//! Canvas texture preview viewport with pan and zoom controls.
//!
//! Renders pixel art sprites with nearest-neighbor interpolation and origin markers.

use eframe::egui::{
    self, Color32, ColorImage, Pos2, Rect, Response, Sense, Stroke, TextureHandle, TextureOptions,
    Ui, Vec2,
};

use crate::state::CanvasPreviewInfo;

/// Cache key identifying an extracted canvas texture page.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CanvasCacheKey {
    pub img_id: usize,
    pub node_idx: usize,
    pub page: u32,
}

/// Viewport widget state for panning, zooming, and texture management.
pub struct CanvasViewport {
    pub pan: Vec2,
    pub zoom: f32,
    current_texture: Option<TextureHandle>,
    last_canvas_key: Option<CanvasCacheKey>,
}

impl Default for CanvasViewport {
    fn default() -> Self {
        Self {
            pan: Vec2::ZERO,
            zoom: 1.0,
            current_texture: None,
            last_canvas_key: None,
        }
    }
}

impl CanvasViewport {
    /// Reset viewport pan and zoom to default.
    pub fn reset_view(&mut self) {
        self.pan = Vec2::ZERO;
        self.zoom = 1.0;
    }

    /// Update or upload the texture if new canvas RGBA data is available.
    pub fn update_texture(&mut self, ctx: &egui::Context, info: &CanvasPreviewInfo) {
        let key = CanvasCacheKey {
            img_id: info.img_id,
            node_idx: info.canvas_node.0,
            page: info.page,
        };
        if self.last_canvas_key == Some(key) && self.current_texture.is_some() {
            return;
        }

        if let Some(ref rgba) = info.rgba {
            if info.width > 0
                && info.height > 0
                && rgba.len() == (info.width * info.height * 4) as usize
            {
                let color_image = ColorImage::from_rgba_unmultiplied(
                    [info.width as usize, info.height as usize],
                    rgba,
                );
                // Use nearest neighbor texture options so MapleStory pixel sprites stay crisp
                let texture = ctx.load_texture(
                    format!(
                        "canvas_{}_{}_{}",
                        info.img_id, info.canvas_node.0, info.page
                    ),
                    color_image,
                    TextureOptions::NEAREST,
                );
                self.current_texture = Some(texture);
                self.last_canvas_key = Some(key);
            }
        }
    }

    /// Clear the active texture.
    pub fn clear_texture(&mut self) {
        self.current_texture = None;
        self.last_canvas_key = None;
    }

    /// Render the interactive viewport.
    pub fn show(&mut self, ui: &mut Ui, canvas_info: Option<&CanvasPreviewInfo>) -> Response {
        let (rect, response) = ui.allocate_exact_size(ui.available_size(), Sense::click_and_drag());

        // Handle pan via dragging
        if response.dragged() {
            self.pan += response.drag_delta();
        }

        // Handle zoom via mouse wheel
        let scroll_delta = ui.input(|i| i.raw_scroll_delta.y);
        if scroll_delta != 0.0 && response.hovered() {
            let zoom_factor = if scroll_delta > 0.0 { 1.15 } else { 0.85 };
            let new_zoom = (self.zoom * zoom_factor).clamp(0.1, 32.0);

            if let Some(mouse_pos) = response.hover_pos() {
                let center = rect.center() + self.pan;
                let mouse_rel = mouse_pos - center;
                self.pan -= mouse_rel * (new_zoom / self.zoom - 1.0);
            }
            self.zoom = new_zoom;
        }

        // Painter for viewport
        let painter = ui.painter_at(rect);

        // Draw background grid pattern
        painter.rect_filled(rect, 0.0, Color32::from_rgb(28, 28, 30));
        self.draw_checkered_background(&painter, rect);

        // Render texture if available
        if let (Some(info), Some(texture)) = (canvas_info, &self.current_texture) {
            let tex_size = Vec2::new(info.width as f32, info.height as f32) * self.zoom;
            let center = rect.center() + self.pan;
            let top_left = center - tex_size * 0.5;
            let image_rect = Rect::from_min_size(top_left, tex_size);

            // Draw sprite texture
            painter.image(
                texture.id(),
                image_rect,
                Rect::from_min_max(Pos2::new(0.0, 0.0), Pos2::new(1.0, 1.0)),
                Color32::WHITE,
            );

            // Draw bounding border
            painter.rect_stroke(
                image_rect,
                0.0,
                Stroke::new(1.0_f32, Color32::from_rgba_unmultiplied(255, 255, 255, 60)),
                egui::StrokeKind::Outside,
            );

            // Draw origin marker if present
            if let Some((ox, oy)) = info.origin {
                let origin_screen = top_left + Vec2::new(ox as f32, oy as f32) * self.zoom;
                // Draw small crosshair
                let cross_size = 6.0;
                let cross_stroke = Stroke::new(1.5_f32, Color32::from_rgb(255, 69, 58)); // Red
                painter.line_segment(
                    [
                        Pos2::new(origin_screen.x - cross_size, origin_screen.y),
                        Pos2::new(origin_screen.x + cross_size, origin_screen.y),
                    ],
                    cross_stroke,
                );
                painter.line_segment(
                    [
                        Pos2::new(origin_screen.x, origin_screen.y - cross_size),
                        Pos2::new(origin_screen.x, origin_screen.y + cross_size),
                    ],
                    cross_stroke,
                );
            }

            // Draw HUD overlay in bottom-left corner of viewport
            let hud_text = format!(
                "{}x{} | {} | Origin: {} | Zoom: {:.0}%",
                info.width,
                info.height,
                info.format,
                info.origin
                    .map(|(x, y)| format!("({x}, {y})"))
                    .unwrap_or_else(|| "none".to_string()),
                self.zoom * 100.0
            );
            painter.text(
                rect.min + Vec2::new(10.0, rect.height() - 24.0),
                egui::Align2::LEFT_BOTTOM,
                hud_text,
                egui::FontId::monospace(12.0),
                Color32::from_rgb(200, 200, 200),
            );
        } else {
            // Placeholder text when no canvas is selected
            painter.text(
                rect.center(),
                egui::Align2::CENTER_CENTER,
                "Select a Canvas property from the tree to preview texture",
                egui::FontId::proportional(14.0),
                Color32::from_rgb(120, 120, 128),
            );
        }

        response
    }

    /// Draw a subtle transparent checkerboard pattern.
    fn draw_checkered_background(&self, painter: &egui::Painter, rect: Rect) {
        let grid_size = 16.0;
        let c1 = Color32::from_rgb(34, 34, 38);
        let c2 = Color32::from_rgb(42, 42, 48);

        let min_x = rect.min.x;
        let max_x = rect.max.x;
        let min_y = rect.min.y;
        let max_y = rect.max.y;

        let start_x = (min_x / grid_size).floor() as i32;
        let end_x = (max_x / grid_size).ceil() as i32;
        let start_y = (min_y / grid_size).floor() as i32;
        let end_y = (max_y / grid_size).ceil() as i32;

        for y in start_y..end_y {
            for x in start_x..end_x {
                let color = if (x + y) % 2 == 0 { c1 } else { c2 };
                let cell_rect = Rect::from_min_max(
                    Pos2::new(x as f32 * grid_size, y as f32 * grid_size),
                    Pos2::new((x + 1) as f32 * grid_size, (y + 1) as f32 * grid_size),
                )
                .intersect(rect);

                if cell_rect.is_positive() {
                    painter.rect_filled(cell_rect, 0.0, color);
                }
            }
        }
    }
}
