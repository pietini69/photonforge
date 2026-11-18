use chrono::{DateTime, Utc};
use egui::{Color32, FontId, Painter, Pos2, Rect, Stroke, Vec2};
use super::coordinates::alt_az_to_ra_dec_deg;
use super::projection::SkyCamera;

pub struct HorizonRenderer;

impl HorizonRenderer {
    pub fn render(
        painter: &Painter,
        camera: &SkyCamera,
        rect: Rect,
        lat_deg: f64,
        lon_deg: f64,
        now: &DateTime<Utc>,
    ) {
        // 1. Draw Horizon Line (Alt = 0°)
        let step_deg = 1.0;
        let num_steps = 360;
        let mut screen_pts = Vec::with_capacity(num_steps);

        for i in 0..num_steps {
            let az = (i as f64) * step_deg;
            let (ra, dec) = alt_az_to_ra_dec_deg(0.0, az, lat_deg, lon_deg, now);
            let pt = camera.project(ra, dec, rect);
            screen_pts.push((pt, az));
        }

        let glow_stroke = Stroke::new(4.5_f32, Color32::from_rgba_unmultiplied(40, 200, 110, 60));
        let core_stroke = Stroke::new(2.0_f32, Color32::from_rgb(60, 240, 130)); // Bright emerald green

        for i in 0..num_steps {
            let next_i = (i + 1) % num_steps;
            if let (Some(p1), Some(p2)) = (screen_pts[i].0, screen_pts[next_i].0) {
                // Ignore segments that wrap across the entire screen
                if p1.distance(p2) < rect.width() * 0.45 {
                    if rect.expand(80.0).contains(p1) || rect.expand(80.0).contains(p2) {
                        painter.line_segment([p1, p2], glow_stroke);
                        painter.line_segment([p1, p2], core_stroke);
                    }
                }
            }
        }

        // 2. Cardinal and Intercardinal Direction Badges
        let directions: &[(&str, &str, f64, bool)] = &[
            ("P", "Pohjoinen (0°)", 0.0, true),
            ("KO", "Koillinen (45°)", 45.0, false),
            ("I", "Itä (90°)", 90.0, true),
            ("KA", "Kaakko (135°)", 135.0, false),
            ("E", "Etelä (180°)", 180.0, true),
            ("LO", "Lounas (225°)", 225.0, false),
            ("L", "Länsi (270°)", 270.0, true),
            ("LU", "Luode (315°)", 315.0, false),
        ];

        for (badge, label, az, is_major) in directions {
            // Position slightly above the horizon (alt = 0.7°)
            let (ra, dec) = alt_az_to_ra_dec_deg(0.7, *az, lat_deg, lon_deg, now);
            if let Some(pos) = camera.project(ra, dec, rect) {
                if rect.contains(pos) {
                    if *is_major {
                        // Prominent HUD Badge for P, I, E, L
                        let badge_w = 44.0;
                        let badge_h = 24.0;
                        let badge_rect = Rect::from_center_size(
                            Pos2::new(pos.x, pos.y - 14.0),
                            Vec2::new(badge_w, badge_h),
                        );

                        painter.rect_filled(badge_rect, 4.0, Color32::from_rgb(10, 24, 18));
                        painter.rect_stroke(
                            badge_rect,
                            4.0,
                            Stroke::new(1.8_f32, Color32::from_rgb(60, 240, 130)),
                            egui::StrokeKind::Inside,
                        );

                        painter.text(
                            badge_rect.center(),
                            egui::Align2::CENTER_CENTER,
                            *badge,
                            FontId::proportional(14.0),
                            Color32::from_rgb(255, 255, 255),
                        );

                        // Full name below
                        if camera.fov_deg < 80.0 {
                            painter.text(
                                Pos2::new(badge_rect.center().x, badge_rect.bottom() + 3.0),
                                egui::Align2::CENTER_TOP,
                                *label,
                                FontId::proportional(10.0),
                                Color32::from_rgb(180, 240, 200),
                            );
                        }
                    } else if camera.fov_deg < 60.0 {
                        // Smaller intercardinal badge for KO, KA, LO, LU
                        let small_rect = Rect::from_center_size(
                            Pos2::new(pos.x, pos.y - 10.0),
                            Vec2::new(32.0, 18.0),
                        );
                        painter.rect_filled(small_rect, 3.0, Color32::from_rgba_unmultiplied(12, 28, 20, 220));
                        painter.rect_stroke(
                            small_rect,
                            3.0,
                            Stroke::new(1.0_f32, Color32::from_rgb(40, 180, 110)),
                            egui::StrokeKind::Inside,
                        );
                        painter.text(
                            small_rect.center(),
                            egui::Align2::CENTER_CENTER,
                            *badge,
                            FontId::proportional(11.0),
                            Color32::from_rgb(220, 245, 230),
                        );
                    }
                }
            }
        }

        // 3. Zenith Marker (directly overhead: Alt = +90°)
        let (z_ra, z_dec) = alt_az_to_ra_dec_deg(90.0, 0.0, lat_deg, lon_deg, now);
        if let Some(z_pos) = camera.project(z_ra, z_dec, rect) {
            if rect.contains(z_pos) {
                let z_color = Color32::from_rgb(100, 220, 255);
                painter.circle_stroke(z_pos, 12.0, Stroke::new(1.5_f32, z_color));
                painter.circle_filled(z_pos, 2.5, z_color);
                painter.line_segment([Pos2::new(z_pos.x - 18.0, z_pos.y), Pos2::new(z_pos.x + 18.0, z_pos.y)], Stroke::new(1.0_f32, z_color));
                painter.line_segment([Pos2::new(z_pos.x, z_pos.y - 18.0), Pos2::new(z_pos.x, z_pos.y + 18.0)], Stroke::new(1.0_f32, z_color));

                painter.text(
                    Pos2::new(z_pos.x, z_pos.y + 16.0),
                    egui::Align2::CENTER_TOP,
                    "Zenith (Z) • 90° Taivaanlaki",
                    FontId::proportional(11.0),
                    z_color,
                );
            }
        }
    }
}
