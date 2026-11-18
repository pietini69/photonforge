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

    /// Sets the rotation of the telescope framing.
    /// In physical smart telescopes like ZWO Seestar (S50/S30), the sensor is permanently
    /// fixed to the mount with NO camera rotator. Therefore, rotating the field of view
    /// physically REQUIRES Mosaic mode!
    pub fn set_rotation(&mut self, rot_deg: f32) {
        let norm = ((rot_deg % 360.0) + 360.0) % 360.0;
        if norm > 2.0 && norm < 358.0 {
            self.rotation_deg = norm;
            // Rotating framing physically requires mosaic mode
            self.show_mosaic = true;
            if self.mosaic_cols < 2 && self.mosaic_rows < 2 {
                self.mosaic_cols = 2;
                self.mosaic_rows = 2;
            }
        } else {
            self.rotation_deg = 0.0;
        }
    }

    /// Sets mosaic mode enabled/disabled.
    /// If disabled, rotation is automatically reset to 0° (fixed sensor).
    pub fn set_mosaic(&mut self, enabled: bool) {
        self.show_mosaic = enabled;
        if !enabled {
            self.rotation_deg = 0.0;
        } else if self.mosaic_cols < 2 && self.mosaic_rows < 2 {
            self.mosaic_cols = 2;
            self.mosaic_rows = 2;
        }
    }

    /// Enforces physical camera constraints: if rotation != 0, mosaic must be enabled
    pub fn update_mosaic_constraints(&mut self) {
        if self.rotation_deg > 2.0 && self.rotation_deg < 358.0 {
            self.show_mosaic = true;
            if self.mosaic_cols < 2 && self.mosaic_rows < 2 {
                self.mosaic_cols = 2;
                self.mosaic_rows = 2;
            }
        } else if !self.show_mosaic {
            self.rotation_deg = 0.0;
        }
    }

    /// Returns the position of the rotation handle on screen, if visible
    pub fn get_rotation_handle_pos(&self, camera: &SkyCamera, rect: Rect) -> Option<Pos2> {
        if !self.enabled {
            return None;
        }
        let target_center = camera.project(self.center_ra_deg, self.center_dec_deg, rect)?;
        let (fov_w, fov_h) = self.get_fov();
        let scale = camera.scale_px_per_rad(rect);
        let w_px = (fov_w.to_radians() * scale) as f32;
        let h_px = (fov_h.to_radians() * scale) as f32;
        if w_px < 15.0 || h_px < 10.0 {
            return None;
        }

        let top_dist = if self.show_mosaic {
            let overlap = (self.mosaic_overlap_pct / 100.0).clamp(0.05, 0.5);
            let step_y = h_px * (1.0 - overlap);
            let total_h = step_y * (self.mosaic_rows as f32 - 1.0) + h_px;
            total_h * 0.5
        } else {
            h_px * 0.5
        };

        let rot_rad = self.rotation_deg.to_radians();
        let cos_r = rot_rad.cos();
        let sin_r = rot_rad.sin();
        let offset = Vec2::new(0.0, -top_dist - 28.0);
        let rx = offset.x * cos_r - offset.y * sin_r;
        let ry = offset.x * sin_r + offset.y * cos_r;
        Some(target_center + Vec2::new(rx, ry))
    }

    /// Renders the sensor framing reticle and telescope tracking indicator
    pub fn render(
        &mut self,
        painter: &Painter,
        camera: &SkyCamera,
        rect: Rect,
        scope_pos: Option<(f64, f64)>, // Live scope RA/Dec
        is_handle_active: bool,
    ) {
        if !self.enabled {
            return;
        }

        self.update_mosaic_constraints();

        let (fov_w, fov_h) = self.get_fov();
        let scale = camera.scale_px_per_rad(rect);

        // 1. Render live telescope position marker if available
        if let Some((scope_ra, scope_dec)) = scope_pos {
            if let Some(pos) = camera.project(scope_ra, scope_dec, rect) {
                if rect.contains(pos) {
                    let scope_color = Color32::from_rgb(0, 255, 170); // Neon emerald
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

        // 2. Render target framing rectangle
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

        let frame_color = Color32::from_rgb(0, 225, 255); // Cyan HUD
        let frame_stroke = Stroke::new(1.8_f32, frame_color);

        let top_dist = if !self.show_mosaic {
            // Single panel framing box (Rotation locked at 0° for fixed sensor)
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

            hh
        } else {
            // Mosaic panels preview (Rotated composition with individual Seestar tiles)
            let overlap = (self.mosaic_overlap_pct / 100.0).clamp(0.05, 0.5);
            let step_x = w_px * (1.0 - overlap);
            let step_y = h_px * (1.0 - overlap);

            let total_w = step_x * (self.mosaic_cols as f32 - 1.0) + w_px;
            let total_h = step_y * (self.mosaic_rows as f32 - 1.0) + h_px;
            let start_x = -total_w * 0.5 + w_px * 0.5;
            let start_y = -total_h * 0.5 + h_px * 0.5;

            // 1. Draw individual sensor tiles in warm amber/gold
            let panel_stroke = Stroke::new(1.0_f32, Color32::from_rgba_unmultiplied(255, 205, 60, 170));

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

            // 2. Outer composite mosaic boundary box
            let hw_tot = total_w * 0.5;
            let hh_tot = total_h * 0.5;
            let m0 = rotate_point(Vec2::new(-hw_tot, -hh_tot));
            let m1 = rotate_point(Vec2::new(hw_tot, -hh_tot));
            let m2 = rotate_point(Vec2::new(hw_tot, hh_tot));
            let m3 = rotate_point(Vec2::new(-hw_tot, hh_tot));

            painter.line_segment([m0, m1], frame_stroke);
            painter.line_segment([m1, m2], frame_stroke);
            painter.line_segment([m2, m3], frame_stroke);
            painter.line_segment([m3, m0], frame_stroke);

            // Outer corner brackets
            let bracket_len = (total_w * 0.12).clamp(10.0, 30.0);
            let b0 = rotate_point(Vec2::new(-hw_tot + bracket_len, -hh_tot));
            let b1 = rotate_point(Vec2::new(-hw_tot, -hh_tot + bracket_len));
            painter.line_segment([m0, b0], Stroke::new(3.0_f32, frame_color));
            painter.line_segment([m0, b1], Stroke::new(3.0_f32, frame_color));

            hh_tot
        };

        // 3. Interactive Rotation Handle Knob
        if w_px > 25.0 {
            let stem_start = rotate_point(Vec2::new(0.0, -top_dist));
            let handle_pos = rotate_point(Vec2::new(0.0, -top_dist - 28.0));

            // Connection stem
            let stem_color = if is_handle_active {
                Color32::from_rgb(255, 220, 80)
            } else {
                Color32::from_rgba_unmultiplied(0, 220, 255, 180)
            };
            painter.line_segment([stem_start, handle_pos], Stroke::new(1.5_f32, stem_color));

            // Rotation Knob
            let knob_fill = Color32::from_rgb(14, 22, 36);
            let knob_stroke = if is_handle_active {
                Stroke::new(2.2_f32, Color32::from_rgb(255, 220, 80))
            } else {
                Stroke::new(1.6_f32, Color32::from_rgb(0, 230, 255))
            };
            painter.circle_filled(handle_pos, 8.5, knob_fill);
            painter.circle_stroke(handle_pos, 8.5, knob_stroke);

            // Icon inside knob
            painter.text(
                handle_pos,
                egui::Align2::CENTER_CENTER,
                "⟳",
                FontId::proportional(11.0),
                if is_handle_active { Color32::from_rgb(255, 230, 100) } else { Color32::WHITE },
            );
        }

        // 4. Center reticle crosshair & concentric circle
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

        // 5. HUD Header tag with FOV & Rotation
        let hud_text = if self.show_mosaic {
            let overlap = (self.mosaic_overlap_pct / 100.0).clamp(0.05, 0.5);
            let total_fov_w = fov_w * (1.0 + (self.mosaic_cols - 1) as f64 * (1.0 - overlap as f64));
            let total_fov_h = fov_h * (1.0 + (self.mosaic_rows - 1) as f64 * (1.0 - overlap as f64));
            format!(
                "🧩 MOSAIIKKI {}×{} ({} paneelia) • PA {:.0}° • {:.2}° × {:.2}°",
                self.mosaic_cols,
                self.mosaic_rows,
                self.mosaic_cols * self.mosaic_rows,
                self.rotation_deg,
                total_fov_w,
                total_fov_h
            )
        } else {
            format!("SEESTAR FOV {:.2}° × {:.2}° • Kiinteä kenno (PA 0°)", fov_w, fov_h)
        };

        painter.text(
            Pos2::new(target_center.x, target_center.y - top_dist - 38.0),
            egui::Align2::CENTER_BOTTOM,
            hud_text,
            FontId::proportional(12.0),
            if self.show_mosaic { Color32::from_rgb(255, 225, 110) } else { Color32::from_rgb(80, 230, 255) },
        );

        // 6. Subtitle below reticle
        let sub_text = if self.show_mosaic {
            "Kiertokulma aktiivinen • Seestar kuvaa mosaiikkina"
        } else {
            "Kenno kiinteä • Kääntäminen vaatii mosaiikin (vedä nupista ⟳)"
        };
        painter.text(
            Pos2::new(target_center.x, target_center.y + top_dist + 16.0),
            egui::Align2::CENTER_TOP,
            sub_text,
            FontId::proportional(11.0),
            if self.show_mosaic { Color32::from_rgb(240, 210, 130) } else { Color32::from_rgb(160, 210, 245) },
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_rotation_forces_mosaic_mode() {
        let mut reticle = ReticleState::default();
        assert!(!reticle.show_mosaic);
        assert_eq!(reticle.rotation_deg, 0.0);

        // Rotating framing by 45° must automatically activate mosaic
        reticle.set_rotation(45.0);
        assert!(reticle.show_mosaic, "Mosaic mode must be enabled when rotation is non-zero!");
        assert_eq!(reticle.rotation_deg, 45.0);
        assert!(reticle.mosaic_cols >= 2 && reticle.mosaic_rows >= 2);

        // Resetting mosaic to false must reset rotation back to 0°
        reticle.set_mosaic(false);
        assert!(!reticle.show_mosaic);
        assert_eq!(reticle.rotation_deg, 0.0, "Rotation must be 0° when mosaic is disabled!");
    }

    #[test]
    fn test_rotation_near_zero_snaps() {
        let mut reticle = ReticleState::default();
        reticle.set_rotation(1.0); // Within 2 degrees of 0°
        assert_eq!(reticle.rotation_deg, 0.0);
        assert!(!reticle.show_mosaic);

        reticle.set_rotation(359.0); // Within 2 degrees of 360°
        assert_eq!(reticle.rotation_deg, 0.0);
        assert!(!reticle.show_mosaic);
    }
}
