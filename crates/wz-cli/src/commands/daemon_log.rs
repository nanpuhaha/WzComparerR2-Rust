//! 데몬 로그(#60).
//!
//! `wz-daemon` 은 `tracing` 으로 로그를 내고, 어디에 쓸지는 여기서 정한다.
//!
//! - `log_file` 이 없으면 stderr(서비스 관리자가 모은다: systemd journal, launchd `StandardErrorPath`).
//! - 있으면 그 파일에 덧붙인다. 파일이 [`ROTATE_BYTES`] 를 넘으면 `<이름>.1` 로 옮기고 새로 쓴다.
//!   옛 파일은 하나만 둔다. 오래 떠 있는 데몬의 로그가 끝없이 커지지 않게 한다.
//! - 패닉도 로그에 남긴다(백그라운드 데몬은 stderr 를 볼 사람이 없다).

use std::fs::{File, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use tracing_subscriber::filter::LevelFilter;

/// 로그 파일을 옮기는 크기(10 MiB).
pub const ROTATE_BYTES: u64 = 10 * 1024 * 1024;

/// 크기가 넘으면 `<이름>.1` 로 옮기는 로그 파일.
#[derive(Debug)]
pub struct RotatingFile {
    path: PathBuf,
    /// 옮기는 동안만 `None`(이름을 바꾸기 전에 닫는다).
    file: Option<File>,
    written: u64,
    limit: u64,
}

impl RotatingFile {
    /// 파일을 덧붙이기로 연다. 폴더가 없으면 만든다. 이미 한도를 넘었으면 먼저 옮긴다.
    ///
    /// # Errors
    ///
    /// 폴더를 만들거나 파일을 열지 못하면 오류.
    pub fn open(path: &Path, limit: u64) -> io::Result<Self> {
        if let Some(dir) = path.parent().filter(|d| !d.as_os_str().is_empty()) {
            std::fs::create_dir_all(dir)?;
        }
        let file = append(path)?;
        let written = file.metadata()?.len();
        let mut this = Self {
            path: path.to_path_buf(),
            file: Some(file),
            written,
            limit,
        };
        if this.written >= limit {
            this.rotate()?;
        }
        Ok(this)
    }

    /// 옛 로그 경로(`<이름>.1`).
    #[must_use]
    pub fn rotated_path(path: &Path) -> PathBuf {
        let mut name = path.as_os_str().to_owned();
        name.push(".1");
        PathBuf::from(name)
    }

    fn rotate(&mut self) -> io::Result<()> {
        // Windows 는 열린 파일 이름을 바꾸지 못할 수 있어 먼저 닫는다. 그래도 실패하면(다른
        // 프로세스가 열고 있는 등) 로그를 잃지 않게 같은 파일에 이어 쓰고, 다음 한도만큼 쓴 뒤
        // 다시 해 본다.
        if let Some(mut file) = self.file.take() {
            let _ = file.flush();
        }
        let _ = std::fs::rename(&self.path, Self::rotated_path(&self.path));
        self.file = Some(append(&self.path)?);
        self.written = 0;
        Ok(())
    }

    fn file(&mut self) -> io::Result<&mut File> {
        match &mut self.file {
            Some(file) => Ok(file),
            None => Err(io::Error::other("로그 파일이 닫혔다")),
        }
    }
}

fn append(path: &Path) -> io::Result<File> {
    OpenOptions::new().create(true).append(true).open(path)
}

impl Write for RotatingFile {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        if self.written >= self.limit {
            self.rotate()?;
        }
        let n = self.file()?.write(buf)?;
        self.written += n as u64;
        Ok(n)
    }

    fn flush(&mut self) -> io::Result<()> {
        self.file()?.flush()
    }
}

/// 로그를 켠다. 한 프로세스에서 한 번만 부른다.
///
/// # Errors
///
/// 로그 파일을 열지 못하면 오류.
pub fn init(level: LevelFilter, file: Option<&Path>) -> Result<(), Box<dyn std::error::Error>> {
    let builder = tracing_subscriber::fmt()
        .with_max_level(level)
        .with_target(false);
    match file {
        Some(path) => builder
            .with_writer(Mutex::new(RotatingFile::open(path, ROTATE_BYTES)?))
            .try_init()
            .map_err(|err| err.to_string())?,
        None => builder
            .with_writer(io::stderr)
            .try_init()
            .map_err(|err| err.to_string())?,
    }
    let previous = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        tracing::error!("패닉: {info}");
        previous(info);
    }));
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rotates_once_over_the_limit_and_keeps_one_old_file() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("logs").join("wzd.log");
        let old = RotatingFile::rotated_path(&path);
        let mut log = RotatingFile::open(&path, 10).unwrap();
        log.write_all(b"first-12345\n").unwrap();
        assert!(!old.exists(), "한도 전에는 옮기지 않는다");
        log.write_all(b"second\n").unwrap();
        assert_eq!(std::fs::read_to_string(&old).unwrap(), "first-12345\n");
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "second\n");
        log.write_all(b"third-678\n").unwrap();
        log.write_all(b"fourth\n").unwrap();
        drop(log);
        // 옛 파일은 하나만: 두 번째 옮김이 첫 번째를 덮는다.
        assert_eq!(
            std::fs::read_to_string(&old).unwrap(),
            "second\nthird-678\n"
        );
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "fourth\n");
    }

    #[test]
    fn reopening_a_full_file_rotates_first() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("wzd.log");
        std::fs::write(&path, "0123456789abc").unwrap();
        let mut log = RotatingFile::open(&path, 10).unwrap();
        log.write_all(b"new\n").unwrap();
        drop(log);
        assert_eq!(
            std::fs::read_to_string(RotatingFile::rotated_path(&path)).unwrap(),
            "0123456789abc"
        );
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "new\n");
    }
}
