//! `MathHelper2.cs` 순수 함수 포트 + XNA 2D 타입 대응.
//!
//! 원본 `WzComparerR2.MapRender/MathHelper2.cs` 는 `Microsoft.Xna.Framework`
//! (`Vector2`/`Matrix`/`Color`/`MathHelper`)만 쓰는 순수 함수 모음이다. 여기서는
//! XNA 타입을 자체 타입으로 대체하되 **연산 순서와 float/double 폭은 원본과
//! 같게** 유지한다. C# 하네스 `mapmath` 가 원본 `MathHelper2.cs` 를 그대로
//! 컴파일해 만든 값과 `crates/wz-db/tests/map_math_parity.rs` 가 bit-exact 로
//! 비교한다.
//!
//! # C#/XNA 의미론 메모
//!
//! - `Math.Round(v, MidpointRounding.AwayFromZero)` → [`round`] (`f32::round`).
//!   `Math.Round` 의 기본값(은행가 반올림)과 **다르다**.
//! - `Vector2.Transform(Vector2, Matrix)` 는 **행벡터** 규약이다:
//!   `x' = x*M11 + y*M21 + M41`, `y' = x*M12 + y*M22 + M42`.
//! - `new Color(Vector3)` 는 성분에 255 를 곱해 **버림**한다 (반올림 아님).
//! - `Math.Max/Min(float,float)` 는 NaN 을 전파한다 (`f32::max` 와 다르다).

use crate::map_ui::RectI;

/// XNA `Color` 대응 RGBA8.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub struct Rgba8 {
    pub r: u8,
    pub g: u8,
    pub b: u8,
    pub a: u8,
}

impl Rgba8 {
    pub const TRANSPARENT: Self = Self::new(0, 0, 0, 0);
    pub const WHITE: Self = Self::new(255, 255, 255, 255);

    pub const fn new(r: u8, g: u8, b: u8, a: u8) -> Self {
        Self { r, g, b, a }
    }

    /// XNA `new Color(Vector3)` — `(byte)(v * 255)` (버림, 알파 255).
    ///
    /// 원본은 성분이 `[0,1]` 범위일 때만 의미가 있다. 범위를 벗어나면 C# 의
    /// unchecked `(byte)` 변환은 IL `conv.u1` 로 **wrap** 되지만 Rust 의
    /// `f32 as u8` 은 **포화**한다 — 원본에서 이 경로는 쓰이지 않으므로
    /// 차이를 문서화만 한다.
    pub fn from_vector3(v: [f32; 3]) -> Self {
        Self {
            r: (v[0] * 255.0) as u8,
            g: (v[1] * 255.0) as u8,
            b: (v[2] * 255.0) as u8,
            a: 255,
        }
    }

    pub fn as_array(self) -> [u8; 4] {
        [self.r, self.g, self.b, self.a]
    }
}

/// XNA `Matrix` 의 2D 부분집합 (`M11 M12 M21 M22 M41 M42`).
///
/// 3D 성분(`M13/M14/M23/M24/M31..M44`)은 2D 변환에서 항상 0/1 이므로 뺐다.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Matrix2D {
    pub m11: f32,
    pub m12: f32,
    pub m21: f32,
    pub m22: f32,
    pub m41: f32,
    pub m42: f32,
}

impl Matrix2D {
    pub const IDENTITY: Self = Self {
        m11: 1.0,
        m12: 0.0,
        m21: 0.0,
        m22: 1.0,
        m41: 0.0,
        m42: 0.0,
    };

    pub const fn new(m11: f32, m12: f32, m21: f32, m22: f32, m41: f32, m42: f32) -> Self {
        Self {
            m11,
            m12,
            m21,
            m22,
            m41,
            m42,
        }
    }

    /// `Matrix.CreateScale` + `Matrix.CreateTranslation` (2D).
    pub const fn from_scale_translation(sx: f32, sy: f32, tx: f32, ty: f32) -> Self {
        Self::new(sx, 0.0, 0.0, sy, tx, ty)
    }

    /// `Matrix.CreateRotationZ` (2D). C# 은 `Math.Sin/Cos` (double) 를 float 로
    /// 캐스팅한다 — [`Matrix2D::from_rotation_z_double`] 참고.
    pub fn from_rotation_z(radians: f32) -> Self {
        let (sin, cos) = radians.sin_cos();
        Self::new(cos, sin, -sin, cos, 0.0, 0.0)
    }

    /// `Matrix.CreateRotationZ(float)` — `Math.Sin((double)radians)` 를 쓴다.
    pub fn from_rotation_z_double(radians: f32) -> Self {
        let (sin, cos) = ((radians as f64).sin(), (radians as f64).cos());
        let (sin, cos) = (sin as f32, cos as f32);
        Self::new(cos, sin, -sin, cos, 0.0, 0.0)
    }

    /// 열벡터 규약 4x4 행렬(glam `Mat4::to_cols_array_2d` 등) → XNA 2D 성분.
    ///
    /// `m[열][행]` 순서이며 `x' = M * v` 규약을 XNA 행벡터 규약으로 바꾼다.
    pub fn from_column_major(m: &[[f32; 4]; 4]) -> Self {
        Self::new(m[0][0], m[1][0], m[0][1], m[1][1], m[3][0], m[3][1])
    }
}

/// `MathHelper2.Round` — 0.5 를 **0 에서 멀어지는 쪽**으로 반올림.
pub fn round(v: [f32; 2]) -> [f32; 2] {
    [v[0].round(), v[1].round()]
}

/// `Vector2.Transform(Vector2, Matrix)` — 행벡터 규약.
pub fn transform_point(p: [f32; 2], m: &Matrix2D) -> [f32; 2] {
    [
        p[0] * m.m11 + p[1] * m.m21 + m.m41,
        p[0] * m.m12 + p[1] * m.m22 + m.m42,
    ]
}

/// `MathHelper2.Transform(Rectangle, Matrix)` — 좌상단/우하단만 변환한다.
///
/// 음수 폭/높이도 원본과 같이 나온다 (클램프 없음).
pub fn transform_rect(rect: RectI, m: &Matrix2D) -> RectI {
    let lt = transform_point([rect.x as f32, rect.y as f32], m);
    let rb = transform_point([rect.right() as f32, rect.bottom() as f32], m);
    RectI::new(
        lt[0] as i32,
        lt[1] as i32,
        (rb[0] - lt[0]) as i32,
        (rb[1] - lt[1]) as i32,
    )
}

/// `MathHelper2.Max(params float[])` — NaN 전파 (`Math.Max` 순서).
pub fn max(values: &[f32]) -> f32 {
    if values.is_empty() {
        return 0.0;
    }
    let mut max_value = values[0];
    for &v in &values[1..] {
        max_value = if max_value > v { max_value } else { v };
    }
    max_value
}

/// `MathHelper2.Min(params float[])` — NaN 전파 (`Math.Min` 순서).
pub fn min(values: &[f32]) -> f32 {
    if values.is_empty() {
        return 0.0;
    }
    let mut min_value = values[0];
    for &v in &values[1..] {
        min_value = if min_value < v { min_value } else { v };
    }
    min_value
}

/// `MathHelper.Lerp(a, b, t)` = `a + (b - a) * t` (float).
#[inline]
pub fn lerp(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

/// `MathHelper2.Lerp(Color[], float)` — 파형 보간. 마지막 색에서 첫 색으로
/// 되돌아오는 **순환**이 아니라 구간 반복(`amount % (len-1)`)이다.
///
/// 음수 `amount` 는 원본에서 인덱스가 음수가 되어 예외가 난다. 여기서도
/// 같은 지점에서 패닉한다 (방어적 클램프 없음).
pub fn lerp_color(colors: &[Rgba8], amount: f32) -> Rgba8 {
    if colors.is_empty() {
        return Rgba8::TRANSPARENT;
    }
    if colors.len() == 1 {
        return colors[0];
    }
    let amount = amount % (colors.len() - 1) as f32;
    let index = amount as i32;
    let amount = amount - index as f32;
    let a = colors[index as usize];
    let b = colors[index as usize + 1];
    let c = |x: u8, y: u8| lerp(x as f32, y as f32, amount) as u8;
    Rgba8::new(c(a.r, b.r), c(a.g, b.g), c(a.b, b.b), c(a.a, b.a))
}

/// `MathHelper2.HSVtoColor(h, s, v)` — `Vector3` → `Color` (버림).
pub fn hsv_to_color(hue: f32, saturation: f32, value: f32) -> Rgba8 {
    let color = if saturation == 0.0 {
        [value, value, value]
    } else {
        let hue = hue / 60.0;
        let i = hue as i32;
        let f = hue - i as f32;
        let a = value * (1.0 - saturation);
        let b = value * (1.0 - saturation * f);
        let c = value * (1.0 - saturation * (1.0 - f));
        match i {
            0 => [value, c, a],
            1 => [b, value, a],
            2 => [a, value, c],
            3 => [a, b, value],
            4 => [c, a, value],
            5 => [value, a, b],
            // C# switch 에 default 가 없어 `Vector3.Zero` 가 남는다.
            _ => [0.0, 0.0, 0.0],
        }
    };
    Rgba8::from_vector3(color)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_is_away_from_zero() {
        assert_eq!(round([0.5, -0.5]), [1.0, -1.0]);
        assert_eq!(round([1.4999, -2.5001]), [1.0, -3.0]);
        // 2.5 는 은행가 반올림이면 2 지만 원본은 3 이다.
        assert_eq!(round([2.5, 3.5]), [3.0, 4.0]);
    }

    #[test]
    fn transform_matches_xna_row_vector_convention() {
        let m = Matrix2D::from_scale_translation(2.0, 3.0, 10.0, 20.0);
        assert_eq!(
            transform_point([1.0, 2.0], &m),
            [1.0 * 2.0 + 10.0, 2.0 * 3.0 + 20.0]
        );
        assert_eq!(
            transform_rect(RectI::new(1, 2, 3, 4), &m),
            RectI::new(12, 26, 6, 12)
        );
    }

    #[test]
    fn max_min_return_zero_for_empty() {
        assert_eq!(max(&[]), 0.0);
        assert_eq!(min(&[]), 0.0);
        assert_eq!(max(&[-3.0, 5.0, 1.0]), 5.0);
        assert_eq!(min(&[-3.0, 5.0, 1.0]), -3.0);
    }

    #[test]
    fn color_lerp_wraps_by_segment_count() {
        let colors = [
            Rgba8::new(0, 0, 0, 255),
            Rgba8::new(100, 200, 0, 255),
            Rgba8::new(10, 20, 30, 255),
        ];
        assert_eq!(lerp_color(&colors, 0.0), colors[0]);
        // 구간 [0,1] 의 0.5 → 러프 50/100.
        assert_eq!(lerp_color(&colors, 0.5), Rgba8::new(50, 100, 0, 255));
        // 2.0 % 2 = 0 → 다시 첫 구간.
        assert_eq!(lerp_color(&colors, 2.0), colors[0]);
        assert_eq!(lerp_color(&[], 1.0), Rgba8::TRANSPARENT);
        assert_eq!(lerp_color(&[colors[2]], 7.0), colors[2]);
    }

    #[test]
    fn hsv_matches_xna_color_truncation() {
        assert_eq!(hsv_to_color(0.0, 0.0, 0.5), Rgba8::new(127, 127, 127, 255));
        assert_eq!(hsv_to_color(0.0, 1.0, 1.0), Rgba8::new(255, 0, 0, 255));
        // hue 30, s 0.5, v 0.5 → (0.5, 0.375, 0.25) → 127/95/63 (버림).
        assert_eq!(hsv_to_color(30.0, 0.5, 0.5), Rgba8::new(127, 95, 63, 255));
        // 6 이상 인덱스는 검정 (switch default 없음).
        assert_eq!(hsv_to_color(360.0, 1.0, 1.0), Rgba8::new(0, 0, 0, 255));
    }
}
