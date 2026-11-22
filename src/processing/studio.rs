use std::path::PathBuf;
use std::sync::Arc;
use egui::{Color32, RichText, Stroke, Ui, Vec2};

use crate::core::image::AstroImage;
use crate::core::loader::ImageLoader;
use crate::processing::background::{BackgroundExtractor, ExtractionMode};
use crate::processing::canvas::{CropAction, ImageViewer, ManualCropState};
use crate::processing::curves::CurvesSet;
use crate::processing::histogram::HistogramProcessor;
use crate::processing::scnr::Scnr;
use crate::processing::sharpening::{ImageSharpening, SharpeningConfig, SharpeningMethod};
use crate::processing::stacking::{Stacker, StackingConfig, StackingMethod};
use crate::processing::star_reduction::StarReduction;
use crate::processing::stf::{StfParameters, StretchMode};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StudioTool {
    Stretch,
    Background,
    Noise,
    StarsSharp,
    Stacking,
    Metadata,
}

pub struct ImageStudio {
    pub current_image: Option<AstroImage>,
    pub original_image: Option<AstroImage>,
    pub undo_stack: Vec<AstroImage>,
    pub redo_stack: Vec<AstroImage>,

    pub stf: StfParameters,
    pub curves: CurvesSet,
    pub viewer: ImageViewer,
    pub crop_state: ManualCropState,
    pub image_id: usize,

    pub active_tool: StudioTool,
    pub status: Option<(String, Color32)>,

    // Tool params
    pub bg_degree: usize,
    pub bg_mode: ExtractionMode,
    pub scnr_amount: f32,
    pub star_red_amount: f32,
    pub star_red_radius: usize,
    pub unsharp_method: SharpeningMethod,
    pub unsharp_radius: f32,
    pub unsharp_amount: f32,

    // Stacking
    pub stack_files: Vec<PathBuf>,
    pub stack_method: StackingMethod,
    pub stack_align: bool,
    pub is_stacking: bool,
    pub stack_status: String,
}

impl Default for ImageStudio {
    fn default() -> Self {
        Self {
            current_image: None,
            original_image: None,
            undo_stack: Vec::new(),
            redo_stack: Vec::new(),
            stf: StfParameters::default(),
            curves: CurvesSet::default(),
            viewer: ImageViewer::default(),
            crop_state: ManualCropState::default(),
            image_id: 1,
            active_tool: StudioTool::Stretch,
            status: None,

            bg_degree: 2,
            bg_mode: ExtractionMode::Subtraction,
            scnr_amount: 1.0,
            star_red_amount: 0.5,
            star_red_radius: 1,
            unsharp_method: SharpeningMethod::Wavelet,
            unsharp_radius: 1.5,
            unsharp_amount: 1.0,

            stack_files: Vec::new(),
            stack_method: StackingMethod::SigmaClipping,
            stack_align: true,
            is_stacking: false,
            stack_status: String::new(),
        }
    }
}

impl ImageStudio {
    pub fn set_image(&mut self, img: AstroImage, source_name: &str) {
        self.original_image = Some(img.clone());
        self.stf = StfParameters::compute_auto(&img, false);
        self.undo_stack.clear();
        self.redo_stack.clear();
        self.image_id = self.image_id.wrapping_add(1);
        self.viewer.reset_view();
        self.status = Some((
            format!("✅ Avattu: {} ({} × {} px, {} kanavaa)", source_name, img.width, img.height, img.channels),
            Color32::from_rgb(0, 240, 180),
        ));
        self.current_image = Some(img);
    }

    pub fn open_file_dialog(&mut self) {
        let picked = rfd::FileDialog::new()
            .set_title("Valitse astrokuva (FITS, XISF, TIFF, PNG, JPG, BMP)")
            .add_filter("Astro & Raw Kuvat", &["fits", "fit", "fts", "xisf", "tiff", "tif", "png", "jpg", "jpeg", "bmp"])
            .add_filter("FITS Files", &["fits", "fit", "fts"])
            .add_filter("XISF Files", &["xisf"])
            .add_filter("Standard Images", &["png", "jpg", "jpeg", "tiff", "tif", "bmp"])
            .pick_file();

        if let Some(path) = picked {
            match ImageLoader::load_file(&path) {
                Ok(img) => {
                    let name = path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_else(|| "Kuvatiedosto".to_string());
                    self.set_image(img, &name);
                }
                Err(err) => {
                    self.status = Some((format!("❌ Virhe ladattaessa kuvaa: {}", err), Color32::from_rgb(255, 90, 90)));
                }
            }
        }
    }

    pub fn load_demo_image(&mut self) {
        let demo = generate_demo_nebula();
        self.set_image(demo, "M42_Orion_Demo_Nebula.fits (Esimerkkikuva)");
    }

    pub fn save_file_dialog(&mut self) {
        let Some(img) = &self.current_image else {
            self.status = Some(("Ei kuvaa tallennettavaksi!".to_string(), Color32::from_rgb(255, 180, 80)));
            return;
        };

        let picked = rfd::FileDialog::new()
            .set_title("Tallenna käsitelty kuva")
            .set_file_name("processed_image.png")
            .add_filter("PNG Image", &["png"])
            .add_filter("TIFF Image", &["tiff", "tif"])
            .add_filter("JPEG Image", &["jpg", "jpeg"])
            .add_filter("FITS File", &["fits"])
            .save_file();

        if let Some(path) = picked {
            let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("").to_lowercase();
            // If saving as standard 8-bit image, bake the current stretch
            let to_save = if ext == "fits" || ext == "fit" || ext == "fts" {
                img.clone()
            } else {
                HistogramProcessor::apply_permanent_stretch_params(img, &self.stf)
            };

            match ImageLoader::save_image(&to_save, &path) {
                Ok(_) => {
                    self.status = Some((
                        format!("💾 Tallennettu onnistuneesti: {}", path.display()),
                        Color32::from_rgb(0, 240, 180),
                    ));
                }
                Err(err) => {
                    self.status = Some((format!("❌ Tallennusvirhe: {}", err), Color32::from_rgb(255, 90, 90)));
                }
            }
        }
    }

    fn push_undo(&mut self) {
        if let Some(ref img) = self.current_image {
            if self.undo_stack.len() >= 12 {
                self.undo_stack.remove(0);
            }
            self.undo_stack.push(img.clone());
            self.redo_stack.clear();
        }
    }

    pub fn undo(&mut self) {
        if let Some(prev) = self.undo_stack.pop() {
            if let Some(cur) = self.current_image.take() {
                self.redo_stack.push(cur);
            }
            self.current_image = Some(prev);
            self.image_id = self.image_id.wrapping_add(1);
            self.status = Some(("↶ Toimenpide kumottu.".to_string(), Color32::from_rgb(200, 225, 255)));
        }
    }

    pub fn redo(&mut self) {
        if let Some(next) = self.redo_stack.pop() {
            if let Some(cur) = self.current_image.take() {
                self.undo_stack.push(cur);
            }
            self.current_image = Some(next);
            self.image_id = self.image_id.wrapping_add(1);
            self.status = Some(("↷ Toimenpide tehty uudelleen.".to_string(), Color32::from_rgb(200, 225, 255)));
        }
    }

    pub fn reset_to_original(&mut self) {
        if let Some(orig) = self.original_image.clone() {
            self.push_undo();
            self.stf = StfParameters::compute_auto(&orig, false);
            self.current_image = Some(orig);
            self.image_id = self.image_id.wrapping_add(1);
            self.status = Some(("↺ Palautettu alkuperäiseen tilaan.".to_string(), Color32::from_rgb(255, 215, 100)));
        }
    }

    pub fn apply_auto_stf(&mut self) {
        if let Some(img) = &self.current_image {
            self.stf = StfParameters::compute_auto(img, false);
            self.image_id = self.image_id.wrapping_add(1);
            self.status = Some(("⚡ Auto-STF venytys laskettu.".to_string(), Color32::from_rgb(0, 230, 255)));
        }
    }

    pub fn bake_stretch(&mut self) {
        let Some(img) = self.current_image.clone() else { return };
        self.push_undo();
        let stretched = HistogramProcessor::apply_permanent_stretch_params(&img, &self.stf);
        self.current_image = Some(stretched);
        self.stf = StfParameters::default();
        self.stf.mode = StretchMode::Linear;
        self.image_id = self.image_id.wrapping_add(1);
        self.status = Some(("✨ Venytys poltettu pysyvästi kuvadataan.".to_string(), Color32::from_rgb(0, 240, 180)));
    }

    pub fn apply_background_extraction(&mut self) {
        let Some(img) = self.current_image.clone() else { return };
        self.push_undo();
        match BackgroundExtractor::extract_with_params(&img, self.bg_degree, self.bg_mode, 3.5) {
            Ok(processed) => {
                self.current_image = Some(processed);
                if let Some(ref img_ref) = self.current_image {
                    self.stf = StfParameters::compute_auto(img_ref, false);
                }
                self.image_id = self.image_id.wrapping_add(1);
                self.status = Some(("🪄 Taustakohina ja valosaaste poistettu (ABE).".to_string(), Color32::from_rgb(0, 240, 180)));
            }
            Err(e) => {
                self.status = Some((format!("❌ Taustan poistovirhe: {}", e), Color32::from_rgb(255, 90, 90)));
            }
        }
    }

    pub fn apply_scnr(&mut self) {
        let Some(img) = self.current_image.clone() else { return };
        self.push_undo();
        match Scnr::remove_green(&img, self.scnr_amount) {
            Ok(processed) => {
                self.current_image = Some(processed);
                self.image_id = self.image_id.wrapping_add(1);
                self.status = Some(("🟢 SCNR vihreän kohinan poisto suoritettu.".to_string(), Color32::from_rgb(0, 240, 180)));
            }
            Err(e) => {
                self.status = Some((format!("❌ SCNR virhe: {}", e), Color32::from_rgb(255, 90, 90)));
            }
        }
    }

    pub fn apply_star_reduction(&mut self) {
        let Some(img) = self.current_image.clone() else { return };
        self.push_undo();
        match StarReduction::reduce_stars(&img, self.star_red_amount, self.star_red_radius, 1) {
            Ok(processed) => {
                self.current_image = Some(processed);
                self.image_id = self.image_id.wrapping_add(1);
                self.status = Some(("✨ Tähtien pienennys suoritettu.".to_string(), Color32::from_rgb(0, 240, 180)));
            }
            Err(e) => {
                self.status = Some((format!("❌ Tähtien pienennysvirhe: {}", e), Color32::from_rgb(255, 90, 90)));
            }
        }
    }

    pub fn apply_sharpening(&mut self) {
        let Some(img) = self.current_image.clone() else { return };
        self.push_undo();
        let config = SharpeningConfig {
            method: self.unsharp_method,
            usm_radius: self.unsharp_radius,
            usm_amount: self.unsharp_amount,
            ..Default::default()
        };
        match ImageSharpening::sharpen(&img, &config) {
            Ok(processed) => {
                self.current_image = Some(processed);
                self.image_id = self.image_id.wrapping_add(1);
                self.status = Some(("🔍 Terävöitys suoritettu.".to_string(), Color32::from_rgb(0, 240, 180)));
            }
            Err(e) => {
                self.status = Some((format!("❌ Terävöitysvirhe: {}", e), Color32::from_rgb(255, 90, 90)));
            }
        }
    }

    pub fn select_stacking_files(&mut self) {
        let picked = rfd::FileDialog::new()
            .set_title("Valitse pinottavat osakuvat (FITS, TIFF, PNG, RAW)")
            .add_filter("Astro Subframes", &["fits", "fit", "fts", "tiff", "tif", "png", "jpg", "jpeg", "bmp"])
            .pick_files();

        if let Some(files) = picked {
            let count = files.len();
            self.stack_files = files;
            self.status = Some((format!("Valittu {} osakuvaa pinoamiseen.", count), Color32::from_rgb(0, 230, 255)));
        }
    }

    pub fn run_stacking(&mut self) {
        if self.stack_files.len() < 2 {
            self.status = Some(("Valitse vähintään 2 osakuvaa pinoamista varten!".to_string(), Color32::from_rgb(255, 180, 80)));
            return;
        }

        self.status = Some(("⏳ Ladataan ja pinotaan osakuvia...".to_string(), Color32::from_rgb(255, 215, 80)));

        // Load images
        let mut loaded: Vec<Arc<AstroImage>> = Vec::new();
        for path in &self.stack_files {
            if let Ok(img) = ImageLoader::load_file(path) {
                loaded.push(Arc::new(img));
            }
        }

        if loaded.len() < 2 {
            self.status = Some(("Ei tarpeeksi onnistuneesti ladattuja kuvia!".to_string(), Color32::from_rgb(255, 90, 90)));
            return;
        }

        let config = StackingConfig {
            method: self.stack_method,
            align_stars: self.stack_align,
            ..Default::default()
        };

        match Stacker::stack(&loaded, &config) {
            Ok(stacked_img) => {
                let count = loaded.len();
                self.set_image(stacked_img, &format!("Master_Stack_{}_frames.fits", count));
                self.status = Some((format!("🎉 Pinoaminen valmis! {} osakuvaa yhdistetty master-kuvaksi.", count), Color32::from_rgb(0, 240, 180)));
            }
            Err(e) => {
                self.status = Some((format!("❌ Pinoamisvirhe: {}", e), Color32::from_rgb(255, 90, 90)));
            }
        }
    }

    pub fn ui(&mut self, ui: &mut Ui) {
        // If no image is loaded yet, show the high-contrast dashboard
        if self.current_image.is_none() {
            self.ui_empty_state(ui);
        } else {
            self.ui_studio_workspace(ui);
        }
    }

    fn ui_empty_state(&mut self, ui: &mut Ui) {
        ui.vertical_centered(|ui| {
            ui.add_space(35.0);
            ui.heading(
                RichText::new("📸 PhotonForge v2 • Kuvankäsittely & Pinoaminen")
                    .color(Color32::from_rgb(0, 230, 255))
                    .strong()
                    .size(24.0),
            );
            ui.add_space(8.0);
            ui.label(
                RichText::new("Ammattitason tähtivalokuvien pinoaminen, taustakohinan poisto ja histogrammin venytys.")
                    .color(Color32::from_rgb(215, 230, 250))
                    .size(14.0),
            );

            if let Some((msg, color)) = &self.status {
                ui.add_space(14.0);
                ui.label(RichText::new(msg).color(*color).strong().size(13.5));
            }

            ui.add_space(30.0);

            let frame = egui::Frame::NONE
                .fill(Color32::from_rgb(14, 20, 34))
                .stroke(Stroke::new(1.2_f32, Color32::from_rgb(45, 85, 150)))
                .corner_radius(10.0)
                .inner_margin(egui::Margin::symmetric(28, 24));

            frame.show(ui, |ui| {
                ui.set_width(540.0);
                ui.heading(RichText::new("Aloita kuvankäsittely:").color(Color32::from_rgb(80, 220, 255)).strong());
                ui.add_space(4.0);
                ui.separator();
                ui.add_space(14.0);

                // 1. Open File
                let btn_open = egui::Button::new(
                    RichText::new("📂 Avaa FITS / XISF / RAW / TIFF / PNG -kuva")
                        .color(Color32::WHITE)
                        .strong()
                        .size(15.0),
                )
                .fill(Color32::from_rgb(20, 48, 90))
                .stroke(Stroke::new(1.0_f32, Color32::from_rgb(0, 200, 255)));

                if ui.add_sized([ui.available_width(), 44.0], btn_open).clicked() {
                    self.open_file_dialog();
                }

                ui.add_space(12.0);

                // 2. Open Multi Stacking
                let btn_stack = egui::Button::new(
                    RichText::new("🥞 Automaattinen pinoaminen (Valitse useita osakuvia)")
                        .color(Color32::WHITE)
                        .strong()
                        .size(15.0),
                )
                .fill(Color32::from_rgb(32, 38, 56))
                .stroke(Stroke::new(1.0_f32, Color32::from_rgb(255, 180, 80)));

                if ui.add_sized([ui.available_width(), 44.0], btn_stack).clicked() {
                    self.select_stacking_files();
                    if !self.stack_files.is_empty() {
                        self.run_stacking();
                    }
                }

                ui.add_space(12.0);

                // 3. Demo Image
                let btn_demo = egui::Button::new(
                    RichText::new("🌌 Avaa tähtisumu-esimerkkikuva (Kokeile heti työkalua)")
                        .color(Color32::from_rgb(0, 255, 200))
                        .strong()
                        .size(14.0),
                )
                .fill(Color32::from_rgb(18, 30, 36))
                .stroke(Stroke::new(1.0_f32, Color32::from_rgb(0, 220, 160)));

                if ui.add_sized([ui.available_width(), 38.0], btn_demo).clicked() {
                    self.load_demo_image();
                }

                ui.add_space(16.0);
                ui.label(
                    RichText::new("💡 Vinkki: PhotonForge v2 tukee suoraan Seestar S50 / S30 FITS -raakakuvia sekä ZWO/DSLR-kameroiden tiedostoja automaattisella debayer-värierottelulla.")
                        .small()
                        .color(Color32::from_rgb(160, 185, 215)),
                );
            });
        });
    }

    fn ui_studio_workspace(&mut self, ui: &mut Ui) {
        // Top Toolbar
        egui::TopBottomPanel::top("studio_top_toolbar")
            .frame(egui::Frame::NONE.fill(Color32::from_rgb(14, 18, 28)).inner_margin(egui::Margin::symmetric(14, 8)))
            .show_inside(ui, |ui| {
                ui.horizontal(|ui| {
                    if ui.add(egui::Button::new(RichText::new("📂 Avaa uusi").color(Color32::WHITE).strong())).clicked() {
                        self.open_file_dialog();
                    }
                    if ui.add(egui::Button::new(RichText::new("💾 Tallenna (Save As)").color(Color32::from_rgb(0, 240, 180)).strong())).clicked() {
                        self.save_file_dialog();
                    }

                    ui.separator();

                    let has_undo = !self.undo_stack.is_empty();
                    if ui.add_enabled(has_undo, egui::Button::new(RichText::new("↶ Kumoa").color(if has_undo { Color32::WHITE } else { Color32::GRAY }))).clicked() {
                        self.undo();
                    }

                    let has_redo = !self.redo_stack.is_empty();
                    if ui.add_enabled(has_redo, egui::Button::new(RichText::new("↷ Tee uudelleen").color(if has_redo { Color32::WHITE } else { Color32::GRAY }))).clicked() {
                        self.redo();
                    }

                    if ui.add(egui::Button::new(RichText::new("↺ Palauta alkuperäinen").color(Color32::from_rgb(255, 200, 120)))).clicked() {
                        self.reset_to_original();
                    }

                    ui.separator();

                    if ui.button("1:1 (100%)").clicked() {
                        self.viewer.set_1_to_1();
                    }
                    if ui.button("Sovita näyttöön").clicked() {
                        self.viewer.reset_view();
                    }

                    ui.label("Zoom:");
                    ui.add(egui::Slider::new(&mut self.viewer.zoom, 0.05..=10.0).logarithmic(true).show_value(true));

                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if let Some((msg, color)) = &self.status {
                            ui.label(RichText::new(msg).color(*color).strong());
                        }
                    });
                });
            });

        // Split Layout: Left is Canvas, Right is Tool Panel
        egui::SidePanel::right("studio_tool_panel")
            .exact_width(380.0)
            .frame(egui::Frame::NONE.fill(Color32::from_rgb(12, 16, 26)).inner_margin(egui::Margin::symmetric(14, 12)))
            .show_inside(ui, |ui| {
                self.ui_tool_panel(ui);
            });

        // Center: Interactive Image Viewer Canvas
        egui::CentralPanel::default()
            .frame(egui::Frame::NONE.fill(Color32::from_rgb(8, 10, 16)))
            .show_inside(ui, |ui| {
                let img_ref = self.current_image.as_ref();
                let (probe, crop_action) = self.viewer.show(
                    ui,
                    img_ref,
                    &self.stf,
                    self.image_id,
                    Some(&self.curves),
                    Some(&mut self.crop_state),
                    None,
                );

                match crop_action {
                    CropAction::Apply => {
                        if let Some(img) = &self.current_image {
                            let (px_x, px_y, px_w, px_h) = self.crop_state.pixel_rect(img.width, img.height);
                            if px_w > 8 && px_h > 8 {
                                if let Ok(cropped) = img.crop(px_x, px_y, px_w, px_h) {
                                    self.push_undo();
                                    self.current_image = Some(cropped);
                                    self.crop_state.is_active = false;
                                    self.image_id = self.image_id.wrapping_add(1);
                                    self.viewer.reset_view();
                                    self.status = Some((format!("✂️ Rajattu kokoon {} × {} px", px_w, px_h), Color32::from_rgb(0, 240, 180)));
                                }
                            }
                        }
                    }
                    CropAction::Cancel => {
                        self.crop_state.is_active = false;
                    }
                    CropAction::Reset => {
                        self.crop_state.reset_to_full();
                    }
                    CropAction::None => {}
                }

                // Pixel Probe floating bar at bottom of canvas
                if let Some((px, py, vals)) = probe {
                    let probe_txt = if vals.len() >= 3 {
                        format!("📍 X: {}, Y: {} | R: {:.3}, G: {:.3}, B: {:.3} | ADU: {:.0}", px, py, vals[0], vals[1], vals[2], vals[0] * 65535.0)
                    } else if !vals.is_empty() {
                        format!("📍 X: {}, Y: {} | M: {:.3} | ADU: {:.0}", px, py, vals[0], vals[0] * 65535.0)
                    } else {
                        String::new()
                    };

                    if !probe_txt.is_empty() {
                        egui::Area::new(egui::Id::new("probe_area"))
                            .anchor(egui::Align2::LEFT_BOTTOM, Vec2::new(16.0, -16.0))
                            .show(ui.ctx(), |ui| {
                                egui::Frame::NONE
                                    .fill(Color32::from_rgba_unmultiplied(10, 14, 22, 230))
                                    .corner_radius(6.0)
                                    .inner_margin(egui::Margin::symmetric(10, 6))
                                    .show(ui, |ui| {
                                        ui.label(RichText::new(probe_txt).monospace().color(Color32::from_rgb(0, 240, 255)).size(12.0));
                                    });
                            });
                    }
                }
            });
    }

    fn ui_tool_panel(&mut self, ui: &mut Ui) {
        ui.heading(RichText::new("🛠️ Käsittelytyökalut").color(Color32::from_rgb(0, 230, 255)).strong().size(18.0));
        ui.add_space(4.0);

        // Tool Selector Tabs
        ui.horizontal_wrapped(|ui| {
            let mut tab_btn = |ui: &mut Ui, label: &str, tool: StudioTool| {
                let is_sel = self.active_tool == tool;
                let col = if is_sel { Color32::from_rgb(0, 240, 255) } else { Color32::from_rgb(200, 220, 245) };
                let bg = if is_sel { Color32::from_rgba_unmultiplied(0, 200, 255, 30) } else { Color32::TRANSPARENT };
                let stroke = if is_sel { Stroke::new(1.2_f32, Color32::from_rgb(0, 230, 255)) } else { Stroke::NONE };
                if ui.add(egui::Button::new(RichText::new(label).color(col).strong().size(12.0)).fill(bg).stroke(stroke)).clicked() {
                    self.active_tool = tool;
                }
            };

            tab_btn(ui, "✨ Venytys", StudioTool::Stretch);
            tab_btn(ui, "🪄 Tausta", StudioTool::Background);
            tab_btn(ui, "🟢 Kohina", StudioTool::Noise);
            tab_btn(ui, "⭐ Tähdet", StudioTool::StarsSharp);
            tab_btn(ui, "🥞 Pinoa", StudioTool::Stacking);
            tab_btn(ui, "ℹ️ Info", StudioTool::Metadata);
        });

        ui.add_space(6.0);
        ui.separator();
        ui.add_space(8.0);

        egui::ScrollArea::vertical().show(ui, |ui| match self.active_tool {
            StudioTool::Stretch => self.ui_tool_stretch(ui),
            StudioTool::Background => self.ui_tool_background(ui),
            StudioTool::Noise => self.ui_tool_noise(ui),
            StudioTool::StarsSharp => self.ui_tool_stars_sharp(ui),
            StudioTool::Stacking => self.ui_tool_stacking(ui),
            StudioTool::Metadata => self.ui_tool_metadata(ui),
        });
    }

    fn ui_tool_stretch(&mut self, ui: &mut Ui) {
        ui.heading(RichText::new("✨ Histogrammin venytys").color(Color32::from_rgb(80, 220, 255)).strong().size(15.0));
        ui.label(RichText::new("Tuo pimeistä raakakuvista esiin sumujen värit ja yksityiskohdat.").small().color(Color32::from_rgb(180, 205, 235)));
        ui.add_space(10.0);

        // Fast Action Buttons
        ui.horizontal(|ui| {
            if ui.add(egui::Button::new(RichText::new("⚡ Auto-STF").strong()).fill(Color32::from_rgb(20, 50, 90))).clicked() {
                self.apply_auto_stf();
            }
            if ui.add(egui::Button::new(RichText::new("🌈 Arcsinh").strong()).fill(Color32::from_rgb(40, 30, 60))).clicked() {
                self.stf.mode = StretchMode::Arcsinh;
                self.stf.enabled = true;
                self.image_id = self.image_id.wrapping_add(1);
            }
            if ui.add(egui::Button::new(RichText::new("🟢 Lineaarinen").strong())).clicked() {
                self.stf.set_linear();
                self.image_id = self.image_id.wrapping_add(1);
            }
        });

        ui.add_space(12.0);
        ui.separator();
        ui.add_space(8.0);

        // Stretch Mode Selector
        ui.horizontal(|ui| {
            ui.label("Venytystapa:");
            egui::ComboBox::from_id_salt("stretch_mode_cb")
                .selected_text(self.stf.mode.display_name())
                .show_ui(ui, |ui| {
                    for m in StretchMode::all() {
                        if ui.selectable_value(&mut self.stf.mode, *m, m.display_name()).clicked() {
                            self.stf.enabled = true;
                            self.image_id = self.image_id.wrapping_add(1);
                        }
                    }
                });
        });

        ui.add_space(12.0);

        match self.stf.mode {
            StretchMode::AutoStf | StretchMode::ManualMtf => {
                ui.checkbox(&mut self.stf.linked_channels, "Linkitä värikanavat (Linked)");
                ui.add_space(8.0);

                // Master / Red channel
                let ch_label = if self.stf.linked_channels { "Kaikki kanavat (RGB)" } else { "Punainen (R)" };
                ui.strong(ch_label);
                ui.horizontal(|ui| {
                    ui.label("Varjot:");
                    if ui.add(egui::Slider::new(&mut self.stf.channels[0].shadows, 0.0..=0.3).show_value(true)).changed() {
                        if self.stf.linked_channels {
                            let s = self.stf.channels[0].shadows;
                            self.stf.channels[1].shadows = s;
                            self.stf.channels[2].shadows = s;
                        }
                        self.image_id = self.image_id.wrapping_add(1);
                    }
                });
                ui.horizontal(|ui| {
                    ui.label("Keskisävyt:");
                    if ui.add(egui::Slider::new(&mut self.stf.channels[0].midtones, 0.01..=0.99).show_value(true)).changed() {
                        if self.stf.linked_channels {
                            let m = self.stf.channels[0].midtones;
                            self.stf.channels[1].midtones = m;
                            self.stf.channels[2].midtones = m;
                        }
                        self.image_id = self.image_id.wrapping_add(1);
                    }
                });
                ui.horizontal(|ui| {
                    ui.label("Valot:");
                    if ui.add(egui::Slider::new(&mut self.stf.channels[0].highlights, 0.7..=1.0).show_value(true)).changed() {
                        if self.stf.linked_channels {
                            let h = self.stf.channels[0].highlights;
                            self.stf.channels[1].highlights = h;
                            self.stf.channels[2].highlights = h;
                        }
                        self.image_id = self.image_id.wrapping_add(1);
                    }
                });

                if !self.stf.linked_channels {
                    ui.add_space(8.0);
                    ui.strong("Vihreä (G)");
                    ui.horizontal(|ui| {
                        ui.label("Keskisävyt:");
                        if ui.add(egui::Slider::new(&mut self.stf.channels[1].midtones, 0.01..=0.99).show_value(true)).changed() {
                            self.image_id = self.image_id.wrapping_add(1);
                        }
                    });
                    ui.add_space(8.0);
                    ui.strong("Sininen (B)");
                    ui.horizontal(|ui| {
                        ui.label("Keskisävyt:");
                        if ui.add(egui::Slider::new(&mut self.stf.channels[2].midtones, 0.01..=0.99).show_value(true)).changed() {
                            self.image_id = self.image_id.wrapping_add(1);
                        }
                    });
                }
            }
            StretchMode::Arcsinh => {
                ui.horizontal(|ui| {
                    ui.label("Venytyskerroin (Stretch):");
                    if ui.add(egui::Slider::new(&mut self.stf.arcsinh_stretch, 1.0..=800.0).logarithmic(true).show_value(true)).changed() {
                        self.image_id = self.image_id.wrapping_add(1);
                    }
                });
                ui.horizontal(|ui| {
                    ui.label("Musta piste (Black point):");
                    if ui.add(egui::Slider::new(&mut self.stf.arcsinh_black, 0.0..=0.15).show_value(true)).changed() {
                        self.image_id = self.image_id.wrapping_add(1);
                    }
                });
            }
            _ => {}
        }

        ui.add_space(18.0);
        let btn_bake = egui::Button::new(
            RichText::new("💾 Polta venytys pysyvästi pikseleihin (Bake Stretch)")
                .color(Color32::from_rgb(0, 240, 180))
                .strong(),
        )
        .fill(Color32::from_rgb(18, 40, 36));

        if ui.add_sized([ui.available_width(), 34.0], btn_bake).clicked() {
            self.bake_stretch();
        }
    }

    fn ui_tool_background(&mut self, ui: &mut Ui) {
        ui.heading(RichText::new("🪄 Taustan tasoitus (ABE)").color(Color32::from_rgb(80, 220, 255)).strong().size(15.0));
        ui.label(RichText::new("Poistaa automaattisesti kaupungin valosaastegradientit ja kuun heijastukset.").small().color(Color32::from_rgb(180, 205, 235)));
        ui.add_space(12.0);

        ui.horizontal(|ui| {
            ui.label("Polynomin aste (Degree):");
            ui.selectable_value(&mut self.bg_degree, 1, "1 (Lineaarinen)");
            ui.selectable_value(&mut self.bg_degree, 2, "2 (Kaareva)");
            ui.selectable_value(&mut self.bg_degree, 3, "3 (Kompleksi)");
        });

        ui.add_space(8.0);
        ui.horizontal(|ui| {
            ui.label("Poistotapa:");
            ui.selectable_value(&mut self.bg_mode, ExtractionMode::Subtraction, "Vähennys (Valosaaste)");
            ui.selectable_value(&mut self.bg_mode, ExtractionMode::Division, "Jakolasku (Vinjetointi)");
        });

        ui.add_space(18.0);
        let btn = egui::Button::new(
            RichText::new("🪄 Suorita taustan tasoitus ja valosaasteen poisto")
                .color(Color32::WHITE)
                .strong(),
        )
        .fill(Color32::from_rgb(25, 55, 95));

        if ui.add_sized([ui.available_width(), 36.0], btn).clicked() {
            self.apply_background_extraction();
        }
    }

    fn ui_tool_noise(&mut self, ui: &mut Ui) {
        ui.heading(RichText::new("🟢 SCNR Vihreän kohinan poisto").color(Color32::from_rgb(80, 220, 255)).strong().size(15.0));
        ui.label(RichText::new("Astrokuvissa digitaaliset sensorit tallentavat usein ylimääräistä vihreää sävyä. SCNR neutraloi vihreän huntun luonnollisen neutraaliksi.").small().color(Color32::from_rgb(180, 205, 235)));
        ui.add_space(12.0);

        ui.horizontal(|ui| {
            ui.label("Poiston voimakkuus:");
            ui.add(egui::Slider::new(&mut self.scnr_amount, 0.0..=1.0).show_value(true));
        });

        ui.add_space(16.0);
        let btn = egui::Button::new(
            RichText::new("🟢 Poista vihreä huntu (Suorita SCNR)")
                .color(Color32::from_rgb(100, 255, 160))
                .strong(),
        )
        .fill(Color32::from_rgb(20, 48, 36));

        if ui.add_sized([ui.available_width(), 36.0], btn).clicked() {
            self.apply_scnr();
        }
    }

    fn ui_tool_stars_sharp(&mut self, ui: &mut Ui) {
        ui.heading(RichText::new("✨ Tähtien pienennys").color(Color32::from_rgb(80, 220, 255)).strong().size(15.0));
        ui.label(RichText::new("Kutistaa ylisuuria tähtien halokehiä niin, että taustan sumut ja galaksit nousevat upeasti esille.").small().color(Color32::from_rgb(180, 205, 235)));
        ui.add_space(10.0);

        ui.horizontal(|ui| {
            ui.label("Voimakkuus:");
            ui.add(egui::Slider::new(&mut self.star_red_amount, 0.05..=1.0).show_value(true));
        });

        ui.horizontal(|ui| {
            ui.label("Tähtien säde:");
            ui.selectable_value(&mut self.star_red_radius, 1, "Pienet");
            ui.selectable_value(&mut self.star_red_radius, 2, "Keskikokoiset");
            ui.selectable_value(&mut self.star_red_radius, 3, "Suuret");
        });

        ui.add_space(10.0);
        if ui.add_sized([ui.available_width(), 32.0], egui::Button::new(RichText::new("✨ Pienennä tähtiä").strong())).clicked() {
            self.apply_star_reduction();
        }

        ui.add_space(20.0);
        ui.separator();
        ui.add_space(8.0);

        ui.heading(RichText::new("🔍 Yksityiskohtien terävöitys").color(Color32::from_rgb(80, 220, 255)).strong().size(15.0));
        ui.label(RichText::new("Korostaa sumujen ja galaksien tomukaistoja ja hienoja rakenteita.").small().color(Color32::from_rgb(180, 205, 235)));
        ui.add_space(10.0);

        ui.horizontal(|ui| {
            ui.label("Menetelmä:");
            ui.selectable_value(&mut self.unsharp_method, SharpeningMethod::Wavelet, "A Trous Wavelet");
            ui.selectable_value(&mut self.unsharp_method, SharpeningMethod::UnsharpMask, "Unsharp Mask");
        });

        ui.horizontal(|ui| {
            ui.label("Voimakkuus:");
            ui.add(egui::Slider::new(&mut self.unsharp_amount, 0.2..=3.0).show_value(true));
        });

        ui.add_space(10.0);
        if ui.add_sized([ui.available_width(), 32.0], egui::Button::new(RichText::new("🔍 Suorita terävöitys").strong())).clicked() {
            self.apply_sharpening();
        }
    }

    fn ui_tool_stacking(&mut self, ui: &mut Ui) {
        ui.heading(RichText::new("🥞 Monikuva-pinoaminen (Stacking)").color(Color32::from_rgb(80, 220, 255)).strong().size(15.0));
        ui.label(RichText::new("Yhdistää useita osakuvia kohinan vaimentamiseksi ja signaali-kohinasuhteen (SNR) maksimoimiseksi.").small().color(Color32::from_rgb(180, 205, 235)));
        ui.add_space(12.0);

        if ui.add_sized([ui.available_width(), 34.0], egui::Button::new(RichText::new("📂 Valitse osakuvat (Light frames)").color(Color32::WHITE).strong())).clicked() {
            self.select_stacking_files();
        }

        ui.add_space(8.0);
        ui.label(RichText::new(format!("Valittuna: {} kpl tiedostoja", self.stack_files.len())).color(Color32::from_rgb(0, 230, 255)).strong());

        ui.add_space(10.0);
        ui.horizontal(|ui| {
            ui.label("Pinoamistapa:");
            ui.selectable_value(&mut self.stack_method, StackingMethod::SigmaClipping, "Sigma-Clipping (Paras)");
            ui.selectable_value(&mut self.stack_method, StackingMethod::Median, "Mediaani");
            ui.selectable_value(&mut self.stack_method, StackingMethod::Average, "Keskiarvo");
        });

        ui.checkbox(&mut self.stack_align, "Kohdista tähdet automaattisesti (Star Alignment)");

        ui.add_space(16.0);
        let btn = egui::Button::new(
            RichText::new("🚀 Pinoa osakuvat master-kuvaksi")
                .color(Color32::from_rgb(0, 255, 180))
                .strong(),
        )
        .fill(Color32::from_rgb(18, 48, 42));

        if ui.add_sized([ui.available_width(), 38.0], btn).clicked() {
            self.run_stacking();
        }
    }

    fn ui_tool_metadata(&mut self, ui: &mut Ui) {
        ui.heading(RichText::new("ℹ️ Kuvan tekniset tiedot").color(Color32::from_rgb(80, 220, 255)).strong().size(15.0));
        ui.add_space(8.0);

        let Some(img) = &self.current_image else {
            ui.label("Ei kuvaa ladattuna.");
            return;
        };

        let meta = &img.metadata;
        let (min_v, max_v) = img.min_max();

        egui::Grid::new("meta_grid").num_columns(2).spacing([12.0, 8.0]).show(ui, |ui| {
            ui.label("Tiedosto:");
            ui.label(RichText::new(&meta.file_name).color(Color32::WHITE).strong());
            ui.end_row();

            ui.label("Resoluutio:");
            ui.label(format!("{} × {} px ({:.2} MP)", img.width, img.height, (img.width * img.height) as f32 / 1_000_000.0));
            ui.end_row();

            ui.label("Kanavat:");
            ui.label(if img.channels == 3 { "3 (Väri RGB)" } else { "1 (Monokromi)" });
            ui.end_row();

            if let Some(target) = &meta.target {
                ui.label("Kohde:");
                ui.label(RichText::new(target).color(Color32::from_rgb(0, 230, 255)));
                ui.end_row();
            }

            if let Some(scope) = &meta.telescope {
                ui.label("Kaukoputki:");
                ui.label(scope);
                ui.end_row();
            }

            if let Some(exp) = meta.exposure_time {
                ui.label("Valotusaika:");
                ui.label(format!("{:.1} s", exp));
                ui.end_row();
            }

            if let Some(gain) = meta.gain {
                ui.label("Gain:");
                ui.label(format!("{:.0}", gain));
                ui.end_row();
            }

            ui.label("Pikseli Min / Max:");
            ui.label(format!("{:.4} .. {:.4}", min_v, max_v));
            ui.end_row();
        });
    }
}

/// Generates a realistic synthetic deep-sky nebula with stars for instant testing
fn generate_demo_nebula() -> AstroImage {
    let width = 1280;
    let height = 800;
    let mut data = vec![0.0f32; width * height * 3];

    let cx = width as f32 * 0.52;
    let cy = height as f32 * 0.48;

    for y in 0..height {
        let dy = (y as f32 - cy) / (height as f32 * 0.35);
        for x in 0..width {
            let dx = (x as f32 - cx) / (width as f32 * 0.35);
            let dist_sq = dx * dx + dy * dy;

            let core_glow = (-dist_sq * 1.5).exp() * 0.45;
            let arm1 = (-(dx * 1.5 - dy * 0.8).powi(2) * 2.0 - (dy * 1.2 + dx * 0.5).powi(2) * 3.0).exp() * 0.30;
            let arm2 = (-(dx * 0.8 + dy * 1.4).powi(2) * 2.5 - (dy * 0.7 - dx * 1.1).powi(2) * 2.0).exp() * 0.25;
            let neb = core_glow + arm1 + arm2;

            let idx = (y * width + x) * 3;
            data[idx] = (0.015 + neb * 0.85 + (x as f32 * 0.000008)).clamp(0.0, 1.0);
            data[idx + 1] = (0.012 + neb * 0.45 + core_glow * 0.25).clamp(0.0, 1.0);
            data[idx + 2] = (0.018 + neb * 0.55 + core_glow * 0.35).clamp(0.0, 1.0);
        }
    }

    // Add 160 stars with realistic point-spread functions
    let mut seed: u64 = 133742;
    let mut rand = || {
        seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1);
        ((seed >> 33) as f32) / ((1u32 << 31) as f32)
    };

    for _ in 0..160 {
        let sx = (rand() * (width - 20) as f32 + 10.0) as usize;
        let sy = (rand() * (height - 20) as f32 + 10.0) as usize;
        let brightness = rand().powf(3.0) * 0.95 + 0.05;
        let star_r = rand() * 0.3 + 0.7;
        let star_b = rand() * 0.4 + 0.6;

        for oy in 0..3 {
            for ox in 0..3 {
                let px = sx + ox - 1;
                let py = sy + oy - 1;
                if px < width && py < height {
                    let falloff = if ox == 1 && oy == 1 { 1.0 } else { 0.35 };
                    let p_idx = (py * width + px) * 3;
                    data[p_idx] = (data[p_idx] + brightness * falloff * star_r).min(1.0);
                    data[p_idx + 1] = (data[p_idx + 1] + brightness * falloff * 0.85).min(1.0);
                    data[p_idx + 2] = (data[p_idx + 2] + brightness * falloff * star_b).min(1.0);
                }
            }
        }
    }

    AstroImage {
        width,
        height,
        channels: 3,
        data,
        metadata: crate::core::image::ImageMetadata {
            file_name: "M42_Orion_Demo_Nebula.fits".to_string(),
            target: Some("M42 Great Orion Nebula (Demo)".to_string()),
            telescope: Some("ZWO Seestar S50".to_string()),
            exposure_time: Some(600.0),
            gain: Some(80.0),
            ..Default::default()
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_image_studio_full_pipeline() {
        let mut studio = ImageStudio::default();
        assert!(studio.current_image.is_none());

        // 1. Load Demo Image
        studio.load_demo_image();
        assert!(studio.current_image.is_some());
        let img = studio.current_image.as_ref().unwrap();
        assert_eq!(img.width, 1280);
        assert_eq!(img.height, 800);
        assert_eq!(img.channels, 3);

        // 2. Auto STF
        studio.apply_auto_stf();
        assert!(studio.stf.enabled);

        // 3. ABE Background Extraction
        studio.apply_background_extraction();
        assert_eq!(studio.undo_stack.len(), 1);

        // 4. SCNR Green Removal
        studio.apply_scnr();
        assert_eq!(studio.undo_stack.len(), 2);

        // 5. Star Reduction
        studio.apply_star_reduction();
        assert_eq!(studio.undo_stack.len(), 3);

        // 6. Sharpening
        studio.apply_sharpening();
        assert_eq!(studio.undo_stack.len(), 4);

        // 7. Undo
        studio.undo();
        assert_eq!(studio.undo_stack.len(), 3);

        // 8. Reset to original
        studio.reset_to_original();
        let cur = studio.current_image.as_ref().unwrap();
        assert_eq!(cur.width, 1280);
    }
}
