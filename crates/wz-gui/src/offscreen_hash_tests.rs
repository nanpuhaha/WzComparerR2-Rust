//! 오프스크린 wgpu 렌더 해시 고정.
//!
//! GPU 어댑터가 없는 환경에서는 skip한다(창/서피스 없이 동작).

#[cfg(test)]
mod tests {
    use crate::offscreen::{render_sprite, render_sprite_sha256, test_sprite, SampleMode};
    use serde::Deserialize;

    #[derive(Deserialize)]
    struct Fixture {
        nearest_4x4: String,
        nearest_8x8: String,
    }

    fn fixture() -> Fixture {
        serde_json::from_str(include_str!("../tests/fixtures/offscreen_sprite.json")).unwrap()
    }

    #[test]
    fn readback_hashes_match_fixture() {
        let sprite = test_sprite();
        let Some(nearest4) = render_sprite_sha256(&sprite, 4, 4, SampleMode::Nearest) else {
            eprintln!("skip: no wgpu adapter");
            return;
        };
        let Some(nearest8) = render_sprite_sha256(&sprite, 8, 8, SampleMode::Nearest) else {
            return;
        };
        let Some((_, _, linear8)) = render_sprite(&sprite, 8, 8, SampleMode::Linear) else {
            return;
        };
        let f = fixture();
        assert_eq!(nearest4, f.nearest_4x4);
        assert_eq!(nearest8, f.nearest_8x8);
        for y in 0..8 {
            for x in 0..8 {
                let u = ((x as f32 + 0.5) / 4.0 - 0.5).clamp(0.0, 1.0);
                let v = ((y as f32 + 0.5) / 4.0 - 0.5).clamp(0.0, 1.0);
                let weights = [(1.0 - u) * (1.0 - v), u * (1.0 - v), (1.0 - u) * v, u * v];
                let mut sample = [0.0f32; 4];
                for (pixel, weight) in sprite.rgba.as_chunks::<4>().0.iter().zip(weights) {
                    for channel in 0..4 {
                        sample[channel] += f32::from(pixel[channel]) / 255.0 * weight;
                    }
                }
                for channel in 0..4 {
                    let expected = if channel == 3 {
                        sample[3]
                    } else {
                        sample[channel] * sample[3]
                    };
                    let actual = linear8[(y * 8 + x) * 4 + channel];
                    assert!(
                        (f32::from(actual) - expected * 255.0).abs() <= 2.0,
                        "pixel ({x},{y}) channel {channel}: actual {actual}, expected {}",
                        expected * 255.0
                    );
                }
            }
        }
        // premultiplied readback 확인.
        let (_, _, rgba) = render_sprite(&sprite, 4, 4, SampleMode::Nearest).unwrap();
        assert_eq!(&rgba[32..36], &[0, 0, 128, 128]);
    }
}
