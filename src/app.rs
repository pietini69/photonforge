use egui::{Color32, Context, RichText, Stroke, Ui};
use std::sync::Arc;

use crate::starmap::StarMapView;
use crate::telescope::{SeestarState, TelescopeClient};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ActiveTab {
    StarMap,
    Telescope,
    Processing,
}

pub struct PhotonForgeV2App {
    pub active_tab: ActiveTab,
    pub starmap: StarMapView,
    pub telescope: Arc<TelescopeClient>,
}

impl Default for PhotonForgeV2App {
    fn default() -> Self {
        Self {
            active_tab: ActiveTab::StarMap,
            starmap: StarMapView::default(),
            telescope: Arc::new(TelescopeClient::new()),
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

        // Sync live telescope telemetry position with star map
        let telem = self.telescope.get_telemetry();
        self.starmap.target_scope_pos = Some((telem.ra_deg, telem.dec_deg));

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
                    self.ui_processing_panel(ui);
                }
            });
    }
}

impl PhotonForgeV2App {
    fn ui_header(&mut self, ui: &mut Ui, telem: &crate::telescope::TelescopeTelemetry) {
        ui.horizontal(|ui| {
            // App Brand
            ui.label(
                RichText::new("⚡ PhotonForge v2")
                    .color(Color32::from_rgb(0, 230, 255))
                    .strong()
                    .size(17.0),
            );
            ui.label(
                RichText::new("• Pro Astrophotography & Planetarium")
                    .small()
                    .color(Color32::from_rgb(180, 210, 245)),
            );

            ui.separator();

            // High-Contrast Navigation Tab Buttons
            let mut render_tab = |ui: &mut Ui, label: &str, tab: ActiveTab| {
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

                let btn = egui::Button::new(RichText::new(label).color(text_color).strong().size(13.0))
                    .fill(bg_fill)
                    .stroke(stroke);
                if ui.add(btn).clicked() {
                    self.active_tab = tab;
                }
            };

            render_tab(ui, "🌌 Tähtikartta & Etsin", ActiveTab::StarMap);
            render_tab(ui, "🔭 Teleskooppi", ActiveTab::Telescope);
            render_tab(ui, "📸 Kuvankäsittely", ActiveTab::Processing);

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
                if ui.add_enabled(!is_slewing, slew_btn).on_hover_text("Käännä Seestar kaukoputki rajattuun kohteeseen").clicked() {
                    self.telescope.slew_to(ra, dec);
                }

                ui.separator();

                // Live status badge
                let (r, g, b) = telem.state.color_rgb();
                ui.label(
                    RichText::new(format!("● {}", telem.state.name_fi()))
                        .color(Color32::from_rgb(r, g, b))
                        .strong()
                        .size(13.0),
                );
            });
        });
    }

    fn ui_status_bar(&mut self, ui: &mut Ui, telem: &crate::telescope::TelescopeTelemetry) {
        ui.horizontal(|ui| {
            ui.label(RichText::new("🔭 Seestar:").strong().color(Color32::from_rgb(80, 210, 255)));
            ui.label(
                RichText::new(format!(
                    "RA: {}   Dec: {}",
                    crate::starmap::coordinates::format_ra_deg(telem.ra_deg),
                    crate::starmap::coordinates::format_dec(telem.dec_deg)
                ))
                .monospace()
                .strong()
                .color(Color32::WHITE),
            );

            ui.separator();

            ui.label(
                RichText::new(format!("Akku: {}%", telem.battery_pct))
                    .strong()
                    .color(Color32::from_rgb(100, 255, 170)),
            );
            ui.label(
                RichText::new(format!("Wi-Fi: {} dBm", telem.wifi_dbm))
                    .strong()
                    .color(Color32::from_rgb(140, 220, 255)),
            );
            ui.label(
                RichText::new(format!("Lämpö: {:.1}°C", telem.temp_c))
                    .strong()
                    .color(Color32::from_rgb(255, 225, 120)),
            );

            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.label(
                    RichText::new("Helsinki (60.17° N, 24.94° E)")
                        .strong()
                        .color(Color32::from_rgb(200, 225, 255)),
                );
            });
        });
    }

    fn ui_telescope_panel(&mut self, ui: &mut Ui, telem: &crate::telescope::TelescopeTelemetry) {
        ui.vertical_centered(|ui| {
            ui.add_space(25.0);
            ui.heading(
                RichText::new("🔭 ZWO Seestar / Älyteleskoopin Ohjauskeskus")
                    .color(Color32::from_rgb(0, 230, 255))
                    .strong(),
            );
            ui.add_space(15.0);
        });

        ui.horizontal(|ui| {
            ui.add_space(35.0);
            ui.vertical(|ui| {
                // Card 1: Connection & Telemetry
                let frame = egui::Frame::NONE
                    .fill(Color32::from_rgb(14, 20, 34))
                    .stroke(Stroke::new(1.2_f32, Color32::from_rgb(45, 85, 150)))
                    .corner_radius(8.0)
                    .inner_margin(egui::Margin::symmetric(18, 16));

                frame.show(ui, |ui| {
                    ui.set_width(390.0);
                    ui.heading(RichText::new("📡 Yhteys ja Telemetria").color(Color32::from_rgb(80, 220, 255)).strong());
                    ui.add_space(4.0);
                    ui.separator();
                    ui.add_space(8.0);

                    ui.horizontal(|ui| {
                        ui.label(RichText::new("Tila:").color(Color32::from_rgb(220, 235, 255)).strong());
                        let (r, g, b) = telem.state.color_rgb();
                        ui.label(RichText::new(telem.state.name_fi()).color(Color32::from_rgb(r, g, b)).strong());
                    });

                    ui.horizontal(|ui| {
                        ui.label(RichText::new("IP-osoite:").color(Color32::from_rgb(220, 235, 255)).strong());
                        ui.label(RichText::new(format!("{} (Portti 11111 Alpaca)", telem.ip)).color(Color32::from_rgb(100, 240, 180)).strong());
                    });

                    ui.horizontal(|ui| {
                        ui.label(RichText::new("Akun varaustaso:").color(Color32::from_rgb(220, 235, 255)).strong());
                        ui.label(RichText::new(format!("{}%", telem.battery_pct)).color(Color32::from_rgb(120, 255, 170)).strong());
                    });

                    ui.horizontal(|ui| {
                        ui.label(RichText::new("Wi-Fi signaali:").color(Color32::from_rgb(220, 235, 255)).strong());
                        ui.label(RichText::new(format!("{} dBm", telem.wifi_dbm)).color(Color32::from_rgb(150, 225, 255)).strong());
                    });

                    ui.horizontal(|ui| {
                        ui.label(RichText::new("Rungon lämpötila:").color(Color32::from_rgb(220, 235, 255)).strong());
                        ui.label(RichText::new(format!("{:.1} °C", telem.temp_c)).color(Color32::from_rgb(255, 220, 130)).strong());
                    });

                    ui.add_space(14.0);
                    let park_btn = egui::Button::new(
                        RichText::new("⏹ Pysäytä / Aja lepoasentoon (Park)")
                            .color(Color32::from_rgb(255, 200, 180))
                            .strong(),
                    );
                    if ui.add(park_btn).clicked() {
                        self.telescope.park();
                    }
                });

                ui.add_space(20.0);

                // Card 2: GoTo Coordinates
                frame.show(ui, |ui| {
                    ui.set_width(390.0);
                    ui.heading(RichText::new("🎯 GoTo Koordinaatit").color(Color32::from_rgb(80, 220, 255)).strong());
                    ui.add_space(4.0);
                    ui.separator();
                    ui.add_space(8.0);

                    ui.horizontal(|ui| {
                        ui.label(RichText::new("Kohde RA:").color(Color32::from_rgb(220, 235, 255)).strong());
                        ui.label(
                            RichText::new(crate::starmap::coordinates::format_ra_deg(telem.target_ra_deg))
                                .monospace()
                                .color(Color32::WHITE)
                                .strong(),
                        );
                    });

                    ui.horizontal(|ui| {
                        ui.label(RichText::new("Kohde Dec:").color(Color32::from_rgb(220, 235, 255)).strong());
                        ui.label(
                            RichText::new(crate::starmap::coordinates::format_dec(telem.target_dec_deg))
                                .monospace()
                                .color(Color32::WHITE)
                                .strong(),
                        );
                    });

                    ui.add_space(14.0);
                    let goto_btn = egui::Button::new(
                        RichText::new("🚀 Aja kaukoputki tähtikartan rajattuun kohteeseen")
                            .color(Color32::from_rgb(0, 240, 180))
                            .strong(),
                    );
                    if ui.add(goto_btn).clicked() {
                        self.telescope.slew_to(
                            self.starmap.reticle.center_ra_deg,
                            self.starmap.reticle.center_dec_deg,
                        );
                    }
                });
            });

            ui.add_space(30.0);

            ui.vertical(|ui| {
                // Card 3: Settings & Filters
                let frame = egui::Frame::NONE
                    .fill(Color32::from_rgb(14, 20, 34))
                    .stroke(Stroke::new(1.2_f32, Color32::from_rgb(45, 85, 150)))
                    .corner_radius(8.0)
                    .inner_margin(egui::Margin::symmetric(18, 16));

                frame.show(ui, |ui| {
                    ui.set_width(430.0);
                    ui.heading(RichText::new("⚙ Kuvausasetukset & Suodattimet").color(Color32::from_rgb(80, 220, 255)).strong());
                    ui.add_space(4.0);
                    ui.separator();
                    ui.add_space(8.0);

                    ui.label(RichText::new("Valitse suodatin:").color(Color32::from_rgb(220, 235, 255)).strong());
                    ui.add_space(4.0);
                    ui.horizontal(|ui| {
                        if ui.add(egui::Button::new(RichText::new("☀ UV/IR Cut (Laajakaista)").color(Color32::WHITE).strong())).clicked() {}
                        if ui.add(egui::Button::new(RichText::new("🔴 Dual-Band (Ha / [OIII])").color(Color32::WHITE).strong())).clicked() {}
                        if ui.add(egui::Button::new(RichText::new("⚫ Dark Mask (Suljettu)").color(Color32::WHITE).strong())).clicked() {}
                    });

                    ui.add_space(18.0);
                    ui.label(RichText::new("Automaattitarkennus (Auto-focus):").color(Color32::from_rgb(220, 235, 255)).strong());
                    ui.add_space(4.0);
                    if ui.add(egui::Button::new(RichText::new("🔍 Suorita automaattinen tarkennus").color(Color32::WHITE).strong())).clicked() {}

                    ui.add_space(18.0);
                    ui.label(RichText::new("Valotusaika per osakuva:").color(Color32::from_rgb(220, 235, 255)).strong());
                    ui.add_space(4.0);
                    ui.horizontal(|ui| {
                        if ui.add(egui::Button::new(RichText::new("10s").color(Color32::WHITE).strong())).clicked() {}
                        if ui.add(egui::Button::new(RichText::new("20s").color(Color32::WHITE).strong())).clicked() {}
                        if ui.add(egui::Button::new(RichText::new("30s").color(Color32::WHITE).strong())).clicked() {}
                    });
                });
            });
        });
    }

    fn ui_processing_panel(&mut self, ui: &mut Ui) {
        ui.vertical_centered(|ui| {
            ui.add_space(35.0);
            ui.heading(
                RichText::new("📸 Kuvankäsittely, Pinoaminen & Kalibrointi")
                    .color(Color32::from_rgb(0, 230, 255))
                    .strong(),
            );
            ui.add_space(10.0);
            ui.label(
                RichText::new("PhotonForge v2 yhdistää v1-version pinoamis- ja käsittelymoottorit suoraan tähän näkymään.")
                    .color(Color32::from_rgb(220, 235, 255)),
            );
            ui.add_space(20.0);

            let frame = egui::Frame::NONE
                .fill(Color32::from_rgb(14, 20, 34))
                .stroke(Stroke::new(1.2_f32, Color32::from_rgb(45, 85, 150)))
                .corner_radius(8.0)
                .inner_margin(egui::Margin::symmetric(22, 20));

            frame.show(ui, |ui| {
                ui.set_width(520.0);
                ui.heading(RichText::new("Valitse toiminto:").color(Color32::from_rgb(80, 220, 255)).strong());
                ui.add_space(4.0);
                ui.separator();
                ui.add_space(10.0);

                let action_btn = |ui: &mut Ui, label: &str| {
                    ui.add_sized(
                        [ui.available_width(), 32.0],
                        egui::Button::new(RichText::new(label).color(Color32::WHITE).strong()),
                    );
                    ui.add_space(6.0);
                };

                action_btn(ui, "📂 Avaa FITS / XISF / RAW -tiedostot");
                action_btn(ui, "🥞 Automaattinen pinoaminen (Lucky Imaging / Live Stacking)");
                action_btn(ui, "✨ Histogrammin venytys (ArcSinh / MTF Stretch)");
                action_btn(ui, "🪄 Taustakohinan ja valosaasteen poisto (Background Neutralization)");
            });
        });
    }
}
