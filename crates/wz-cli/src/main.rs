//! `wzd` — command line WZ dumper.
//!
//! Replaces the WinForms front end of the original WZ-Dumper. Everything the GUI
//! could do is a flag here, plus a couple of things it could not: machine
//! readable output, non-zero exit codes on failure, and Ctrl-C that actually
//! stops the dump.

use std::io::IsTerminal;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use clap::{Parser, Subcommand, ValueEnum};
use wz_core::dumper::{Context, DumpOptions, Dumper, Format, LinkType, Reporter};
use wz_core::Structure;

/// Cross-platform WZ dumper, ported from WZ-Dumper (C#).
#[derive(Parser, Debug)]
#[command(name = "wzd", version, about, long_about = None)]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand, Debug)]
enum Command {
    /// Dump a .wz file, .img, or .ms bundle.
    Dump {
        /// File or folder to dump. If omitted, attempts to auto-detect platform MapleStory Data path.
        input: Option<PathBuf>,

        /// Output directory.
        #[arg(short, long)]
        output: PathBuf,

        /// Serialisation format for property trees.
        #[arg(short, long, value_enum, default_value_t = FormatArg::Xml)]
        format: FormatArg,

        /// Write PNG and sound payloads alongside the property trees.
        #[arg(short = 'a', long)]
        assets: bool,

        /// Fast-dump mode: extract raw assets only, skipping XML/JSON serialization.
        #[arg(long)]
        only_assets: bool,

        /// Skip extracting canvas (PNG) images.
        #[arg(long)]
        skip_canvas: bool,

        /// Skip extracting audio/sound assets.
        #[arg(long)]
        skip_sound: bool,

        /// PNG folder layout: "one-level" (<img>/<dir>/1.0.png, default) or "flat" (<img>/ani.1.0.png).
        #[arg(long, value_enum, default_value_t = AssetLayoutArg::OneLevel)]
        asset_layout: AssetLayoutArg,

        /// Continue dumping remaining images when a single image fails.
        #[arg(long)]
        ignore_errors: bool,

        /// Only dump images matching a substring or wildcard pattern (e.g. `*effect*`, `0001.img`).
        #[arg(long)]
        filter: Option<String>,

        /// How to duplicate assets that appear in several places.
        #[arg(short, long, value_enum, default_value_t = LinkArg::Copy)]
        link: LinkArg,

        /// Append the client version to the output folder name.
        #[arg(long)]
        version_in_folder: bool,

        /// Replace an existing output folder instead of creating a `-1` copy.
        #[arg(long)]
        overwrite: bool,

        /// Verify image checksums before dumping. Slower, but catches corruption.
        #[arg(long)]
        verify_checksums: bool,

        /// Number of files to dump concurrently when the input is a folder without asset extraction.
        #[arg(short = 'j', long, default_value_t = 0)]
        threads: usize,

        /// List the files that would be dumped, then stop.
        #[arg(long)]
        dry_run: bool,

        /// Print one line per image as it is written.
        #[arg(long)]
        verbose: bool,

        /// Ctrl-C stops after the current image instead of aborting.
        #[arg(long)]
        graceful_cancel: bool,
    },

    /// Show header, client version, and image counts without dumping.
    Info {
        /// File or folder to inspect. If omitted, attempts to auto-detect platform MapleStory Data path.
        input: Option<PathBuf>,
        /// Emit JSON instead of text.
        #[arg(long)]
        json: bool,
    },

    /// Print the directory tree of an archive.
    Tree {
        /// File or folder to inspect. If omitted, attempts to auto-detect platform MapleStory Data path.
        input: Option<PathBuf>,
        /// Only show entries at or above this depth.
        #[arg(long)]
        max_depth: Option<usize>,
        /// Emit JSON instead of text.
        #[arg(long)]
        json: bool,
    },

    /// Compare two .wz files, images, or archives and generate a diff report.
    Diff {
        /// Baseline (old) WZ file or image.
        old: PathBuf,

        /// Target (new) WZ file or image.
        new: PathBuf,

        /// Output report format: "markdown" or "json".
        #[arg(short, long, value_enum, default_value_t = DiffFormatArg::Markdown)]
        format: DiffFormatArg,

        /// Optional file path to write the diff report to. If omitted, prints to stdout.
        #[arg(short, long)]
        output: Option<PathBuf>,

        /// Only report numerical property changes.
        #[arg(long)]
        numeric_only: bool,

        /// Only report asset (Canvas, Sound, Blob) changes.
        #[arg(long)]
        asset_only: bool,

        /// Substring or path prefix filter.
        #[arg(long)]
        filter: Option<String>,
    },
}

#[derive(Copy, Clone, PartialEq, Eq, Debug, ValueEnum)]
enum DiffFormatArg {
    Markdown,
    Json,
}

#[derive(Copy, Clone, PartialEq, Eq, Debug, ValueEnum)]
enum AssetLayoutArg {
    Flat,
    OneLevel,
}

impl From<AssetLayoutArg> for wz_core::dumper::AssetLayout {
    fn from(a: AssetLayoutArg) -> Self {
        match a {
            AssetLayoutArg::Flat => Self::Flat,
            AssetLayoutArg::OneLevel => Self::OneLevel,
        }
    }
}

#[derive(Copy, Clone, PartialEq, Eq, Debug, ValueEnum)]
enum FormatArg {
    Xml,
    Json,
}

impl From<FormatArg> for Format {
    fn from(f: FormatArg) -> Self {
        match f {
            FormatArg::Xml => Format::Xml,
            FormatArg::Json => Format::Json,
        }
    }
}

#[derive(Copy, Clone, PartialEq, Eq, Debug, ValueEnum)]
enum LinkArg {
    /// A real second copy; always works.
    Copy,
    /// A hard link; same volume only.
    Hard,
    /// A symbolic link; needs elevation on Windows.
    Symbolic,
}

impl From<LinkArg> for LinkType {
    fn from(l: LinkArg) -> Self {
        match l {
            LinkArg::Copy => LinkType::Copy,
            LinkArg::Hard => LinkType::Hard,
            LinkArg::Symbolic => LinkType::Symbolic,
        }
    }
}

use indicatif::{ProgressBar, ProgressStyle};

/// Reports progress either via an indicatif ProgressBar (when stderr is a TTY and not verbose)
/// or plain eprintln lines.
struct StderrReporter {
    verbose: bool,
    bar: Option<ProgressBar>,
    errors: AtomicBool,
    warnings: AtomicBool,
}

impl StderrReporter {
    fn log(&self, msg: impl std::fmt::Display) {
        if let Some(ref bar) = self.bar {
            bar.println(msg.to_string());
        } else {
            eprintln!("{msg}");
        }
    }
}

impl Reporter for StderrReporter {
    fn status(&self, message: &str) {
        if self.bar.is_none() && self.verbose {
            eprintln!("  {message}");
        }
    }

    fn progress_image(&self, name: &str) {
        if let Some(ref bar) = self.bar {
            bar.inc(1);
            bar.set_message(format!("Dumping {name}"));
        } else if self.verbose {
            eprintln!("  Dumping {name}");
        }
    }

    fn error(&self, message: &str) {
        self.errors.store(true, Ordering::Relaxed);
        self.log(format_args!("error: {message}"));
    }

    fn warn(&self, message: &str) {
        self.warnings.store(true, Ordering::Relaxed);
        self.log(format_args!("warning: {message}"));
    }
}

fn resolve_input_path(input: Option<PathBuf>) -> Result<PathBuf, i32> {
    if let Some(p) = input {
        return Ok(p);
    }
    if let Some(p) = wz_core::existing_default_maple_path() {
        return Ok(p);
    }
    eprintln!("error: no input path specified and default MapleStory Data path not found");
    Err(2)
}

fn main() {
    let cli = Cli::parse();

    let code = match cli.command {
        Command::Dump {
            input,
            output,
            format,
            assets,
            only_assets,
            skip_canvas,
            skip_sound,
            asset_layout,
            ignore_errors,
            filter,
            link,
            version_in_folder,
            overwrite,
            verify_checksums,
            threads,
            dry_run,
            verbose,
            graceful_cancel,
        } => {
            let input_path = match resolve_input_path(input) {
                Ok(p) => p,
                Err(code) => std::process::exit(code),
            };
            run_dump(DumpArgs {
                input: input_path,
                threads,
                dry_run,
                verbose,
                graceful_cancel,
                opts: DumpOptions {
                    output_root: output,
                    format: format.into(),
                    link_type: link.into(),
                    extract_assets: assets,
                    only_assets,
                    skip_canvas,
                    skip_sound,
                    asset_layout: asset_layout.into(),
                    ignore_errors,
                    filter,
                    version_in_folder,
                    overwrite,
                    verify_checksums,
                },
            })
        }
        Command::Info { input, json } => {
            let input_path = match resolve_input_path(input) {
                Ok(p) => p,
                Err(code) => std::process::exit(code),
            };
            run_info(&input_path, json)
        }
        Command::Tree {
            input,
            max_depth,
            json,
        } => {
            let input_path = match resolve_input_path(input) {
                Ok(p) => p,
                Err(code) => std::process::exit(code),
            };
            run_tree(&input_path, max_depth, json)
        }
        Command::Diff {
            old,
            new,
            format,
            output,
            numeric_only,
            asset_only,
            filter,
        } => run_diff(old, new, format, output, numeric_only, asset_only, filter),
    };

    std::process::exit(code);
}

struct DumpArgs {
    input: PathBuf,
    threads: usize,
    dry_run: bool,
    verbose: bool,
    graceful_cancel: bool,
    opts: DumpOptions,
}

/// Exit codes: 0 ok, 1 some input failed, 2 bad usage.
fn run_dump(args: DumpArgs) -> i32 {
    if !args.input.exists() {
        eprintln!("error: {} does not exist", args.input.display());
        return 2;
    }
    std::fs::create_dir_all(&args.opts.output_root).ok();

    let input_plan = match wz_core::plan_inputs(&args.input) {
        Ok(plan) => plan,
        Err(e) => {
            eprintln!("error: {e}");
            return 2;
        }
    };
    let mut files: Vec<PathBuf> = input_plan
        .inputs
        .iter()
        .map(|input| input.path.clone())
        .collect();
    // Small archives finish first, leaving the largest files at the tail.
    files.sort_by_key(|path| std::fs::metadata(path).map(|meta| meta.len()).unwrap_or(0));
    if files.is_empty() {
        eprintln!(
            "error: no .wz, .img, .ms or .mn files found in {}",
            args.input.display()
        );
        return 2;
    }

    if args.dry_run {
        let merged_directory =
            args.input.is_dir() && (args.opts.extract_assets || args.opts.only_assets);
        if merged_directory {
            println!(
                "{} archive input(s) would be merged and dumped into {}",
                files.len(),
                args.opts.output_root.display()
            );
        } else {
            println!(
                "{} file(s) would be dumped into {}",
                files.len(),
                args.opts.output_root.display()
            );
        }
        for f in &files {
            println!("  {}", f.display());
            if let Some(input) = input_plan.inputs.iter().find(|input| input.path == *f) {
                for companion in &input.companions {
                    println!(
                        "    companion candidate (KMST1125 rules): {}",
                        companion.display()
                    );
                }
            }
        }
        return 0;
    }

    // TTY progress bar: when stdout or stderr is interactive and verbose is not requested.
    let bar = if !args.verbose
        && (std::io::stderr().is_terminal() || std::io::stdout().is_terminal())
    {
        let pb = ProgressBar::new_spinner();
        let style = ProgressStyle::default_spinner()
            .template("{spinner:.green} [{elapsed_precise}] [{per_sec:.cyan}] {pos} images ({msg:.yellow})")
            .unwrap_or_else(|_| ProgressStyle::default_spinner());
        pb.set_style(style);
        pb.enable_steady_tick(std::time::Duration::from_millis(80));
        Some(pb)
    } else {
        None
    };

    // Ctrl-C: ask every worker to stop at the next image boundary.
    let reporter = Arc::new(StderrReporter {
        verbose: args.verbose,
        bar: bar.clone(),
        errors: AtomicBool::new(false),
        warnings: AtomicBool::new(false),
    });
    let ctx = Context::new(reporter.clone());
    let cancel_ctx = ctx.clone();
    if args.graceful_cancel {
        install_ctrlc(move || cancel_ctx.cancel());
    }

    if args.input.is_dir() && (args.opts.extract_assets || args.opts.only_assets) {
        ctx.status(format!("parsing {}", args.input.display()));
        let (stats, archive_errors) =
            match dump_merged_directory(&args.input, args.opts.clone(), ctx.clone()) {
                Ok(stats) => (stats, 0),
                Err(error) => {
                    ctx.error(format!("{}: {error}", args.input.display()));
                    let stats = wz_core::dumper::Stats {
                        errors: 1,
                        ..wz_core::dumper::Stats::default()
                    };
                    (stats, 1)
                }
            };
        if let Some(pb) = bar {
            pb.finish_and_clear();
        }
        print_summary(&stats, ctx.cancelled());
        return i32::from(
            ctx.cancelled()
                || (!args.opts.ignore_errors
                    && (archive_errors > 0
                        || stats.errors > 0
                        || reporter.errors.load(Ordering::Relaxed))),
        );
    }

    // One structure per worker thread: each owns its file handles, so there is
    // no shared mutable state to lock around.
    let workers = if args.threads == 0 {
        std::thread::available_parallelism()
            .map(|n| n.get())
            .unwrap_or(1)
    } else {
        args.threads
    }
    .min(files.len())
    .max(1);

    let queue = Arc::new(Mutex::new(files.into_iter()));
    let mut handles = Vec::with_capacity(workers);
    for _ in 0..workers {
        let queue = Arc::clone(&queue);
        let ctx = ctx.clone();
        let opts = args.opts.clone();
        handles.push(std::thread::spawn(move || {
            let mut stats = wz_core::dumper::Stats::default();
            let mut archive_errors = 0usize;
            loop {
                if ctx.cancelled() {
                    break;
                }
                let next = { queue.lock().unwrap().next() };
                let path = match next {
                    Some(p) => p,
                    None => break,
                };
                match dump_one(&path, opts.clone(), &ctx) {
                    Ok(s) => {
                        stats.images_dumped += s.images_dumped;
                        stats.assets_written += s.assets_written;
                        stats.links_created += s.links_created;
                        stats.links_fallback += s.links_fallback;
                        stats.errors += s.errors;
                        stats.warnings += s.warnings;
                    }
                    Err(e) => {
                        ctx.error(format!("{}: {e}", path.display()));
                        stats.errors += 1;
                        archive_errors += 1;
                    }
                }
            }
            (stats, archive_errors)
        }));
    }
    let mut total = wz_core::dumper::Stats::default();
    let mut total_archive_errors = 0usize;
    let mut worker_panics = 0usize;
    for h in handles {
        match h.join() {
            Ok((s, ae)) => {
                total.images_dumped += s.images_dumped;
                total.assets_written += s.assets_written;
                total.links_created += s.links_created;
                total.links_fallback += s.links_fallback;
                total.errors += s.errors;
                total.warnings += s.warnings;
                total_archive_errors += ae;
            }
            Err(_) => {
                eprintln!("error: a dump worker panicked");
                total.errors += 1;
                worker_panics += 1;
            }
        }
    }

    if let Some(pb) = bar {
        pb.finish_and_clear();
    }

    let cancelled = ctx.cancelled();
    print_summary(&total, cancelled);

    // Cancelling and thread panics are always fatal failures. When ignore_errors is set,
    // archive and per-image extraction errors are reported in stats and stderr but do not
    // cause run_dump to return a non-zero exit code.
    let failed = cancelled
        || worker_panics > 0
        || (!args.opts.ignore_errors
            && (total_archive_errors > 0
                || total.errors > 0
                || reporter.errors.load(Ordering::Relaxed)));
    i32::from(failed)
}

fn print_summary(stats: &wz_core::dumper::Stats, cancelled: bool) {
    println!(
        "{} image(s), {} asset(s), {} link(s){}, {} error(s), {} warning(s){}",
        stats.images_dumped,
        stats.assets_written,
        stats.links_created,
        if stats.links_fallback > 0 {
            format!(" ({} fallback)", stats.links_fallback)
        } else {
            String::new()
        },
        stats.errors,
        stats.warnings,
        if cancelled { " [cancelled]" } else { "" }
    );
}

fn dump_merged_directory(
    path: &Path,
    opts: DumpOptions,
    ctx: Context,
) -> wz_core::Result<wz_core::dumper::Stats> {
    let mut structure = Structure::load(path)?;
    if structure.use_list_wz {
        return Ok(wz_core::dumper::Stats::default());
    }
    let mut dumper = Dumper::with_context(&mut structure, opts, ctx);
    dumper.dump_all()?;
    Ok(wz_core::dumper::Stats {
        images_dumped: dumper.stats.images_dumped,
        assets_written: dumper.stats.assets_written,
        links_created: dumper.stats.links_created,
        links_fallback: dumper.stats.links_fallback,
        errors: dumper.stats.errors,
        warnings: dumper.stats.warnings,
    })
}

/// Dump a single file and report its stats.
fn dump_one(
    path: &Path,
    opts: DumpOptions,
    ctx: &Context,
) -> wz_core::Result<wz_core::dumper::Stats> {
    ctx.status(format!("parsing {}", path.display()));
    let mut wz = Structure::load(path)?;
    if wz.use_list_wz {
        // `List.wz` only names its siblings; there is nothing to serialise.
        return Ok(wz_core::dumper::Stats::default());
    }

    let mut dumper = Dumper::with_context(&mut wz, opts, ctx.clone());
    dumper.dump_all()?;
    let stats = wz_core::dumper::Stats {
        images_dumped: dumper.stats.images_dumped,
        assets_written: dumper.stats.assets_written,
        links_created: dumper.stats.links_created,
        links_fallback: dumper.stats.links_fallback,
        errors: dumper.stats.errors,
        warnings: dumper.stats.warnings,
    };
    Ok(stats)
}

/// Print archive metadata: format, client version, encryption, counts.
fn run_info(input: &Path, json: bool) -> i32 {
    let wz = match Structure::load(input) {
        Ok(w) => w,
        Err(e) => {
            eprintln!("error: {}: {e}", input.display());
            return 1;
        }
    };

    if json {
        let files: Vec<serde_json::Value> = wz
            .files
            .iter()
            .map(|f| {
                let mut m = serde_json::Map::new();
                m.insert("path".into(), f.path.display().to_string().into());
                m.insert("kind".into(), format!("{:?}", f.kind).to_lowercase().into());
                if let Some(h) = &f.header {
                    m.insert("header".into(), h.label().into());
                    if !h.copyright_text().is_empty() {
                        m.insert("copyright".into(), h.copyright_text().into());
                    }
                }
                serde_json::Value::Object(m)
            })
            .collect();

        let mut root = serde_json::Map::new();
        root.insert("input".into(), input.display().to_string().into());
        root.insert("image_count".into(), wz.image_count.into());
        root.insert("node_count".into(), wz.node_count(wz.root).into());
        root.insert(
            "version".into(),
            match wz.version {
                Some(v) => v.into(),
                None => serde_json::Value::Null,
            },
        );
        root.insert("encryption".into(), wz.encryption.clone().into());
        root.insert("files".into(), serde_json::Value::Array(files));
        root.insert("use_list_wz".into(), wz.use_list_wz.into());
        root.insert("list_entries".into(), wz.list.len().into());
        println!(
            "{}",
            serde_json::to_string_pretty(&root).unwrap_or_default()
        );
        return 0;
    }

    println!("input       {}", input.display());
    for f in &wz.files {
        let detail = match &f.header {
            Some(h) if !h.copyright_text().is_empty() => {
                format!("{}  ({})", h.label(), h.copyright_text())
            }
            Some(h) => h.label(),
            None => format!("{:?}", f.kind),
        };
        println!("  {:<28} {}", f.path.display(), detail);
    }
    println!(
        "version     {}",
        wz.version
            .map(|v| v.to_string())
            .unwrap_or_else(|| "unknown".into())
    );
    println!("encryption  {}", wz.encryption);
    println!("images      {}", wz.image_count);
    println!("nodes       {}", wz.node_count(wz.root));
    if wz.use_list_wz {
        println!("list.wz     {} entr(ies)", wz.list.len());
    }
    0
}

/// Print the directory tree of an archive without parsing any image payloads.
fn run_tree(input: &Path, max_depth: Option<usize>, json: bool) -> i32 {
    let mut wz = match Structure::load(input) {
        Ok(w) => w,
        Err(e) => {
            eprintln!("error: {}: {e}", input.display());
            return 1;
        }
    };

    if json {
        let mut items: Vec<serde_json::Value> = Vec::new();
        let root = wz.root;
        collect_tree_json(&mut wz, root, 0, max_depth, &mut items);
        println!(
            "{}",
            serde_json::to_string_pretty(&serde_json::Value::Array(items)).unwrap_or_default()
        );
        return 0;
    }

    let root = wz.root;
    print_tree_text(&mut wz, root, 0, max_depth);
    0
}

/// A JSON node: `{"name", "depth", "image", "children": [...]}`.
fn collect_tree_json(
    wz: &mut Structure,
    node: wz_core::NodeId,
    depth: usize,
    max: Option<usize>,
    out: &mut Vec<serde_json::Value>,
) {
    if let Some(m) = max {
        if depth > m {
            return;
        }
    }
    let entry_data = wz.node_entry(node);
    let data = wz.tree.get(node);
    let mut m = serde_json::Map::new();
    m.insert("name".into(), entry_data.name.into());
    m.insert("depth".into(), depth.into());
    if data.image.is_some() {
        m.insert("image".into(), true.into());
    }
    if !entry_data.is_property {
        m.insert("value_type".into(), entry_data.value_type.into());
    }
    let mut entry = serde_json::Value::Object(m);

    let children = data.children.clone();
    if !children.is_empty() {
        let mut kids: Vec<serde_json::Value> = Vec::new();
        for c in children {
            collect_tree_json(wz, c, depth + 1, max, &mut kids);
        }
        if let serde_json::Value::Object(obj) = &mut entry {
            obj.insert("children".into(), serde_json::Value::Array(kids));
        }
    }
    out.push(entry);
}

fn print_tree_text(wz: &mut Structure, node: wz_core::NodeId, depth: usize, max: Option<usize>) {
    if let Some(m) = max {
        if depth > m {
            return;
        }
    }
    let data = wz.tree.get(node);
    let kind = match &data.value {
        Some(v) => format!(" <{}>", v.xml_tag()),
        None => String::new(),
    };
    let marker = if data.image.is_some() { " [img]" } else { "" };
    println!("{}{}{}{}", "  ".repeat(depth), data.text, kind, marker);
    for c in data.children.clone() {
        print_tree_text(wz, c, depth + 1, max);
    }
}

/// Run WZ diff engine between two archive structures.
fn run_diff(
    old_path: PathBuf,
    new_path: PathBuf,
    format: DiffFormatArg,
    output: Option<PathBuf>,
    numeric_only: bool,
    asset_only: bool,
    filter: Option<String>,
) -> i32 {
    let mut old_wz = match Structure::load(&old_path) {
        Ok(s) => s,
        Err(e) => {
            eprintln!(
                "error: failed to load baseline WZ ({}): {e}",
                old_path.display()
            );
            return 1;
        }
    };
    let mut new_wz = match Structure::load(&new_path) {
        Ok(s) => s,
        Err(e) => {
            eprintln!(
                "error: failed to load target WZ ({}): {e}",
                new_path.display()
            );
            return 1;
        }
    };

    let opts = wz_diff::DiffOptions {
        numeric_only,
        asset_only,
        path_filter: filter,
        ..Default::default()
    };

    let differ = wz_diff::WzDiffer::with_options(opts);
    let old_label = old_path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("baseline");
    let new_label = new_path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("target");

    let result = differ.diff_structures(&mut old_wz, &mut new_wz, old_label, new_label);

    let content = match format {
        DiffFormatArg::Markdown => wz_diff::format_markdown(&result),
        DiffFormatArg::Json => match wz_diff::to_json_pretty(&result) {
            Ok(s) => s,
            Err(e) => {
                eprintln!("error: failed to format JSON report: {e}");
                return 1;
            }
        },
    };

    if let Some(out_path) = output {
        if let Err(e) = std::fs::write(&out_path, &content) {
            eprintln!(
                "error: failed to write diff report to {}: {e}",
                out_path.display()
            );
            return 1;
        }
        eprintln!("Diff report written to {}", out_path.display());
    } else {
        println!("{content}");
    }

    0
}

/// Install a Ctrl-C handler.
///
/// Only Windows is wired up: it needs a `extern "system"` callback, which cannot
/// capture. Other platforms keep working — the flag is always reachable through
/// the library's `Context`, and `--graceful-cancel` documents the intent.
#[cfg(windows)]
fn install_ctrlc<F: Fn() + Send + Sync + 'static>(f: F) {
    use std::sync::OnceLock;
    // The handler must outlive main, so the closure is leaked once.
    static CALLBACK: OnceLock<&'static (dyn Fn() + Send + Sync)> = OnceLock::new();
    CALLBACK.get_or_init(|| {
        let boxed: &'static (dyn Fn() + Send + Sync) = Box::leak(Box::new(f));
        boxed
    });

    extern "system" fn handler(_event: u32) -> u32 {
        if let Some(cb) = CALLBACK.get() {
            cb();
        }
        // Handled: do not let the process die mid-write.
        1
    }

    // SAFETY: `handler` matches the Win32 signature and only touches statics.
    unsafe {
        SetConsoleCtrlHandler(Some(handler), 1);
    }
}

#[cfg(not(windows))]
fn install_ctrlc<F: Fn() + Send + Sync + 'static>(_f: F) {}

#[cfg(windows)]
extern "system" {
    fn SetConsoleCtrlHandler(
        handler: Option<unsafe extern "system" fn(u32) -> u32>,
        add: i32,
    ) -> i32;
}
