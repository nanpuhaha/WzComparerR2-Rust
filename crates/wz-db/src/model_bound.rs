//! `ModelBound` — 정점 배열의 경계 상자 (`Common/Animation/ModelBound.cs`).
//!
//! XNA `Rectangle` 을 쓰지 않고 정수 사각형만 돌려준다. C# `Math.Round` 의
//! 기본 banker's rounding(짝수 반올림)을 그대로 재현한다.

use serde::{Deserialize, Serialize};

/// `ModelBound` struct.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct ModelBound {
    pub min_x: f32,
    pub min_y: f32,
    pub max_x: f32,
    pub max_y: f32,
}

/// 정수 사각형 (`X`, `Y`, `Width`, `Height`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct BoundRect {
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
}

impl ModelBound {
    /// `ModelBound.Empty` — min 은 `f32::MAX`, max 는 `f32::MIN`.
    pub fn empty() -> Self {
        Self {
            min_x: f32::MAX,
            min_y: f32::MAX,
            max_x: f32::MIN,
            max_y: f32::MIN,
        }
    }

    /// `IsEmpty` — `minX >= maxX || minY >= maxY`.
    pub fn is_empty(&self) -> bool {
        self.min_x >= self.max_x || self.min_y >= self.max_y
    }

    /// `Update(float[] vertices, int count)`.
    ///
    /// C# 은 `count % 4 != 0` 이면 첫 2개 값을 별도로 처리한 뒤 4개씩
    /// (사각형 두 점) 묶어 min/max 를 갱신한다. 인덱스 초과는 원본과 같이
    /// 패닉 대신 무시한다(호출자는 올바른 count 를 넘긴다).
    pub fn update(&mut self, vertices: &[f32], count: usize) {
        let count = count.min(vertices.len());
        let mut i = 0usize;
        if !count.is_multiple_of(4) {
            if count >= 2 {
                if vertices[0] > self.max_x {
                    self.max_x = vertices[0];
                }
                if vertices[0] < self.min_x {
                    self.min_x = vertices[0];
                }
                if vertices[1] > self.max_y {
                    self.max_y = vertices[1];
                }
                if vertices[1] < self.min_y {
                    self.min_y = vertices[1];
                }
            }
            i += 2;
        }

        while i + 3 < count {
            let (x0, y0, x1, y1) = (
                vertices[i],
                vertices[i + 1],
                vertices[i + 2],
                vertices[i + 3],
            );
            if x0 > x1 {
                if x0 > self.max_x {
                    self.max_x = x0;
                }
                if x1 < self.min_x {
                    self.min_x = x1;
                }
            } else {
                if x1 > self.max_x {
                    self.max_x = x1;
                }
                if x0 < self.min_x {
                    self.min_x = x0;
                }
            }

            if y0 > y1 {
                if y0 > self.max_y {
                    self.max_y = y0;
                }
                if y1 < self.min_y {
                    self.min_y = y1;
                }
            } else {
                if y1 > self.max_y {
                    self.max_y = y1;
                }
                if y0 < self.min_y {
                    self.min_y = y0;
                }
            }
            i += 4;
        }
    }

    /// `GetBound()` — `Math.Round`(banker's) 후 정수 사각형.
    pub fn get_bound(&self) -> BoundRect {
        if self.is_empty() {
            return BoundRect {
                x: 0,
                y: 0,
                width: 0,
                height: 0,
            };
        }
        let x = round_ties_even(self.min_x);
        let y = round_ties_even(self.min_y);
        let width = round_ties_even(self.max_x - self.min_x);
        let height = round_ties_even(self.max_y - self.min_y);
        BoundRect {
            x,
            y,
            width,
            height,
        }
    }
}

/// C# `Math.Round(double)` — banker's rounding.
fn round_ties_even(v: f32) -> i32 {
    (v as f64).round_ties_even() as i32
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn empty_bound_is_zero() {
        let b = ModelBound::empty();
        assert!(b.is_empty());
        assert_eq!(
            b.get_bound(),
            BoundRect {
                x: 0,
                y: 0,
                width: 0,
                height: 0
            }
        );
    }

    #[test]
    fn quads_update_min_max() {
        let mut b = ModelBound::empty();
        b.update(&[10.0, 20.0, -5.0, 40.0, 7.0, 8.0, 3.0, 9.0], 8);
        assert_eq!(b.min_x, -5.0);
        assert_eq!(b.max_x, 10.0);
        assert_eq!(b.min_y, 8.0);
        assert_eq!(b.max_y, 40.0);
        assert_eq!(
            b.get_bound(),
            BoundRect {
                x: -5,
                y: 8,
                width: 15,
                height: 32
            }
        );
    }

    #[test]
    fn odd_count_handles_first_pair() {
        let mut b = ModelBound::empty();
        b.update(&[2.0, 3.0, 4.0, 5.0, 6.0, 7.0, 8.0], 7);
        assert_eq!(b.min_x, 2.0);
        assert_eq!(b.max_x, 6.0);
        assert_eq!(b.min_y, 3.0);
        assert_eq!(b.max_y, 7.0);
    }

    #[test]
    fn rounds_ties_to_even() {
        let mut b = ModelBound::empty();
        b.update(&[0.5, 0.5, 1.5, 1.5], 4);
        // C# Math.Round(0.5)=0, Math.Round(1.5)=2 (banker's).
        assert_eq!(
            b.get_bound(),
            BoundRect {
                x: 0,
                y: 0,
                width: 1,
                height: 1
            }
        );
    }
}
