//! Formatting and value conversion utilities adhering to C# WzComparerR2 parity rules.

use wz_core::node::Value;

/// Format a 64-bit floating point number according to the C# `0.0########` format.
///
/// Ensures at least one decimal place is preserved and up to 8 fractional digits are shown,
/// omitting trailing zeros beyond the first decimal place.
pub fn format_float(val: f64) -> String {
    if val.is_nan() {
        return "NaN".to_string();
    }
    if val.is_infinite() {
        return if val > 0.0 { "Infinity" } else { "-Infinity" }.to_string();
    }
    // Format up to 8 decimal places
    let s = format!("{:.8}", val);
    let trimmed = s.trim_end_matches('0');
    if trimmed.ends_with('.') {
        format!("{}0", trimmed)
    } else {
        trimmed.to_string()
    }
}

/// Format a 32-bit floating point number according to the C# `0.0########` format.
pub fn format_float_f32(val: f32) -> String {
    format_float(val as f64)
}

/// Format a boolean matching C# `True` / `False`.
pub fn format_bool(val: bool) -> &'static str {
    if val {
        "True"
    } else {
        "False"
    }
}

/// Helper to extract an integer (i64) from various numeric `Value` variants.
pub fn value_as_i64(val: &Value) -> Option<i64> {
    match val {
        Value::Short(v) => Some(*v as i64),
        Value::Int(v) => Some(*v as i64),
        Value::Long(v) => Some(*v),
        Value::Float(v) => Some(*v as i64),
        Value::Double(v) => Some(*v as i64),
        Value::Text(s) => s.parse::<i64>().ok(),
        _ => None,
    }
}

/// Helper to extract an integer (i32) from various numeric `Value` variants.
pub fn value_as_i32(val: &Value) -> Option<i32> {
    value_as_i64(val).and_then(|v| i32::try_from(v).ok())
}

/// Helper to extract an integer (u32) from various numeric `Value` variants.
pub fn value_as_u32(val: &Value) -> Option<u32> {
    value_as_i64(val).and_then(|v| u32::try_from(v).ok())
}

/// Helper to extract a float (f64) from various numeric `Value` variants.
pub fn value_as_f64(val: &Value) -> Option<f64> {
    match val {
        Value::Short(v) => Some(*v as f64),
        Value::Int(v) => Some(*v as f64),
        Value::Long(v) => Some(*v as f64),
        Value::Float(v) => Some(*v as f64),
        Value::Double(v) => Some(*v),
        Value::Text(s) => s.parse::<f64>().ok(),
        _ => None,
    }
}

/// Helper to extract a string slice from `Value::Text` or other string-like representations.
pub fn value_as_str(val: &Value) -> Option<&str> {
    match val {
        Value::Text(s) => Some(s.as_str()),
        Value::Uol(s) => Some(s.as_str()),
        _ => None,
    }
}

/// Helper to extract a boolean from `Value::Bool` or numeric `Value` (0 = false, non-zero = true).
pub fn value_as_bool(val: &Value) -> Option<bool> {
    match val {
        Value::Bool(b) => Some(*b),
        Value::Short(v) => Some(*v != 0),
        Value::Int(v) => Some(*v != 0),
        Value::Long(v) => Some(*v != 0),
        Value::Text(s) => match s.to_ascii_lowercase().as_str() {
            "true" | "1" => Some(true),
            "false" | "0" => Some(false),
            _ => None,
        },
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_format_float() {
        assert_eq!(format_float(1.0), "1.0");
        assert_eq!(format_float(0.0), "0.0");
        assert_eq!(format_float(1.5), "1.5");
        assert_eq!(format_float(1.23456789), "1.23456789");
        assert_eq!(format_float(0.12345000), "0.12345");
        assert_eq!(format_float(100.00000000), "100.0");
    }

    #[test]
    fn test_format_bool() {
        assert_eq!(format_bool(true), "True");
        assert_eq!(format_bool(false), "False");
    }

    #[test]
    fn test_value_conversions() {
        assert_eq!(value_as_i64(&Value::Int(42)), Some(42));
        assert_eq!(value_as_i32(&Value::Short(10)), Some(10));
        assert_eq!(value_as_f64(&Value::Float(3.5)), Some(3.5));
        assert_eq!(value_as_bool(&Value::Int(1)), Some(true));
        assert_eq!(value_as_bool(&Value::Int(0)), Some(false));
    }
}
