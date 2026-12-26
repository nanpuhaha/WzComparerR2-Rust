//! 데이터 루트의 `Packs` 폴더(`Data/Packs/*.ms`, `*.mn`).
//!
//! 게임은 `Mob`·`Skill` 같은 폴더의 이미지를 이 팩들로 옮겨 담기도 한다. 엔트리 이름은 데이터
//! 루트부터의 전체 경로(`Mob/0100100.img`)다. 원본은 `Base.wz` 를 열 때 이 팩들을 같은 트리에
//! 덧붙인다(`MainForm.openWz`, `Ms_File.GetDirTree`). 이미 있는 이미지는 팩의 것이 덮는다.

use std::io;
use std::path::{Path, PathBuf};

use rayon::prelude::*;
use wz_error::Result as WzResult;

use crate::dirtree::DirTree;
use crate::WzArchive;

/// 원본이 여는 순서의 확장자.
const EXTENSIONS: [&str; 2] = ["ms", "mn"];

/// `data_root/Packs` 의 팩 파일. `.ms` 다음 `.mn` 이고 각각 이름순이다. 폴더가 없으면 빈 목록.
///
/// # Errors
///
/// 폴더가 있는데 읽지 못하면 오류.
pub fn files(data_root: &Path) -> io::Result<Vec<PathBuf>> {
    let entries = match std::fs::read_dir(data_root.join("Packs")) {
        Ok(entries) => entries,
        Err(err)
            if matches!(
                err.kind(),
                io::ErrorKind::NotFound | io::ErrorKind::NotADirectory
            ) =>
        {
            return Ok(Vec::new())
        }
        Err(err) => return Err(err),
    };
    let mut found = Vec::new();
    for entry in entries {
        let path = entry?.path();
        let order = path.extension().and_then(|ext| {
            EXTENSIONS
                .iter()
                .position(|want| ext.eq_ignore_ascii_case(want))
        });
        if let Some(order) = order.filter(|_| path.is_file()) {
            found.push((order, path));
        }
    }
    found.sort();
    Ok(found.into_iter().map(|(_, path)| path).collect())
}

/// 팩들을 열어 디렉터리 트리까지 읽는다. 엔트리 테이블을 모두 풀어야 해서 여러 스레드로 나눈다.
/// 결과는 `files` 순서다.
pub fn open_all(files: &[PathBuf]) -> Vec<WzResult<(WzArchive, DirTree)>> {
    files
        .par_iter()
        .map(|path| {
            let archive = WzArchive::open(path)?;
            let tree = archive.read_tree()?;
            Ok((archive, tree))
        })
        .collect()
}

/// 데이터 루트가 `folder` 를 실제 폴더로든 그 이름의 팩으로든 가졌는가. 팩은 열지 않고 파일 이름만 본다.
#[must_use]
pub fn has_folder(data_root: &Path, folder: &str) -> bool {
    data_root.join(folder).is_dir()
        || files(data_root)
            .is_ok_and(|files| files.iter().any(|file| folder_of(file) == Some(folder)))
}

/// `Mob_00003.ms` 는 `Mob` 폴더의 팩이다. 번호가 없는 이름이면 `None`.
#[must_use]
pub fn folder_of(file: &Path) -> Option<&str> {
    let (folder, number) = file.file_stem()?.to_str()?.rsplit_once('_')?;
    (!folder.is_empty() && !number.is_empty() && number.bytes().all(|b| b.is_ascii_digit()))
        .then_some(folder)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn folder_of_needs_a_number() {
        assert_eq!(folder_of(Path::new("Packs/Mob_00003.ms")), Some("Mob"));
        assert_eq!(folder_of(Path::new("Mob.ms")), None);
        assert_eq!(folder_of(Path::new("Mob_x.ms")), None);
        assert_eq!(folder_of(Path::new("_1.ms")), None);
    }
}
