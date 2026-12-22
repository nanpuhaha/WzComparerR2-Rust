//! 원본 `UnitySoundIndex`: `Assets/WzAssets/Sound/<지역>/<분류>/<이름>.<확장자>` 를 묶는다.

use std::collections::{BTreeMap, HashMap};

use super::{region_priority, EntryLocation};
use crate::objects::class_id;

const PREFIX: &str = "Assets/WzAssets/Sound/";

/// 한 소리 묶음(예: `Sound/Bgm00`)의 한 지역판.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SoundGroup {
    /// 묶음 설명(MonoBehaviour).
    pub metadata: Option<EntryLocation>,
    /// 조각 이름 → AudioClip.
    pub clips: BTreeMap<String, EntryLocation>,
}

#[derive(Debug, Clone, Default)]
pub struct SoundIndex {
    /// 묶음 열쇠 → 지역(소문자) → 묶음.
    groups: BTreeMap<String, HashMap<String, (String, SoundGroup)>>,
}

fn starts_with_ignore_case(s: &str, prefix: &str) -> bool {
    s.len() >= prefix.len() && s.as_bytes()[..prefix.len()].eq_ignore_ascii_case(prefix.as_bytes())
}

pub(crate) fn is_supported_extension(ext: &str) -> bool {
    [".wzjson", ".mp3", ".wav"]
        .iter()
        .any(|e| e.eq_ignore_ascii_case(ext))
}

impl SoundIndex {
    /// 소리 경로면 (지역, 열쇠 `분류/이름`) 을 돌려준다.
    pub fn normalize_path(path: &str) -> Option<(String, String)> {
        if !starts_with_ignore_case(path, PREFIX) {
            return None;
        }
        let rest = &path[PREFIX.len()..];
        let sep = rest.find('/').filter(|&i| i > 0)?;
        let relative = &rest[sep + 1..];
        let ext_at = relative.rfind('.')?;
        if !is_supported_extension(&relative[ext_at..]) {
            return None;
        }
        let key = &relative[..ext_at];
        let category_end = key.find('/')?;
        if category_end == 0 || category_end == key.len() - 1 {
            return None;
        }
        Some((rest[..sep].to_string(), key.to_string()))
    }

    /// 묶음에 넣으면 `true`. 원본과 같이 두 토막 열쇠(`Bgm00/GoPicnic`)의 AudioClip 은
    /// 묶을 곳이 없어 `false` 를 돌려주고, 부르는 쪽이 일반 항목으로 남겨 잃지 않게 한다.
    pub fn add(&mut self, region: &str, key: &str, location: EntryLocation) -> bool {
        let metadata = location.class_id == class_id::MONO_BEHAVIOUR;
        if !metadata && location.class_id != class_id::AUDIO_CLIP {
            return false;
        }
        let first = key.find('/');
        let separator = first.and_then(|f| key[f + 1..].find('/').map(|s| f + 1 + s));
        if !metadata && separator.is_none() {
            return false;
        }
        let group_key = separator.map_or(key, |s| &key[..s]).to_string();
        let regions = self.groups.entry(group_key).or_default();
        let (_, group) = regions
            .entry(region.to_ascii_lowercase())
            .or_insert_with(|| (region.to_string(), SoundGroup::default()));
        match separator {
            _ if metadata => group.metadata = Some(location),
            Some(s) => {
                group.clips.insert(key[s + 1..].to_string(), location);
            }
            None => {}
        }
        true
    }

    pub fn keys(&self) -> impl Iterator<Item = &str> {
        self.groups.keys().map(String::as_str)
    }

    /// 지역판이 여럿이면 원본 우선순위(Common·CN·TW·JP·KR), 그다음 이름 순으로 고른다.
    pub fn group(&self, key: &str) -> Option<&SoundGroup> {
        self.groups
            .get(key)?
            .values()
            .min_by(|(a, _), (b, _)| {
                region_priority(a)
                    .cmp(&region_priority(b))
                    .then_with(|| a.cmp(b))
            })
            .map(|(_, g)| g)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn loc(class: i32, n: u64) -> EntryLocation {
        EntryLocation {
            bundle_index: 0,
            node_index: 0,
            absolute_offset: n,
            byte_size: 1,
            class_id: class,
        }
    }

    #[test]
    fn normalizes_sound_paths() {
        assert_eq!(
            SoundIndex::normalize_path("Assets/WzAssets/Sound/KR/Bgm00/GoPicnic.mp3"),
            Some(("KR".into(), "Bgm00/GoPicnic".into()))
        );
        assert_eq!(
            SoundIndex::normalize_path("assets/wzassets/sound/Common/Bgm00.wzjson"),
            None,
            "분류만 있고 이름이 없다"
        );
        assert_eq!(
            SoundIndex::normalize_path("Assets/WzAssets/Sound/KR/Bgm00/a.ogg"),
            None
        );
        assert_eq!(
            SoundIndex::normalize_path("Assets/Other/KR/Bgm00/a.mp3"),
            None
        );
    }

    #[test]
    fn groups_clips_and_picks_the_preferred_region() {
        let mut s = SoundIndex::default();
        s.add("KR", "Mob/0100100/Die", loc(class_id::AUDIO_CLIP, 1));
        s.add("Common", "Mob/0100100/Die", loc(class_id::AUDIO_CLIP, 2));
        s.add("Common", "Mob/0100100", loc(class_id::MONO_BEHAVIOUR, 3));
        s.add("Common", "Mob/0100100/Hit", loc(class_id::TEXTURE_2D, 4)); // 소리가 아니다
        s.add("KR", "Mob", loc(class_id::AUDIO_CLIP, 5)); // 묶음 열쇠가 없다
        assert_eq!(s.keys().collect::<Vec<_>>(), ["Mob/0100100"]);
        let g = s.group("Mob/0100100").unwrap();
        assert_eq!(g.clips["Die"].absolute_offset, 2);
        assert_eq!(g.metadata.unwrap().absolute_offset, 3);
        assert!(s.group("none").is_none());
    }
}
