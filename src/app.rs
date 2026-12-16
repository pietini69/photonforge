use egui::{Color32, Context, FontId, Pos2, RichText, Stroke, Ui, Vec2};
use std::sync::Arc;
use chrono::Utc;

use crate::starmap::StarMapView;
use crate::telescope::{
    discover_telescope, night_altitude_profile, FilterChoice, LiveIngestManager,
    NightSequencer, SeestarState, TelescopeClient, TelescopeConfig, TelescopeModel,
    TelescopeTelemetry,
};
use crate::telescope::coordinates::{
    calculate_moon_phase, format_dec, format_ra, lst_hours, DEFAULT_LATITUDE_DEG,
    DEFAULT_LONGITUDE_DEG,
};
use crate::processing::studio::{ImageStudio, StudioTool};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ActiveTab {
    StarMap,
    Telescope,
    Processing,
}

#[allow(dead_code)]
pub struct PhotonForgeV2App {
    pub active_tab: ActiveTab,
    pub starmap: StarMapView,
    pub telescope: Arc<TelescopeClient>,
    pub studio: ImageStudio,
    pub sequencer: Arc<NightSequencer>,
    pub ingest_manager: Arc<LiveIngestManager>,
    pub telescope_config: TelescopeConfig,

    // Discovery state
    pub is_discovering: bool,
    pub discovery_rx: Option<std::sync::mpsc::Receiver<Result<String, String>>>,
    pub discovery_status: Option<String>,

    // Manual motion & settings
    pub jog_speed_rate: f64, // Slew speed: 0.5, 1.0, 3.0, 8.0 deg/sec
    pub target_exposure_secs: u32,
    pub sequence_duration_mins: u32,
    pub ip_input: String,
    pub is_sequencing: bool,
}

impl Default for PhotonForgeV2App {
    fn default() -> Self {
        let cfg = TelescopeConfig::load();
        let client = Arc::new(TelescopeClient::new());
        client.set_model(cfg.get_model());
        client.set_simulation(cfg.is_simulation);

        let ip_init = cfg.last_ip.clone();
        let args: Vec<String> = std::env::args().collect();
        let initial_tab = if args.iter().any(|a| a == "--studio" || a == "studio" || a == "--stacking" || a == "stacking" || a == "--demo-stacking") {
            ActiveTab::Processing
        } else {
            ActiveTab::StarMap
        };

        let mut studio = ImageStudio::default();
        if args.iter().any(|a| a == "--stacking" || a == "stacking" || a == "--demo-stacking") {
            studio.active_tool = StudioTool::Stacking;
        }
        if args.iter().any(|a| a == "--demo-stacking") {
            let mut f1 = crate::processing::studio::generate_demo_nebula();
            f1.metadata.file_name = "Sub_001_Light.fits".to_string();
            let mut f2 = crate::processing::studio::generate_demo_nebula();
            f2.metadata.file_name = "Sub_002_Light.fits".to_string();
            let mut f3 = crate::processing::studio::generate_demo_nebula();
            f3.metadata.file_name = "Sub_003_Light.fits".to_string();
            studio.add_images(vec![f1, f2, f3]);
            studio.stacking_config.drizzle_scale = 2; // Default to 2x Drizzle preview in demo mode
        }

        Self {
            active_tab: initial_tab,
            starmap: StarMapView::default(),
            telescope: client,
            studio,
            sequencer: Arc::new(NightSequencer::new()),
            ingest_manager: Arc::new(LiveIngestManager::new()),
            telescope_config: cfg,

            is_discovering: false,
            discovery_rx: None,
            discovery_status: None,

            jog_speed_rate: 2.0,
            target_exposure_secs: 10,
            sequence_duration_mins: 15,
            ip_input: ip_init,
            is_sequencing: false,
        }
    }
}

impl eframe::App for PhotonForgeV2App {
    fn update(&mut self, ctx: &Context, _frame: &mut eframe::Frame) {
        // Enforce high-contrast, crystal-clear readability across all egui widgets
        let mut visuals = egui::Visuals::dark();
        visuals.override_text_color = Some(Color32::from_rgb(245, 248, 255));
        visuals.widgets.noninteractive.fg_stroke = Stroke::new(1.0_f32, Color32::from_rgb(230, 240, 255));
        visuals.widgets.inactive.fg_stroke = Stroke::new(1.0_f32, Color32::from_rgb(215, 230, 250));
        visuals.widgets.inactive.bg_fill = Color32::from_rgb(18, 26, 42);
        visuals.widgets.hovered.fg_stroke = Stroke::new(1.2_f32, Color32::WHITE);
        visuals.widgets.hovered.bg_fill = Color32::from_rgb(28, 42, 68);
        visuals.widgets.active.fg_stroke = Stroke::new(1.2_f32, Color32::WHITE);
        visuals.panel_fill = Color32::from_rgb(8, 12, 20);
        visuals.window_fill = Color32::from_rgb(12, 16, 26);
        ctx.set_visuals(visuals);

        // Continuous repaint for smooth animations and live tracking
        ctx.request_repaint_after(std::time::Duration::from_millis(50));

        // Poll discovery thread
        if self.is_discovering {
            if let Some(rx) = &self.discovery_rx {
                if let Ok(res) = rx.try_recv() {
                    self.is_discovering = false;
                    self.discovery_rx = None;
                    match res {
                        Ok(found_ip) => {
                            self.ip_input = found_ip.clone();
                            self.telescope_config.last_ip = found_ip.clone();
                            self.telescope_config.save();
                            self.discovery_status = Some(format!("✅ Löydetty Seestar osoitteesta {}", found_ip));
                            self.telescope.connect(&found_ip);
                        }
                        Err(err) => {
                            self.discovery_status = Some(format!("❌ {}", err));
                        }
                    }
                }
            }
        }

        // Handle drag-and-drop files onto the window
        let dropped_files = ctx.input(|i| i.raw.dropped_files.clone());
        if !dropped_files.is_empty() && !self.studio.is_loading_files {
            let paths: Vec<std::path::PathBuf> = dropped_files.into_iter().filter_map(|d| d.path).collect();
            if !paths.is_empty() {
                self.studio.start_loading_files(paths);
                self.active_tab = ActiveTab::Processing;
            }
        }

        // Global keyboard navigation shortcuts: Cmd+1 / Cmd+2 / Cmd+3
        ctx.input(|i| {
            if i.modifiers.command && i.key_pressed(egui::Key::Num1) {
                self.active_tab = ActiveTab::StarMap;
            } else if i.modifiers.command && i.key_pressed(egui::Key::Num2) {
                self.active_tab = ActiveTab::Telescope;
            } else if i.modifiers.command && i.key_pressed(egui::Key::Num3) {
                self.active_tab = ActiveTab::Processing;
            }
        });

        // Sync live telescope telemetry position with star map
        let telem = self.telescope.get_telemetry();
        let scope_ra_deg = ((telem.current_ra * 15.0) % 360.0 + 360.0) % 360.0;
        self.starmap.target_scope_pos = Some((scope_ra_deg, telem.current_dec));

        // Top Navigation Header
        egui::TopBottomPanel::top("header_panel")
            .frame(egui::Frame::NONE.fill(Color32::from_rgb(12, 16, 26)).inner_margin(egui::Margin::symmetric(14, 8)))
            .show(ctx, |ui| {
                self.ui_header(ui, &telem);
            });

        // Bottom Status Bar
        egui::TopBottomPanel::bottom("status_bar")
            .frame(egui::Frame::NONE.fill(Color32::from_rgb(8, 12, 20)).inner_margin(egui::Margin::symmetric(14, 6)))
            .show(ctx, |ui| {
                self.ui_status_bar(ui, &telem);
            });

        // Central View Area
        egui::CentralPanel::default()
            .frame(egui::Frame::NONE.fill(Color32::from_rgb(6, 9, 17)))
            .show(ctx, |ui| match self.active_tab {
                ActiveTab::StarMap => {
                    self.starmap.ui(ui);
                }
                ActiveTab::Telescope => {
                    self.ui_telescope_panel(ui, &telem);
                }
                ActiveTab::Processing => {
                    self.studio.ui(ui);
                }
            });
    }
}

impl PhotonForgeV2App {
    fn ui_header(&mut self, ui: &mut Ui, telem: &TelescopeTelemetry) {
        let now_utc = Utc::now();
        let lst = lst_hours(&now_utc, DEFAULT_LONGITUDE_DEG);
        let moon = calculate_moon_phase(&now_utc);

        ui.horizontal(|ui| {
            // App Brand
            ui.label(
                RichText::new("⚡ PhotonForge v2")
                    .color(Color32::from_rgb(0, 230, 255))
                    .strong()
                    .size(17.5),
            );
            ui.label(
                RichText::new("• Pro Astrophotography & Planetarium")
                    .small()
                    .color(Color32::from_rgb(170, 205, 245)),
            );

            ui.add_space(10.0);
            ui.separator();
            ui.add_space(10.0);

            // High-Contrast Navigation Tab Buttons
            let mut render_tab = |ui: &mut Ui, label: &str, tab: ActiveTab, badge: Option<String>| {
                let is_active = self.active_tab == tab;
                let text_color = if is_active {
                    Color32::from_rgb(0, 240, 255)
                } else {
                    Color32::from_rgb(215, 230, 250)
                };
                let bg_fill = if is_active {
                    Color32::from_rgba_unmultiplied(0, 200, 255, 38)
                } else {
                    Color32::TRANSPARENT
                };
                let stroke = if is_active {
                    Stroke::new(1.5_f32, Color32::from_rgb(0, 230, 255))
                } else {
                    Stroke::NONE
                };

                let btn_text = if let Some(b) = badge {
                    format!("{} {}", label, b)
                } else {
                    label.to_string()
                };

                let btn = egui::Button::new(RichText::new(btn_text).color(text_color).strong().size(13.5))
                    .fill(bg_fill)
                    .stroke(stroke);
                if ui.add(btn).clicked() {
                    self.active_tab = tab;
                }
            };

            render_tab(ui, "🌌 Tähtikartta", ActiveTab::StarMap, None);

            let scope_badge = if telem.connected {
                Some("●".to_string())
            } else if telem.is_simulation {
                Some("⚪ Sim".to_string())
            } else {
                None
            };
            render_tab(ui, "🔭 Kaukoputki", ActiveTab::Telescope, scope_badge);

            let img_count = self.studio.images.len();
            let proc_badge = if img_count > 0 {
                Some(format!("({})", img_count))
            } else {
                None
            };
            render_tab(ui, "🎨 Kuvankäsittely", ActiveTab::Processing, proc_badge);

            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                // Slew to reticle target button
                let (ra, dec) = (self.starmap.reticle.center_ra_deg, self.starmap.reticle.center_dec_deg);
                let is_slewing = telem.state == SeestarState::Slewing;

                let slew_btn = egui::Button::new(
                    RichText::new(if is_slewing { "⏳ Kääntyy..." } else { "🎯 Slew Scope (GoTo)" })
                        .color(if is_slewing { Color32::from_rgb(255, 210, 70) } else { Color32::from_rgb(0, 255, 180) })
                        .strong()
                        .size(13.0),
                );
                if ui.add_enabled(!is_slewing, slew_btn).on_hover_text("Käännä kaukoputki tähtikartan rajattuun kohteeseen").clicked() {
                    self.telescope.slew_to(ra, dec);
                }

                ui.separator();

                // Live Telescope Status Pill
                let (r, g, b) = telem.state.color_rgb();
                let status_pill = egui::Frame::NONE
                    .fill(Color32::from_rgb(14, 22, 36))
                    .stroke(Stroke::new(1.0_f32, Color32::from_rgb(r, g, b)))
                    .corner_radius(4.0)
                    .inner_margin(egui::Margin::symmetric(8, 3));

                status_pill.show(ui, |ui| {
                    ui.label(
                        RichText::new(format!("● {}", telem.state.display_fi()))
                            .color(Color32::from_rgb(r, g, b))
                            .strong()
                            .size(12.5),
                    );
                });

                ui.separator();

                // Live Moon Phase Indicator
                ui.label(
                    RichText::new(format!("{} {:.0}%", moon.emoji, moon.illumination_pct))
                        .color(Color32::from_rgb(255, 225, 120))
                        .strong()
                        .size(12.5),
                ).on_hover_text(format!("Kuu: {} ({:.1} vrk)\n{}", moon.phase_name, moon.age_days, moon.astro_rating));

                ui.separator();

                // LST & UTC Clocks
                ui.label(
                    RichText::new(format!("LST {:02}h {:02}m • UTC {}", lst.floor() as u32, ((lst.fract() * 60.0).floor()) as u32, now_utc.format("%H:%M:%S")))
                        .monospace()
                        .color(Color32::from_rgb(180, 215, 250))
                        .size(12.0),
                );
            });
        });
    }

    fn ui_status_bar(&mut self, ui: &mut Ui, telem: &TelescopeTelemetry) {
        ui.horizontal(|ui| {
            if self.active_tab == ActiveTab::Processing {
                if let Some((msg, color)) = &self.studio.status {
                    ui.label(RichText::new("🎨 Studio:").strong().color(Color32::from_rgb(0, 230, 255)));
                    ui.label(RichText::new(msg).strong().color(*color));
                    ui.separator();
                }
            }

            ui.label(RichText::new("🔭 Kaukoputki:").strong().color(Color32::from_rgb(80, 210, 255)));

            ui.label(
                RichText::new(format!(
                    "RA: {}   Dec: {}",
                    format_ra(telem.current_ra),
                    format_dec(telem.current_dec)
                ))
                .monospace()
                .strong()
                .color(Color32::WHITE),
            );

            ui.separator();

            ui.label(
                RichText::new(format!("Alt: {:+.1}°  Az: {:.1}°", telem.current_alt, telem.current_az))
                    .monospace()
                    .strong()
                    .color(if telem.current_alt > 0.0 { Color32::from_rgb(100, 255, 170) } else { Color32::from_rgb(255, 140, 90) }),
            );

            ui.separator();

            // Battery bar
            let bat_col = if telem.battery_pct > 50 {
                Color32::from_rgb(100, 255, 170)
            } else if telem.battery_pct > 20 {
                Color32::from_rgb(255, 210, 70)
            } else {
                Color32::from_rgb(255, 90, 90)
            };
            ui.label(RichText::new(format!("🔋 {}%", telem.battery_pct)).strong().color(bat_col));

            ui.separator();

            ui.label(
                RichText::new(format!("❄ {:.1}°C", telem.temp_c))
                    .strong()
                    .color(Color32::from_rgb(255, 225, 120)),
            );

            ui.separator();

            if telem.stacked_frames > 0 {
                ui.label(
                    RichText::new(format!("📚 Pinottu: {} ruutua ({}s)", telem.stacked_frames, telem.total_stack_seconds))
                        .strong()
                        .color(Color32::from_rgb(255, 140, 200)),
                );
                ui.separator();
            }

            ui.label(RichText::new(format!("Filtteri: {}", telem.current_filter.display_fi())).color(Color32::from_rgb(180, 225, 255)));

            if ui.available_width() >= 195.0 {
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.label(
                        RichText::new("Helsinki (60.17° N, 24.94° E)")
                            .strong()
                            .color(Color32::from_rgb(170, 205, 240)),
                    );
                });
            }
        });
    }

    fn ui_telescope_panel(&mut self, ui: &mut Ui, telem: &TelescopeTelemetry) {
        ui.add_space(10.0);

        // Header Deck Title
        ui.horizontal(|ui| {
            ui.add_space(20.0);
            ui.heading(
                RichText::new("🔭 Älyteleskoopin Ohjauskeskus (Mission Control Deck)")
                    .color(Color32::from_rgb(0, 230, 255))
                    .strong()
                    .size(19.0),
            );
            ui.label(
                RichText::new("• ZWO Seestar S50 / S30 / DwarfLab / ASCOM Alpaca")
                    .small()
                    .color(Color32::from_rgb(160, 200, 240)),
            );
        });

        ui.add_space(12.0);

        // 3-Column Mission Control Layout
        egui::ScrollArea::both().show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.add_space(20.0);

                // ==========================================
                // COLUMN 1: Connection, Hardware & Jog D-Pad
                // ==========================================
                ui.vertical(|ui| {
                    ui.set_width(380.0);

                    // Card 1: Connection & Hardware
                    let frame = egui::Frame::NONE
                        .fill(Color32::from_rgb(14, 20, 34))
                        .stroke(Stroke::new(1.2_f32, Color32::from_rgb(45, 85, 150)))
                        .corner_radius(8.0)
                        .inner_margin(egui::Margin::symmetric(16, 14));

                    frame.show(ui, |ui| {
                        ui.heading(RichText::new("📡 Yhteys & Laitteisto").color(Color32::from_rgb(80, 220, 255)).strong().size(15.0));
                        ui.add_space(4.0);
                        ui.separator();
                        ui.add_space(8.0);

                        // Model Selector
                        ui.label(RichText::new("Teleskooppimalli:").strong().color(Color32::WHITE));
                        let cur_model = self.telescope_config.get_model();
                        let mut selected_model = cur_model;
                        egui::ComboBox::from_id_salt("scope_model_combo")
                            .selected_text(RichText::new(cur_model.display_short()).color(Color32::from_rgb(0, 230, 255)).strong())
                            .width(330.0)
                            .show_ui(ui, |ui| {
                                for &m in TelescopeModel::all() {
                                    if ui.selectable_value(&mut selected_model, m, m.display_name()).clicked() {
                                        self.telescope_config.scope_model = Some(m.display_short().to_string());
                                        self.telescope_config.save();
                                        self.telescope.set_model(m);
                                    }
                                }
                            });

                        ui.add_space(10.0);

                        // IP Address & Discovery
                        ui.label(RichText::new("IP-osoite tai isäntänimi:").strong().color(Color32::WHITE));
                        ui.horizontal(|ui| {
                            ui.add(egui::TextEdit::singleline(&mut self.ip_input).desired_width(175.0));

                            let btn_discover = egui::Button::new(
                                RichText::new(if self.is_discovering { "🔍 Etsitään..." } else { "🔍 Etsi" })
                                    .color(Color32::from_rgb(255, 225, 120))
                                    .strong(),
                            );
                            if ui.add_enabled(!self.is_discovering, btn_discover).on_hover_text("Skannaa lähiverkko ja löydä Seestar automaattisesti").clicked() {
                                self.is_discovering = true;
                                self.discovery_status = Some("Skannataan lähiverkkoa...".to_string());
                                let last_ip = self.ip_input.clone();
                                let (tx, rx) = std::sync::mpsc::channel();
                                self.discovery_rx = Some(rx);
                                std::thread::spawn(move || {
                                    let res = discover_telescope(&last_ip);
                                    let _ = tx.send(res);
                                });
                            }
                        });

                        if let Some(msg) = &self.discovery_status {
                            ui.add_space(4.0);
                            ui.label(RichText::new(msg).small().color(Color32::from_rgb(180, 220, 255)));
                        }

                        ui.add_space(12.0);

                        // Connect / Disconnect Buttons
                        ui.horizontal(|ui| {
                            if !telem.connected {
                                let connect_btn = egui::Button::new(
                                    RichText::new("⚡ Yhdistä kaukoputkeen")
                                        .color(Color32::WHITE)
                                        .strong()
                                        .size(13.5),
                                )
                                .fill(Color32::from_rgb(20, 90, 60))
                                .stroke(Stroke::new(1.0_f32, Color32::from_rgb(0, 240, 160)));

                                if ui.add_sized([160.0, 32.0], connect_btn).clicked() {
                                    self.telescope_config.last_ip = self.ip_input.clone();
                                    self.telescope_config.save();
                                    self.telescope.connect(&self.ip_input);
                                }
                            } else {
                                let disconnect_btn = egui::Button::new(
                                    RichText::new("Katkaise yhteys")
                                        .color(Color32::from_rgb(255, 180, 180))
                                        .strong(),
                                )
                                .fill(Color32::from_rgb(90, 30, 30));

                                if ui.add_sized([160.0, 32.0], disconnect_btn).clicked() {
                                    self.telescope.disconnect();
                                }
                            }

                            // Simulation checkbox
                            let mut sim = telem.is_simulation;
                            if ui.checkbox(&mut sim, "🔬 Simulaatio").on_hover_text("Testaa ohjausta ja animaatioita ilman fyysistä laitetta").changed() {
                                self.telescope.set_simulation(sim);
                                self.telescope_config.is_simulation = sim;
                                self.telescope_config.save();
                            }
                        });
                    });

                    ui.add_space(14.0);

                    // Card 2: Manual Jog & D-Pad Control
                    let frame = egui::Frame::NONE
                        .fill(Color32::from_rgb(14, 20, 34))
                        .stroke(Stroke::new(1.2_f32, Color32::from_rgb(45, 85, 150)))
                        .corner_radius(8.0)
                        .inner_margin(egui::Margin::symmetric(16, 14));

                    frame.show(ui, |ui| {
                        ui.heading(RichText::new("🕹 Manuaalinen Ohjaus (D-Pad)").color(Color32::from_rgb(80, 220, 255)).strong().size(15.0));
                        ui.add_space(4.0);
                        ui.separator();
                        ui.add_space(8.0);

                        ui.horizontal(|ui| {
                            ui.label("Ajonopeus:");
                            ui.selectable_value(&mut self.jog_speed_rate, 0.5, "1x (0.5°/s)");
                            ui.selectable_value(&mut self.jog_speed_rate, 1.5, "4x (1.5°/s)");
                            ui.selectable_value(&mut self.jog_speed_rate, 3.5, "Max");
                        });

                        ui.add_space(10.0);

                        // Directional D-Pad Layout
                        ui.vertical_centered(|ui| {
                            let pad_btn_size = Vec2::new(60.0, 36.0);

                            // North (Up)
                            if ui.add_sized(pad_btn_size, egui::Button::new(RichText::new("▲ N").strong().color(Color32::WHITE))).on_hover_text("Aja pohjoiseen (+Dec)").clicked() {
                                self.telescope.jog(1, self.jog_speed_rate);
                            }

                            ui.add_space(4.0);
                            ui.horizontal(|ui| {
                                ui.add_space(65.0);
                                // West (Left)
                                if ui.add_sized(pad_btn_size, egui::Button::new(RichText::new("◀ W").strong().color(Color32::WHITE))).on_hover_text("Aja länteen (-RA)").clicked() {
                                    self.telescope.jog(0, -self.jog_speed_rate);
                                }
                                ui.add_space(8.0);
                                // Stop button (Center)
                                let stop_btn = egui::Button::new(RichText::new("⏹").color(Color32::from_rgb(255, 90, 90)).strong().size(16.0))
                                    .fill(Color32::from_rgb(60, 20, 20));
                                if ui.add_sized(pad_btn_size, stop_btn).on_hover_text("Pysäytä moottorit").clicked() {
                                    self.telescope.stop_motion();
                                }
                                ui.add_space(8.0);
                                // East (Right)
                                if ui.add_sized(pad_btn_size, egui::Button::new(RichText::new("E ▶").strong().color(Color32::WHITE))).on_hover_text("Aja itään (+RA)").clicked() {
                                    self.telescope.jog(0, self.jog_speed_rate);
                                }
                            });

                            ui.add_space(4.0);
                            // South (Down)
                            if ui.add_sized(pad_btn_size, egui::Button::new(RichText::new("▼ S").strong().color(Color32::WHITE))).on_hover_text("Aja etelään (-Dec)").clicked() {
                                self.telescope.jog(1, -self.jog_speed_rate);
                            }
                        });

                        ui.add_space(12.0);

                        // Park & Stop Action Buttons
                        ui.horizontal(|ui| {
                            let park_btn = egui::Button::new(RichText::new("🏠 Park (Lepoasento)").color(Color32::from_rgb(255, 200, 160)).strong());
                            if ui.add(park_btn).clicked() {
                                self.telescope.park();
                            }

                            let unpark_btn = egui::Button::new(RichText::new("🔓 Unpark").color(Color32::from_rgb(180, 230, 255)).strong());
                            if ui.add(unpark_btn).clicked() {
                                self.telescope.unpark();
                            }
                        });
                    });
                });

                ui.add_space(20.0);

                // ==========================================
                // COLUMN 2: Target, Optics & Altitude Graph
                // ==========================================
                ui.vertical(|ui| {
                    ui.set_width(400.0);

                    // Card 3: Target Coordinates & GoTo
                    let frame = egui::Frame::NONE
                        .fill(Color32::from_rgb(14, 20, 34))
                        .stroke(Stroke::new(1.2_f32, Color32::from_rgb(45, 85, 150)))
                        .corner_radius(8.0)
                        .inner_margin(egui::Margin::symmetric(16, 14));

                    frame.show(ui, |ui| {
                        ui.heading(RichText::new("🎯 Kohde & Suuntaus (GoTo)").color(Color32::from_rgb(80, 220, 255)).strong().size(15.0));
                        ui.add_space(4.0);
                        ui.separator();
                        ui.add_space(8.0);

                        let target_name = if let Some(t) = &self.starmap.selected_target {
                            format!("{} ({})", t.name, t.id)
                        } else {
                            "Tähtikartan vapaa rajauspiste".to_string()
                        };

                        ui.label(RichText::new(format!("Valittu kohde: {}", target_name)).strong().color(Color32::from_rgb(255, 225, 120)));
                        ui.add_space(4.0);

                        let (ret_ra, ret_dec) = (self.starmap.reticle.center_ra_deg, self.starmap.reticle.center_dec_deg);
                        ui.horizontal(|ui| {
                            ui.label("Kohde RA:");
                            ui.label(RichText::new(format_ra(ret_ra / 15.0)).monospace().strong().color(Color32::WHITE));
                            ui.label("  Dec:");
                            ui.label(RichText::new(format_dec(ret_dec)).monospace().strong().color(Color32::WHITE));
                        });

                        ui.add_space(10.0);

                        let is_slewing = telem.state == SeestarState::Slewing;
                        let goto_btn = egui::Button::new(
                            RichText::new(if is_slewing { "⏳ Kääntyy kohteeseen..." } else { "🚀 Aja kaukoputki kohteeseen (GoTo)" })
                                .color(Color32::WHITE)
                                .strong()
                                .size(14.0),
                        )
                        .fill(if is_slewing { Color32::from_rgb(100, 80, 20) } else { Color32::from_rgb(18, 90, 110) })
                        .stroke(Stroke::new(1.2_f32, Color32::from_rgb(0, 240, 220)));

                        if ui.add_sized([ui.available_width(), 38.0], goto_btn).clicked() {
                            self.telescope.slew_to(ret_ra, ret_dec);
                        }
                    });

                    ui.add_space(14.0);

                    // Card 4: Optics, Filters & Camera
                    let frame = egui::Frame::NONE
                        .fill(Color32::from_rgb(14, 20, 34))
                        .stroke(Stroke::new(1.2_f32, Color32::from_rgb(45, 85, 150)))
                        .corner_radius(8.0)
                        .inner_margin(egui::Margin::symmetric(16, 14));

                    frame.show(ui, |ui| {
                        ui.heading(RichText::new("📷 Optiikka, Suodattimet & Valotus").color(Color32::from_rgb(80, 220, 255)).strong().size(15.0));
                        ui.add_space(4.0);
                        ui.separator();
                        ui.add_space(8.0);

                        // Filter Selection
                        ui.label(RichText::new("Suodattimen valinta:").strong().color(Color32::WHITE));
                        ui.horizontal(|ui| {
                            let cur_f = telem.current_filter;
                            if ui.selectable_label(cur_f == FilterChoice::Normal, "☀ UV/IR Cut").on_hover_text("Laajakaistasuodatin (galaksit ja tähtijoukot)").clicked() {
                                self.telescope.set_filter(FilterChoice::Normal);
                            }
                            if ui.selectable_label(cur_f == FilterChoice::LightPollution, "🔴 Dual-Band LP").on_hover_text("Kapeakaistasuodatin Ha + [OIII] (kaasusumut)").clicked() {
                                self.telescope.set_filter(FilterChoice::LightPollution);
                            }
                            if ui.selectable_label(cur_f == FilterChoice::Dark, "⚫ Dark Mask").on_hover_text("Suljettu suodatin pimeäkuvien ottoon").clicked() {
                                self.telescope.set_filter(FilterChoice::Dark);
                            }
                        });

                        ui.add_space(10.0);

                        // Auto-Focus
                        ui.horizontal(|ui| {
                            let af_btn = egui::Button::new(RichText::new("🔍 Suorita automaattitarkennus (AF)").color(Color32::WHITE).strong());
                            if ui.add(af_btn).on_hover_text("Suorittaa tähtien FWHM-pohjaisen automaattisen tarkennuksen").clicked() {
                                self.telescope.auto_focus();
                            }
                            ui.label(RichText::new(format!("Fokus: {}", telem.focus_position)).monospace().color(Color32::from_rgb(180, 220, 255)));
                        });

                        ui.add_space(10.0);

                        // Sub-exposure time
                        ui.label(RichText::new("Valotusaika per osakuva:").strong().color(Color32::WHITE));
                        ui.horizontal(|ui| {
                            let mut exp = telem.exposure_seconds;
                            if ui.selectable_value(&mut exp, 10, "10s").clicked() {
                                self.telescope.set_exposure(10);
                            }
                            if ui.selectable_value(&mut exp, 20, "20s").clicked() {
                                self.telescope.set_exposure(20);
                            }
                            if ui.selectable_value(&mut exp, 30, "30s").clicked() {
                                self.telescope.set_exposure(30);
                            }
                            ui.label(RichText::new(format!("(Nykyinen: {}s)", telem.exposure_seconds)).color(Color32::from_rgb(160, 200, 240)));
                        });
                    });

                    ui.add_space(14.0);

                    // Card 5: Night Altitude Profile Chart
                    let frame = egui::Frame::NONE
                        .fill(Color32::from_rgb(14, 20, 34))
                        .stroke(Stroke::new(1.2_f32, Color32::from_rgb(45, 85, 150)))
                        .corner_radius(8.0)
                        .inner_margin(egui::Margin::symmetric(16, 14));

                    frame.show(ui, |ui| {
                        ui.heading(RichText::new("📈 Yön Näkyvyyskäyrä (Altitude Profile)").color(Color32::from_rgb(80, 220, 255)).strong().size(15.0));
                        ui.add_space(4.0);
                        ui.separator();
                        ui.add_space(8.0);

                        let (ret_ra, ret_dec) = (self.starmap.reticle.center_ra_deg, self.starmap.reticle.center_dec_deg);
                        let profile = night_altitude_profile(ret_ra / 15.0, ret_dec, DEFAULT_LATITUDE_DEG, DEFAULT_LONGITUDE_DEG, &Utc::now());

                        // Render altitude chart
                        let chart_size = Vec2::new(360.0, 95.0);
                        let (resp, painter) = ui.allocate_painter(chart_size, egui::Sense::hover());
                        let cr = resp.rect;

                        // Background
                        painter.rect_filled(cr, 4.0, Color32::from_rgb(10, 14, 24));
                        painter.rect_stroke(cr, 4.0, Stroke::new(1.0_f32, Color32::from_rgb(30, 50, 80)), egui::StrokeKind::Inside);

                        // 30° Optimal Astrophotography Limit line
                        let y_30 = cr.bottom() - (30.0 / 90.0) * cr.height();
                        painter.line_segment([Pos2::new(cr.left(), y_30), Pos2::new(cr.right(), y_30)], Stroke::new(1.0_f32, Color32::from_rgba_unmultiplied(0, 240, 160, 100)));
                        painter.text(Pos2::new(cr.left() + 6.0, y_30 - 2.0), egui::Align2::LEFT_BOTTOM, "30° Kuvausraja", FontId::proportional(10.0), Color32::from_rgb(0, 220, 150));

                        // 0° Horizon line
                        let y_0 = cr.bottom() - (0.0 / 90.0) * cr.height();
                        painter.line_segment([Pos2::new(cr.left(), y_0), Pos2::new(cr.right(), y_0)], Stroke::new(1.0_f32, Color32::from_rgb(60, 80, 110)));

                        // Plot curve
                        if profile.len() >= 2 {
                            let mut points = Vec::new();
                            for (idx, (_label, alt)) in profile.iter().enumerate() {
                                let x = cr.left() + (idx as f32 / (profile.len() - 1) as f32) * cr.width();
                                let alt_clamped = alt.clamp(-10.0, 90.0);
                                let y = cr.bottom() - ((alt_clamped + 10.0) / 100.0) as f32 * cr.height();
                                points.push(Pos2::new(x, y));
                            }

                            for i in 0..points.len() - 1 {
                                painter.line_segment([points[i], points[i + 1]], Stroke::new(2.2_f32, Color32::from_rgb(0, 230, 255)));
                            }
                        }

                        // Time labels
                        ui.horizontal(|ui| {
                            ui.label(RichText::new("18:00").small().color(Color32::from_rgb(160, 190, 230)));
                            ui.add_space(60.0);
                            ui.label(RichText::new("22:00").small().color(Color32::from_rgb(160, 190, 230)));
                            ui.add_space(60.0);
                            ui.label(RichText::new("02:00").small().color(Color32::from_rgb(160, 190, 230)));
                            ui.add_space(60.0);
                            ui.label(RichText::new("06:00").small().color(Color32::from_rgb(160, 190, 230)));
                        });
                    });
                });

                ui.add_space(20.0);

                // ==========================================
                // COLUMN 3: Autonomous Night Sequencer
                // ==========================================
                ui.vertical(|ui| {
                    ui.set_width(400.0);

                    // Card 6: Night Sequencer
                    let frame = egui::Frame::NONE
                        .fill(Color32::from_rgb(14, 20, 34))
                        .stroke(Stroke::new(1.2_f32, Color32::from_rgb(45, 85, 150)))
                        .corner_radius(8.0)
                        .inner_margin(egui::Margin::symmetric(16, 14));

                    frame.show(ui, |ui| {
                        ui.heading(RichText::new("⏱ Autonominen Yösekvensseri").color(Color32::from_rgb(80, 220, 255)).strong().size(15.0));
                        ui.add_space(4.0);
                        ui.separator();
                        ui.add_space(8.0);

                        ui.label(RichText::new("Määritä kuvausjakson pituus:").strong().color(Color32::WHITE));
                        ui.add_space(4.0);
                        ui.horizontal(|ui| {
                            ui.add(egui::Slider::new(&mut self.sequence_duration_mins, 5..=180).text("minuuttia"));
                        });

                        let subs_count = (self.sequence_duration_mins * 60) / telem.exposure_seconds.max(5);
                        ui.label(
                            RichText::new(format!("Yhteensä: {} osakuvaa ({}s/kpl) = {} min valotusta", subs_count, telem.exposure_seconds, self.sequence_duration_mins))
                                .small()
                                .color(Color32::from_rgb(0, 255, 180)),
                        );

                        ui.add_space(14.0);

                        // Start / Stop Stacking Buttons
                        let is_stacking = telem.state == SeestarState::Stacking;
                        let stack_btn = egui::Button::new(
                            RichText::new(if is_stacking { "⏹ Pysäytä valotus & pinoaminen" } else { "▶ Aloita kuvausjakso (Valota & Pinoa)" })
                                .color(Color32::WHITE)
                                .strong()
                                .size(14.0),
                        )
                        .fill(if is_stacking { Color32::from_rgb(120, 30, 40) } else { Color32::from_rgb(20, 100, 60) })
                        .stroke(Stroke::new(1.2_f32, if is_stacking { Color32::from_rgb(255, 90, 110) } else { Color32::from_rgb(0, 240, 160) }));

                        if ui.add_sized([ui.available_width(), 42.0], stack_btn).clicked() {
                            if is_stacking {
                                self.telescope.stop_stacking();
                            } else {
                                self.telescope.start_stacking();
                            }
                        }

                        if is_stacking {
                            ui.add_space(10.0);
                            ui.label(
                                RichText::new(format!("📚 Valotetaan: {} ruutua pinottu ({:.1} min)", telem.stacked_frames, telem.total_stack_seconds as f32 / 60.0))
                                    .color(Color32::from_rgb(255, 140, 200))
                                    .strong(),
                            );
                        }
                    });

                    ui.add_space(14.0);

                    // Card 7: Live Ingest & Studio Handoff
                    let frame = egui::Frame::NONE
                        .fill(Color32::from_rgb(14, 20, 34))
                        .stroke(Stroke::new(1.2_f32, Color32::from_rgb(45, 85, 150)))
                        .corner_radius(8.0)
                        .inner_margin(egui::Margin::symmetric(16, 14));

                    frame.show(ui, |ui| {
                        ui.heading(RichText::new("📥 Automaattinen Kuvansiirto (Live Ingest)").color(Color32::from_rgb(80, 220, 255)).strong().size(15.0));
                        ui.add_space(4.0);
                        ui.separator();
                        ui.add_space(8.0);

                        ui.label("Kuvatiedostot tallentuvat Seestarin EMMC-muistiin. Voit siirtää ne suoraan Kuvankäsittelystudioon.");
                        ui.add_space(10.0);

                        let open_studio_btn = egui::Button::new(
                            RichText::new("🎨 Avaa Kuvankäsittelystudio")
                                .color(Color32::WHITE)
                                .strong()
                                .size(14.0),
                        )
                        .fill(Color32::from_rgb(26, 45, 75))
                        .stroke(Stroke::new(1.0_f32, Color32::from_rgb(0, 210, 255)));

                        if ui.add_sized([ui.available_width(), 38.0], open_studio_btn).clicked() {
                            self.active_tab = ActiveTab::Processing;
                        }
                    });
                });

                ui.add_space(20.0);
            });
        });
    }
}
