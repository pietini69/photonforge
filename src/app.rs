use egui::{Color32, Context, RichText, Ui};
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
                    .color(Color32::from_rgb(0, 220, 255))
                    .strong()
                    .size(16.0),
            );
            ui.label(RichText::new("• Pro Astrophotography & Planetarium").small().color(Color32::from_rgb(140, 160, 190)));

            ui.separator();

            // Navigation Tabs
            if ui.selectable_label(self.active_tab == ActiveTab::StarMap, "🌌 Tähtikartta & Etsin").clicked() {
                self.active_tab = ActiveTab::StarMap;
            }
            if ui.selectable_label(self.active_tab == ActiveTab::Telescope, "🔭 Teleskooppi").clicked() {
                self.active_tab = ActiveTab::Telescope;
            }
            if ui.selectable_label(self.active_tab == ActiveTab::Processing, "📸 Kuvankäsittely").clicked() {
                self.active_tab = ActiveTab::Processing;
            }

            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                // Slew to reticle target button
                let (ra, dec) = (self.starmap.reticle.center_ra_deg, self.starmap.reticle.center_dec_deg);
                let is_slewing = telem.state == SeestarState::Slewing;

                let slew_btn = egui::Button::new(
                    RichText::new(if is_slewing { "⏳ Kääntyy..." } else { "🎯 Slew Scope (GoTo)" })
                        .color(if is_slewing { Color32::from_rgb(255, 200, 60) } else { Color32::from_rgb(0, 230, 180) })
                        .strong(),
                );
                if ui.add_enabled(!is_slewing, slew_btn).on_hover_text("Käännä Seestar kaukoputki rajattuun kohteeseen").clicked() {
                    self.telescope.slew_to(ra, dec);
                }

                ui.separator();

                // Live status badge
                let (r, g, b) = telem.state.color_rgb();
                ui.label(RichText::new(format!("● {}", telem.state.name_fi())).color(Color32::from_rgb(r, g, b)).strong());
            });
        });
    }

    fn ui_status_bar(&mut self, ui: &mut Ui, telem: &crate::telescope::TelescopeTelemetry) {
        ui.horizontal(|ui| {
            ui.label(RichText::new("🔭 Seestar:").small().color(Color32::from_rgb(130, 160, 200)));
            ui.label(
                RichText::new(format!(
                    "RA: {}   Dec: {}",
                    crate::starmap::coordinates::format_ra_deg(telem.ra_deg),
                    crate::starmap::coordinates::format_dec(telem.dec_deg)
                ))
                .monospace()
                .small()
                .color(Color32::from_rgb(180, 215, 255)),
            );

            ui.separator();

            ui.label(RichText::new(format!("Akku: {}%", telem.battery_pct)).small().color(Color32::from_rgb(120, 230, 160)));
            ui.label(RichText::new(format!("Wi-Fi: {} dBm", telem.wifi_dbm)).small().color(Color32::from_rgb(160, 200, 240)));
            ui.label(RichText::new(format!("Lämpö: {:.1}°C", telem.temp_c)).small().color(Color32::from_rgb(200, 200, 220)));

            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.label(RichText::new("Helsinki (60.17° N, 24.94° E)").small().color(Color32::from_rgb(120, 150, 180)));
            });
        });
    }

    fn ui_telescope_panel(&mut self, ui: &mut Ui, telem: &crate::telescope::TelescopeTelemetry) {
        ui.vertical_centered(|ui| {
            ui.add_space(30.0);
            ui.heading(RichText::new("🔭 ZWO Seestar / Älyteleskoopin Ohjauskeskus").color(Color32::from_rgb(80, 210, 255)));
            ui.add_space(15.0);
        });

        ui.horizontal(|ui| {
            ui.add_space(40.0);
            ui.vertical(|ui| {
                ui.group(|ui| {
                    ui.set_width(380.0);
                    ui.heading("📡 Yhteys ja Telemetria");
                    ui.separator();
                    ui.label(format!("Tila: {}", telem.state.name_fi()));
                    ui.label(format!("IP-osoite: {} (Portti 11111 Alpaca)", telem.ip));
                    ui.label(format!("Akun varaustaso: {}%", telem.battery_pct));
                    ui.label(format!("Wi-Fi signaali: {} dBm", telem.wifi_dbm));
                    ui.label(format!("Rungon lämpötila: {:.1} °C", telem.temp_c));
                    ui.add_space(10.0);
                    if ui.button("⏹️ Pysäytä / Aja lepoasentoon (Park)").clicked() {
                        self.telescope.park();
                    }
                });

                ui.add_space(20.0);

                ui.group(|ui| {
                    ui.set_width(380.0);
                    ui.heading("🎯 GoTo Koordinaatit");
                    ui.separator();
                    ui.label(format!(
                        "Kohde RA: {}",
                        crate::starmap::coordinates::format_ra_deg(telem.target_ra_deg)
                    ));
                    ui.label(format!(
                        "Kohde Dec: {}",
                        crate::starmap::coordinates::format_dec(telem.target_dec_deg)
                    ));
                    ui.add_space(10.0);
                    if ui.button("🚀 Aja kaukoputki tähtikartan rajattuun kohteeseen").clicked() {
                        self.telescope.slew_to(
                            self.starmap.reticle.center_ra_deg,
                            self.starmap.reticle.center_dec_deg,
                        );
                    }
                });
            });

            ui.add_space(30.0);

            ui.vertical(|ui| {
                ui.group(|ui| {
                    ui.set_width(420.0);
                    ui.heading("⚙️ Kuvausasetukset & Suodattimet");
                    ui.separator();
                    ui.label("Valitse suodatin:");
                    ui.horizontal(|ui| {
                        if ui.button("☀️ UV/IR Cut (Laajakaista)").clicked() {}
                        if ui.button("🔴 Dual-Band (Ha / [OIII])").clicked() {}
                        if ui.button("🌑 Dark Mask (Suljettu)").clicked() {}
                    });

                    ui.add_space(15.0);
                    ui.label("Automaattitarkennus (Auto-focus):");
                    if ui.button("🔍 Suorita automaattinen tarkennus").clicked() {}

                    ui.add_space(15.0);
                    ui.label("Valotusaika per osakuva:");
                    ui.horizontal(|ui| {
                        if ui.button("10s").clicked() {}
                        if ui.button("20s").clicked() {}
                        if ui.button("30s").clicked() {}
                    });
                });
            });
        });
    }

    fn ui_processing_panel(&mut self, ui: &mut Ui) {
        ui.vertical_centered(|ui| {
            ui.add_space(40.0);
            ui.heading(RichText::new("📸 Kuvankäsittely, Pinoaminen & Kalibrointi").color(Color32::from_rgb(0, 220, 255)));
            ui.add_space(10.0);
            ui.label("PhotonForge v2 yhdistää v1-version pinoamis- ja käsittelymoottorit suoraan tähän näkymään.");
            ui.add_space(20.0);

            ui.group(|ui| {
                ui.set_width(500.0);
                ui.heading("Valitse toiminto:");
                ui.separator();
                if ui.button("📂 Avaa FITS / XISF / RAW -tiedostot").clicked() {}
                ui.add_space(5.0);
                if ui.button("🥞 Automaattinen pinoaminen (Lucky Imaging / Live Stacking)").clicked() {}
                ui.add_space(5.0);
                if ui.button("✨ Histogrammin venytys (ArcSinh / MTF Stretch)").clicked() {}
                ui.add_space(5.0);
                if ui.button("🪄 Taustakohinan ja valosaasteen poisto (Background Neutralization)").clicked() {}
            });
        });
    }
}
