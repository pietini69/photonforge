use egui::{Color32, FontId, Painter, Pos2, Rect, Stroke, Vec2};
use super::projection::SkyCamera;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum TelescopeModel {
    SeestarS50,
    SeestarS30,
    DwarfII,
    Custom,
}

impl TelescopeModel {
    #[allow(dead_code)]
    pub fn name(&self) -> &'static str {
        match self {
            TelescopeModel::SeestarS50 => "ZWO Seestar S50 (1.29° × 0.73°)",
            TelescopeModel::SeestarS30 => "ZWO Seestar S30 (1.80° × 1.00°)",
            TelescopeModel::DwarfII => "Dwarf II / III (3.00° × 2.00°)",
            TelescopeModel::Custom => "Oma kaukoputki / kenno",
        }
    }

    pub fn fov_deg(&self) -> (f64, f64) {
        match self {
            TelescopeModel::SeestarS50 => (1.29, 0.73),
            TelescopeModel::SeestarS30 => (1.80, 1.00),
            TelescopeModel::DwarfII => (3.00, 2.00),
            TelescopeModel::Custom => (1.29, 0.73),
        }
    }
}

#[derive(Clone, Debug)]
pub struct ReticleState {
    pub enabled: bool,
    pub model: TelescopeModel,
    pub custom_w_deg: f64,
    pub custom_h_deg: f64,
    pub center_ra_deg: f64,
    pub center_dec_deg: f64,
    pub rotation_deg: f32, // Position angle 0..360°
    pub show_rule_of_thirds: bool,
    pub show_mosaic: bool,
    pub mosaic_cols: usize, // e.g. 2
    pub mosaic_rows: usize, // e.g. 2
    pub mosaic_overlap_pct: f32, // e.g. 20%
}

impl Default for ReticleState {
    fn default() -> Self {
        Self {
            enabled: true,
            model: TelescopeModel::SeestarS50,
            custom_w_deg: 1.29,
            custom_h_deg: 0.73,
            center_ra_deg: 84.0, // Default Orion/M42
            center_dec_deg: -5.4,
            rotation_deg: 0.0,
            show_rule_of_thirds: true,
            show_mosaic: false,
            mosaic_cols: 2,
            mosaic_rows: 2,
            mosaic_overlap_pct: 20.0,
        }
    }
}

impl ReticleState {
    pub fn get_fov(&self) -> (f64, f64) {
        if self.model == TelescopeModel::Custom {
            (self.custom_w_deg, self.custom_h_deg)
        } else {
            self.model.fov_deg()
        }
    }

    /// Renders the sensor framing reticle and telescope tracking indicator
    pub fn render(
        &self,
        painter: &Painter,
        camera: &SkyCamera,
        rect: Rect,
        scope_pos: Option<(f64, f64)>, // Live scope RA/Dec
    ) {
        if !self.enabled {
            return;
        }

        let (fov_w, fov_h) = self.get_fov();
        let scale = camera.scale_px_per_rad(rect);

        // Render live telescope position marker if available
        if let Some((scope_ra, scope_dec)) = scope_pos {
            if let Some(pos) = camera.project(scope_ra, scope_dec, rect) {
                if rect.contains(pos) {
                    let scope_color = Color32::from_rgb(0, 255, 170); // Vibrant neon teal/emerald
                    painter.circle_stroke(pos, 14.0, Stroke::new(2.0_f32, scope_color));
                    painter.circle_stroke(pos, 4.0, Stroke::new(1.5_f32, scope_color));

                    painter.text(
                        Pos2::new(pos.x, pos.y + 18.0),
                        egui::Align2::CENTER_TOP,
                        "🔭 Seestar Live",
                        FontId::proportional(11.0),
                        scope_color,
                    );
                }
            }
        }

        // Render target framing rectangle
        let target_center = match camera.project(self.center_ra_deg, self.center_dec_deg, rect) {
            Some(pos) => pos,
            None => return, // Center is out of view
        };

        let w_px = (fov_w.to_radians() * scale) as f32;
        let h_px = (fov_h.to_radians() * scale) as f32;

        if w_px < 6.0 || h_px < 4.0 {
            // Far zoomed out: render compact targeting target icon
            let small_color = Color32::from_rgb(80, 200, 255);
            painter.circle_stroke(target_center, 8.0, Stroke::new(1.5_f32, small_color));
            painter.line_segment(
                [Pos2::new(target_center.x - 12.0, target_center.y), Pos2::new(target_center.x + 12.0, target_center.y)],
                Stroke::new(1.0_f32, small_color),
            );
            painter.line_segment(
                [Pos2::new(target_center.x, target_center.y - 12.0), Pos2::new(target_center.x, target_center.y + 12.0)],
                Stroke::new(1.0_f32, small_color),
            );
            return;
        }

        let rot_rad = self.rotation_deg.to_radians();
        let cos_r = rot_rad.cos();
        let sin_r = rot_rad.sin();

        let rotate_point = |offset: Vec2| -> Pos2 {
            let rx = offset.x * cos_r - offset.y * sin_r;
            let ry = offset.x * sin_r + offset.y * cos_r;
            target_center + Vec2::new(rx, ry)
        };

        let frame_color = Color32::from_rgb(0, 220, 255); // Cyan HUD
        let frame_stroke = Stroke::new(1.8_f32, frame_color);

        if !self.show_mosaic {
            // Single panel framing box
            let hw = w_px * 0.5;
            let hh = h_px * 0.5;

            let c0 = rotate_point(Vec2::new(-hw, -hh));
            let c1 = rotate_point(Vec2::new(hw, -hh));
            let c2 = rotate_point(Vec2::new(hw, hh));
            let c3 = rotate_point(Vec2::new(-hw, hh));

            painter.line_segment([c0, c1], frame_stroke);
            painter.line_segment([c1, c2], frame_stroke);
            painter.line_segment([c2, c3], frame_stroke);
            painter.line_segment([c3, c0], frame_stroke);

            // Sleek corner brackets
            let bracket_len = (w_px * 0.15).clamp(8.0, 24.0);
            let b0 = rotate_point(Vec2::new(-hw + bracket_len, -hh));
            let b1 = rotate_point(Vec2::new(-hw, -hh + bracket_len));
            painter.line_segment([c0, b0], Stroke::new(3.0_f32, frame_color));
            painter.line_segment([c0, b1], Stroke::new(3.0_f32, frame_color));

            // Rule of thirds lines
            if self.show_rule_of_thirds && w_px > 40.0 {
                let rot_stroke = Stroke::new(0.8_f32, Color32::from_rgba_unmultiplied(0, 220, 255, 60));
                for factor in [-0.1666, 0.1666] {
                    let v_top = rotate_point(Vec2::new(w_px * factor, -hh));
                    let v_bot = rotate_point(Vec2::new(w_px * factor, hh));
                    painter.line_segment([v_top, v_bot], rot_stroke);

                    let h_left = rotate_point(Vec2::new(-hw, h_px * factor));
                    let h_right = rotate_point(Vec2::new(hw, h_px * factor));
                    painter.line_segment([h_left, h_right], rot_stroke);
                }
            }
        } else {
            // Mosaic panels preview
            let overlap = (self.mosaic_overlap_pct / 100.0).clamp(0.05, 0.5);
            let step_x = w_px * (1.0 - overlap);
            let step_y = h_px * (1.0 - overlap);

            let total_w = step_x * (self.mosaic_cols as f32 - 1.0) + w_px;
            let total_h = step_y * (self.mosaic_rows as f32 - 1.0) + h_px;
            let start_x = -total_w * 0.5 + w_px * 0.5;
            let start_y = -total_h * 0.5 + h_px * 0.5;

            let panel_stroke = Stroke::new(1.0_f32, Color32::from_rgba_unmultiplied(255, 200, 60, 180));

            for r in 0..self.mosaic_rows {
                for c in 0..self.mosaic_cols {
                    let px = start_x + (c as f32) * step_x;
                    let py = start_y + (r as f32) * step_y;
                    let hw = w_px * 0.5;
                    let hh = h_px * 0.5;

                    let p0 = rotate_point(Vec2::new(px - hw, py - hh));
                    let p1 = rotate_point(Vec2::new(px + hw, py - hh));
                    let p2 = rotate_point(Vec2::new(px + hw, py + hh));
                    let p3 = rotate_point(Vec2::new(px - hw, py + hh));

                    painter.line_segment([p0, p1], panel_stroke);
                    painter.line_segment([p1, p2], panel_stroke);
                    painter.line_segment([p2, p3], panel_stroke);
                    painter.line_segment([p3, p0], panel_stroke);
                }
            }
        }

        // Center reticle crosshair & concentric circle
        let cross_len = (w_px * 0.08).clamp(6.0, 15.0);
        painter.line_segment(
            [Pos2::new(target_center.x - cross_len, target_center.y), Pos2::new(target_center.x + cross_len, target_center.y)],
            Stroke::new(1.2_f32, Color32::from_rgb(255, 220, 80)),
        );
        painter.line_segment(
            [Pos2::new(target_center.x, target_center.y - cross_len), Pos2::new(target_center.x, target_center.y + cross_len)],
            Stroke::new(1.2_f32, Color32::from_rgb(255, 220, 80)),
        );
        painter.circle_stroke(target_center, cross_len * 0.6, Stroke::new(1.0_f32, Color32::from_rgba_unmultiplied(255, 220, 80, 140)));

        // HUD Header tag with FOV & Rotation
        let hud_text = if self.show_mosaic {
            format!("MOSAIC {}×{} ({}%) • {:.2}° × {:.2}°", self.mosaic_cols, self.mosaic_rows, self.mosaic_overlap_pct as u32, fov_w, fov_h)
        } else {
            format!("SEESTAR FOV {:.2}° × {:.2}° • PA {:.0}°", fov_w, fov_h, self.rotation_deg)
        };
        painter.text(
            Pos2::new(target_center.x, target_center.y - h_px * 0.5 - 16.0),
            egui::Align2::CENTER_BOTTOM,
            hud_text,
            FontId::proportional(11.0),
            Color32::from_rgb(80, 220, 255),
        );
    }
}
