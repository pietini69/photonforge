use egui::{Color32, Painter, Pos2, Rect, Stroke};
use super::projection::SkyCamera;

#[derive(Clone, Debug)]
pub struct Star {
    pub ra_deg: f64,
    pub dec_deg: f64,
    pub mag: f32,
    pub bv: f32,
    pub name: String,
}

pub struct StarCatalog {
    pub stars: Vec<Star>,
}

impl StarCatalog {
    pub fn load_embedded() -> Self {
        let json_str = include_str!("../../assets/data/stars.json");
        let raw_entries: Vec<(f64, f64, f32, f32, String)> =
            serde_json::from_str(json_str).unwrap_or_default();

        let stars = raw_entries
            .into_iter()
            .map(|(ra_deg, dec_deg, mag, bv, name)| Star {
                ra_deg,
                dec_deg,
                mag,
                bv,
                name,
            })
            .collect();

        Self { stars }
    }

    /// Returns realistic RGB color for a star based on its B-V color index
    pub fn bv_to_color(bv: f32, alpha: u8) -> Color32 {
        let (r, g, b) = if bv < -0.15 {
            (160, 190, 255) // Hot O-type star (electric blue)
        } else if bv < 0.05 {
            (190, 220, 255) // B-type (blue-white)
        } else if bv < 0.35 {
            (230, 240, 255) // A-type (pure crisp white-blue, Sirius/Vega)
        } else if bv < 0.65 {
            (255, 252, 235) // F-type (warm white, Procyon)
        } else if bv < 0.95 {
            (255, 240, 175) // G-type (golden yellow, Sun/Capella)
        } else if bv < 1.40 {
            (255, 190, 115) // K-type (warm amber, Arcturus/Aldebaran)
        } else {
            (255, 130, 75) // M-type (deep red giant, Betelgeuse/Antares)
        };

        Color32::from_rgba_unmultiplied(r, g, b, alpha)
    }

    /// Renders stars onto the canvas
    pub fn render(
        &self,
        painter: &Painter,
        camera: &SkyCamera,
        rect: Rect,
        show_names: bool,
    ) {
        // Compute limiting magnitude based on FOV
        // At 60° FOV, mag ~5.8; at 5° FOV, show all stars down to mag 6.5+
        let mag_boost = (2.5 * (45.0 / camera.fov_deg).log10()) as f32;
        let limit_mag = (5.5 + mag_boost).clamp(3.5, 7.5);

        for star in &self.stars {
            if star.mag > limit_mag {
                continue;
            }

            if let Some(pos) = camera.project(star.ra_deg, star.dec_deg, rect) {
                if !rect.contains(pos) {
                    continue;
                }

                // Magnitude-based size scaling
                // Sirius: mag -1.4, Vega: 0.0, faint stars: 5.5
                let size_factor = ((6.0 - star.mag).max(0.1) * 0.75).clamp(1.0, 5.5);
                let core_radius = size_factor * 0.9;

                // Opacity fades gracefully near the limiting magnitude
                let alpha_ratio = ((limit_mag - star.mag) / 1.5).clamp(0.2, 1.0);
                let alpha = (255.0 * alpha_ratio) as u8;

                let star_color = Self::bv_to_color(star.bv, alpha);

                // Halo / diffraction glow for bright stars (mag < 2.5)
                if star.mag < 2.5 {
                    let halo_r = core_radius * 2.8;
                    let halo_color = Self::bv_to_color(star.bv, (alpha as f32 * 0.25) as u8);
                    painter.circle_filled(pos, halo_r, halo_color);

                    // Cross diffraction spike for very bright stars (mag < 1.0)
                    if star.mag < 1.0 {
                        let spike_len = core_radius * 3.5;
                        let spike_stroke = Stroke::new(1.0_f32, Self::bv_to_color(star.bv, (alpha as f32 * 0.4) as u8));
                        painter.line_segment([Pos2::new(pos.x - spike_len, pos.y), Pos2::new(pos.x + spike_len, pos.y)], spike_stroke);
                        painter.line_segment([Pos2::new(pos.x, pos.y - spike_len), Pos2::new(pos.x, pos.y + spike_len)], spike_stroke);
                    }
                }

                // Solid star core
                painter.circle_filled(pos, core_radius, star_color);

                // Star name label (if bright or enabled)
                if show_names && !star.name.is_empty() && (star.mag < 3.0 || camera.fov_deg < 25.0) {
                    let label_pos = Pos2::new(pos.x + core_radius + 4.0, pos.y - 2.0);
                    painter.text(
                        label_pos,
                        egui::Align2::LEFT_CENTER,
                        &star.name,
                        egui::FontId::proportional(11.0),
                        Color32::from_rgba_unmultiplied(200, 220, 245, (alpha as f32 * 0.85) as u8),
                    );
                }
            }
        }
    }
}
