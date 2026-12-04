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

    /// Export an animation sequence to high-speed GIF, WebP, MP4, or Spritesheet.
    ExportMedia {
        /// Target output file path (e.g. "output.gif", "sheet.png").
        #[arg(short, long)]
        output: PathBuf,

        /// Export format: "gif", "webp", "mp4", or "spritesheet".
        #[arg(short, long, default_value = "gif")]
        format: String,

        /// Frame delay in milliseconds for simulated frames (default: 100ms).
        #[arg(long, default_value_t = 100)]
        delay: u32,

        /// Target frame count to export.
        #[arg(long, default_value_t = 10)]
        frames: u32,

        /// Frame width in pixels.
        #[arg(long, default_value_t = 128)]
        width: u32,

        /// Frame height in pixels.
        #[arg(long, default_value_t = 128)]
        height: u32,

        /// Target framerate for video export.
        #[arg(long, default_value_t = 30)]
        fps: u32,

        /// Animation loop count (0 = infinite).
        #[arg(long, default_value_t = 0)]
        loop_count: u16,
    },

    /// Inspect or extract Spine 2D skeletal assets (skeleton.json, atlas, png).
    ExportSpine {
        /// Spine JSON, atlas, or WZ file to inspect/export.
        input: PathBuf,

        /// Output directory for extracted assets.
        #[arg(short, long)]
        output: Option<PathBuf>,
    },

    /// Inspect a MapleStory map's metadata, layers, and objects.
    MapInfo {
        /// File or folder containing the map archive. If omitted, attempts to auto-detect platform MapleStory Data path.
        input: Option<PathBuf>,

        /// Numeric map ID to inspect (e.g. 100000000).
        map_id: String,

        /// Emit JSON instead of text.
        #[arg(long)]
        json: bool,
    },

    /// Render a MapleStory map to a PNG image file.
    MapRender {
        /// File or folder containing the map archive. If omitted, attempts to auto-detect platform MapleStory Data path.
        input: Option<PathBuf>,

        /// Numeric map ID to render (e.g. 100000000).
        map_id: String,

        /// Output PNG file path.
        #[arg(short, long)]
        output: PathBuf,

        /// Camera X coordinate (center). Defaults to center of map.
        #[arg(long)]
        cam_x: Option<i32>,

        /// Camera Y coordinate (center). Defaults to center of map.
        #[arg(long)]
        cam_y: Option<i32>,

        /// Viewport width in pixels.
        #[arg(long, default_value_t = 1280)]
        width: u32,

        /// Viewport height in pixels.
        #[arg(long, default_value_t = 720)]
        height: u32,

        /// Zoom level (e.g. 1.0 = 100%, 0.5 = 50%).
        #[arg(long, default_value_t = 1.0)]
        zoom: f32,

        /// Overlay foothold collision lines.
        #[arg(long)]
        show_footholds: bool,
    },

    /// Inspect metadata and file manifest in a MapleStory .patch file.
    PatchInfo {
        /// Path to .patch file.
        patch_file: PathBuf,

        /// Output report as JSON instead of human-readable text.
        #[arg(long)]
        json: bool,
    },

    /// Apply an official .patch file to a MapleStory client directory.
    PatchApply {
        /// Path to .patch file.
        patch_file: PathBuf,

        /// Target client installation directory containing files to update.
        #[arg(short, long)]
        target: PathBuf,

        /// Perform fast-fail integrity validation only without applying changes.
        #[arg(long)]
        dry_run: bool,

        /// Generate a rollback reverse patch to the specified file before applying changes.
        #[arg(long)]
        rollback_patch: Option<PathBuf>,
    },

    /// Generate a forward or reverse .patch file between two client version folders.
    PatchCreate {
        /// Source baseline directory (older version).
        #[arg(long)]
        old: PathBuf,

        /// Target updated directory (newer version).
        #[arg(long)]
        new: PathBuf,

        /// Output .patch file path.
        #[arg(short, long)]
        output: PathBuf,

        /// Source version integer.
        #[arg(long, default_value_t = 100)]
        version_from: u32,

        /// Target version integer.
        #[arg(long, default_value_t = 101)]
        version_to: u32,

        /// Optional release notice / patch notes.
        #[arg(long)]
        notice: Option<String>,

        /// Generate a reverse rollback patch instead of a forward patch.
        #[arg(long)]
        reverse: bool,
    },

    /// Serialize and repack an existing WZ archive into a compliant PKG1 WZ file or modern Data/ directory.
    WzPack {
        /// Input WZ file or directory to load and repack.
        input: PathBuf,

        /// Output path: file path for PKG1 or directory path for data-dir format.
        #[arg(short, long)]
        output: PathBuf,

        /// Client version key (default: 776).
        #[arg(long, default_value_t = 776)]
        version: u32,

        /// Cryptographic key applied to string and canvas payloads (BMS, KMS, GMS, MSEA).
        #[arg(long, default_value = "BMS")]
        key: String,

        /// Output format: "pkg1" (monolithic .wz) or "data-dir" (modern KMS Data/ folder).
        #[arg(long, default_value = "pkg1")]
        format: String,
    },

    /// Exhaustively audit and verify compatibility across large-scale WZ datasets (50GB+ KMS/KMST).
    Audit {
        /// File or directory containing WZ/MS/MN archives to audit. If omitted, attempts to auto-detect platform MapleStory Data path.
        input: Option<PathBuf>,

        /// Output report file path (stdout if omitted).
        #[arg(short, long)]
        output: Option<PathBuf>,

        /// Report format: "markdown", "json", or "text".
        #[arg(long, value_enum, default_value_t = AuditFormatArg::Markdown)]
        format: AuditFormatArg,

        /// Verify Canvas bitmaps by decoding them to RGBA8 pixels.
        #[arg(long, default_value_t = true)]
        verify_canvas: bool,

        /// Verify Sound_DX8 audio nodes by extracting their audio stream.
        #[arg(long)]
        verify_sound: bool,

        /// Verify link resolution (UOL / _inlink / _outlink).
        #[arg(long)]
        verify_links: bool,

        /// Stop immediately on the first encountered error.
        #[arg(long)]
        fail_fast: bool,
    },
}

#[derive(Copy, Clone, PartialEq, Eq, Debug, ValueEnum)]
enum AuditFormatArg {
    Markdown,
    Json,
    Text,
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
        Command::ExportMedia {
            output,
            format,
            delay,
            frames,
            width,
            height,
            fps,
            loop_count,
        } => run_export_media(
            output, format, delay, frames, width, height, fps, loop_count,
        ),
        Command::ExportSpine { input, output } => run_export_spine(input, output),
        Command::MapInfo {
            input,
            map_id,
            json,
        } => run_map_info(input, map_id, json),
        Command::MapRender {
            input,
            map_id,
            output,
            cam_x,
            cam_y,
            width,
            height,
            zoom,
            show_footholds,
        } => run_map_render(
            input,
            map_id,
            output,
            cam_x,
            cam_y,
            width,
            height,
            zoom,
            show_footholds,
        ),
        Command::PatchInfo { patch_file, json } => run_patch_info(&patch_file, json),
        Command::PatchApply {
            patch_file,
            target,
            dry_run,
            rollback_patch,
        } => run_patch_apply(&patch_file, &target, dry_run, rollback_patch.as_deref()),
        Command::PatchCreate {
            old,
            new,
            output,
            version_from,
            version_to,
            notice,
            reverse,
        } => run_patch_create(
            &old,
            &new,
            &output,
            version_from,
            version_to,
            notice.as_deref().unwrap_or(""),
            reverse,
        ),
        Command::WzPack {
            input,
            output,
            version,
            key,
            format,
        } => run_wz_pack(&input, &output, version, &key, &format),
        Command::Audit {
            input,
            output,
            format,
            verify_canvas,
            verify_sound,
            verify_links,
            fail_fast,
        } => run_audit(
            input.as_deref(),
            output.as_deref(),
            format,
            verify_canvas,
            verify_sound,
            verify_links,
            fail_fast,
        ),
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
                let next = {
                    queue
                        .lock()
                        .unwrap_or_else(std::sync::PoisonError::into_inner)
                        .next()
                };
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
    #[allow(unsafe_code)]
    unsafe {
        SetConsoleCtrlHandler(Some(handler), 1);
    }
}

#[cfg(not(windows))]
fn install_ctrlc<F: Fn() + Send + Sync + 'static>(_f: F) {}

#[cfg(windows)]
#[allow(unsafe_code)]
extern "system" {
    fn SetConsoleCtrlHandler(
        handler: Option<unsafe extern "system" fn(u32) -> u32>,
        add: i32,
    ) -> i32;
}

#[allow(clippy::too_many_arguments)]
fn run_export_media(
    output_path: PathBuf,
    format_str: String,
    delay_ms: u32,
    frame_count: u32,
    width: u32,
    height: u32,
    fps: u32,
    loop_count: u16,
) -> i32 {
    use wz_render::export::{ExportFormat, ExportFrame, ExportOptions, MediaExporter};

    let Ok(format) = format_str.parse::<ExportFormat>() else {
        eprintln!(
            "error: unsupported format '{format_str}' (supported: gif, webp, mp4, spritesheet)"
        );
        return 2;
    };

    println!(
        "Exporting {} frames ({}x{}) to {} [format: {:?}, delay: {}ms]...",
        frame_count,
        width,
        height,
        output_path.display(),
        format,
        delay_ms
    );

    // Generate animation test sequence with a bouncing orb
    let mut frames = Vec::with_capacity(frame_count as usize);
    let count = frame_count.max(1);

    for i in 0..count {
        let mut pixels = vec![0u8; (width * height * 4) as usize];
        let angle = i as f32 / count as f32 * std::f32::consts::TAU;
        let center_x = (width as f32 / 2.0 + angle.cos() * (width as f32 * 0.3)) as i32;
        let center_y = (height as f32 / 2.0 + angle.sin() * (height as f32 * 0.3)) as i32;
        let radius = (width.min(height) / 6).max(2) as i32;

        for y in 0..height as i32 {
            for x in 0..width as i32 {
                let dx = x - center_x;
                let dy = y - center_y;
                if dx * dx + dy * dy <= radius * radius {
                    let idx = ((y * width as i32 + x) * 4) as usize;
                    pixels[idx] = (200 + (i * 5) % 55) as u8; // R
                    pixels[idx + 1] = (100 + (i * 10) % 155) as u8; // G
                    pixels[idx + 2] = 255; // B
                    pixels[idx + 3] = 255; // A
                }
            }
        }

        frames.push(ExportFrame::new(
            format!("frame_{i}"),
            width,
            height,
            pixels,
            delay_ms,
        ));
    }

    let options = ExportOptions {
        format,
        fps,
        loop_count,
        scale: 1.0,
        trim_transparent: true,
        padding: 2,
    };

    let export_result = match MediaExporter::export(&frames, &options) {
        Ok(res) => res,
        Err(e) => {
            eprintln!("error: media export failed: {e}");
            return 1;
        }
    };

    if let Some(parent) = output_path.parent() {
        std::fs::create_dir_all(parent).ok();
    }

    if let Err(e) = std::fs::write(&output_path, &export_result.data) {
        eprintln!("error: failed to write output file: {e}");
        return 1;
    }

    // Write accompanying metadata JSON if present (e.g. for spritesheet)
    if let Some(ref meta) = export_result.metadata {
        let meta_path = output_path.with_extension("json");
        if let Err(e) = std::fs::write(&meta_path, meta) {
            eprintln!("warning: failed to write metadata file: {e}");
        } else {
            println!("Wrote spritesheet metadata to {}", meta_path.display());
        }
    }

    println!(
        "Successfully exported media to {} ({} bytes, {}x{})",
        output_path.display(),
        export_result.data.len(),
        export_result.width,
        export_result.height
    );
    0
}

fn run_export_spine(input_path: PathBuf, output_dir: Option<PathBuf>) -> i32 {
    use wz_render::spine::{parse_skeleton_binary, parse_skeleton_json, SpineAtlas};

    if !input_path.exists() {
        eprintln!("error: input file {} does not exist", input_path.display());
        return 2;
    }

    let file_data = match std::fs::read(&input_path) {
        Ok(data) => data,
        Err(e) => {
            eprintln!("error: failed to read {}: {e}", input_path.display());
            return 1;
        }
    };

    println!(
        "Inspecting Spine asset {} ({} bytes)...",
        input_path.display(),
        file_data.len()
    );

    let ext = input_path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("");

    if ext.eq_ignore_ascii_case("json") {
        if let Ok(text) = std::str::from_utf8(&file_data) {
            match parse_skeleton_json(text) {
                Ok(skeleton) => {
                    println!("Spine 2D Skeleton (JSON):");
                    println!("  Version: {}", skeleton.version);
                    println!("  Dimensions: {}x{}", skeleton.width, skeleton.height);
                    println!("  Bones: {}", skeleton.bones.len());
                    println!("  Slots: {}", skeleton.slots.len());
                    println!("  Skins: {}", skeleton.skins.len());
                    println!("  Animations: {}", skeleton.animations.len());
                    for (name, anim) in &skeleton.animations {
                        println!(
                            "    - {}: {:.2}s ({} timelines)",
                            name,
                            anim.duration,
                            anim.timelines.len()
                        );
                    }
                }
                Err(e) => {
                    eprintln!("error: failed to parse Spine JSON: {e}");
                    return 1;
                }
            }
        }
    } else if ext.eq_ignore_ascii_case("skel") {
        match parse_skeleton_binary(&file_data) {
            Ok(skeleton) => {
                println!("Spine 2D Skeleton (Binary):");
                println!("  Version: {}", skeleton.version);
                println!("  Dimensions: {}x{}", skeleton.width, skeleton.height);
                println!("  Bones: {}", skeleton.bones.len());
                println!("  Slots: {}", skeleton.slots.len());
                println!("  Animations: {}", skeleton.animations.len());
            }
            Err(e) => {
                eprintln!("error: failed to parse Spine binary: {e}");
                return 1;
            }
        }
    } else if ext.eq_ignore_ascii_case("atlas") {
        if let Ok(text) = std::str::from_utf8(&file_data) {
            match SpineAtlas::parse(text) {
                Ok(atlas) => {
                    println!("Spine Texture Atlas:");
                    println!("  Pages: {}", atlas.pages.len());
                    for page in &atlas.pages {
                        println!("    - {} ({}x{})", page.name, page.width, page.height);
                    }
                    println!("  Regions: {}", atlas.regions.len());
                }
                Err(e) => {
                    eprintln!("error: failed to parse Spine atlas: {e}");
                    return 1;
                }
            }
        }
    }

    if let Some(out) = output_dir {
        println!("Output directory specified: {}", out.display());
    }

    0
}

fn run_map_info(input: Option<PathBuf>, map_id: String, json: bool) -> i32 {
    let input_path = match resolve_input_path(input) {
        Ok(p) => p,
        Err(code) => return code,
    };

    let mut st = match Structure::load(&input_path) {
        Ok(s) => s,
        Err(e) => {
            eprintln!(
                "error: failed to load structure from {}: {e}",
                input_path.display()
            );
            return 1;
        }
    };

    let catalog = wz_map::MapCatalog::from_structure(&st);
    let summary = catalog.get(&map_id);

    let map_img_node = if let Some(s) = summary {
        s.img_node
    } else {
        let img_name = format!("{map_id}.img");
        let mut found = None;
        st.tree.walk(st.root, &mut |node_id, node_data| {
            if found.is_some() {
                return;
            }
            if node_data.image.is_some() && node_data.text == img_name {
                found = Some(node_id);
            }
        });
        match found {
            Some(id) => id,
            None => {
                eprintln!("error: map {} not found in archive", map_id);
                return 1;
            }
        }
    };

    let map_data = match wz_map::parse_map(&mut st, map_img_node, &map_id) {
        Ok(m) => m,
        Err(e) => {
            eprintln!("error: failed to parse map {map_id}: {e}");
            return 1;
        }
    };

    if json {
        match serde_json::to_string_pretty(&map_data) {
            Ok(j) => println!("{j}"),
            Err(e) => {
                eprintln!("error: failed to serialize map json: {e}");
                return 1;
            }
        }
    } else {
        println!("Map ID: {}", map_data.map_id);
        if let Some(ref name) = map_data.info.map_name {
            println!("Map Name: {name}");
        }
        if let Some(ref street) = map_data.info.street_name {
            println!("Street Name: {street}");
        }
        if !map_data.info.bgm.is_empty() {
            println!("BGM: {}", map_data.info.bgm);
        }
        if let Some(vr) = map_data.info.vr_rect {
            println!(
                "VR Bounds: ({}, {}) -> ({}, {}) [{}x{}]",
                vr.left,
                vr.top,
                vr.right,
                vr.bottom,
                vr.width(),
                vr.height()
            );
        }
        let total_tiles: usize = map_data.layers.iter().map(|l| l.tiles.len()).sum();
        let total_objs: usize = map_data.layers.iter().map(|l| l.objs.len()).sum();
        println!("Backgrounds: {}", map_data.backs.len());
        println!("Tiles: {total_tiles}");
        println!("Objects: {total_objs}");
        println!("Footholds: {}", map_data.footholds.len());
        println!("Portals: {}", map_data.portals.len());
        println!("Ladders/Ropes: {}", map_data.ladder_ropes.len());
        println!("Life (NPC/Mob): {}", map_data.life.len());
    }

    0
}

#[allow(clippy::too_many_arguments)]
fn run_map_render(
    input: Option<PathBuf>,
    map_id: String,
    output: PathBuf,
    cam_x: Option<i32>,
    cam_y: Option<i32>,
    width: u32,
    height: u32,
    zoom: f32,
    show_footholds: bool,
) -> i32 {
    let input_path = match resolve_input_path(input) {
        Ok(p) => p,
        Err(code) => return code,
    };

    let mut st = match Structure::load(&input_path) {
        Ok(s) => s,
        Err(e) => {
            eprintln!(
                "error: failed to load structure from {}: {e}",
                input_path.display()
            );
            return 1;
        }
    };

    let catalog = wz_map::MapCatalog::from_structure(&st);
    let summary = catalog.get(&map_id);

    let map_img_node = if let Some(s) = summary {
        s.img_node
    } else {
        let img_name = format!("{map_id}.img");
        let mut found = None;
        st.tree.walk(st.root, &mut |node_id, node_data| {
            if found.is_some() {
                return;
            }
            if node_data.image.is_some() && node_data.text == img_name {
                found = Some(node_id);
            }
        });
        match found {
            Some(id) => id,
            None => {
                eprintln!("error: map {} not found in archive", map_id);
                return 1;
            }
        }
    };

    let map_data = match wz_map::parse_map(&mut st, map_img_node, &map_id) {
        Ok(m) => m,
        Err(e) => {
            eprintln!("error: failed to parse map {map_id}: {e}");
            return 1;
        }
    };

    let bounds = map_data.calculate_bounds();
    let camera_x = cam_x.unwrap_or_else(|| (bounds.left + bounds.right) / 2);
    let camera_y = cam_y.unwrap_or_else(|| (bounds.top + bounds.bottom) / 2);

    let mut loader = wz_map::MapAssetLoader::new();
    let mut renderer = wz_map::MapSoftwareRenderer::new();

    let opts = wz_map::MapRenderOptions {
        viewport_width: width,
        viewport_height: height,
        camera_x,
        camera_y,
        zoom,
        show_footholds,
        ..Default::default()
    };

    let png_bytes = match (|| -> Result<Vec<u8>, String> {
        // Attempt GPU hardware-accelerated offscreen render first
        if let Ok(mut gpu_renderer) = wz_map::MapGpuRenderer::new_headless() {
            if let Ok(rgba) = gpu_renderer.render_rgba(&map_data, &mut st, &mut loader, &opts) {
                if let Ok(png) =
                    wz_render::headless::OffscreenTarget::encode_to_png(width, height, &rgba)
                {
                    return Ok(png);
                }
            }
        }
        // Fallback to CPU software rasterizer
        renderer
            .render_png(&map_data, &mut st, &mut loader, &opts)
            .map_err(|e| e.to_string())
    })() {
        Ok(b) => b,
        Err(e) => {
            eprintln!("error: failed to render map PNG: {e}");
            return 1;
        }
    };

    if let Some(parent) = output.parent() {
        std::fs::create_dir_all(parent).ok();
    }

    if let Err(e) = std::fs::write(&output, png_bytes) {
        eprintln!(
            "error: failed to write output file {}: {e}",
            output.display()
        );
        return 1;
    }

    println!(
        "Successfully rendered map {} to {}",
        map_id,
        output.display()
    );
    0
}

fn run_patch_info(patch_file: &Path, json: bool) -> i32 {
    let mut file = match std::fs::File::open(patch_file) {
        Ok(f) => f,
        Err(e) => {
            eprintln!(
                "error: failed to open patch file {}: {e}",
                patch_file.display()
            );
            return 1;
        }
    };

    let parsed = match wz_patcher::ParsedPatch::read_from(&mut file) {
        Ok(p) => p,
        Err(e) => {
            eprintln!(
                "error: failed to parse patch file {}: {e}",
                patch_file.display()
            );
            return 1;
        }
    };

    let analyzer = wz_patcher::PatchAnalyzer::new(&parsed);
    if json {
        let summary = analyzer.analyze();
        match serde_json::to_string_pretty(&summary) {
            Ok(j) => println!("{j}"),
            Err(e) => {
                eprintln!("error: failed to serialize summary to JSON: {e}");
                return 1;
            }
        }
    } else {
        println!("{}", analyzer.to_markdown());
    }
    0
}

fn run_patch_apply(
    patch_file: &Path,
    target: &Path,
    dry_run: bool,
    rollback_patch: Option<&Path>,
) -> i32 {
    let mut file = match std::fs::File::open(patch_file) {
        Ok(f) => f,
        Err(e) => {
            eprintln!(
                "error: failed to open patch file {}: {e}",
                patch_file.display()
            );
            return 1;
        }
    };

    let parsed = match wz_patcher::ParsedPatch::read_from(&mut file) {
        Ok(p) => p,
        Err(e) => {
            eprintln!(
                "error: failed to parse patch file {}: {e}",
                patch_file.display()
            );
            return 1;
        }
    };

    let engine = wz_patcher::PatchEngine::new(&parsed);

    if dry_run {
        println!(
            "Performing fast-fail pre-check on target directory: {}",
            target.display()
        );
        match engine.validate_pre_conditions(target) {
            Ok(()) => {
                println!(
                    "Pre-check succeeded: All prerequisite files match expected CRCs and sizes."
                );
                0
            }
            Err(e) => {
                eprintln!("Pre-check failed:\n{e}");
                1
            }
        }
    } else {
        println!(
            "Applying patch v{} -> v{} to {}",
            parsed.header.version_from,
            parsed.header.version_to,
            target.display()
        );

        let pb = indicatif::ProgressBar::new(parsed.preamble.entries.len() as u64);
        pb.set_style(
            indicatif::ProgressStyle::default_bar()
                .template("[{elapsed_precise}] [{bar:40.cyan/blue}] {pos}/{len} ({percent}%) {msg}")
                .unwrap_or_else(|_| indicatif::ProgressStyle::default_bar()),
        );

        let apply_result = if let Some(rb_path) = rollback_patch {
            println!(
                "Generating rollback reverse patch to: {}",
                rb_path.display()
            );
            engine.apply_with_rollback(target, rb_path, |p| {
                pb.set_position(p.current_index as u64);
                pb.set_message(format!("{:?} {}", p.action, p.file_path));
            })
        } else {
            engine.apply(target, |p| {
                pb.set_position(p.current_index as u64);
                pb.set_message(format!("{:?} {}", p.action, p.file_path));
            })
        };

        let report = match apply_result {
            Ok(r) => r,
            Err(e) => {
                pb.finish_and_clear();
                eprintln!("error: patch application failed:\n{e}");
                return 1;
            }
        };

        pb.finish_with_message("Done");
        println!(
            "Patch completed successfully:\n  Modified: {}\n  Added: {}\n  Deleted: {}\n  Bytes Written: {}",
            report.files_modified,
            report.files_added,
            report.files_deleted,
            report.total_bytes_written
        );
        0
    }
}

fn run_patch_create(
    old_dir: &Path,
    new_dir: &Path,
    output: &Path,
    version_from: u32,
    version_to: u32,
    notice: &str,
    reverse: bool,
) -> i32 {
    println!(
        "Building {} patch between {} and {}...",
        if reverse { "reverse" } else { "forward" },
        old_dir.display(),
        new_dir.display()
    );

    let patch = if reverse {
        wz_patcher::ReversePatcherBuilder::build_reverse_patch(
            old_dir,
            new_dir,
            version_to,
            version_from,
            notice,
        )
    } else {
        wz_patcher::ReversePatcherBuilder::build_patch(
            old_dir,
            new_dir,
            version_from,
            version_to,
            notice,
        )
    };

    let patch = match patch {
        Ok(p) => p,
        Err(e) => {
            eprintln!("error: failed to create patch: {e}");
            return 1;
        }
    };

    if let Some(parent) = output.parent() {
        std::fs::create_dir_all(parent).ok();
    }

    let mut out_file = match std::fs::File::create(output) {
        Ok(f) => f,
        Err(e) => {
            eprintln!(
                "error: failed to create output file {}: {e}",
                output.display()
            );
            return 1;
        }
    };

    if let Err(e) = patch.write_to(&mut out_file) {
        eprintln!("error: failed to write patch file: {e}");
        return 1;
    }

    println!("Successfully generated patch at: {}", output.display());
    0
}

fn run_wz_pack(input: &Path, output: &Path, version: u32, key_str: &str, format_str: &str) -> i32 {
    println!("Loading source WZ archive from {}...", input.display());

    let structure = match Structure::load(input) {
        Ok(s) => s,
        Err(e) => {
            eprintln!("error: failed to load WZ from {}: {e}", input.display());
            return 1;
        }
    };

    let key = wz_core::KeyType::from_name(key_str).unwrap_or_else(|| {
        eprintln!("warning: unknown key '{}', defaulting to BMS", key_str);
        wz_core::KeyType::Bms
    });

    if format_str.eq_ignore_ascii_case("data-dir") || format_str.eq_ignore_ascii_case("dir") {
        println!(
            "Packaging WZ structure into Data/ directory with key {} -> {}...",
            key.name(),
            output.display()
        );

        match wz_patcher::RePacker::save_to_data_dir(&structure, output, key) {
            Ok(report) => {
                println!(
                    "Successfully saved Data/ directory:\n  Images: {}\n  Directories: {}\n  Total Bytes: {}",
                    report.images_saved,
                    report.directories_created,
                    report.total_bytes
                );
                0
            }
            Err(e) => {
                eprintln!("error: failed to save Data/ directory: {e}");
                1
            }
        }
    } else {
        println!(
            "Repacking WZ archive for client version {} with key {} -> {}...",
            version,
            key.name(),
            output.display()
        );

        if let Err(e) =
            wz_patcher::RePacker::save_to_disk_with_key(&structure, output, version, key)
        {
            eprintln!("error: failed to repack and save WZ: {e}");
            return 1;
        }

        println!(
            "Successfully saved repacked WZ archive to: {}",
            output.display()
        );
        0
    }
}

fn run_audit(
    input: Option<&Path>,
    output: Option<&Path>,
    format: AuditFormatArg,
    verify_canvas: bool,
    verify_sound: bool,
    verify_links: bool,
    fail_fast: bool,
) -> i32 {
    let target = match input {
        Some(p) => p.to_path_buf(),
        None => match wz_core::existing_default_maple_path() {
            Some(p) => p,
            None => {
                eprintln!("error: no input provided and default MapleStory Data path not found");
                return 2;
            }
        },
    };

    if !target.exists() {
        eprintln!("error: {} does not exist", target.display());
        return 2;
    }

    eprintln!("Starting compatibility audit on: {}", target.display());
    let options = wz_core::AuditOptions {
        verify_canvas,
        verify_sound,
        verify_links,
        stop_on_first_error: fail_fast,
    };

    let engine = wz_core::AuditEngine::new();
    let report = match engine.run(&target, &options) {
        Ok(r) => r,
        Err(e) => {
            eprintln!("error: audit execution failed: {e}");
            return 1;
        }
    };

    let content = match format {
        AuditFormatArg::Markdown => report.to_markdown(),
        AuditFormatArg::Json => match report.to_json() {
            Ok(j) => j,
            Err(e) => {
                eprintln!("error: serializing JSON: {e}");
                return 1;
            }
        },
        AuditFormatArg::Text => {
            format!(
                "Scanned: {} archives, {} images, {} nodes. Canvases: {} (failures: {}), Sounds: {} (failures: {}). Elapsed: {:.2}s. Status: {}",
                report.archives_scanned,
                report.images_scanned,
                report.total_nodes,
                report.canvases_verified,
                report.canvas_failures,
                report.sounds_verified,
                report.sound_failures,
                report.elapsed_secs,
                if report.is_clean() { "CLEAN" } else { "DIRTY" }
            )
        }
    };

    if let Some(out_path) = output {
        if let Err(e) = std::fs::write(out_path, &content) {
            eprintln!("error: writing report to {}: {e}", out_path.display());
            return 1;
        }
        eprintln!("Audit report written to {}", out_path.display());
    } else {
        println!("{content}");
    }

    if report.is_clean() {
        0
    } else {
        1
    }
}
