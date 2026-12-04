//! Parse every image in each `.wz`, `.ms`, and `.mn` file under a directory.
//!
//! MS image plaintext digests are written to stdout as TSV so an independent
//! decoder can be compared without retaining game assets in the repository.

use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use wz_core::Structure;

#[derive(Default)]
struct Counts {
    files: usize,
    images: usize,
    parsed: usize,
    failures: usize,
}

fn collect_archives(path: &Path, out: &mut Vec<PathBuf>) -> std::io::Result<()> {
    if path.is_file() {
        if is_archive(path) {
            out.push(path.to_path_buf());
        }
        return Ok(());
    }

    for item in fs::read_dir(path)? {
        let item = item?;
        let child = item.path();
        if child.is_dir() {
            collect_archives(&child, out)?;
        } else if is_archive(&child) {
            out.push(child);
        }
    }
    Ok(())
}

fn is_archive(path: &Path) -> bool {
    path.extension()
        .and_then(|ext| ext.to_str())
        .is_some_and(|ext| matches!(ext.to_ascii_lowercase().as_str(), "wz" | "ms" | "mn"))
}

fn main() {
    let Some(root) = env::args_os().nth(1).map(PathBuf::from) else {
        eprintln!(
            "usage: cargo run --release -p wz-core --example audit_installed_data -- <Data path>"
        );
        std::process::exit(2);
    };

    let mut archives = Vec::new();
    if let Err(error) = collect_archives(&root, &mut archives) {
        eprintln!("failed to enumerate {}: {error}", root.display());
        std::process::exit(2);
    }
    archives.sort();
    let archive_total = archives.len();

    let mut summaries: BTreeMap<String, Counts> = BTreeMap::new();
    for (archive_index, path) in archives.into_iter().enumerate() {
        if archive_index.is_multiple_of(50) || archive_index + 1 == archive_total {
            eprintln!(
                "archive progress\t{}/{}\t{}",
                archive_index + 1,
                archive_total,
                path.display()
            );
        }
        let extension = path
            .extension()
            .and_then(|ext| ext.to_str())
            .unwrap_or("unknown")
            .to_ascii_lowercase();
        let summary = summaries.entry(extension.clone()).or_default();
        summary.files += 1;

        let mut structure = match Structure::load(&path) {
            Ok(structure) => structure,
            Err(error) => {
                summary.failures += 1;
                eprintln!("archive error\t{}\t{error}", path.display());
                continue;
            }
        };

        summary.images += structure.images.len();
        for image in 0..structure.images.len() {
            let image_name = structure.images[image].name.clone();
            if let Err(error) = structure.extract_image(image) {
                summary.failures += 1;
                eprintln!("image error\t{}\t{}\t{error}", path.display(), image_name);
                continue;
            }
            summary.parsed += 1;

            if matches!(extension.as_str(), "ms" | "mn") {
                let mut bytes = match structure.image_slice(image) {
                    Ok(slice) => slice,
                    Err(error) => {
                        summary.failures += 1;
                        summary.parsed -= 1;
                        eprintln!(
                            "image read error\t{}\t{}\t{error}",
                            path.display(),
                            image_name
                        );
                        continue;
                    }
                };
                let plaintext = match bytes.read_vec(bytes.file_len() as usize) {
                    Ok(plaintext) => plaintext,
                    Err(error) => {
                        summary.failures += 1;
                        summary.parsed -= 1;
                        eprintln!(
                            "image read error\t{}\t{}\t{error}",
                            path.display(),
                            image_name
                        );
                        continue;
                    }
                };
                let digest = Sha256::digest(&plaintext);
                let relative = path.strip_prefix(&root).unwrap_or(&path);
                println!(
                    "{}\t{}\t{}\t{:x}",
                    relative.display(),
                    image_name,
                    plaintext.len(),
                    digest
                );
            }
        }
    }

    let mut failures = 0;
    for (extension, counts) in summaries {
        failures += counts.failures;
        eprintln!(
            ".{extension}\tfiles={}\timages={}\tparsed={}\tfailures={}",
            counts.files, counts.images, counts.parsed, counts.failures
        );
    }
    if failures > 0 {
        std::process::exit(1);
    }
}
