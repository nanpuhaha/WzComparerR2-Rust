//! 2D Orthographic camera and projection matrix utilities.

/// 16-element uniform buffer data representing a 4x4 matrix in column-major order.
#[repr(C)]
#[derive(Copy, Clone, Debug, bytemuck::Pod, bytemuck::Zeroable, PartialEq)]
pub struct CameraUniform {
    pub projection: [[f32; 4]; 4],
}

impl Default for CameraUniform {
    fn default() -> Self {
        Self {
            projection: [
                [1.0, 0.0, 0.0, 0.0],
                [0.0, 1.0, 0.0, 0.0],
                [0.0, 0.0, 1.0, 0.0],
                [0.0, 0.0, 0.0, 1.0],
            ],
        }
    }
}

/// 2D Camera for viewport navigation and orthographic projection.
#[derive(Debug, Clone, PartialEq)]
pub struct Camera2D {
    /// Center position of the camera in world coordinates [x, y].
    pub center: [f32; 2],
    /// Zoom scale factor, where 1.0 = 100% (unscaled 1:1 pixel size).
    pub zoom: f32,
    /// Viewport width in pixels.
    pub viewport_width: f32,
    /// Viewport height in pixels.
    pub viewport_height: f32,
}

impl Camera2D {
    /// Create a camera with (0,0) as the top-left of the viewport.
    pub fn top_left(viewport_width: f32, viewport_height: f32) -> Self {
        Self {
            center: [viewport_width / 2.0, viewport_height / 2.0],
            zoom: 1.0,
            viewport_width,
            viewport_height,
        }
    }

    /// Create a camera centered at `center` with specified viewport dimensions and zoom.
    pub fn new(center: [f32; 2], viewport_width: f32, viewport_height: f32, zoom: f32) -> Self {
        Self {
            center,
            zoom: if zoom <= 0.0 { 1.0 } else { zoom },
            viewport_width: viewport_width.max(1.0),
            viewport_height: viewport_height.max(1.0),
        }
    }

    /// Compute the 4x4 column-major orthographic projection matrix.
    ///
    /// Maps 2D world coordinates (where +x is right and +y is down) to WGPU's
    /// normalized device coordinates (NDC: x in [-1, 1], y in [1, -1]).
    pub fn build_projection_matrix(&self) -> [[f32; 4]; 4] {
        let half_w = (self.viewport_width / 2.0) / self.zoom;
        let half_h = (self.viewport_height / 2.0) / self.zoom;

        let left = self.center[0] - half_w;
        let right = self.center[0] + half_w;
        let top = self.center[1] - half_h;
        let bottom = self.center[1] + half_h;

        let sx = 2.0 / (right - left);
        let sy = -2.0 / (bottom - top); // Negative because NDC top is +1.0 and bottom is -1.0
        let tx = -(right + left) / (right - left);
        let ty = (bottom + top) / (bottom - top);

        // Column-major order: col0, col1, col2, col3
        [
            [sx, 0.0, 0.0, 0.0],
            [0.0, sy, 0.0, 0.0],
            [0.0, 0.0, 1.0, 0.0],
            [tx, ty, 0.0, 1.0],
        ]
    }

    /// Build a uniform struct ready to upload to a WGPU buffer.
    pub fn build_uniform(&self) -> CameraUniform {
        CameraUniform {
            projection: self.build_projection_matrix(),
        }
    }

    /// Convert screen coordinates [px, py] to world coordinates.
    pub fn screen_to_world(&self, screen_pos: [f32; 2]) -> [f32; 2] {
        let offset_x = (screen_pos[0] - self.viewport_width / 2.0) / self.zoom;
        let offset_y = (screen_pos[1] - self.viewport_height / 2.0) / self.zoom;
        [self.center[0] + offset_x, self.center[1] + offset_y]
    }

    /// Convert world coordinates [wx, wy] to screen coordinates.
    pub fn world_to_screen(&self, world_pos: [f32; 2]) -> [f32; 2] {
        let offset_x = (world_pos[0] - self.center[0]) * self.zoom;
        let offset_y = (world_pos[1] - self.center[1]) * self.zoom;
        [
            self.viewport_width / 2.0 + offset_x,
            self.viewport_height / 2.0 + offset_y,
        ]
    }
}
