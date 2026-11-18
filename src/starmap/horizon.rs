use egui::{Color32, FontId, Painter, Pos2, Rect, Stroke, Vec2};
use super::projection::{CameraMode, SkyCamera};

pub struct HorizonRenderer;

impl HorizonRenderer {
    pub fn render(painter: &Painter, camera: &SkyCamera, rect: Rect) {
        let glow_stroke = Stroke::new(4.5_f32, Color32::from_rgba_unmultiplied(40, 210, 120, 60));
        let core_stroke = Stroke::new(2.0_f32, Color32::from_rgb(60, 245, 140)); // Bright emerald green

        match camera.mode {
            CameraMode::AltAz => {
                // In AltAz mode, the horizon line is mathematically guaranteed to be a straight horizontal line!
                let scale = camera.scale_px_per_rad(rect);
                let center = rect.center();
                let tan_alt = camera.center_alt_deg.to_radians().tan();
                let y_horizon = center.y + (tan_alt * scale) as f32;

                // 1. Earth ground shading below the horizon line
                if y_horizon < rect.bottom() {
                    let ground_top = y_horizon.max(rect.top());
                    let ground_rect = Rect::from_min_max(
                        Pos2::new(rect.left(), ground_top),
                        rect.right_bottom(),
                    );
                    // Dark nocturnal terrestrial landscape shading
                    painter.rect_filled(
                        ground_rect,
                        0.0,
                        Color32::from_rgba_unmultiplied(6, 14, 10, 205),
                    );
                }

                // 2. Straight horizontal horizon line across the entire screen
                if y_horizon >= rect.top() - 10.0 && y_horizon <= rect.bottom() + 10.0 {
                    painter.line_segment(
                        [Pos2::new(rect.left(), y_horizon), Pos2::new(rect.right(), y_horizon)],
                        glow_stroke,
                    );
                    painter.line_segment(
                        [Pos2::new(rect.left(), y_horizon), Pos2::new(rect.right(), y_horizon)],
                        core_stroke,
                    );
                }

                // 3. Cardinal & Intercardinal Badges anchored to the level horizon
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
                    if let Some(pos) = camera.project_alt_az(*az, 0.0, rect) {
                        if pos.x >= rect.left() - 25.0
                            && pos.x <= rect.right() + 25.0
                            && y_horizon >= rect.top() - 40.0
                            && y_horizon <= rect.bottom() + 40.0
                        {
                            Self::render_direction_badge(
                                painter,
                                Pos2::new(pos.x, y_horizon - 14.0),
                                badge,
                                label,
                                *is_major,
                                camera.fov_deg,
                            );
                        }
                    }
                }
            }
            CameraMode::Equatorial => {
                // In Equatorial mode, horizon is curved/tilted relative to celestial equator
                let step_deg = 1.0;
                let num_steps = 360;
                let mut screen_pts = Vec::with_capacity(num_steps);

                for i in 0..num_steps {
                    let az = (i as f64) * step_deg;
                    let pt = camera.project_alt_az(az, 0.0, rect);
                    screen_pts.push((pt, az));
                }

                for i in 0..num_steps {
                    let next_i = (i + 1) % num_steps;
                    if let (Some(p1), Some(p2)) = (screen_pts[i].0, screen_pts[next_i].0) {
                        if p1.distance(p2) < rect.width() * 0.45 {
                            if rect.expand(80.0).contains(p1) || rect.expand(80.0).contains(p2) {
                                painter.line_segment([p1, p2], glow_stroke);
                                painter.line_segment([p1, p2], core_stroke);
                            }
                        }
                    }
                }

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
                    if let Some(pos) = camera.project_alt_az(*az, 0.7, rect) {
                        if rect.contains(pos) {
                            Self::render_direction_badge(
                                painter,
                                Pos2::new(pos.x, pos.y - 14.0),
                                badge,
                                label,
                                *is_major,
                                camera.fov_deg,
                            );
                        }
                    }
                }
            }
        }

        // 4. Zenith Marker (directly overhead: Alt = +90°)
        if let Some(z_pos) = camera.project_alt_az(0.0, 90.0, rect) {
            if rect.contains(z_pos) {
                let z_color = Color32::from_rgb(100, 225, 255);
                painter.circle_stroke(z_pos, 13.0, Stroke::new(1.6_f32, z_color));
                painter.circle_filled(z_pos, 2.5, z_color);
                painter.line_segment(
                    [Pos2::new(z_pos.x - 20.0, z_pos.y), Pos2::new(z_pos.x + 20.0, z_pos.y)],
                    Stroke::new(1.0_f32, z_color),
                );
                painter.line_segment(
                    [Pos2::new(z_pos.x, z_pos.y - 20.0), Pos2::new(z_pos.x, z_pos.y + 20.0)],
                    Stroke::new(1.0_f32, z_color),
                );

                painter.text(
                    Pos2::new(z_pos.x, z_pos.y + 18.0),
                    egui::Align2::CENTER_TOP,
                    "Zenith (Z) • 90° Taivaanlaki",
                    FontId::proportional(11.0),
                    z_color,
                );
            }
        }
    }

    fn render_direction_badge(
        painter: &Painter,
        center_pos: Pos2,
        badge: &str,
        label: &str,
        is_major: bool,
        fov_deg: f64,
    ) {
        if is_major {
            let badge_w = 46.0;
            let badge_h = 24.0;
            let badge_rect = Rect::from_center_size(center_pos, Vec2::new(badge_w, badge_h));

            painter.rect_filled(badge_rect, 4.0, Color32::from_rgb(10, 25, 18));
            painter.rect_stroke(
                badge_rect,
                4.0,
                Stroke::new(1.8_f32, Color32::from_rgb(60, 245, 140)),
                egui::StrokeKind::Inside,
            );

            painter.text(
                badge_rect.center(),
                egui::Align2::CENTER_CENTER,
                badge,
                FontId::proportional(14.0),
                Color32::from_rgb(255, 255, 255),
            );

            if fov_deg < 85.0 {
                painter.text(
                    Pos2::new(badge_rect.center().x, badge_rect.bottom() + 3.0),
                    egui::Align2::CENTER_TOP,
                    label,
                    FontId::proportional(10.0),
                    Color32::from_rgb(180, 245, 205),
                );
            }
        } else if fov_deg < 65.0 {
            let small_rect = Rect::from_center_size(center_pos, Vec2::new(34.0, 18.0));
            painter.rect_filled(
                small_rect,
                3.0,
                Color32::from_rgba_unmultiplied(12, 28, 20, 230),
            );
            painter.rect_stroke(
                small_rect,
                3.0,
                Stroke::new(1.1_f32, Color32::from_rgb(45, 190, 115)),
                egui::StrokeKind::Inside,
            );
            painter.text(
                small_rect.center(),
                egui::Align2::CENTER_CENTER,
                badge,
                FontId::proportional(11.0),
                Color32::from_rgb(225, 250, 235),
            );
        }
    }
}
