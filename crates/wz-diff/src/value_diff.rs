//! Detailed value diff and numerical delta calculations.
//!
//! Complies with C# / WzComparerR2 parity requirements:
//! - Float formatting: "0.0########"
//! - Double formatting: "0.0################"
//! - Booleans: "True" / "False"
//! - UOL references preserved as original relative strings.

use serde::{Deserialize, Serialize};
use wz_core::node::{format_fixed, Vec2};
use wz_core::Value;

/// Specific numerical change delta.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", content = "details")]
pub enum NumericDelta {
    Short {
        old: i16,
        new: i16,
        delta: i32,
    },
    Int {
        old: i32,
        new: i32,
        delta: i64,
    },
    Long {
        old: i64,
        new: i64,
        delta: i128,
    },
    Float {
        old: f32,
        new: f32,
        delta: f64,
        old_formatted: String,
        new_formatted: String,
        delta_formatted: String,
    },
    Double {
        old: f64,
        new: f64,
        delta: f64,
        old_formatted: String,
        new_formatted: String,
        delta_formatted: String,
    },
    Vector {
        old_x: i32,
        old_y: i32,
        new_x: i32,
        new_y: i32,
        dx: i32,
        dy: i32,
    },
}

impl NumericDelta {
    /// Summary string describing the numerical change.
    pub fn delta_summary(&self) -> String {
        match self {
            Self::Short { old, new, delta } => {
                let sign = if *delta > 0 { "+" } else { "" };
                format!("{old} -> {new} ({sign}{delta})")
            }
            Self::Int { old, new, delta } => {
                let sign = if *delta > 0 { "+" } else { "" };
                format!("{old} -> {new} ({sign}{delta})")
            }
            Self::Long { old, new, delta } => {
                let sign = if *delta > 0 { "+" } else { "" };
                format!("{old} -> {new} ({sign}{delta})")
            }
            Self::Float {
                old_formatted,
                new_formatted,
                delta,
                delta_formatted,
                ..
            } => {
                let sign = if *delta > 0.0 { "+" } else { "" };
                format!("{old_formatted} -> {new_formatted} ({sign}{delta_formatted})")
            }
            Self::Double {
                old_formatted,
                new_formatted,
                delta,
                delta_formatted,
                ..
            } => {
                let sign = if *delta > 0.0 { "+" } else { "" };
                format!("{old_formatted} -> {new_formatted} ({sign}{delta_formatted})")
            }
            Self::Vector {
                old_x,
                old_y,
                new_x,
                new_y,
                dx,
                dy,
            } => {
                let sign_x = if *dx > 0 { "+" } else { "" };
                let sign_y = if *dy > 0 { "+" } else { "" };
                format!(
                    "({old_x}, {old_y}) -> ({new_x}, {new_y}) (dx: {sign_x}{dx}, dy: {sign_y}{dy})"
                )
            }
        }
    }
}

/// Detailed difference between two property values.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", content = "data")]
pub enum ValueDiff {
    Numeric(NumericDelta),
    Bool {
        old: bool,
        new: bool,
    },
    Text {
        old: String,
        new: String,
    },
    Uol {
        old: String,
        new: String,
    },
    Convex {
        old_points: Vec<Vec2Wrapper>,
        new_points: Vec<Vec2Wrapper>,
    },
    TypeMismatch {
        old_type: String,
        new_type: String,
        old_repr: String,
        new_repr: String,
    },
}

/// Serializable wrapper around [`Vec2`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Vec2Wrapper {
    pub x: i32,
    pub y: i32,
}

impl From<Vec2> for Vec2Wrapper {
    fn from(v: Vec2) -> Self {
        Vec2Wrapper { x: v.x, y: v.y }
    }
}

impl ValueDiff {
    /// Format boolean in C# True/False style.
    #[inline]
    pub fn format_bool(b: bool) -> &'static str {
        if b {
            "True"
        } else {
            "False"
        }
    }

    /// User-friendly summary representation.
    pub fn summary(&self) -> String {
        match self {
            Self::Numeric(num) => num.delta_summary(),
            Self::Bool { old, new } => {
                format!("{} -> {}", Self::format_bool(*old), Self::format_bool(*new))
            }
            Self::Text { old, new } => {
                format!("\"{old}\" -> \"{new}\"")
            }
            Self::Uol { old, new } => {
                format!("UOL({old}) -> UOL({new})")
            }
            Self::Convex {
                old_points,
                new_points,
            } => {
                format!("{} points -> {} points", old_points.len(), new_points.len())
            }
            Self::TypeMismatch {
                old_type,
                new_type,
                old_repr,
                new_repr,
            } => {
                format!("[{old_type}: {old_repr}] -> [{new_type}: {new_repr}]")
            }
        }
    }
}

/// Compare two scalar/property values and return a [`ValueDiff`] if they differ.
///
/// Returns `None` if the values are considered identical.
pub fn compare_values(old: &Value, new: &Value) -> Option<ValueDiff> {
    match (old, new) {
        (Value::Short(o), Value::Short(n)) => {
            if o != n {
                Some(ValueDiff::Numeric(NumericDelta::Short {
                    old: *o,
                    new: *n,
                    delta: (*n as i32) - (*o as i32),
                }))
            } else {
                None
            }
        }
        (Value::Int(o), Value::Int(n)) => {
            if o != n {
                Some(ValueDiff::Numeric(NumericDelta::Int {
                    old: *o,
                    new: *n,
                    delta: (*n as i64) - (*o as i64),
                }))
            } else {
                None
            }
        }
        (Value::Long(o), Value::Long(n)) => {
            if o != n {
                Some(ValueDiff::Numeric(NumericDelta::Long {
                    old: *o,
                    new: *n,
                    delta: (*n as i128) - (*o as i128),
                }))
            } else {
                None
            }
        }
        (Value::Float(o), Value::Float(n)) => {
            if o.to_bits() != n.to_bits() {
                let delta = (*n as f64) - (*o as f64);
                Some(ValueDiff::Numeric(NumericDelta::Float {
                    old: *o,
                    new: *n,
                    delta,
                    old_formatted: format_fixed(*o as f64, 8),
                    new_formatted: format_fixed(*n as f64, 8),
                    delta_formatted: format_fixed(delta.abs(), 8),
                }))
            } else {
                None
            }
        }
        (Value::Double(o), Value::Double(n)) => {
            if o.to_bits() != n.to_bits() {
                let delta = *n - *o;
                Some(ValueDiff::Numeric(NumericDelta::Double {
                    old: *o,
                    new: *n,
                    delta,
                    old_formatted: format_fixed(*o, 16),
                    new_formatted: format_fixed(*n, 16),
                    delta_formatted: format_fixed(delta.abs(), 16),
                }))
            } else {
                None
            }
        }
        (Value::Bool(o), Value::Bool(n)) => {
            if o != n {
                Some(ValueDiff::Bool { old: *o, new: *n })
            } else {
                None
            }
        }
        (Value::Text(o), Value::Text(n)) => {
            if o != n {
                Some(ValueDiff::Text {
                    old: o.clone(),
                    new: n.clone(),
                })
            } else {
                None
            }
        }
        (Value::Uol(o), Value::Uol(n)) => {
            if o != n {
                Some(ValueDiff::Uol {
                    old: o.clone(),
                    new: n.clone(),
                })
            } else {
                None
            }
        }
        (Value::Vector(o), Value::Vector(n)) => {
            if o != n {
                Some(ValueDiff::Numeric(NumericDelta::Vector {
                    old_x: o.x,
                    old_y: o.y,
                    new_x: n.x,
                    new_y: n.y,
                    dx: n.x - o.x,
                    dy: n.y - o.y,
                }))
            } else {
                None
            }
        }
        (Value::Convex(o), Value::Convex(n)) => {
            if o != n {
                Some(ValueDiff::Convex {
                    old_points: o.iter().copied().map(Vec2Wrapper::from).collect(),
                    new_points: n.iter().copied().map(Vec2Wrapper::from).collect(),
                })
            } else {
                None
            }
        }
        // If types mismatch across old and new
        _ => {
            if old.xml_tag() != new.xml_tag() {
                Some(ValueDiff::TypeMismatch {
                    old_type: old.xml_tag().to_string(),
                    new_type: new.xml_tag().to_string(),
                    old_repr: old.to_dump_string(),
                    new_repr: new.to_dump_string(),
                })
            } else {
                // Same variant but canvas/sound/blob handled in asset diff
                None
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_numeric_diff_int() {
        let old = Value::Int(100);
        let new = Value::Int(150);
        let diff = compare_values(&old, &new).expect("should differ");
        if let ValueDiff::Numeric(NumericDelta::Int { old, new, delta }) = diff {
            assert_eq!(old, 100);
            assert_eq!(new, 150);
            assert_eq!(delta, 50);
        } else {
            panic!("expected Int delta");
        }
    }

    #[test]
    fn test_float_csharp_formatting_parity() {
        let old = Value::Float(1.5);
        let new = Value::Float(2.125);
        let diff = compare_values(&old, &new).expect("should differ");
        if let ValueDiff::Numeric(NumericDelta::Float {
            old_formatted,
            new_formatted,
            ..
        }) = diff
        {
            assert_eq!(old_formatted, "1.5");
            assert_eq!(new_formatted, "2.125");
        } else {
            panic!("expected Float delta");
        }
    }

    #[test]
    fn test_uol_diff_preservation() {
        let old = Value::Uol("../stand/0".into());
        let new = Value::Uol("../walk/0".into());
        let diff = compare_values(&old, &new).expect("should differ");
        if let ValueDiff::Uol { old, new } = diff {
            assert_eq!(old, "../stand/0");
            assert_eq!(new, "../walk/0");
        } else {
            panic!("expected UOL diff");
        }
    }

    #[test]
    fn test_bool_diff_formatting() {
        let old = Value::Bool(false);
        let new = Value::Bool(true);
        let diff = compare_values(&old, &new).expect("should differ");
        assert_eq!(diff.summary(), "False -> True");
    }
}
