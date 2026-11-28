pub mod catalog;
pub mod constellations;
pub mod coordinates;
pub mod horizon;
pub mod milkyway;
pub mod projection;
pub mod reticle;
pub mod stars;
pub mod textures;

use catalog::{load_default_catalog, CatalogFilter, CatalogObject, DsoType};
use constellations::Constellations;
use coordinates::{
    format_dec, format_ra_deg, DEFAULT_LATITUDE_DEG, DEFAULT_LONGITUDE_DEG,
};
use horizon::HorizonRenderer;
use milkyway::MilkyWay;
use projection::{CameraMode, SkyCamera};
use reticle::ReticleState;
use stars::StarCatalog;
use textures::DsoTextureManager;

use chrono::Utc;
use egui::{
    Color32, FontId, Key, Pos2, Rect, RichText, Sense, Stroke, Ui, Vec2,
};

pub struct StarMapView {
    pub camera: SkyCamera,
    pub stars: StarCatalog,
    pub constellations: Constellations,
    pub milkyway: MilkyWay,
    pub textures: DsoTextureManager,
    pub reticle: ReticleState,
    pub catalog: Vec<CatalogObject>,

    // Observer location & time
    pub latitude: f64,
    pub longitude: f64,

    // Toggles
    pub show_stars: bool,
    pub show_star_names: bool,
    pub show_constellations: bool,
    pub show_constellation_names: bool,
    pub show_milkyway: bool,
    pub show_dso_textures: bool,
    pub show_dso_markers: bool,
    pub show_horizon: bool,
    pub filter_category: CatalogFilter,

    // Interaction state
    pub search_query: String,
    pub selected_target: Option<CatalogObject>,
    pub hovered_target: Option<CatalogObject>,
    pub target_scope_pos: Option<(f64, f64)>, // Live scope RA/Dec
    pub is_rotating_reticle: bool,
}

impl Default for StarMapView {
    fn default() -> Self {
        Self {
            camera: SkyCamera::default(),
            stars: StarCatalog::load_embedded(),
            constellations: Constellations::load_embedded(),
            milkyway: MilkyWay::load_embedded(),
            textures: DsoTextureManager::new(),
            reticle: ReticleState::default(),
            catalog: load_default_catalog(),

            latitude: DEFAULT_LATITUDE_DEG,
            longitude: DEFAULT_LONGITUDE_DEG,

            show_stars: true,
            show_star_names: true,
            show_constellations: true,
            show_constellation_names: true,
            show_milkyway: true,
            show_dso_textures: true,
            show_dso_markers: true,
            show_horizon: true,
            filter_category: CatalogFilter::All,

            search_query: String::new(),
            selected_target: None,
            hovered_target: None,
            target_scope_pos: None,
            is_rotating_reticle: false,
        }
    }
}

impl StarMapView {
    /// Centers camera and reticle onto an object
    pub fn jump_to(&mut self, ra_deg: f64, dec_deg: f64, target_fov: Option<f64>) {
        self.camera.look_at_ra_dec(ra_deg, dec_deg);
        if let Some(fov) = target_fov {
            self.camera.fov_deg = fov;
        }
        self.reticle.center_ra_deg = ra_deg;
        self.reticle.center_dec_deg = dec_deg;
    }

    /// Looks towards a specific Azimuth and Altitude from the observer's location
    pub fn look_towards(&mut self, alt_deg: f64, az_deg: f64) {
        self.camera.look_at_alt_az(alt_deg, az_deg);
    }

    /// Renders the entire interactive star chart viewport and HUD
    pub fn ui(&mut self, ui: &mut Ui) {
        let now_utc = Utc::now();
        let lst = coordinates::lst_hours(&now_utc, self.longitude);
        self.camera.update_observer(self.latitude, self.longitude, lst);

        // Ensure texture handles are registered with the GPU context
        self.textures.ensure_textures_loaded(ui.ctx());

        // Top Toolbar
        self.ui_toolbar(ui, &now_utc);

        // Canvas Area
        let available_size = ui.available_size();
        let (response, painter) = ui.allocate_painter(available_size, Sense::click_and_drag());
        let rect = response.rect;

        let mouse_pos = ui.input(|i| i.pointer.hover_pos());

        // Check if cursor is over the reticle rotation handle
        let handle_pos = self.reticle.get_rotation_handle_pos(&self.camera, rect);
        let is_hovering_handle = match (mouse_pos, handle_pos) {
            (Some(mp), Some(hp)) => mp.distance(hp) < 18.0,
            _ => false,
        };

        if is_hovering_handle && response.drag_started() {
            self.is_rotating_reticle = true;
        }

        if self.is_rotating_reticle {
            ui.ctx().set_cursor_icon(egui::CursorIcon::Crosshair);
            if response.dragged() {
                if let Some(mp) = mouse_pos {
                    if let Some(target_center) = self.camera.project(self.reticle.center_ra_deg, self.reticle.center_dec_deg, rect) {
                        let d = mp - target_center;
                        let angle_rad = d.x.atan2(-d.y);
                        let mut angle_deg = angle_rad.to_degrees();
                        if angle_deg < 0.0 {
                            angle_deg += 360.0;
                        }
                        self.reticle.set_rotation(angle_deg);
                    }
                }
            }
            if response.drag_stopped() {
                self.is_rotating_reticle = false;
            }
        } else if is_hovering_handle {
            ui.ctx().set_cursor_icon(egui::CursorIcon::Grab);
        }

        // 1. Mouse Drag / Pan (Level Horizon: Azimuth left/right, Altitude up/down)
        if response.dragged() && !self.is_rotating_reticle {
            let drag_delta = response.drag_delta();
            self.camera.pan(drag_delta.x, drag_delta.y, rect);
        }

        // 2. Mouse Scroll / CAD-Style Zoom towards cursor
        let scroll_delta = ui.input(|i| i.raw_scroll_delta.y);
        if response.hovered() && scroll_delta.abs() > 0.0 {
            let factor = if scroll_delta > 0.0 { 0.88 } else { 1.14 };
            self.camera.zoom_towards(factor, mouse_pos, rect);
        }

        // 3. Deep Space Canvas Background (cosmic twilight)
        painter.rect_filled(rect, 0.0, Color32::from_rgb(6, 9, 17));

        // 4. Milky Way glow contours
        self.milkyway.render(&painter, &self.camera, rect, self.show_milkyway);

        // 5. Realistic Astrophotography DSO Textures (fading in at high zoom)
        self.textures.render(&painter, &self.camera, rect, self.show_dso_textures);

        // 6. Constellation lines and labels
        self.constellations.render(
            &painter,
            &self.camera,
            rect,
            self.show_constellations,
            self.show_constellation_names,
        );

        // 7. Stars with realistic B-V temperatures and PSF halo
        if self.show_stars {
            self.stars.render(&painter, &self.camera, rect, self.show_star_names);
        }

        // 8. Ground Horizon & Cardinal Directions (P, I, E, L, Zenith)
        if self.show_horizon {
            HorizonRenderer::render(
                &painter,
                &self.camera,
                rect,
            );
        }

        // 9. DSO Catalog Markers and Icons
        self.hovered_target = None;
        let mouse_pos = ui.input(|i| i.pointer.hover_pos());

        if self.show_dso_markers {
            for obj in &self.catalog {
                if !self.filter_category.matches(obj.obj_type) {
                    continue;
                }
                if let Some(pos) = self.camera.project(obj.ra_deg, obj.dec_deg, rect) {
                    if !rect.contains(pos) {
                        continue;
                    }

                    // Check hover
                    let is_hovered = mouse_pos.map(|mp| mp.distance(pos) < 14.0).unwrap_or(false);
                    if is_hovered {
                        self.hovered_target = Some(obj.clone());
                        if response.clicked() {
                            self.selected_target = Some(obj.clone());
                            self.reticle.center_ra_deg = obj.ra_deg;
                            self.reticle.center_dec_deg = obj.dec_deg;
                        }
                    }

                    let (r, g, b) = obj.obj_type.color_rgb();
                    let marker_color = Color32::from_rgb(r, g, b);

                    // Draw DSO symbol
                    match obj.obj_type {
                        DsoType::Galaxy => {
                            painter.circle_stroke(pos, 5.0, Stroke::new(1.2_f32, marker_color));
                            painter.line_segment([Pos2::new(pos.x - 7.0, pos.y), Pos2::new(pos.x + 7.0, pos.y)], Stroke::new(1.0_f32, marker_color));
                        }
                        DsoType::EmissionNebula | DsoType::SupernovaRemnant => {
                            painter.rect_stroke(Rect::from_center_size(pos, Vec2::splat(9.0)), 1.5, Stroke::new(1.2_f32, marker_color), egui::StrokeKind::Inside);
                        }
                        DsoType::ReflectionNebula => {
                            let d = 5.0;
                            painter.circle_filled(pos, 2.5, marker_color);
                            painter.circle_stroke(pos, d, Stroke::new(1.0_f32, marker_color));
                        }
                        DsoType::PlanetaryNebula => {
                            painter.circle_stroke(pos, 5.0, Stroke::new(1.4_f32, marker_color));
                            painter.line_segment([Pos2::new(pos.x, pos.y - 7.0), Pos2::new(pos.x, pos.y + 7.0)], Stroke::new(1.0_f32, marker_color));
                        }
                        DsoType::OpenCluster | DsoType::GlobularCluster => {
                            painter.circle_stroke(pos, 5.5, Stroke::new(1.0_f32, marker_color));
                            painter.circle_stroke(pos, 2.5, Stroke::new(0.8_f32, marker_color));
                        }
                        _ => {
                            painter.circle_filled(pos, 3.0, marker_color);
                        }
                    }

                    // Label with crisp high contrast
                    if self.camera.fov_deg < 40.0 || obj.magnitude < 5.0 || is_hovered {
                        painter.text(
                            Pos2::new(pos.x + 8.0, pos.y - 2.0),
                            egui::Align2::LEFT_CENTER,
                            &obj.id,
                            FontId::proportional(12.0),
                            Color32::from_rgb(255, 255, 255),
                        );
                    }
                }
            }
        }

        // 10. Seestar Sensor Framing Reticle & Telescope Live Marker
        self.reticle.render(
            &painter,
            &self.camera,
            rect,
            self.target_scope_pos,
            is_hovering_handle || self.is_rotating_reticle,
        );

        // 11. Click on empty space moves reticle target
        if response.clicked()
            && self.hovered_target.is_none()
            && !is_hovering_handle
            && !self.is_rotating_reticle
        {
            if let Some(mp) = mouse_pos {
                if rect.contains(mp) {
                    let (click_ra, click_dec) = self.camera.unproject(mp, rect);
                    self.reticle.center_ra_deg = click_ra;
                    self.reticle.center_dec_deg = click_dec;
                    self.selected_target = None;
                }
            }
        }

        // 12. Floating HUD Overlay (Coordinates, Selected Target Card, Scope Info)
        self.ui_hud_overlay(ui, rect, &now_utc);
    }

    /// Renders the top toolbar with quick jumps, search, and direction controls
    fn ui_toolbar(&mut self, ui: &mut Ui, now_utc: &chrono::DateTime<Utc>) {
        let (cam_alt, cam_az) = (self.camera.center_alt_deg, self.camera.center_az_deg);

        let cardinal = if cam_alt > 75.0 {
            "Zenith (Taivaanlaki)"
        } else if cam_az >= 337.5 || cam_az < 22.5 {
            "Pohjoinen (P)"
        } else if cam_az < 67.5 {
            "Koillinen (KO)"
        } else if cam_az < 112.5 {
            "Itä (I)"
        } else if cam_az < 157.5 {
            "Kaakko (KA)"
        } else if cam_az < 202.5 {
            "Etelä (E)"
        } else if cam_az < 247.5 {
            "Lounas (LO)"
        } else if cam_az < 292.5 {
            "Länsi (L)"
        } else {
            "Luode (LU)"
        };

        ui.horizontal_wrapped(|ui| {
            ui.heading(RichText::new("🌌 StarMap v2").color(Color32::from_rgb(0, 230, 255)).strong());
            ui.separator();

            // Mode Toggle Button (AltAz / Horizon vs Equatorial)
            let (mode_text, mode_tt) = match self.camera.mode {
                CameraMode::AltAz => ("🧭 Horisontti (Alt/Az)", "Horisontti pysyy suorassa vaakatasossa. Klikkaa vaihtaaksesi ekvatoriaaliseen (RA/Dec)."),
                CameraMode::Equatorial => ("🌌 Ekvatoriaali (RA/Dec)", "Pohjoisnapa ylhäällä (RA/Dec). Klikkaa vaihtaaksesi vaakasuoraan horisonttinäkymään."),
            };
            if ui.add(egui::Button::new(RichText::new(mode_text).strong().color(Color32::from_rgb(0, 230, 255))))
                .on_hover_text(mode_tt)
                .clicked()
            {
                let next = match self.camera.mode {
                    CameraMode::AltAz => CameraMode::Equatorial,
                    CameraMode::Equatorial => CameraMode::AltAz,
                };
                self.camera.set_mode(next);
            }

            ui.separator();

            // Current look direction badge (High contrast)
            let dir_badge = egui::Frame::NONE
                .fill(Color32::from_rgb(14, 26, 38))
                .stroke(Stroke::new(1.0_f32, Color32::from_rgb(50, 180, 120)))
                .inner_margin(egui::Margin::symmetric(8, 3));

            dir_badge.show(ui, |ui| {
                ui.label(
                    RichText::new(format!("🧭 Katse: {} {:.0}° • Alt {:+.0}°", cardinal, cam_az, cam_alt))
                        .color(Color32::from_rgb(80, 250, 160))
                        .strong(),
                );
            });

            // Quick Cardinal Orientation buttons
            ui.label(RichText::new("Käännä:").strong().color(Color32::from_rgb(220, 235, 255)));

            let mut dir_btn = |ui: &mut Ui, label: &str, tooltip: &str, alt: f64, az: f64| {
                if ui.add(egui::Button::new(RichText::new(label).strong().color(Color32::from_rgb(240, 245, 255))))
                    .on_hover_text(tooltip)
                    .clicked()
                {
                    self.look_towards(alt, az);
                }
            };

            dir_btn(ui, "P", "Käännä katse Pohjoiseen (0°)", 25.0, 0.0);
            dir_btn(ui, "I", "Käännä katse Itään (90°)", 25.0, 90.0);
            dir_btn(ui, "E", "Käännä katse Etelään (180°)", 25.0, 180.0);
            dir_btn(ui, "L", "Käännä katse Länteen (270°)", 25.0, 270.0);
            dir_btn(ui, "Zenith", "Käännä katse suoraan ylös (90°)", 88.0, 180.0);

            ui.separator();

            // Quick jumps to popular photo targets
            ui.label(RichText::new("Kohteet:").strong().color(Color32::from_rgb(220, 235, 255)));

            if ui.small_button(RichText::new("M31 Andromeda").color(Color32::WHITE)).clicked() {
                self.jump_to(10.68, 41.27, Some(3.5));
            }
            if ui.small_button(RichText::new("M42 Orion").color(Color32::WHITE)).clicked() {
                self.jump_to(83.82, -5.39, Some(2.8));
            }
            if ui.small_button(RichText::new("M45 Plejadit").color(Color32::WHITE)).clicked() {
                self.jump_to(56.87, 24.11, Some(3.2));
            }
            if ui.small_button(RichText::new("M51").color(Color32::WHITE)).clicked() {
                self.jump_to(202.47, 47.20, Some(1.8));
            }
            if ui.small_button(RichText::new("M8 Laguuni").color(Color32::WHITE)).clicked() {
                self.jump_to(270.94, -24.38, Some(2.5));
            }
            if ui.small_button(RichText::new("NGC 7000").color(Color32::WHITE)).clicked() {
                self.jump_to(314.75, 44.53, Some(3.8));
            }

            ui.separator();

            // Category filter chips
            ui.label(RichText::new("Luokka:").strong().color(Color32::from_rgb(220, 235, 255)));
            for &fc in CatalogFilter::all() {
                let is_sel = self.filter_category == fc;
                if ui.selectable_label(is_sel, fc.label_fi()).clicked() {
                    self.filter_category = fc;
                }
            }

            ui.separator();

            // Search bar
            ui.label(RichText::new("🔍").color(Color32::from_rgb(220, 235, 255)));
            let search_edit = ui.add(
                egui::TextEdit::singleline(&mut self.search_query)
                    .hint_text("Etsi M31, Orion...")
                    .desired_width(125.0),
            );

            let mut jump_target: Option<CatalogObject> = None;

            if !self.search_query.trim().is_empty() {
                if ui.small_button("✕").on_hover_text("Tyhjennä haku").clicked() {
                    self.search_query.clear();
                }

                // Show live floating suggestions popup under search
                let q = self.search_query.trim().to_lowercase();
                let matches: Vec<CatalogObject> = self.catalog.iter()
                    .filter(|o| {
                        if !self.filter_category.matches(o.obj_type) {
                            return false;
                        }
                        o.id.to_lowercase().contains(&q)
                            || o.name.to_lowercase().contains(&q)
                            || o.constellation.to_lowercase().contains(&q)
                    })
                    .take(8)
                    .cloned()
                    .collect();

                if !matches.is_empty() {
                    egui::Window::new("🔍 Kohteet")
                        .collapsible(false)
                        .resizable(false)
                        .default_width(320.0)
                        .current_pos(Pos2::new(search_edit.rect.left(), search_edit.rect.bottom() + 4.0))
                        .show(ui.ctx(), |ui| {
                            ui.label(RichText::new(format!("Löydetty {} kohdetta:", matches.len())).small().color(Color32::from_rgb(170, 205, 240)));
                            ui.separator();
                            for target in matches {
                                let (alt, _) = coordinates::ra_dec_deg_to_alt_az(target.ra_deg, target.dec_deg, self.latitude, self.longitude, now_utc);
                                let is_up = alt > 0.0;
                                let alt_text = if is_up {
                                    format!("Alt: {:+.0}° 🟢", alt)
                                } else {
                                    format!("Alt: {:+.0}° 🔴", alt)
                                };
                                let btn_text = format!("{} {} • {} ({}) [{}]", target.obj_type.icon(), target.id, target.name, target.constellation, alt_text);
                                let btn = egui::Button::new(RichText::new(btn_text).color(if is_up { Color32::WHITE } else { Color32::from_rgb(180, 180, 180) }).size(12.0))
                                    .fill(if is_up { Color32::from_rgb(20, 32, 48) } else { Color32::from_rgb(24, 24, 28) });

                                if ui.add_sized([ui.available_width(), 26.0], btn).clicked() {
                                    jump_target = Some(target);
                                }
                            }
                        });
                }
            }

            if let Some(target) = jump_target {
                self.jump_to(target.ra_deg, target.dec_deg, Some(2.5));
                self.selected_target = Some(target);
                self.search_query.clear();
            } else if search_edit.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) {
                let q = self.search_query.trim().to_lowercase();
                if let Some(target) = self.catalog.iter().find(|o| o.id.to_lowercase() == q || o.name.to_lowercase().contains(&q)).cloned() {
                    self.jump_to(target.ra_deg, target.dec_deg, Some(2.5));
                    self.selected_target = Some(target);
                    self.search_query.clear();
                }
            }

            ui.separator();

            // Zoom buttons
            if ui.small_button(RichText::new("➕ Zoom").color(Color32::WHITE)).clicked() {
                self.camera.zoom(0.75);
            }
            if ui.small_button(RichText::new("➖ Zoom").color(Color32::WHITE)).clicked() {
                self.camera.zoom(1.33);
            }
            if ui.small_button(RichText::new("🌐 Koko taivas").color(Color32::WHITE)).clicked() {
                self.camera.fov_deg = 65.0;
            }

            ui.separator();

            // Visual Layer toggles menu
            ui.menu_button(RichText::new("👁️ Tasot").color(Color32::from_rgb(220, 235, 255)), |ui| {
                ui.checkbox(&mut self.show_horizon, "🟢 Horisontti & Ilmansuunnat (P, I, E, L)");
                ui.checkbox(&mut self.show_dso_textures, "📸 Realistiset sumu- & galaksikuvat");
                ui.checkbox(&mut self.show_stars, "⭐ Tähdet (Väri-indeksi B-V)");
                ui.checkbox(&mut self.show_star_names, "🏷️ Tähtien nimet");
                ui.checkbox(&mut self.show_constellations, "📐 Tähdistöviivat");
                ui.checkbox(&mut self.show_constellation_names, "🌌 Tähdistöjen nimet");
                ui.checkbox(&mut self.show_milkyway, "🌌 Linnunradan hehku");
                ui.checkbox(&mut self.show_dso_markers, "🌀 Kohdemerkit (DSO)");
                ui.separator();
                ui.checkbox(&mut self.reticle.enabled, "🎯 Seestar Rajausruutu");
                ui.checkbox(&mut self.reticle.show_rule_of_thirds, "📐 Kolmanneksen sääntö -apuviivat");
                let mut mosaic = self.reticle.show_mosaic;
                if ui.checkbox(&mut mosaic, "🧩 Mosaiikkiruudukko").changed() {
                    self.reticle.set_mosaic(mosaic);
                }
            });

            // Reticle Settings menu
            ui.menu_button(RichText::new("🔭 Rajain & Kaukoputki").color(Color32::from_rgb(220, 235, 255)), |ui| {
                ui.label(RichText::new("Valitse kaukoputki / kenno:").strong().color(Color32::WHITE));
                for &model in crate::telescope::mosaic::TelescopeModel::all() {
                    ui.selectable_value(&mut self.reticle.model, model, model.display_name());
                }

                ui.separator();
                ui.label(RichText::new("Kuvakulma / Kiertokulma (PA):").strong().color(Color32::WHITE));
                let mut rot = self.reticle.rotation_deg;
                if ui.add(egui::Slider::new(&mut rot, 0.0..=360.0).text("°")).changed() {
                    self.reticle.set_rotation(rot);
                }

                if self.reticle.show_mosaic {
                    ui.label(
                        RichText::new("🧩 Mosaiikki aktivoitu: Kiertokulma vaatii mosaiikin, sillä Seestarissa ei ole mekaanista kääntäjää.")
                            .small()
                            .color(Color32::from_rgb(255, 215, 80)),
                    );
                    if ui.small_button(RichText::new("↺ Palauta 0° (Yksittäiskuva)").color(Color32::WHITE)).clicked() {
                        self.reticle.set_mosaic(false);
                    }
                } else {
                    ui.label(
                        RichText::new("ℹ️ Seestarin kenno on kiinteä (0°). Kiertokulman kääntäminen ottaa mosaiikin automaattisesti käyttöön.")
                            .small()
                            .color(Color32::from_rgb(160, 215, 245)),
                    );
                }

                ui.separator();
                let mut mosaic = self.reticle.show_mosaic;
                if ui.checkbox(&mut mosaic, "🧩 Mosaiikkisuunnittelu").changed() {
                    self.reticle.set_mosaic(mosaic);
                }
                if self.reticle.show_mosaic {
                    ui.add(egui::Slider::new(&mut self.reticle.mosaic_cols, 1..=4).text("Sarakkeet"));
                    ui.add(egui::Slider::new(&mut self.reticle.mosaic_rows, 1..=4).text("Rivit"));
                    ui.add(egui::Slider::new(&mut self.reticle.mosaic_overlap_pct, 10.0..=40.0).text("Päällekkäisyys %"));
                }
            });
        });
    }

    /// Renders the floating HUD cards on top of the celestial canvas
    fn ui_hud_overlay(&mut self, ui: &mut Ui, rect: Rect, now_utc: &chrono::DateTime<Utc>) {
        let (alt, az) = (self.camera.center_alt_deg, self.camera.center_az_deg);

        // 1. Bottom-Left: Camera Info Card (High contrast)
        let info_rect = Rect::from_min_size(
            Pos2::new(rect.left() + 15.0, rect.bottom() - 90.0),
            Vec2::new(310.0, 75.0),
        );
        let painter = ui.painter();
        painter.rect_filled(info_rect, 6.0, Color32::from_rgb(12, 18, 30));
        painter.rect_stroke(
            info_rect,
            6.0,
            Stroke::new(1.2_f32, Color32::from_rgb(0, 190, 240)),
            egui::StrokeKind::Inside,
        );

        painter.text(
            Pos2::new(info_rect.left() + 12.0, info_rect.top() + 8.0),
            egui::Align2::LEFT_TOP,
            format!("RA: {}   Dec: {}", format_ra_deg(self.camera.center_ra_deg), format_dec(self.camera.center_dec_deg)),
            FontId::monospace(12.0),
            Color32::from_rgb(255, 255, 255),
        );
        painter.text(
            Pos2::new(info_rect.left() + 12.0, info_rect.top() + 28.0),
            egui::Align2::LEFT_TOP,
            format!("Korkeus: {:+.1}°   Atsimuutti: {:.1}°", alt, az),
            FontId::proportional(12.0),
            if alt >= 0.0 { Color32::from_rgb(80, 255, 160) } else { Color32::from_rgb(255, 140, 90) },
        );
        painter.text(
            Pos2::new(info_rect.left() + 12.0, info_rect.top() + 48.0),
            egui::Align2::LEFT_TOP,
            format!(
                "Näkökenttä: {:.2}° • {} • CAD-Zoom",
                self.camera.fov_deg,
                match self.camera.mode {
                    CameraMode::AltAz => "Horisontti suorassa",
                    CameraMode::Equatorial => "Ekvatoriaalinen",
                }
            ),
            FontId::proportional(11.0),
            Color32::from_rgb(190, 225, 255),
        );

        // 2. Bottom-Right: Target Info Card (if selected)
        let target_to_show = self.hovered_target.as_ref().or(self.selected_target.as_ref());
        if let Some(target) = target_to_show {
            let card_rect = Rect::from_min_size(
                Pos2::new(rect.right() - 330.0, rect.bottom() - 130.0),
                Vec2::new(315.0, 115.0),
            );
            painter.rect_filled(card_rect, 6.0, Color32::from_rgb(14, 22, 36));
            painter.rect_stroke(
                card_rect,
                6.0,
                Stroke::new(1.4_f32, Color32::from_rgb(0, 230, 255)),
                egui::StrokeKind::Inside,
            );

            let (target_alt, target_az) = coordinates::ra_dec_deg_to_alt_az(target.ra_deg, target.dec_deg, self.latitude, self.longitude, now_utc);
            let alt_status = if target_alt >= 25.0 {
                ("🟢 Paras kuvausalue", Color32::from_rgb(80, 255, 170))
            } else if target_alt > 0.0 {
                ("🟡 Matalalla", Color32::from_rgb(255, 215, 80))
            } else {
                ("🔴 Horisontin alla", Color32::from_rgb(255, 120, 100))
            };

            painter.text(
                Pos2::new(card_rect.left() + 12.0, card_rect.top() + 8.0),
                egui::Align2::LEFT_TOP,
                format!("{} {}", target.obj_type.icon(), target.id),
                FontId::proportional(16.0),
                Color32::from_rgb(255, 255, 255),
            );
            painter.text(
                Pos2::new(card_rect.left() + 95.0, card_rect.top() + 10.0),
                egui::Align2::LEFT_TOP,
                &target.name,
                FontId::proportional(13.0),
                Color32::from_rgb(180, 230, 255),
            );
            painter.text(
                Pos2::new(card_rect.left() + 12.0, card_rect.top() + 32.0),
                egui::Align2::LEFT_TOP,
                format!("Tyyppi: {} • Tähdistö: {}", target.obj_type.name_fi(), target.constellation),
                FontId::proportional(11.5),
                Color32::from_rgb(220, 235, 255),
            );
            painter.text(
                Pos2::new(card_rect.left() + 12.0, card_rect.top() + 50.0),
                egui::Align2::LEFT_TOP,
                format!("Korkeus: {:+.1}° (Az {:.0}°) • {}", target_alt, target_az, alt_status.0),
                FontId::proportional(11.5),
                alt_status.1,
            );
            painter.text(
                Pos2::new(card_rect.left() + 12.0, card_rect.top() + 68.0),
                egui::Align2::LEFT_TOP,
                format!("Kirkkaus: mag {:.1} • Koko: {:.1}'", target.magnitude, target.size_arcmin),
                FontId::proportional(11.5),
                Color32::from_rgb(255, 235, 140),
            );
            painter.text(
                Pos2::new(card_rect.left() + 12.0, card_rect.top() + 86.0),
                egui::Align2::LEFT_TOP,
                format!("Suositeltu suodatin: {}", target.filter),
                FontId::proportional(11.5),
                Color32::from_rgb(100, 255, 180),
            );
        }
    }
}
