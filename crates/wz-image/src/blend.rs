//! straight alpha RGBA8 버퍼에 그리는 작은 합성 도구(source-over).
//!
//! 맵 장면(`map.render`)과 미니맵 창(`map.minimap`)이 함께 쓴다.

/// `dst` 픽셀 위에 `src` 픽셀을 `alpha`(0..=255) 만큼 겹친다(straight alpha, source-over).
pub fn blend_over(dst: &mut [u8], src: [u8; 4], alpha: u8) {
    let sa = u32::from(src[3]) * u32::from(alpha) / 255;
    if sa == 0 || dst.len() < 4 {
        return;
    }
    let da = u32::from(dst[3]);
    // out_a = sa + da * (1 - sa), 255 배율.
    let out_a = sa * 255 + da * (255 - sa);
    for c in 0..3 {
        let v = (u32::from(src[c]) * sa * 255 + u32::from(dst[c]) * da * (255 - sa) + out_a / 2)
            / out_a;
        dst[c] = v.min(255) as u8;
    }
    dst[3] = ((out_a + 127) / 255).min(255) as u8;
}

/// 사각형(`x`, `y`, 너비, 높이)을 한 색으로 겹쳐 칠한다. 버퍼 밖은 잘린다.
pub fn fill_over(
    dst: &mut [u8],
    dst_w: u32,
    dst_h: u32,
    rect: (i32, i32, i32, i32),
    color: [u8; 4],
) {
    let (x0, y0, x1, y1) = clip(dst_w, dst_h, rect);
    for y in y0..y1 {
        for x in x0..x1 {
            let at = (y * dst_w as usize + x) * 4;
            blend_over(&mut dst[at..at + 4], color, 255);
        }
    }
}

/// `src` 를 사각형(`x`, `y`, 너비, 높이)에 늘려(최근접) 겹친다. 원본 `SpriteBatch.Draw(texture,
/// rectangle, Color.White)` 와 같은 자리에 그린다. 버퍼 밖은 잘린다.
pub fn stretch_over(
    dst: &mut [u8],
    dst_w: u32,
    dst_h: u32,
    src: &[u8],
    src_w: u32,
    src_h: u32,
    rect: (i32, i32, i32, i32),
) {
    let (_, _, rw, rh) = rect;
    if src_w == 0 || src_h == 0 || rw <= 0 || rh <= 0 {
        return;
    }
    if src.len() < (src_w as usize) * (src_h as usize) * 4 {
        return;
    }
    let (x0, y0, x1, y1) = clip(dst_w, dst_h, rect);
    let (rx, ry) = (i64::from(rect.0), i64::from(rect.1));
    for y in y0..y1 {
        // 출력 픽셀 중심이 떨어지는 소스 행.
        let sy = ((y as i64 - ry) * i64::from(src_h) / i64::from(rh)) as usize;
        for x in x0..x1 {
            let sx = ((x as i64 - rx) * i64::from(src_w) / i64::from(rw)) as usize;
            let s = (sy * src_w as usize + sx) * 4;
            let px = [src[s], src[s + 1], src[s + 2], src[s + 3]];
            let at = (y * dst_w as usize + x) * 4;
            blend_over(&mut dst[at..at + 4], px, 255);
        }
    }
}

/// 사각형을 버퍼 안으로 잘라 `(x0, y0, x1, y1)`(끝 제외)로 돌려준다.
fn clip(dst_w: u32, dst_h: u32, rect: (i32, i32, i32, i32)) -> (usize, usize, usize, usize) {
    let (x, y, w, h) = (
        i64::from(rect.0),
        i64::from(rect.1),
        i64::from(rect.2.max(0)),
        i64::from(rect.3.max(0)),
    );
    let x0 = x.clamp(0, i64::from(dst_w));
    let y0 = y.clamp(0, i64::from(dst_h));
    let x1 = (x + w).clamp(0, i64::from(dst_w));
    let y1 = (y + h).clamp(0, i64::from(dst_h));
    (x0 as usize, y0 as usize, x1 as usize, y1 as usize)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn blend_mixes_straight_alpha() {
        let mut px = [255, 255, 255, 255];
        blend_over(&mut px, [0, 0, 0, 255], 128);
        assert_eq!(px, [127, 127, 127, 255]);
        let mut empty = [0, 0, 0, 0];
        blend_over(&mut empty, [0, 0, 255, 128], 255);
        assert_eq!(empty, [0, 0, 255, 128]);
    }

    #[test]
    fn stretch_repeats_source_pixels_and_clips() {
        // 2x1(빨강, 파랑)을 4x2 로 늘리면 열마다 두 번씩.
        let src = [255, 0, 0, 255, 0, 0, 255, 255];
        let mut dst = vec![0u8; 4 * 2 * 4];
        stretch_over(&mut dst, 4, 2, &src, 2, 1, (0, 0, 4, 2));
        let row: Vec<[u8; 4]> = dst.as_chunks::<4>().0.to_vec();
        assert_eq!(row[0], [255, 0, 0, 255]);
        assert_eq!(row[1], [255, 0, 0, 255]);
        assert_eq!(row[2], [0, 0, 255, 255]);
        assert_eq!(row[7], [0, 0, 255, 255]);

        // 버퍼 밖으로 나간 사각형은 잘리고, 잘린 만큼 소스도 건너뛴다.
        let mut dst = vec![0u8; 4];
        stretch_over(&mut dst, 1, 1, &src, 2, 1, (-1, 0, 2, 1));
        assert_eq!(dst, vec![0, 0, 255, 255]);
        // 빈 사각형·짧은 소스는 그리지 않는다.
        let mut dst = vec![0u8; 4];
        stretch_over(&mut dst, 1, 1, &src[..4], 2, 1, (0, 0, 1, 1));
        stretch_over(&mut dst, 1, 1, &src, 2, 1, (0, 0, 0, 1));
        assert_eq!(dst, vec![0, 0, 0, 0]);
    }

    #[test]
    fn fill_clips_to_buffer() {
        let mut dst = vec![0u8; 2 * 2 * 4];
        fill_over(&mut dst, 2, 2, (1, -5, 10, 6), [0, 0, 0, 153]);
        assert_eq!(&dst[0..4], &[0, 0, 0, 0]);
        assert_eq!(&dst[4..8], &[0, 0, 0, 153]);
        // 위로 넘친 사각형은 첫 행만 덮는다.
        assert_eq!(&dst[12..16], &[0, 0, 0, 0]);
    }
}
