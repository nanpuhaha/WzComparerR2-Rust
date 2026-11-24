use wz_render::text::{TextOptions, TextRenderer};

#[test]
fn test_text_measurement_single_line() {
    let mut renderer = TextRenderer::new();
    let options = TextOptions {
        font_size: 16.0,
        line_height: 20.0,
        max_width: None,
        color: [1.0, 1.0, 1.0, 1.0],
    };

    let metrics = renderer.measure("MapleStory WZ Renderer", &options);
    assert!(
        metrics.width > 0.0,
        "width should be positive: {}",
        metrics.width
    );
    assert_eq!(metrics.line_count, 1);
    assert_eq!(metrics.height, 20.0);
}

#[test]
fn test_text_measurement_multi_line_wrap() {
    let mut renderer = TextRenderer::new();
    let options = TextOptions {
        font_size: 14.0,
        line_height: 18.0,
        max_width: Some(100.0), // Force wrapping into multiple lines
        color: [1.0, 1.0, 1.0, 1.0],
    };

    let metrics = renderer.measure(
        "MapleStory character avatar equipment skin weapon shield and skills",
        &options,
    );
    assert!(
        metrics.line_count > 1,
        "should wrap into multiple lines, got {}",
        metrics.line_count
    );
    assert!(metrics.width <= 100.0, "width should not exceed max_width");
    assert_eq!(metrics.height, (metrics.line_count as f32) * 18.0);
}
