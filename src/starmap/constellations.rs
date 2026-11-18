use egui::{Color32, FontId, Painter, Rect, Stroke};
use serde::Deserialize;
use std::collections::HashMap;
use super::projection::SkyCamera;

#[derive(Clone, Debug, Deserialize)]
pub struct ConstellationSegment {
    pub id: String,
    pub pts: Vec<[f64; 2]>, // [ra_deg, dec_deg]
}

pub struct Constellations {
    pub segments: Vec<ConstellationSegment>,
    pub names: HashMap<&'static str, (&'static str, &'static str)>, // ID -> (Finnish, English)
}

impl Constellations {
    pub fn load_embedded() -> Self {
        let json_str = include_str!("../../assets/data/constellations.json");
        let segments: Vec<ConstellationSegment> =
            serde_json::from_str(json_str).unwrap_or_default();

        let mut names = HashMap::new();
        names.insert("Ori", ("Orion", "Orion"));
        names.insert("UMa", ("Iso karhu (Otava)", "Ursa Major"));
        names.insert("UMi", ("Pieni karhu", "Ursa Minor"));
        names.insert("Cas", ("Kassiopeia", "Cassiopeia"));
        names.insert("Cyg", ("Joutsen", "Cygnus"));
        names.insert("Lyr", ("Lyyra", "Lyra"));
        names.insert("Aql", ("Kotka", "Aquila"));
        names.insert("Tau", ("Härkä", "Taurus"));
        names.insert("Gem", ("Kaksoset", "Gemini"));
        names.insert("Aur", ("Ajomies", "Auriga"));
        names.insert("Per", ("Perseus", "Perseus"));
        names.insert("And", ("Andromeda", "Andromeda"));
        names.insert("Peg", ("Pegasus", "Pegasus"));
        names.insert("Leo", ("Leijona", "Leo"));
        names.insert("Vir", ("Neitsyt", "Virgo"));
        names.insert("Boo", ("Karhunvartija", "Boötes"));
        names.insert("Her", ("Herkules", "Hercules"));
        names.insert("Sco", ("Skorpioni", "Scorpius"));
        names.insert("Sgr", ("Jousimies", "Sagittarius"));
        names.insert("Cep", ("Kefeus", "Cepheus"));
        names.insert("CVn", ("Ajokoirat", "Canes Venatici"));
        names.insert("Cnc", ("Krapu", "Cancer"));
        names.insert("CMa", ("Iso koira", "Canis Major"));

        Self { segments, names }
    }

    pub fn render(
        &self,
        painter: &Painter,
        camera: &SkyCamera,
        rect: Rect,
        show_lines: bool,
        show_labels: bool,
    ) {
        if !show_lines && !show_labels {
            return;
        }

        let stroke_color = Color32::from_rgba_unmultiplied(75, 115, 175, 130);
        let stroke = Stroke::new(1.0_f32, stroke_color);

        let mut centers: HashMap<String, (f64, f64, usize)> = HashMap::new();

        for seg in &self.segments {
            if seg.pts.len() < 2 {
                continue;
            }

            for i in 0..seg.pts.len() - 1 {
                let p1 = seg.pts[i];
                let p2 = seg.pts[i + 1];

                // Check for RA wrapping between 359° and 0°
                if (p1[0] - p2[0]).abs() > 180.0 {
                    continue;
                }

                if show_lines {
                    if let (Some(s1), Some(s2)) = (
                        camera.project(p1[0], p1[1], rect),
                        camera.project(p2[0], p2[1], rect),
                    ) {
                        if rect.expand(50.0).contains(s1) || rect.expand(50.0).contains(s2) {
                            painter.line_segment([s1, s2], stroke);
                        }
                    }
                }

                if show_labels {
                    let entry = centers.entry(seg.id.clone()).or_insert((0.0, 0.0, 0));
                    entry.0 += p1[0];
                    entry.1 += p1[1];
                    entry.2 += 1;
                }
            }
        }

        // Draw constellation names at their calculated centers
        if show_labels && camera.fov_deg > 15.0 {
            for (id, (sum_ra, sum_dec, count)) in centers {
                if count == 0 {
                    continue;
                }
                let avg_ra = sum_ra / (count as f64);
                let avg_dec = sum_dec / (count as f64);

                if let Some(pos) = camera.project(avg_ra, avg_dec, rect) {
                    if rect.contains(pos) {
                        let label = self
                            .names
                            .get(id.as_str())
                            .map(|(fi, _)| *fi)
                            .unwrap_or(id.as_str());

                        let alpha = ((camera.fov_deg - 10.0) / 30.0).clamp(0.2, 0.85);
                        painter.text(
                            pos,
                            egui::Align2::CENTER_CENTER,
                            label,
                            FontId::proportional(13.0),
                            Color32::from_rgba_unmultiplied(120, 165, 225, (255.0 * alpha) as u8),
                        );
                    }
                }
            }
        }
    }
}
