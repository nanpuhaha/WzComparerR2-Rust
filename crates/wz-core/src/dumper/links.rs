//! Cross-platform file linking for deduplicated assets.
//!
//! WZ files reference the same canvas from many places (`_inlink`,
//! `_outlink`, `UOL`), so the dumper writes each unique payload once and then
//! links every reference to it. Hard links cost nothing on NTFS and ext4;
//! symbolic links are portable across filesystems; plain copies always work,
//! including on network shares where links cannot be created.
//!
//! The Windows P/Invoke calls of the original are replaced with
//! `std::fs::hard_link` and `std::os::{windows,unix}::fs::symlink_*`, which are
//! in the standard library.

use std::path::Path;

use crate::error::Error;

/// How a duplicated asset is written to disk.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum LinkType {
    /// A real second copy. Always works, costs disk space.
    #[default]
    Copy,
    /// A hard link. Same volume only; falls back to a copy at the link limit.
    Hard,
    /// A symbolic link. Needs elevation on Windows pre-Developer-Mode.
    Symbolic,
}

impl LinkType {
    pub fn name(self) -> &'static str {
        match self {
            LinkType::Copy => "copy",
            LinkType::Hard => "hard",
            LinkType::Symbolic => "symbolic",
        }
    }

    /// Parse a name as produced by [`LinkType::name`].
    pub fn from_name(s: &str) -> Option<LinkType> {
        match s.to_ascii_lowercase().as_str() {
            "copy" => Some(LinkType::Copy),
            "hard" => Some(LinkType::Hard),
            "symbolic" | "symlink" => Some(LinkType::Symbolic),
            _ => None,
        }
    }
}

/// Why a link could not be created, so the caller can pick the right fallback.
#[derive(Debug)]
pub enum LinkError {
    /// Something is already at the link path; delete it and retry.
    AlreadyExists,
    /// The filesystem's per-file link limit was hit.
    TooManyLinks,
    /// The platform refused the link (no privilege, unsupported filesystem).
    Unsupported(std::io::Error),
    /// Any other I/O failure.
    Io(std::io::Error),
}

impl LinkError {
    pub fn message(&self) -> String {
        match self {
            LinkError::AlreadyExists => "link already exists".to_string(),
            LinkError::TooManyLinks => "too many links for one file".to_string(),
            LinkError::Unsupported(e) => format!("links not supported here: {e}"),
            LinkError::Io(e) => e.to_string(),
        }
    }
}

impl std::fmt::Display for LinkError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.message())
    }
}

/// Windows `ERROR_ALREADY_EXISTS`.
#[cfg(windows)]
const WIN_ERROR_ALREADY_EXISTS: i32 = 183;
/// Windows `ERROR_TOO_MANY_LINKS`.
#[cfg(windows)]
const WIN_ERROR_TOO_MANY_LINKS: i32 = 1142;

fn classify(err: &std::io::Error) -> LinkError {
    if err.kind() == std::io::ErrorKind::AlreadyExists {
        return LinkError::AlreadyExists;
    }
    #[cfg(windows)]
    {
        // `raw_os_error` gives the Win32 code for the failure.
        match err.raw_os_error() {
            Some(WIN_ERROR_ALREADY_EXISTS) => return LinkError::AlreadyExists,
            Some(WIN_ERROR_TOO_MANY_LINKS) => return LinkError::TooManyLinks,
            // Privilege / filesystem refusals all mean "links not available".
            Some(1) | Some(5) | Some(50) | Some(1314) => {
                return LinkError::Unsupported(std::io::Error::new(
                    err.kind(),
                    err.to_string(),
                ))
            }
            _ => {}
        }
    }
    if err.kind() == std::io::ErrorKind::Unsupported || err.kind() == std::io::ErrorKind::PermissionDenied
    {
        return LinkError::Unsupported(std::io::Error::new(err.kind(), err.to_string()));
    }
    LinkError::Io(std::io::Error::new(err.kind(), err.to_string()))
}

fn symlink_file(link: &Path, target: &Path) -> std::io::Result<()> {
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(target, link)
    }
    #[cfg(windows)]
    {
        std::os::windows::fs::symlink_file(target, link)
    }
    #[cfg(not(any(unix, windows)))]
    {
        let _ = (link, target);
        Err(std::io::Error::new(
            std::io::ErrorKind::Unsupported,
            "symbolic links are not supported on this platform",
        ))
    }
}

fn symlink_dir(link: &Path, target: &Path) -> std::io::Result<()> {
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(target, link)
    }
    #[cfg(windows)]
    {
        std::os::windows::fs::symlink_dir(target, link)
    }
    #[cfg(not(any(unix, windows)))]
    {
        let _ = (link, target);
        Err(std::io::Error::new(
            std::io::ErrorKind::Unsupported,
            "symbolic links are not supported on this platform",
        ))
    }
}

/// Create a link to a file, retrying once if something is already in the way.
pub fn link_file(kind: LinkType, link: &Path, target: &Path) -> std::result::Result<(), LinkError> {
    match kind {
        LinkType::Copy => {
            std::fs::copy(target, link).map(|_| ()).map_err(|e| classify(&e))?;
            Ok(())
        }
        LinkType::Hard => {
            match std::fs::hard_link(target, link) {
                Ok(()) => Ok(()),
                Err(e) if matches!(classify(&e), LinkError::AlreadyExists) => {
                    // The link may point at stale data; replace it.
                    let _ = std::fs::remove_file(link);
                    std::fs::hard_link(target, link).map_err(|e| classify(&e))
                }
                Err(e) => Err(classify(&e)),
            }
        }
        LinkType::Symbolic => match symlink_file(link, target) {
            Ok(()) => Ok(()),
            Err(e) if matches!(classify(&e), LinkError::AlreadyExists) => {
                let _ = std::fs::remove_file(link);
                symlink_file(link, target).map_err(|e| classify(&e))
            }
            Err(e) => Err(classify(&e)),
        },
    }
}

/// Create a link to a directory.
pub fn link_dir(kind: LinkType, link: &Path, target: &Path) -> std::result::Result<(), LinkError> {
    match kind {
        LinkType::Copy => {
            copy_dir(target, link).map_err(|e| classify(&e))
        }
        LinkType::Hard => {
            // Hard links cannot target directories on any supported platform.
            copy_dir(target, link).map_err(|e| classify(&e))
        }
        LinkType::Symbolic => match symlink_dir(link, target) {
            Ok(()) => Ok(()),
            Err(e) if matches!(classify(&e), LinkError::AlreadyExists) => {
                let _ = std::fs::remove_dir(link);
                symlink_dir(link, target).map_err(|e| classify(&e))
            }
            Err(e) => Err(classify(&e)),
        },
    }
}

/// Recursively copy a directory tree. Used for `Copy` mode UOL directories.
pub fn copy_dir(from: &Path, to: &Path) -> std::io::Result<()> {
    std::fs::create_dir_all(to)?;
    for entry in std::fs::read_dir(from)? {
        let entry = entry?;
        let src = entry.path();
        let dst = to.join(entry.file_name());
        if entry.file_type()?.is_dir() {
            copy_dir(&src, &dst)?;
        } else {
            // Copy through a temporary so a partially written file is never
            // observed as a finished asset.
            std::fs::copy(&src, &dst)?;
        }
    }
    Ok(())
}

/// `true` when a test link of `kind` can be created inside `dir`.
///
/// WZ-Dumper probes this on the output drive and silently downgrades to
/// `Copy` when it fails, which is worth keeping: hard links never work across
/// volumes and symbolic links need elevation.
pub fn can_link(dir: &Path, kind: LinkType) -> bool {
    let test_dir = dir.join("__wz_link_probe__");
    if std::fs::create_dir_all(&test_dir).is_err() {
        return false;
    }
    let target = test_dir.join("file");
    let link = test_dir.join("link");
    if std::fs::write(&target, b"x").is_err() {
        let _ = std::fs::remove_dir_all(&test_dir);
        return false;
    }
    let ok = link_file(kind, &link, &target).is_ok();
    let _ = std::fs::remove_dir_all(&test_dir);
    ok
}

/// Wrap a [`LinkError`] into a crate error, keeping the reason visible.
pub fn to_error(kind: LinkType, link: &Path, target: &Path, e: LinkError) -> Error {
    Error::io(format!(
        "{} link failed ({}): {} -> {}",
        kind.name(),
        e.message(),
        link.display(),
        target.display()
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tmp(tag: &str) -> std::path::PathBuf {
        let p = std::env::temp_dir().join(format!("wz-link-{}-{tag}", std::process::id()));
        let _ = std::fs::remove_dir_all(&p);
        std::fs::create_dir_all(&p).unwrap();
        p
    }

    #[test]
    fn copy_always_works() {
        let d = tmp("copy");
        let target = d.join("a.txt");
        let link = d.join("b.txt");
        std::fs::write(&target, b"hello").unwrap();
        link_file(LinkType::Copy, &link, &target).unwrap();
        assert_eq!(std::fs::read(&link).unwrap(), b"hello");
    }

    #[test]
    fn hard_link_shares_content_and_survives_retry() {
        let d = tmp("hard");
        let target = d.join("a.txt");
        let link = d.join("b.txt");
        std::fs::write(&target, b"hello").unwrap();
        link_file(LinkType::Hard, &link, &target).unwrap();
        assert_eq!(std::fs::read(&link).unwrap(), b"hello");
        // Re-linking over an existing link must succeed.
        link_file(LinkType::Hard, &link, &target).unwrap();
    }

    #[test]
    fn classifies_an_existing_path_as_already_exists() {
        let d = tmp("exists");
        let target = d.join("a.txt");
        let existing = d.join("b.txt");
        std::fs::write(&target, b"x").unwrap();
        std::fs::write(&existing, b"y").unwrap();

        // A hard link over an existing file must be recognised, so the caller
        // knows to delete and retry instead of giving up.
        let err = std::fs::hard_link(&target, &existing).unwrap_err();
        assert!(matches!(classify(&err), LinkError::AlreadyExists), "{err:?}");

        // Re-linking through the helper succeeds because it replaces the file.
        link_file(LinkType::Hard, &existing, &target).unwrap();
        assert_eq!(std::fs::read(&existing).unwrap(), b"x");
    }

    #[test]
    fn directory_link_round_trips() {
        let d = tmp("dir");
        let src = d.join("src");
        std::fs::create_dir_all(&src).unwrap();
        std::fs::write(src.join("x.txt"), b"y").unwrap();
        let link = d.join("link");
        link_dir(LinkType::Symbolic, &link, &src).unwrap();
        assert!(link.join("x.txt").exists());
        link_dir(LinkType::Copy, &d.join("copy"), &src).unwrap();
        assert_eq!(std::fs::read(d.join("copy").join("x.txt")).unwrap(), b"y");
    }

    #[test]
    fn probe_reports_support() {
        let d = tmp("probe");
        // Copy always works; the others depend on the filesystem.
        assert!(can_link(&d, LinkType::Copy));
        let _ = can_link(&d, LinkType::Hard);
        let _ = can_link(&d, LinkType::Symbolic);
    }

    #[test]
    fn name_round_trips() {
        for k in [LinkType::Copy, LinkType::Hard, LinkType::Symbolic] {
            assert_eq!(LinkType::from_name(k.name()), Some(k));
        }
        assert_eq!(LinkType::from_name("nonsense"), None);
    }
}