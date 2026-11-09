//! `SummonPreset.cs` — `/summon preset` 정적 프리셋 테이블과 선택 규칙.
//!
//! 원본에서 이 파일은 **WZ 를 읽지 않는다.** 맵 ID → 프리셋 이름 목록
//! (`MapPresets`) 과 프리셋 이름 → 소환 정보 목록 (`AllPresets`) 두 개의
//! 하드코딩 테이블이고, 선택은 `FrmMapRender2.ChatCommand` 의 `/summon preset`
//! 블록이 한다 (`FrmMapRender2.cs:1153-1188`).
//!
//! 그래서 여기서 옮기는 것은:
//!
//! 1. 두 테이블 그대로 ([`MAP_PRESETS`], [`ALL_PRESETS`]).
//! 2. 1부터 시작하는 인덱스 선택 + 범위 검사 ([`preset_by_index`]).
//! 3. `/summon preset (list|N)` 명령 해석 ([`resolve_preset_command`]).
//!
//! 소환 자체(`MapData.SummonMob` — WZ `Mob\{id:D7}.img` 로딩, `LifeItem`,
//! `BehaviorController` 생성, 레이어 추가)는 렌더/월드 결합이라 옮기지 않는다.
//! 여기서는 **무엇을 어디에 소환하는지**만 값으로 낸다.
//!
//! 원본에는 **랜덤 선택도, `Summon.img` 파싱도 없다.** 사용자는 `/summon
//! preset list` 로 목록을 보고 `/summon preset N` 으로 1부터 시작하는 인덱스를
//! 고른다. 무작위 소환은 `MapData.AddNpcAI`/`TrySummonMob(Revive)` 쪽이고
//! (`BehaviorController`·`IRandom` 담당), 이 테이블과는 무관하다.
//!
//! # 데이터 근거
//!
//! 테이블의 맵 23개는 실데이터에 존재한다 (220080100~300 은 `Map2_000.wz`,
//! 41000xxxx 는 `Map4_000.wz`). 몹 11종 중 9종이 `Mob/_Canvas` 에 있고
//! `8500013`/`8500014` 는 이 데이터셋에 없다 (`docs/data-availability.md`).

use crate::dotnet_text::int_try_parse as csharp_int_try_parse;

/// `SummonInfo` — 한 마리 소환 위치/옵션.
///
/// C# `struct SummonInfo` 필드 순서/의미 그대로. `Foothold = -1` 은
/// "발판에 붙이지 않음"(원본 `SummonMob(..., fh: -1, ...)`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SummonInfo {
    pub mob_id: i32,
    pub x: i32,
    pub y: i32,
    pub z0: i32,
    pub z1: i32,
    pub foothold: i32,
    pub flip: bool,
    pub regen: bool,
}

impl SummonInfo {
    /// 발판/반전/리젠이 기본값인 항목용 생성자 (`Foothold = -1`, `Regen = true`).
    const fn new(mob_id: i32, x: i32, y: i32, flip: bool) -> Self {
        Self {
            mob_id,
            x,
            y,
            z0: 0,
            z1: 0,
            foothold: -1,
            flip,
            regen: true,
        }
    }
}

/// `MapPresets` 의 한 행.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MapPreset {
    pub map_id: i32,
    pub names: &'static [&'static str],
}

/// `AllPresets` 의 한 행.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NamedPreset {
    pub name: &'static str,
    pub summons: &'static [SummonInfo],
}

const TIME_SPHERE: &[SummonInfo] = &[SummonInfo::new(8500000, 0, 178, false)];
const TIME_RIFT: &[SummonInfo] = &[
    SummonInfo::new(8500014, -562, 179, false),
    SummonInfo::new(8500014, -9, 179, false),
    SummonInfo::new(8500014, 662, 179, false),
];
const OTHERWORLD_PAPULATUS: &[SummonInfo] = &[
    SummonInfo::new(8500013, -400, -100, false),
    SummonInfo::new(8500013, -9, -150, false),
    SummonInfo::new(8500013, 200, -100, false),
    SummonInfo::new(8500013, 400, 5, false),
];
const KARING_P1_BOWMAN: &[SummonInfo] = &[SummonInfo::new(8880830, 512, 106, true)];
const KARING_P1_DOLL: &[SummonInfo] = &[SummonInfo::new(8880831, -1, 405, true)];
const KARING_P1_CHAOS: &[SummonInfo] = &[SummonInfo::new(8880832, 534, 106, true)];
const KARING_P2: &[SummonInfo] = &[SummonInfo::new(8880837, 398, 106, true)];
const KARING_P3_ALL: &[SummonInfo] = &[
    SummonInfo::new(8880839, -1598, 362, true),
    SummonInfo::new(8880841, -594, 362, false),
    SummonInfo::new(8880840, 402, 362, false),
    SummonInfo::new(8880842, -243, 398, true),
];
const KARING_P3_FLOOD_ONLY: &[SummonInfo] = &[
    SummonInfo::new(8880839, -1598, 362, true),
    SummonInfo::new(8880841, -594, 362, false),
    SummonInfo::new(8880840, 402, 362, false),
];

const TIME_TEMPLE_PRESETS: &[&str] = &["시간의 구", "시간의 틈", "이계의 파풀라투스"];
const KARING_P1_BOWMAN_LIST: &[&str] = &["카링 1페이즈 궁기"];
const KARING_P1_DOLL_LIST: &[&str] = &["카링 1페이즈 도올"];
const KARING_P1_CHAOS_LIST: &[&str] = &["카링 1페이즈 혼돈"];
const KARING_P2_LIST: &[&str] = &["카링 2페이즈"];
const KARING_P3_LIST: &[&str] = &["카링 3페이즈 모두", "카링 3페이즈 흉수만"];

/// `SummonPreset.MapPresets` — 맵 ID 오름차순 (C# `Dictionary` 삽입 순서와 같다).
pub const MAP_PRESETS: &[MapPreset] = &[
    MapPreset {
        map_id: 220080100,
        names: TIME_TEMPLE_PRESETS,
    },
    MapPreset {
        map_id: 220080200,
        names: TIME_TEMPLE_PRESETS,
    },
    MapPreset {
        map_id: 220080300,
        names: TIME_TEMPLE_PRESETS,
    },
    MapPreset {
        map_id: 410007140,
        names: KARING_P1_BOWMAN_LIST,
    },
    MapPreset {
        map_id: 410007180,
        names: KARING_P1_DOLL_LIST,
    },
    MapPreset {
        map_id: 410007220,
        names: KARING_P1_CHAOS_LIST,
    },
    MapPreset {
        map_id: 410007260,
        names: KARING_P2_LIST,
    },
    MapPreset {
        map_id: 410007300,
        names: KARING_P3_LIST,
    },
    MapPreset {
        map_id: 410008040,
        names: KARING_P1_BOWMAN_LIST,
    },
    MapPreset {
        map_id: 410008080,
        names: KARING_P1_DOLL_LIST,
    },
    MapPreset {
        map_id: 410008120,
        names: KARING_P1_CHAOS_LIST,
    },
    MapPreset {
        map_id: 410008160,
        names: KARING_P2_LIST,
    },
    MapPreset {
        map_id: 410008200,
        names: KARING_P3_LIST,
    },
    MapPreset {
        map_id: 410008340,
        names: KARING_P1_BOWMAN_LIST,
    },
    MapPreset {
        map_id: 410008380,
        names: KARING_P1_DOLL_LIST,
    },
    MapPreset {
        map_id: 410008420,
        names: KARING_P1_CHAOS_LIST,
    },
    MapPreset {
        map_id: 410008460,
        names: KARING_P2_LIST,
    },
    MapPreset {
        map_id: 410008500,
        names: KARING_P3_LIST,
    },
    MapPreset {
        map_id: 410008640,
        names: KARING_P1_BOWMAN_LIST,
    },
    MapPreset {
        map_id: 410008680,
        names: KARING_P1_DOLL_LIST,
    },
    MapPreset {
        map_id: 410008720,
        names: KARING_P1_CHAOS_LIST,
    },
    MapPreset {
        map_id: 410008760,
        names: KARING_P2_LIST,
    },
    MapPreset {
        map_id: 410008800,
        names: KARING_P3_LIST,
    },
];

/// `SummonPreset.AllPresets` — C# 사전 삽입 순서 그대로.
pub const ALL_PRESETS: &[NamedPreset] = &[
    NamedPreset {
        name: "시간의 구",
        summons: TIME_SPHERE,
    },
    NamedPreset {
        name: "시간의 틈",
        summons: TIME_RIFT,
    },
    NamedPreset {
        name: "이계의 파풀라투스",
        summons: OTHERWORLD_PAPULATUS,
    },
    NamedPreset {
        name: "카링 1페이즈 궁기",
        summons: KARING_P1_BOWMAN,
    },
    NamedPreset {
        name: "카링 1페이즈 도올",
        summons: KARING_P1_DOLL,
    },
    NamedPreset {
        name: "카링 1페이즈 혼돈",
        summons: KARING_P1_CHAOS,
    },
    NamedPreset {
        name: "카링 2페이즈",
        summons: KARING_P2,
    },
    NamedPreset {
        name: "카링 3페이즈 모두",
        summons: KARING_P3_ALL,
    },
    NamedPreset {
        name: "카링 3페이즈 흉수만",
        summons: KARING_P3_FLOOD_ONLY,
    },
];

/// 맵의 프리셋 이름 목록 (`MapPresets.TryGetValue`). 없으면 `None`.
pub fn map_presets(map_id: i32) -> Option<&'static [&'static str]> {
    MAP_PRESETS
        .iter()
        .find(|preset| preset.map_id == map_id)
        .map(|preset| preset.names)
}

/// 이름으로 소환 목록 찾기 (`AllPresets.TryGetValue`).
pub fn all_presets(name: &str) -> Option<&'static [SummonInfo]> {
    ALL_PRESETS
        .iter()
        .find(|preset| preset.name == name)
        .map(|preset| preset.summons)
}

/// 1부터 시작하는 프리셋 인덱스 선택.
///
/// C# 조건 그대로: `index >= 1 && index <= presets.Count` **그리고**
/// `AllPresets` 에 이름이 있어야 한다 (테이블이 어긋나면 실패).
pub fn preset_by_index(map_id: i32, one_based_index: i32) -> Option<&'static [SummonInfo]> {
    let names = map_presets(map_id)?;
    if one_based_index < 1 || one_based_index as usize > names.len() {
        return None;
    }
    all_presets(names[one_based_index as usize - 1])
}

/// `/summon preset` 블록의 결과 (`FrmMapRender2.cs:1153-1188`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PresetCommand {
    /// `list` — 프리셋 목록 출력.
    List(&'static [&'static str]),
    /// `N` — 소환 목록 적용.
    Apply {
        index: i32,
        summons: &'static [SummonInfo],
    },
    /// `N` 이 정수이긴 한데 범위 밖/미등록 — "올바르지 않은 프리셋 번호입니다."
    InvalidIndex,
    /// `list` 도 정수도 아님 — 사용법 2줄 출력.
    Usage,
    /// 맵에 프리셋이 없음 — "현재 맵에 사용 가능한 프리셋이 없습니다."
    NoPreset,
}

/// `/summon preset <arg>` 해석.
///
/// 원본 순서: 맵에 프리셋이 있는지 **먼저** 보고, 그 다음 `list` → 정수 →
/// 사용법. 그래서 프리셋이 없는 맵에서는 `list` 도 `NoPreset` 이다.
pub fn resolve_preset_command(map_id: i32, arg: &str) -> PresetCommand {
    let Some(names) = map_presets(map_id) else {
        return PresetCommand::NoPreset;
    };
    if arg.eq_ignore_ascii_case("list") {
        return PresetCommand::List(names);
    }
    if let Some(index) = csharp_int_try_parse(arg) {
        if let Some(summons) = preset_by_index(map_id, index) {
            return PresetCommand::Apply { index, summons };
        }
        return PresetCommand::InvalidIndex;
    }
    PresetCommand::Usage
}

/// 테이블에 등장하는 모든 몹 ID (실데이터 존재 확인용, 중복 없음).
pub fn referenced_mob_ids() -> Vec<i32> {
    let mut ids: Vec<i32> = ALL_PRESETS
        .iter()
        .flat_map(|preset| preset.summons.iter().map(|summon| summon.mob_id))
        .collect();
    ids.sort_unstable();
    ids.dedup();
    ids
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tables_match_original_sizes() {
        assert_eq!(MAP_PRESETS.len(), 23);
        assert_eq!(ALL_PRESETS.len(), 9);
    }

    #[test]
    fn map_presets_are_sorted_by_map_id() {
        let ids: Vec<i32> = MAP_PRESETS.iter().map(|p| p.map_id).collect();
        let mut sorted = ids.clone();
        sorted.sort_unstable();
        assert_eq!(ids, sorted, "MapPresets 는 맵 ID 오름차순이어야 한다");
    }

    #[test]
    fn every_map_preset_name_exists_in_all_presets() {
        for map in MAP_PRESETS {
            for name in map.names {
                assert!(all_presets(name).is_some(), "{name} 누락");
            }
        }
    }

    #[test]
    fn time_temple_presets() {
        assert_eq!(
            map_presets(220080100).unwrap(),
            ["시간의 구", "시간의 틈", "이계의 파풀라투스"]
        );
        // 220080200/300 은 같은 목록을 공유한다.
        assert_eq!(map_presets(220080200), map_presets(220080100));
        assert_eq!(map_presets(220080300), map_presets(220080100));

        let sphere = preset_by_index(220080100, 1).unwrap();
        assert_eq!(
            sphere,
            [SummonInfo {
                mob_id: 8500000,
                x: 0,
                y: 178,
                z0: 0,
                z1: 0,
                foothold: -1,
                flip: false,
                regen: true,
            }]
        );
        let rift = preset_by_index(220080100, 2).unwrap();
        assert_eq!(rift.len(), 3);
        assert_eq!(rift[0].x, -562);
        assert_eq!(rift[2].x, 662);
        let pap = preset_by_index(220080100, 3).unwrap();
        assert_eq!(pap.len(), 4);
        assert_eq!(pap[3].y, 5);
    }

    #[test]
    fn karing_third_phase_variants() {
        let all = preset_by_index(410007300, 1).unwrap();
        let flood_only = preset_by_index(410007300, 2).unwrap();
        assert_eq!(all.len(), 4);
        assert_eq!(flood_only.len(), 3);
        // 흉수만 = 모두의 앞 3개.
        assert_eq!(&all[..3], flood_only);
        assert_eq!(all[3].mob_id, 8880842);
        // flip 패턴: 1,4번째만 반전.
        assert_eq!(
            all.iter().map(|s| s.flip).collect::<Vec<_>>(),
            [true, false, false, true]
        );
        // 41000xxxx 맵은 같은 목록을 공유한다.
        for map_id in [410008200, 410008500, 410008800] {
            assert_eq!(map_presets(map_id), map_presets(410007300));
        }
        // 각 페이즈별 단일 몹.
        assert_eq!(preset_by_index(410007140, 1).unwrap()[0].mob_id, 8880830);
        assert_eq!(preset_by_index(410007180, 1).unwrap()[0].mob_id, 8880831);
        assert_eq!(preset_by_index(410007220, 1).unwrap()[0].mob_id, 8880832);
        assert_eq!(preset_by_index(410007260, 1).unwrap()[0].mob_id, 8880837);
    }

    #[test]
    fn index_bounds_are_one_based() {
        assert!(preset_by_index(220080100, 0).is_none());
        assert!(preset_by_index(220080100, -1).is_none());
        assert!(preset_by_index(220080100, 1).is_some());
        assert!(preset_by_index(220080100, 3).is_some());
        assert!(preset_by_index(220080100, 4).is_none());
        // 프리셋 없는 맵.
        assert!(preset_by_index(0, 1).is_none());
        assert!(map_presets(999_999_999).is_none());
    }

    #[test]
    fn preset_command_matches_chat_block() {
        assert_eq!(
            resolve_preset_command(220080100, "LIST"),
            PresetCommand::List(map_presets(220080100).unwrap())
        );
        assert_eq!(
            resolve_preset_command(220080100, "2"),
            PresetCommand::Apply {
                index: 2,
                summons: preset_by_index(220080100, 2).unwrap()
            }
        );
        // 앞뒤 공백/+부호는 int.TryParse 가 허용한다.
        assert_eq!(
            resolve_preset_command(220080100, " 02 "),
            PresetCommand::Apply {
                index: 2,
                summons: preset_by_index(220080100, 2).unwrap()
            }
        );
        assert_eq!(
            resolve_preset_command(220080100, "+1").to_apply_index(),
            Some(1)
        );
        assert_eq!(
            resolve_preset_command(220080100, "0"),
            PresetCommand::InvalidIndex
        );
        assert_eq!(
            resolve_preset_command(220080100, "4"),
            PresetCommand::InvalidIndex
        );
        assert_eq!(
            resolve_preset_command(220080100, "-1"),
            PresetCommand::InvalidIndex
        );
        assert_eq!(
            resolve_preset_command(220080100, "2.0"),
            PresetCommand::Usage
        );
        assert_eq!(resolve_preset_command(220080100, ""), PresetCommand::Usage);
        // 프리셋이 없는 맵은 list 도 NoPreset.
        assert_eq!(resolve_preset_command(1, "list"), PresetCommand::NoPreset);
        assert_eq!(resolve_preset_command(1, "1"), PresetCommand::NoPreset);
    }

    impl PresetCommand {
        fn to_apply_index(self) -> Option<i32> {
            match self {
                PresetCommand::Apply { index, .. } => Some(index),
                _ => None,
            }
        }
    }

    #[test]
    fn referenced_mobs_are_unique() {
        assert_eq!(
            referenced_mob_ids(),
            vec![
                8500000, 8500013, 8500014, 8880830, 8880831, 8880832, 8880837, 8880839, 8880840,
                8880841, 8880842
            ]
        );
    }
}
