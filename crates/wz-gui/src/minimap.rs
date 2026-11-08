//! 미니맵 아이콘 분류 (`FrmMapRender2.SceneManager.AfterLoadMap`,
//! `FrmMapRender2.SceneRendering.UpdateMinimapIcons`).
//!
//! 원본은 포탈/조명 클러스터/NPC/몹을 순서대로 아이콘 목록에 넣고
//! `UIMinimap2.MapArea.OnDraw` 가 그 순서대로(마지막이 위) 그린다.
//! 툴팁 히트테스트는 역순(위에 있는 것 먼저)이다.

/// `UIMinimap2.IconType` (+ 몹 타입).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MinimapIconKind {
    Portal,
    EnchantPortal,
    HiddenPortal,
    Transport,
    Npc,
    EventNpc,
    Shop,
    Trunk,
    ArrowUp,
    #[allow(dead_code)]
    Another,
    /// `IconType.Mob` + `MobIconType`.
    Mob(i32),
}

#[allow(dead_code)]
impl MinimapIconKind {
    /// `Map/MapHelper.img/minimap/<key>` 리소스 키 (몹은 `mob`).
    pub fn resource_key(&self) -> &'static str {
        match self {
            Self::Portal => "portal",
            Self::EnchantPortal => "enchantportal",
            Self::HiddenPortal => "hiddenportal",
            Self::Transport => "transport",
            Self::Npc => "npc",
            Self::EventNpc => "eventnpc",
            Self::Shop => "shop",
            Self::Trunk => "trunk",
            Self::ArrowUp => "arrowup",
            Self::Another => "another",
            Self::Mob(_) => "mob",
        }
    }

    /// 몹 아이콘 인덱스 (아니면 `None`).
    pub fn mob_type(&self) -> Option<i32> {
        match self {
            Self::Mob(value) => Some(*value),
            _ => None,
        }
    }
}

/// 툴팁을 만들기 위한 원본 대상.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MinimapIconTarget {
    None,
    Portal {
        to_map: Option<i32>,
        to_name: Option<String>,
    },
    Npc(i32),
    Mob(i32),
}

/// 미니맵에 찍을 아이콘 하나.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MinimapIcon {
    pub kind: MinimapIconKind,
    pub x: i32,
    pub y: i32,
    pub target: MinimapIconTarget,
}

/// 포탈 → 미니맵 아이콘 (C# `switch (portal.Type)`).
///
/// `map_id` 는 현재 맵 ID 다 (스크립트 포탈의 `arrowup` 판정).
pub fn portal_icon(
    portal_type: i32,
    enchant_portal: bool,
    shown_at_minimap: bool,
    to_map: Option<i32>,
    to_name: Option<&str>,
    map_id: Option<i32>,
) -> Option<MinimapIconKind> {
    match portal_type {
        2 | 7 => Some(if enchant_portal {
            MinimapIconKind::EnchantPortal
        } else {
            MinimapIconKind::Portal
        }),
        8 => shown_at_minimap.then_some(MinimapIconKind::HiddenPortal),
        10 => {
            let arrow = to_map.is_some_and(|id| Some(id) == map_id)
                || (to_map == Some(999_999_999) && to_name.is_some_and(|name| !name.is_empty()));
            Some(if arrow {
                MinimapIconKind::ArrowUp
            } else {
                MinimapIconKind::HiddenPortal
            })
        }
        11 => shown_at_minimap.then_some(MinimapIconKind::HiddenPortal),
        _ => None,
    }
}

/// `Npc/<id>.img/info` 에서 아이콘 분류에 쓰는 필드.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct NpcIconInfo {
    pub hide: bool,
    pub shop: bool,
    pub mini_map_type: i32,
    /// `trunkPut` (없으면 -1 취급).
    pub trunk_put: Option<i32>,
}

/// NPC → 미니맵 아이콘. `hide` 면 그리지 않는다(`None`).
pub fn npc_icon(id: i32, info: Option<&NpcIconInfo>) -> Option<MinimapIconKind> {
    let info = info.copied().unwrap_or_default();
    if info.hide {
        return None;
    }
    if id == 9_010_022 || info.mini_map_type == 3 {
        Some(MinimapIconKind::Transport)
    } else if info.shop || info.mini_map_type == 1 {
        Some(MinimapIconKind::Shop)
    } else if info.mini_map_type == 2 {
        Some(MinimapIconKind::EventNpc)
    } else if info.trunk_put.unwrap_or(-1) != -1 {
        Some(MinimapIconKind::Trunk)
    } else {
        Some(MinimapIconKind::Npc)
    }
}

/// 몹 → 미니맵 아이콘. `info/minimap` 이 0/없음이면 그리지 않는다.
pub fn mob_icon(minimap_type: i32) -> Option<MinimapIconKind> {
    (minimap_type != 0).then_some(MinimapIconKind::Mob(minimap_type))
}

/// 맵 데이터 → 아이콘 목록 (원본과 같은 삽입 순서).
///
/// - 포탈(타입 2/7/8/10/11)
/// - 조명 클러스터 시작점 → `hiddenportal`
/// - NPC (숨김이면 제외)
/// - 몹 (`info/minimap` 이 있는 것만)
pub fn build_icons(
    map: &wz_db::MapData,
    npc_info: &dyn Fn(i32) -> Option<NpcIconInfo>,
    mob_minimap: &dyn Fn(i32) -> Option<i32>,
) -> Vec<MinimapIcon> {
    let mut icons = Vec::new();
    let map_id = map.info.map_id;
    for portal in &map.portals {
        let Some(kind) = portal_icon(
            portal.p_type,
            portal.enchant_portal,
            portal.shown_at_minimap,
            portal.to_map,
            portal.to_name.as_deref(),
            map_id,
        ) else {
            continue;
        };
        icons.push(MinimapIcon {
            kind,
            x: portal.x,
            y: portal.y,
            target: MinimapIconTarget::Portal {
                to_map: portal.to_map,
                to_name: portal.to_name.clone(),
            },
        });
    }
    for cluster in &map.illuminant_clusters {
        icons.push(MinimapIcon {
            kind: MinimapIconKind::HiddenPortal,
            x: cluster.start.0,
            y: cluster.start.1,
            target: MinimapIconTarget::None,
        });
    }
    for life in &map.life {
        if life.hide {
            continue;
        }
        let Ok(id) = life.id.parse::<i32>() else {
            continue;
        };
        match life.life_type.as_str() {
            "n" | "N" => {
                let Some(kind) = npc_icon(id, npc_info(id).as_ref()) else {
                    continue;
                };
                icons.push(MinimapIcon {
                    kind,
                    x: life.x,
                    y: life.y,
                    target: MinimapIconTarget::Npc(id),
                });
            }
            "m" | "M" => {
                let Some(kind) = mob_minimap(id).and_then(mob_icon) else {
                    continue;
                };
                icons.push(MinimapIcon {
                    kind,
                    x: life.x,
                    y: life.y,
                    target: MinimapIconTarget::Mob(id),
                });
            }
            _ => {}
        }
    }
    icons
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn portal_rules_match_csharp() {
        assert_eq!(
            portal_icon(2, false, false, Some(1), None, Some(1)),
            Some(MinimapIconKind::Portal)
        );
        assert_eq!(
            portal_icon(7, true, false, None, None, None),
            Some(MinimapIconKind::EnchantPortal)
        );
        assert_eq!(portal_icon(8, false, false, None, None, None), None);
        assert_eq!(
            portal_icon(8, false, true, None, None, None),
            Some(MinimapIconKind::HiddenPortal)
        );
        // 같은 맵으로 가는 스크립트 포탈 = arrowup
        assert_eq!(
            portal_icon(10, false, false, Some(5), Some("sp"), Some(5)),
            Some(MinimapIconKind::ArrowUp)
        );
        // 999999999 + 이름 있음 = arrowup
        assert_eq!(
            portal_icon(10, false, false, Some(999_999_999), Some("sp"), Some(5)),
            Some(MinimapIconKind::ArrowUp)
        );
        // 그 외 = hiddenportal
        assert_eq!(
            portal_icon(10, false, false, Some(999_999_999), Some(""), Some(5)),
            Some(MinimapIconKind::HiddenPortal)
        );
        assert_eq!(
            portal_icon(11, false, true, None, None, None),
            Some(MinimapIconKind::HiddenPortal)
        );
        assert_eq!(portal_icon(0, false, true, None, None, None), None);
    }

    #[test]
    fn npc_rules_match_csharp() {
        assert_eq!(npc_icon(1, None), Some(MinimapIconKind::Npc));
        assert_eq!(
            npc_icon(
                1,
                Some(&NpcIconInfo {
                    hide: true,
                    ..Default::default()
                })
            ),
            None
        );
        assert_eq!(
            npc_icon(
                1,
                Some(&NpcIconInfo {
                    mini_map_type: 3,
                    ..Default::default()
                })
            ),
            Some(MinimapIconKind::Transport)
        );
        assert_eq!(npc_icon(9_010_022, None), Some(MinimapIconKind::Transport));
        assert_eq!(
            npc_icon(
                1,
                Some(&NpcIconInfo {
                    shop: true,
                    ..Default::default()
                })
            ),
            Some(MinimapIconKind::Shop)
        );
        assert_eq!(
            npc_icon(
                1,
                Some(&NpcIconInfo {
                    mini_map_type: 2,
                    ..Default::default()
                })
            ),
            Some(MinimapIconKind::EventNpc)
        );
        assert_eq!(
            npc_icon(
                1,
                Some(&NpcIconInfo {
                    trunk_put: Some(0),
                    ..Default::default()
                })
            ),
            Some(MinimapIconKind::Trunk)
        );
        // trunkPut = -1 은 트렁크가 아니다.
        assert_eq!(
            npc_icon(
                1,
                Some(&NpcIconInfo {
                    trunk_put: Some(-1),
                    ..Default::default()
                })
            ),
            Some(MinimapIconKind::Npc)
        );
        // shop + miniMapType 3 충돌 시 transport 가 먼저다.
        assert_eq!(
            npc_icon(
                1,
                Some(&NpcIconInfo {
                    shop: true,
                    mini_map_type: 3,
                    ..Default::default()
                })
            ),
            Some(MinimapIconKind::Transport)
        );
    }

    #[test]
    fn mob_rules_match_csharp() {
        assert_eq!(mob_icon(0), None);
        assert_eq!(mob_icon(2), Some(MinimapIconKind::Mob(2)));
        assert_eq!(MinimapIconKind::Mob(2).resource_key(), "mob");
    }
}
