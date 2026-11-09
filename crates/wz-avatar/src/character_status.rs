//! `CharacterStatus` — 캐릭터 스탯 컨테이너 (`WzComparerR2/CharaSim/CharacterStatus.cs` 포트).
//!
//! C# 프로퍼티(`HP`/`MP`/`Exp`/`Ap`)는 setter/getter 에 클램프가 들어 있다.
//! Rust 에서는 관측 가능한 동작을 [`CharacterStatus::hp`]/[`CharacterStatus::set_hp`]
//! 같은 메서드로 옮겼다.
//!
//! 필드 순서/기본 `totalMax` 는 원본 생성자와 같다:
//! `maxHP`/`maxMP` = 99999, `pdd`/`mdd`/`pAcc`/`mAcc`/`pEva`/`mEva` = 9999,
//! 나머지 `CharaProp` = 0.

use wz_db::chara_prop::CharaProp;

use crate::character::Character;

/// `CharacterStatus`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CharacterStatus {
    pub job: i32,
    pub level: i32,
    hp: i32,
    mp: i32,
    exp: i64,
    pop: i32,
    ap: i32,

    pub max_hp: CharaProp,
    pub max_mp: CharaProp,
    pub strength: CharaProp,
    pub dexterity: CharaProp,
    pub intelligence: CharaProp,
    pub luck: CharaProp,
    pub pa_damage: CharaProp,
    pub ma_damage: CharaProp,
    pub pd_damage: CharaProp,
    pub md_damage: CharaProp,
    pub p_accurate: CharaProp,
    pub m_accurate: CharaProp,
    pub p_evasion: CharaProp,
    pub m_evasion: CharaProp,
    pub critical_rate: CharaProp,
    pub move_speed: CharaProp,
    pub jump: CharaProp,
    pub critical_damage: CharaProp,
    pub mastery: CharaProp,
    pub damage_rate: CharaProp,
    pub boss_damage_rate: CharaProp,
    pub final_damage_rate: CharaProp,
    pub ignore_mob_defence_rate: CharaProp,
    pub status_resistance: CharaProp,
    pub knockback_resistance: CharaProp,
}

impl Default for CharacterStatus {
    fn default() -> Self {
        Self {
            job: 0,
            level: 0,
            hp: 0,
            mp: 0,
            exp: 0,
            pop: 0,
            ap: 0,

            max_hp: CharaProp {
                total_max: 99999,
                ..CharaProp::default()
            },
            max_mp: CharaProp {
                total_max: 99999,
                ..CharaProp::default()
            },
            strength: CharaProp::default(),
            dexterity: CharaProp::default(),
            intelligence: CharaProp::default(),
            luck: CharaProp::default(),
            pa_damage: CharaProp::default(),
            ma_damage: CharaProp::default(),
            pd_damage: CharaProp {
                total_max: 9999,
                ..CharaProp::default()
            },
            md_damage: CharaProp {
                total_max: 9999,
                ..CharaProp::default()
            },
            p_accurate: CharaProp {
                total_max: 9999,
                ..CharaProp::default()
            },
            m_accurate: CharaProp {
                total_max: 9999,
                ..CharaProp::default()
            },
            p_evasion: CharaProp {
                total_max: 9999,
                ..CharaProp::default()
            },
            m_evasion: CharaProp {
                total_max: 9999,
                ..CharaProp::default()
            },
            critical_rate: CharaProp::default(),
            move_speed: CharaProp::default(),
            jump: CharaProp::default(),
            critical_damage: CharaProp::default(),
            mastery: CharaProp::default(),
            damage_rate: CharaProp::default(),
            boss_damage_rate: CharaProp::default(),
            final_damage_rate: CharaProp::default(),
            ignore_mob_defence_rate: CharaProp::default(),
            status_resistance: CharaProp::default(),
            knockback_resistance: CharaProp::default(),
        }
    }
}

impl CharacterStatus {
    /// `CharacterStatus.Exptnl` — `Character.ExpToNextLevel(level)`.
    pub fn exptnl(&self) -> i64 {
        Character::exp_to_next_level(self.level)
    }

    /// `CharacterStatus.HP` getter — `0 ..= MaxHP.GetSum()` 클램프.
    pub fn hp(&self) -> i32 {
        self.hp.clamp(0, self.max_hp.get_sum())
    }

    /// `CharacterStatus.HP` setter.
    pub fn set_hp(&mut self, value: i32) {
        self.hp = value.clamp(0, self.max_hp.get_sum());
    }

    /// `CharacterStatus.MP` getter.
    pub fn mp(&self) -> i32 {
        self.mp.clamp(0, self.max_mp.get_sum())
    }

    /// `CharacterStatus.MP` setter.
    pub fn set_mp(&mut self, value: i32) {
        self.mp = value.clamp(0, self.max_mp.get_sum());
    }

    /// `CharacterStatus.Exp` getter.
    ///
    /// `Exptnl == -1` (레벨 범위 밖)이면 `-1`. C# getter 는 필드도 갱신하지만
    /// 관측값은 같으므로 이식본은 필드를 바꾸지 않는다.
    pub fn exp(&self) -> i64 {
        if self.exptnl() == -1 {
            -1
        } else {
            self.exp.clamp(0, self.exptnl() - 1)
        }
    }

    /// `CharacterStatus.Exp` setter.
    pub fn set_exp(&mut self, value: i64) {
        self.exp = if self.exptnl() == -1 {
            -1
        } else {
            value.clamp(0, self.exptnl() - 1)
        };
    }

    /// `CharacterStatus.Pop`.
    pub fn pop(&self) -> i32 {
        self.pop
    }

    pub fn set_pop(&mut self, value: i32) {
        self.pop = value;
    }

    /// `CharacterStatus.Ap` setter — 음수는 무시.
    pub fn ap(&self) -> i32 {
        self.ap
    }

    pub fn set_ap(&mut self, value: i32) {
        if value >= 0 {
            self.ap = value;
        }
    }
}
