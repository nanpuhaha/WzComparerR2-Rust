//! 텍스처 삼각형을 RGBA 버퍼에 그리는 CPU 래스터라이저.
//!
//! 원본은 MonoGame 으로 GPU 에서 그린다. 헤드리스 렌더(CLI·MCP)는 GPU 를 쓰지 않으므로 같은
//! 삼각형 목록을 여기서 그린다. 픽셀 단위로 원본과 같은 결과를 목표로 하지 않는다(ADR-0008).
//!
//! 내부 버퍼는 미리 곱한 알파(f32)로 쌓고, [`Canvas::into_rgba8`] 에서 straight alpha 로 바꾼다.

/// 섞는 방식(Spine `BlendMode`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Blend {
    Normal,
    /// 더하기. 투명 배경에 내보낼 때 보이도록 알파는 `Normal` 처럼 쌓는다.
    Additive,
    Multiply,
    Screen,
}

/// straight alpha RGBA8 텍스처.
#[derive(Debug, Clone)]
pub struct Texture {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

impl Texture {
    /// `u`·`v`(0~1, 아래로 증가)의 이중 선형 표본. 미리 곱한 알파로 돌려준다.
    fn sample(&self, u: f32, v: f32) -> [f32; 4] {
        if self.width == 0 || self.height == 0 {
            return [0.0; 4];
        }
        let x = u * self.width as f32 - 0.5;
        let y = v * self.height as f32 - 0.5;
        let x0 = x.floor();
        let y0 = y.floor();
        let fx = x - x0;
        let fy = y - y0;
        let mut out = [0.0f32; 4];
        for (dy, wy) in [(0.0, 1.0 - fy), (1.0, fy)] {
            for (dx, wx) in [(0.0, 1.0 - fx), (1.0, fx)] {
                let w = wx * wy;
                if w <= 0.0 {
                    continue;
                }
                let p = self.texel((x0 + dx) as i64, (y0 + dy) as i64);
                for (o, c) in out.iter_mut().zip(p) {
                    *o += c * w;
                }
            }
        }
        out
    }

    /// 가장자리를 늘인 텍셀(미리 곱한 알파).
    fn texel(&self, x: i64, y: i64) -> [f32; 4] {
        let x = x.clamp(0, i64::from(self.width) - 1) as usize;
        let y = y.clamp(0, i64::from(self.height) - 1) as usize;
        let i = (y * self.width as usize + x) * 4;
        let Some(p) = self.rgba.get(i..i + 4) else {
            return [0.0; 4];
        };
        let a = f32::from(p[3]) / 255.0;
        [
            f32::from(p[0]) / 255.0 * a,
            f32::from(p[1]) / 255.0 * a,
            f32::from(p[2]) / 255.0 * a,
            a,
        ]
    }
}

/// 그리는 대상(미리 곱한 알파 f32).
#[derive(Debug, Clone)]
pub struct Canvas {
    pub width: u32,
    pub height: u32,
    pixels: Vec<[f32; 4]>,
}

/// 삼각형 목록 하나(같은 텍스처·색·섞는 방식).
#[derive(Debug, Clone, Copy)]
pub struct Mesh<'a> {
    /// 캔버스 픽셀 좌표(아래로 증가).
    pub positions: &'a [[f32; 2]],
    pub uvs: &'a [[f32; 2]],
    pub indices: &'a [u16],
    /// 곱할 색 RGBA(0~1, straight).
    pub color: [f32; 4],
    pub blend: Blend,
}

impl Canvas {
    #[must_use]
    pub fn new(width: u32, height: u32) -> Self {
        Self {
            width,
            height,
            pixels: vec![[0.0; 4]; width as usize * height as usize],
        }
    }

    /// 삼각형 목록을 그린다. 범위를 벗어난 인덱스의 삼각형은 건너뛴다.
    pub fn draw(&mut self, texture: &Texture, mesh: Mesh<'_>) {
        let [cr, cg, cb, ca] = mesh.color;
        // 미리 곱한 알파로 곱할 색.
        let tint = [cr * ca, cg * ca, cb * ca, ca];
        for tri in mesh.indices.as_chunks::<3>().0 {
            let idx = tri.map(usize::from);
            let (Some(p), Some(t)) = (
                idx.iter()
                    .map(|&i| mesh.positions.get(i).copied())
                    .collect::<Option<Vec<_>>>(),
                idx.iter()
                    .map(|&i| mesh.uvs.get(i).copied())
                    .collect::<Option<Vec<_>>>(),
            ) else {
                continue;
            };
            self.triangle(
                texture,
                [p[0], p[1], p[2]],
                [t[0], t[1], t[2]],
                tint,
                mesh.blend,
            );
        }
    }

    fn triangle(
        &mut self,
        texture: &Texture,
        p: [[f32; 2]; 3],
        t: [[f32; 2]; 3],
        tint: [f32; 4],
        blend: Blend,
    ) {
        let mut p = p;
        let mut t = t;
        let mut area = edge(p[0], p[1], p[2]);
        if area.abs() < 1e-6 || !area.is_finite() {
            return;
        }
        // 감는 방향을 하나로 맞춘다(넓이가 양수).
        if area < 0.0 {
            p.swap(1, 2);
            t.swap(1, 2);
            area = -area;
        }
        // 모서리 위에 놓인 픽셀 중심은 한쪽 삼각형만 칠한다(공유 모서리를 두 번 칠하지 않는다).
        let owns = [
            owns_edge(p[1], p[2]),
            owns_edge(p[2], p[0]),
            owns_edge(p[0], p[1]),
        ];
        let min_x = p.iter().map(|q| q[0]).fold(f32::INFINITY, f32::min);
        let max_x = p.iter().map(|q| q[0]).fold(f32::NEG_INFINITY, f32::max);
        let min_y = p.iter().map(|q| q[1]).fold(f32::INFINITY, f32::min);
        let max_y = p.iter().map(|q| q[1]).fold(f32::NEG_INFINITY, f32::max);
        let x0 = min_x.floor().max(0.0) as u32;
        let y0 = min_y.floor().max(0.0) as u32;
        let x1 = (max_x.ceil().max(0.0) as u32).min(self.width);
        let y1 = (max_y.ceil().max(0.0) as u32).min(self.height);
        for y in y0..y1 {
            for x in x0..x1 {
                let c = [x as f32 + 0.5, y as f32 + 0.5];
                let w0 = edge(p[1], p[2], c) / area;
                let w1 = edge(p[2], p[0], c) / area;
                let w2 = edge(p[0], p[1], c) / area;
                if !inside(w0, owns[0]) || !inside(w1, owns[1]) || !inside(w2, owns[2]) {
                    continue;
                }
                let u = w0 * t[0][0] + w1 * t[1][0] + w2 * t[2][0];
                let v = w0 * t[0][1] + w1 * t[1][1] + w2 * t[2][1];
                let s = texture.sample(u, v);
                let src = [
                    s[0] * tint[0],
                    s[1] * tint[1],
                    s[2] * tint[2],
                    s[3] * tint[3],
                ];
                if src[3] <= 0.0 && blend != Blend::Additive {
                    continue;
                }
                let i = y as usize * self.width as usize + x as usize;
                if let Some(dst) = self.pixels.get_mut(i) {
                    *dst = mix(*dst, src, blend);
                }
            }
        }
    }

    /// straight alpha RGBA8.
    #[must_use]
    pub fn into_rgba8(self) -> Vec<u8> {
        let mut out = Vec::with_capacity(self.pixels.len() * 4);
        for [r, g, b, a] in self.pixels {
            let a = a.clamp(0.0, 1.0);
            if a <= 0.0 {
                out.extend_from_slice(&[0, 0, 0, 0]);
                continue;
            }
            for c in [r, g, b] {
                out.push(to_u8((c / a).clamp(0.0, 1.0)));
            }
            out.push(to_u8(a));
        }
        out
    }
}

fn to_u8(v: f32) -> u8 {
    (v * 255.0).round().clamp(0.0, 255.0) as u8
}

/// 무게 `w` 인 점이 안쪽인지. 모서리 위(거의 0)면 그 모서리를 가진 삼각형만 칠한다.
fn inside(w: f32, owns: bool) -> bool {
    const ON_EDGE: f32 = 1e-6;
    if w.abs() <= ON_EDGE {
        owns
    } else {
        w > 0.0
    }
}

/// 공유 모서리를 두 삼각형은 서로 반대 방향으로 지난다. 방향에 따라 한쪽만 참이다.
fn owns_edge(a: [f32; 2], b: [f32; 2]) -> bool {
    b[1] < a[1] || (b[1] == a[1] && b[0] > a[0])
}

fn edge(a: [f32; 2], b: [f32; 2], c: [f32; 2]) -> f32 {
    (b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0])
}

/// 미리 곱한 알파끼리 섞는다.
fn mix(dst: [f32; 4], src: [f32; 4], blend: Blend) -> [f32; 4] {
    let inv = 1.0 - src[3];
    let alpha = (src[3] + dst[3] * inv).min(1.0);
    let rgb =
        |f: &dyn Fn(f32, f32) -> f32| [f(src[0], dst[0]), f(src[1], dst[1]), f(src[2], dst[2])];
    let [r, g, b] = match blend {
        Blend::Normal => rgb(&|s, d| s + d * inv),
        Blend::Additive => rgb(&|s, d| (s + d).min(1.0)),
        Blend::Multiply => rgb(&|s, d| s * d + d * inv),
        Blend::Screen => rgb(&|s, d| s + d * (1.0 - s)),
    };
    [r.min(alpha), g.min(alpha), b.min(alpha), alpha]
}

#[cfg(test)]
mod tests {
    use super::*;

    fn solid(rgba: [u8; 4]) -> Texture {
        Texture {
            width: 2,
            height: 2,
            rgba: rgba.repeat(4),
        }
    }

    fn quad(x: f32, y: f32, w: f32, h: f32) -> ([[f32; 2]; 4], [[f32; 2]; 4], [u16; 6]) {
        (
            [[x, y], [x + w, y], [x + w, y + h], [x, y + h]],
            [[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]],
            [0, 1, 2, 2, 3, 0],
        )
    }

    fn px(rgba: &[u8], width: u32, x: u32, y: u32) -> [u8; 4] {
        let i = ((y * width + x) * 4) as usize;
        [rgba[i], rgba[i + 1], rgba[i + 2], rgba[i + 3]]
    }

    #[test]
    fn quad_covers_exactly_its_pixels() {
        let mut canvas = Canvas::new(6, 6);
        let (pos, uv, idx) = quad(1.0, 2.0, 3.0, 2.0);
        canvas.draw(
            &solid([255, 0, 0, 255]),
            Mesh {
                positions: &pos,
                uvs: &uv,
                indices: &idx,
                color: [1.0; 4],
                blend: Blend::Normal,
            },
        );
        let rgba = canvas.into_rgba8();
        assert_eq!(px(&rgba, 6, 1, 2), [255, 0, 0, 255]);
        assert_eq!(px(&rgba, 6, 3, 3), [255, 0, 0, 255]);
        assert_eq!(px(&rgba, 6, 0, 2), [0, 0, 0, 0]);
        assert_eq!(px(&rgba, 6, 4, 2), [0, 0, 0, 0]);
        assert_eq!(px(&rgba, 6, 1, 4), [0, 0, 0, 0]);
        let covered = rgba.as_chunks::<4>().0.iter().filter(|p| p[3] > 0).count();
        assert_eq!(covered, 6);
    }

    #[test]
    fn tint_and_blend_modes() {
        let (pos, uv, idx) = quad(0.0, 0.0, 1.0, 1.0);
        let draw = |canvas: &mut Canvas, rgba: [u8; 4], color: [f32; 4], blend: Blend| {
            canvas.draw(
                &solid(rgba),
                Mesh {
                    positions: &pos,
                    uvs: &uv,
                    indices: &idx,
                    color,
                    blend,
                },
            );
        };
        // 반투명 색 곱하기.
        let mut c = Canvas::new(1, 1);
        draw(
            &mut c,
            [255, 255, 255, 255],
            [0.0, 1.0, 0.0, 0.5],
            Blend::Normal,
        );
        assert_eq!(c.into_rgba8(), vec![0, 255, 0, 128]);
        // 빨강 위에 초록 더하기 → 노랑.
        let mut c = Canvas::new(1, 1);
        draw(&mut c, [255, 0, 0, 255], [1.0; 4], Blend::Normal);
        draw(&mut c, [0, 255, 0, 255], [1.0; 4], Blend::Additive);
        assert_eq!(c.into_rgba8(), vec![255, 255, 0, 255]);
        // 회색 위에 회색 곱하기.
        let mut c = Canvas::new(1, 1);
        draw(&mut c, [128, 128, 128, 255], [1.0; 4], Blend::Normal);
        draw(&mut c, [128, 128, 128, 255], [1.0; 4], Blend::Multiply);
        assert_eq!(c.into_rgba8(), vec![64, 64, 64, 255]);
        // 검정 위에 회색 스크린.
        let mut c = Canvas::new(1, 1);
        draw(&mut c, [0, 0, 0, 255], [1.0; 4], Blend::Normal);
        draw(&mut c, [128, 128, 128, 255], [1.0; 4], Blend::Screen);
        assert_eq!(c.into_rgba8(), vec![128, 128, 128, 255]);
    }

    #[test]
    fn shared_edges_are_drawn_once() {
        for (w, h) in [(1.0, 1.0), (3.0, 2.0), (2.0, 5.0)] {
            let mut c = Canvas::new(w as u32, h as u32);
            let (pos, uv, idx) = quad(0.0, 0.0, w, h);
            c.draw(
                &solid([255; 4]),
                Mesh {
                    positions: &pos,
                    uvs: &uv,
                    indices: &idx,
                    color: [1.0, 1.0, 1.0, 0.5],
                    blend: Blend::Normal,
                },
            );
            assert!(
                c.into_rgba8()
                    .as_chunks::<4>()
                    .0
                    .iter()
                    .all(|p| p[3] == 128),
                "{w}x{h}"
            );
        }
    }

    #[test]
    fn bad_indices_and_degenerate_triangles_are_skipped() {
        let mut c = Canvas::new(2, 2);
        c.draw(
            &solid([255; 4]),
            Mesh {
                positions: &[[0.0, 0.0], [2.0, 0.0], [4.0, 0.0]],
                uvs: &[[0.0, 0.0], [1.0, 0.0], [1.0, 1.0]],
                indices: &[0, 1, 2, 0, 1, 9],
                color: [1.0; 4],
                blend: Blend::Normal,
            },
        );
        assert!(c.into_rgba8().iter().all(|&b| b == 0));
    }
}
