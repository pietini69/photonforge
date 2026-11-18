use egui::{Color32, Painter, Rect, Stroke};
use super::projection::SkyCamera;

pub struct MilkyWay {
    // 5 brightness levels, each having multiple closed rings
    pub layers: Vec<Vec<Vec<[f64; 2]>>>,
}

impl MilkyWay {
    pub fn load_embedded() -> Self {
        let json_str = include_str!("../../assets/data/milkyway.json");
        let layers: Vec<Vec<Vec<[f64; 2]>>> = serde_json::from_str(json_str).unwrap_or_default();
        Self { layers }
    }

    pub fn render(&self, painter: &Painter, camera: &SkyCamera, rect: Rect, enabled: bool) {
        if !enabled || camera.fov_deg < 5.0 {
            return;
        }

        // Transparency fades as zoom gets very close
        let base_alpha = ((camera.fov_deg - 5.0) / 20.0).clamp(0.0, 1.0);

        for (lvl_idx, rings) in self.layers.iter().enumerate() {
            let alpha = ((20.0 + (lvl_idx as f32) * 12.0) * (base_alpha as f32)) as u8;
            let stroke_color = Color32::from_rgba_unmultiplied(70, 95, 150, alpha);
            let stroke = Stroke::new(1.2_f32, stroke_color);

            for ring in rings {
                if ring.len() < 3 {
                    continue;
                }

                for i in 0..ring.len() - 1 {
                    let p1 = ring[i];
                    let p2 = ring[i + 1];

                    if (p1[0] - p2[0]).abs() > 180.0 {
                        continue;
                    }

                    if let (Some(s1), Some(s2)) = (
                        camera.project(p1[0], p1[1], rect),
                        camera.project(p2[0], p2[1], rect),
                    ) {
                        if rect.expand(80.0).contains(s1) || rect.expand(80.0).contains(s2) {
                            painter.line_segment([s1, s2], stroke);
                        }
                    }
                }
            }
        }
    }
}
