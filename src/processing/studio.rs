use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use egui::{Color32, RichText, Stroke, Ui, Vec2};

use crate::core::image::AstroImage;
use crate::core::loader::ImageLoader;
use crate::processing::background::{BackgroundExtractor, ExtractionMode};
use crate::processing::canvas::{CropAction, ImageViewer, ManualCropState};
use crate::processing::curves::CurvesSet;
use crate::processing::histogram::HistogramProcessor;
use crate::processing::scnr::Scnr;
use crate::processing::sharpening::{ImageSharpening, SharpeningConfig, SharpeningMethod};
use crate::processing::stacking::{Stacker, StackingConfig, StackingMethod, StackingProgress};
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

#[derive(Clone, Debug)]
pub struct LoadProgress {
    pub current: usize,
    pub total: usize,
    pub filename: String,
    pub fraction: f32,
}

#[derive(Clone)]
pub struct AppStateSnapshot {
    pub description: String,
    pub images: Vec<Arc<AstroImage>>,
    pub active_image_index: usize,
    pub stf: StfParameters,
}

pub struct ImageStudio {
    pub images: Vec<Arc<AstroImage>>,
    pub active_image_index: usize,
    pub original_image: Option<AstroImage>,
    pub undo_stack: Vec<AppStateSnapshot>,
    pub redo_stack: Vec<AppStateSnapshot>,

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

    // Async image loading
    pub is_loading_files: bool,
    pub load_progress: Arc<Mutex<Option<LoadProgress>>>,
    pub load_cancel: Arc<AtomicBool>,
    pub load_rx: Option<std::sync::mpsc::Receiver<Result<Vec<AstroImage>, String>>>,

    // Stacking
    pub is_stacking: bool,
    pub stacking_config: StackingConfig,
    pub stacking_progress: Arc<Mutex<Option<StackingProgress>>>,
    pub stacking_cancel: Arc<AtomicBool>,
    pub stacking_rx: Option<std::sync::mpsc::Receiver<(Result<AstroImage, String>, Duration)>>,
    pub selected_stack_filter: Option<String>,
}

impl Default for ImageStudio {
    fn default() -> Self {
        Self {
            images: Vec::new(),
            active_image_index: 0,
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

            is_loading_files: false,
            load_progress: Arc::new(Mutex::new(None)),
            load_cancel: Arc::new(AtomicBool::new(false)),
            load_rx: None,

            is_stacking: false,
            stacking_config: StackingConfig {
                method: StackingMethod::SigmaClipping,
                sigma_low: 2.5,
                sigma_high: 3.0,
                align_stars: true,
                normalize_background: true,
                auto_crop_borders: true,
                auto_stretch_after_stack: true,
                ..Default::default()
            },
            stacking_progress: Arc::new(Mutex::new(None)),
            stacking_cancel: Arc::new(AtomicBool::new(false)),
            stacking_rx: None,
            selected_stack_filter: None,
        }
    }
}

impl ImageStudio {
    pub fn active_image(&self) -> Option<&AstroImage> {
        self.images.get(self.active_image_index).map(|arc| arc.as_ref())
    }

    pub fn set_image(&mut self, mut img: AstroImage, source_name: &str) {
        if !source_name.is_empty() {
            img.metadata.file_name = source_name.to_string();
        }
        self.original_image = Some(img.clone());
        self.stf = StfParameters::compute_auto(&img, false);
        self.push_undo("Avaa kuva");
        self.images.clear();
        self.images.push(Arc::new(img));
        self.active_image_index = 0;
        self.image_id = self.image_id.wrapping_add(1);
        self.viewer.reset_view();
        if let Some(cur) = self.active_image() {
            self.status = Some((
                format!("✅ Avattu: {} ({} × {} px, {} kanavaa)", cur.metadata.file_name, cur.width, cur.height, cur.channels),
                Color32::from_rgb(0, 240, 180),
            ));
        }
    }

    pub fn add_images(&mut self, new_imgs: Vec<AstroImage>) {
        if new_imgs.is_empty() {
            return;
        }
        self.push_undo("Lisää kuvia");
        let count = new_imgs.len();
        for img in new_imgs {
            self.images.push(Arc::new(img));
        }
        self.active_image_index = self.images.len() - 1;
        self.image_id = self.image_id.wrapping_add(1);
        if let Some(img_arc) = self.images.get(self.active_image_index).cloned() {
            self.original_image = Some((*img_arc).clone());
            self.stf = StfParameters::compute_auto(&img_arc, false);
        }
        self.viewer.reset_view();
        self.status = Some((
            format!("✅ Tuotu {} kuvaa (yhteensä {} työtilassa).", count, self.images.len()),
            Color32::from_rgb(0, 240, 180),
        ));
    }

    pub fn select_image(&mut self, idx: usize) {
        if idx < self.images.len() && idx != self.active_image_index {
            self.active_image_index = idx;
            self.image_id = self.image_id.wrapping_add(1);
            if let Some(img_arc) = self.images.get(self.active_image_index).cloned() {
                self.original_image = Some((*img_arc).clone());
                if self.stf.mode == StretchMode::AutoStf || self.stf.enabled {
                    self.stf = StfParameters::compute_auto(&img_arc, false);
                }
            }
        }
    }

    pub fn remove_image(&mut self, idx: usize) {
        if idx < self.images.len() {
            self.push_undo("Poista kuva");
            self.images.remove(idx);
            if self.active_image_index >= self.images.len() && !self.images.is_empty() {
                self.active_image_index = self.images.len() - 1;
            }
            self.image_id = self.image_id.wrapping_add(1);
            if let Some(img) = self.active_image() {
                self.stf = StfParameters::compute_auto(img, false);
            }
        }
    }

    pub fn clear_all_images(&mut self) {
        if !self.images.is_empty() {
            self.push_undo("Tyhjennä kuvat");
            self.images.clear();
            self.active_image_index = 0;
            self.original_image = None;
            self.image_id = self.image_id.wrapping_add(1);
            self.status = Some(("🗑 Kuvalista tyhjennetty.".to_string(), Color32::from_rgb(200, 220, 250)));
        }
    }

    pub fn replace_active_image(&mut self, new_img: AstroImage) {
        if self.active_image_index < self.images.len() {
            self.images[self.active_image_index] = Arc::new(new_img);
        } else {
            self.images.push(Arc::new(new_img));
            self.active_image_index = self.images.len() - 1;
        }
        self.image_id = self.image_id.wrapping_add(1);
    }

    pub fn open_files_dialog(&mut self) {
        if self.is_loading_files {
            return;
        }

        let picked = rfd::FileDialog::new()
            .set_title("Valitse astrokuvat (FITS, XISF, TIFF, PNG, RAW)")
            .add_filter("Astro Images (FITS, XISF, TIFF, PNG, JPG)", &["fits", "fit", "fts", "xisf", "tiff", "tif", "png", "jpg", "jpeg", "bmp"])
            .add_filter("FITS Files (.fits, .fit)", &["fits", "fit", "fts"])
            .add_filter("PixInsight XISF (.xisf)", &["xisf"])
            .add_filter("TIFF & Standard Images", &["tiff", "tif", "png", "jpg", "jpeg", "bmp"])
            .pick_files();

        if let Some(paths) = picked {
            self.start_loading_files(paths);
        }
    }

    pub fn start_loading_files(&mut self, raw_paths: Vec<PathBuf>) {
        if raw_paths.is_empty() || self.is_loading_files {
            return;
        }

        let paths = expand_image_paths(raw_paths);
        if paths.is_empty() {
            self.status = Some(("Valituista tiedostoista ei löytynyt tuettuja kuvatiedostoja.".to_string(), Color32::from_rgb(255, 180, 80)));
            return;
        }

        self.is_loading_files = true;
        self.load_cancel.store(false, Ordering::SeqCst);
        let cancel = Arc::clone(&self.load_cancel);
        let progress_arc = Arc::clone(&self.load_progress);
        *progress_arc.lock().unwrap() = Some(LoadProgress {
            current: 0,
            total: paths.len(),
            filename: "Valmistellaan tiedostoja...".to_string(),
            fraction: 0.0,
        });

        let (tx, rx) = std::sync::mpsc::channel();
        self.load_rx = Some(rx);

        let total = paths.len();
        std::thread::spawn(move || {
            use rayon::prelude::*;

            let counter = Arc::new(AtomicUsize::new(0));
            let results = Arc::new(Mutex::new(Vec::with_capacity(total)));

            paths.par_iter().for_each(|p| {
                if cancel.load(Ordering::Relaxed) {
                    return;
                }

                let file_name = p.file_name().unwrap_or_default().to_string_lossy().to_string();

                match ImageLoader::load_file(p) {
                    Ok(img) => {
                        let mut lock = results.lock().unwrap();
                        lock.push(img);
                    }
                    Err(e) => {
                        eprintln!("Virhe ladattaessa {}: {}", p.display(), e);
                    }
                }

                let done = counter.fetch_add(1, Ordering::SeqCst) + 1;
                let frac = (done as f32 / total as f32).clamp(0.0, 1.0);
                if let Ok(mut prog) = progress_arc.lock() {
                    *prog = Some(LoadProgress {
                        current: done,
                        total,
                        filename: file_name,
                        fraction: frac,
                    });
                }
            });

            if cancel.load(Ordering::SeqCst) {
                let _ = tx.send(Err("Kuvien lataus peruutettiin käyttäjän toimesta.".to_string()));
                return;
            }

            let mut loaded = match Arc::try_unwrap(results) {
                Ok(mutex) => mutex.into_inner().unwrap(),
                Err(arc) => arc.lock().unwrap().clone(),
            };

            loaded.sort_by(|a, b| a.metadata.file_path.cmp(&b.metadata.file_path));

            let _ = tx.send(Ok(loaded));
        });
    }

    pub fn load_demo_image(&mut self) {
        let demo = generate_demo_nebula();
        self.set_image(demo, "M42_Orion_Demo_Nebula.fits (Esimerkkikuva)");
    }

    pub fn save_file_dialog(&mut self) {
        let Some(img) = self.active_image().cloned() else {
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
                img
            } else {
                HistogramProcessor::apply_permanent_stretch_params(&img, &self.stf)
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

    pub fn push_undo(&mut self, desc: &str) {
        let snapshot = AppStateSnapshot {
            description: desc.to_string(),
            images: self.images.clone(),
            active_image_index: self.active_image_index,
            stf: self.stf.clone(),
        };
        if self.undo_stack.len() >= 20 {
            self.undo_stack.remove(0);
        }
        self.undo_stack.push(snapshot);
        self.redo_stack.clear();
    }

    pub fn undo(&mut self) {
        if let Some(prev) = self.undo_stack.pop() {
            let current = AppStateSnapshot {
                description: prev.description.clone(),
                images: self.images.clone(),
                active_image_index: self.active_image_index,
                stf: self.stf.clone(),
            };
            self.redo_stack.push(current);
            self.images = prev.images;
            self.active_image_index = prev.active_image_index.min(self.images.len().saturating_sub(1));
            self.stf = prev.stf;
            self.image_id = self.image_id.wrapping_add(1);
            self.status = Some((format!("↶ Kumottu: {}", prev.description), Color32::from_rgb(200, 225, 255)));
        }
    }

    pub fn redo(&mut self) {
        if let Some(next) = self.redo_stack.pop() {
            let current = AppStateSnapshot {
                description: next.description.clone(),
                images: self.images.clone(),
                active_image_index: self.active_image_index,
                stf: self.stf.clone(),
            };
            self.undo_stack.push(current);
            self.images = next.images;
            self.active_image_index = next.active_image_index.min(self.images.len().saturating_sub(1));
            self.stf = next.stf;
            self.image_id = self.image_id.wrapping_add(1);
            self.status = Some((format!("↷ Tehty uudelleen: {}", next.description), Color32::from_rgb(200, 225, 255)));
        }
    }

    pub fn reset_to_original(&mut self) {
        if let Some(orig) = self.original_image.clone() {
            self.push_undo("Palauta alkuperäinen");
            self.replace_active_image(orig.clone());
            self.stf = StfParameters::compute_auto(&orig, false);
            self.image_id = self.image_id.wrapping_add(1);
            self.status = Some(("↺ Palautettu alkuperäiseen tilaan.".to_string(), Color32::from_rgb(255, 215, 100)));
        }
    }

    pub fn apply_auto_stf(&mut self) {
        if let Some(img) = self.active_image() {
            self.stf = StfParameters::compute_auto(img, false);
            self.image_id = self.image_id.wrapping_add(1);
            self.status = Some(("⚡ Auto-STF venytys laskettu.".to_string(), Color32::from_rgb(0, 230, 255)));
        }
    }

    pub fn bake_stretch(&mut self) {
        let Some(img) = self.active_image().cloned() else { return };
        self.push_undo("Polta venytys pysyväksi");
        let stretched = HistogramProcessor::apply_permanent_stretch_params(&img, &self.stf);
        self.replace_active_image(stretched);
        self.stf = StfParameters::default();
        self.stf.mode = StretchMode::Linear;
        self.image_id = self.image_id.wrapping_add(1);
        self.status = Some(("✨ Venytys poltettu pysyvästi kuvadataan.".to_string(), Color32::from_rgb(0, 240, 180)));
    }

    pub fn apply_background_extraction(&mut self) {
        let Some(img) = self.active_image().cloned() else { return };
        self.push_undo("Taustakohinan poisto (ABE)");
        match BackgroundExtractor::extract_with_params(&img, self.bg_degree, self.bg_mode, 3.5) {
            Ok(processed) => {
                self.replace_active_image(processed);
                if let Some(img_ref) = self.active_image() {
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
        let Some(img) = self.active_image().cloned() else { return };
        self.push_undo("SCNR vihreän kohinan poisto");
        match Scnr::remove_green(&img, self.scnr_amount) {
            Ok(processed) => {
                self.replace_active_image(processed);
                self.image_id = self.image_id.wrapping_add(1);
                self.status = Some(("🟢 SCNR vihreän kohinan poisto suoritettu.".to_string(), Color32::from_rgb(0, 240, 180)));
            }
            Err(e) => {
                self.status = Some((format!("❌ SCNR virhe: {}", e), Color32::from_rgb(255, 90, 90)));
            }
        }
    }

    pub fn apply_star_reduction(&mut self) {
        let Some(img) = self.active_image().cloned() else { return };
        self.push_undo("Tähtien pienennys");
        match StarReduction::reduce_stars(&img, self.star_red_amount, self.star_red_radius, 1) {
            Ok(processed) => {
                self.replace_active_image(processed);
                self.image_id = self.image_id.wrapping_add(1);
                self.status = Some(("✨ Tähtien pienennys suoritettu.".to_string(), Color32::from_rgb(0, 240, 180)));
            }
            Err(e) => {
                self.status = Some((format!("❌ Tähtien pienennysvirhe: {}", e), Color32::from_rgb(255, 90, 90)));
            }
        }
    }

    pub fn apply_sharpening(&mut self) {
        let Some(img) = self.active_image().cloned() else { return };
        self.push_undo("Terävöitys");
        let config = SharpeningConfig {
            method: self.unsharp_method,
            usm_radius: self.unsharp_radius,
            usm_amount: self.unsharp_amount,
            ..Default::default()
        };
        match ImageSharpening::sharpen(&img, &config) {
            Ok(processed) => {
                self.replace_active_image(processed);
                self.image_id = self.image_id.wrapping_add(1);
                self.status = Some(("🔍 Terävöitys suoritettu.".to_string(), Color32::from_rgb(0, 240, 180)));
            }
            Err(e) => {
                self.status = Some((format!("❌ Terävöitysvirhe: {}", e), Color32::from_rgb(255, 90, 90)));
            }
        }
    }

    pub fn run_stacking(&mut self) {
        let images_to_stack: Vec<Arc<AstroImage>> = if let Some(ref filt) = self.selected_stack_filter {
            self.images
                .iter()
                .filter(|img| img.metadata.filter_name.as_deref() == Some(filt.as_str()))
                .cloned()
                .collect()
        } else {
            self.images.clone()
        };

        if images_to_stack.len() < 2 {
            self.status = Some(("Pinoamiseen tarvitaan vähintään 2 osakuvaa!".to_string(), Color32::from_rgb(255, 180, 80)));
            return;
        }

        if self.is_stacking {
            return;
        }

        // Verify all dimensions match
        let ref_img = &images_to_stack[0];
        let w = ref_img.width;
        let h = ref_img.height;
        let c = ref_img.channels;
        for (i, img) in images_to_stack.iter().enumerate() {
            if img.width != w || img.height != h || img.channels != c {
                self.status = Some((
                    format!(
                        "❌ Kokoero havaittu: Kuva #{}: {} ({}×{}×{}) eroaa referenssikuvasta ({}×{}×{}). Kaikkien osakuvien täytyy olla samankokoisia!",
                        i + 1, img.metadata.file_name, img.width, img.height, img.channels, w, h, c
                    ),
                    Color32::from_rgb(255, 90, 90),
                ));
                return;
            }
        }

        self.is_stacking = true;
        self.stacking_cancel.store(false, Ordering::SeqCst);

        let progress_arc = Arc::clone(&self.stacking_progress);
        let total_frames = images_to_stack.len();
        *progress_arc.lock().unwrap() = Some(StackingProgress {
            stage: "Valmistellaan pinoamista...".to_string(),
            detail: format!("Valmistellaan {} osakuvaa rinnakkaiskäsittelyyn", total_frames),
            fraction: 0.0,
        });

        self.status = Some((
            format!("⏳ Pinotaan {} osakuvaa taustalla...", total_frames),
            Color32::from_rgb(0, 230, 255),
        ));

        let config = self.stacking_config.clone();
        let cancel_token = Arc::clone(&self.stacking_cancel);
        let (tx, rx) = std::sync::mpsc::channel();
        self.stacking_rx = Some(rx);

        let start = Instant::now();
        let filt_tag = self.selected_stack_filter.clone();

        std::thread::spawn(move || {
            let on_progress = {
                let progress_arc = Arc::clone(&progress_arc);
                move |p: StackingProgress| {
                    if let Ok(mut lock) = progress_arc.lock() {
                        *lock = Some(p);
                    }
                }
            };

            let res = Stacker::stack_with_progress(&images_to_stack, &config, Some(Box::new(on_progress)), cancel_token);
            let duration = start.elapsed();
            let res_with_name = res.map(|mut img| {
                if let Some(ref f) = filt_tag {
                    img.metadata.file_name = format!("Master_Stack_{}_{}frames.fits", f, total_frames);
                    img.metadata.filter_name = Some(f.clone());
                } else {
                    img.metadata.file_name = format!("Master_Stack_{}_frames.fits", total_frames);
                }
                img
            });
            let _ = tx.send((res_with_name, duration));
        });
    }

    pub fn ui(&mut self, ui: &mut Ui) {
        // Poll background file loading completion
        if self.is_loading_files {
            ui.ctx().request_repaint();
            if let Some(rx) = &self.load_rx {
                if let Ok(result) = rx.try_recv() {
                    self.is_loading_files = false;
                    self.load_rx = None;
                    if let Ok(mut lock) = self.load_progress.lock() {
                        *lock = None;
                    }
                    match result {
                        Ok(new_imgs) => {
                            let count = new_imgs.len();
                            if count > 0 {
                                self.add_images(new_imgs);
                            } else {
                                self.status = Some(("Ei tuettuja kuvatiedostoja valittu.".to_string(), Color32::from_rgb(255, 180, 80)));
                            }
                        }
                        Err(e) => {
                            self.status = Some((format!("❌ Tuontivirhe: {}", e), Color32::from_rgb(255, 90, 90)));
                        }
                    }
                }
            }
        }

        // Poll background stacking completion
        if self.is_stacking {
            ui.ctx().request_repaint();
            if let Some(rx) = &self.stacking_rx {
                if let Ok((result, duration)) = rx.try_recv() {
                    self.is_stacking = false;
                    self.stacking_rx = None;
                    if let Ok(mut lock) = self.stacking_progress.lock() {
                        *lock = None;
                    }
                    match result {
                        Ok(master_img) => {
                            self.push_undo("Pinoaminen");
                            let total_stacked = self.images.len();
                            self.images.push(Arc::new(master_img));
                            self.active_image_index = self.images.len() - 1;
                            self.image_id = self.image_id.wrapping_add(1);
                            if let Some(img_arc) = self.images.get(self.active_image_index).cloned() {
                                self.original_image = Some((*img_arc).clone());
                                if self.stacking_config.auto_stretch_after_stack {
                                    self.stf = StfParameters::compute_auto(&img_arc, false);
                                }
                            }
                            self.viewer.reset_view();
                            self.active_tool = StudioTool::Stretch;
                            self.status = Some((
                                format!("🎉 Pinoaminen valmis! {} osakuvaa yhdistetty master-kuvaksi (kesto: {:.1} s).", total_stacked, duration.as_secs_f32()),
                                Color32::from_rgb(0, 255, 180),
                            ));
                        }
                        Err(e) => {
                            self.status = Some((format!("❌ Pinoamisvirhe: {}", e), Color32::from_rgb(255, 90, 90)));
                        }
                    }
                }
            }
        }

        // Display dashboard or studio workspace
        if self.images.is_empty() && !self.is_loading_files {
            self.ui_empty_state(ui);
        } else {
            self.ui_studio_workspace(ui);
        }
    }

    fn ui_empty_state(&mut self, ui: &mut Ui) {
        ui.vertical_centered(|ui| {
            ui.add_space(35.0);
            ui.heading(
                RichText::new("📸 PhotonForge v2 • Tähtikuvien käsittely & Pinoaminen")
                    .color(Color32::from_rgb(0, 230, 255))
                    .strong()
                    .size(24.0),
            );
            ui.add_space(8.0);
            ui.label(
                RichText::new("Ammattitason osakuvien pinoaminen, taustakohinan poisto ja histogrammin venytys.")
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
                ui.set_width(560.0);
                ui.heading(RichText::new("Aloita kuvien tuonti:").color(Color32::from_rgb(80, 220, 255)).strong());
                ui.add_space(4.0);
                ui.separator();
                ui.add_space(14.0);

                // 1. Open Files
                let btn_open = egui::Button::new(
                    RichText::new("📂 Tuo kuvia työtilaan (FITS, XISF, RAW, TIFF, PNG)")
                        .color(Color32::WHITE)
                        .strong()
                        .size(15.0),
                )
                .fill(Color32::from_rgb(20, 48, 90))
                .stroke(Stroke::new(1.0_f32, Color32::from_rgb(0, 200, 255)));

                if ui.add_sized([ui.available_width(), 44.0], btn_open).clicked() {
                    self.open_files_dialog();
                }

                ui.add_space(12.0);

                // 2. Open Stacking Files
                let btn_stack = egui::Button::new(
                    RichText::new("🥞 Monikuva-pinoaminen (Tuo osakuvat listaan)")
                        .color(Color32::WHITE)
                        .strong()
                        .size(15.0),
                )
                .fill(Color32::from_rgb(32, 38, 56))
                .stroke(Stroke::new(1.0_f32, Color32::from_rgb(255, 180, 80)));

                if ui.add_sized([ui.available_width(), 44.0], btn_stack).clicked() {
                    self.active_tool = StudioTool::Stacking;
                    self.open_files_dialog();
                }

                ui.add_space(12.0);

                // 3. Demo Image
                let btn_demo = egui::Button::new(
                    RichText::new("🌌 Avaa tähtisumu-esimerkkikuva (Kokeile työkaluja heti)")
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
                    RichText::new("💡 Vinkki: Kuvat ladataan rinnakkaisesti taustalla. Voit tarkastella ja poistaa osakuvia listalta ennen lopullista pinoamista.")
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
                    if ui.add(egui::Button::new(RichText::new("➕ Lisää kuvia").color(Color32::WHITE).strong())).clicked() {
                        self.open_files_dialog();
                    }
                    if ui.add(egui::Button::new(RichText::new("💾 Tallenna kuva").color(Color32::from_rgb(0, 240, 180)).strong())).clicked() {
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

                    if ui.add(egui::Button::new(RichText::new("↺ Palauta").color(Color32::from_rgb(255, 200, 120)))).clicked() {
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

        // Left Side Panel: Files & Subframes List
        egui::SidePanel::left("studio_files_panel")
            .exact_width(260.0)
            .frame(egui::Frame::NONE.fill(Color32::from_rgb(10, 14, 22)).inner_margin(egui::Margin::symmetric(10, 10)))
            .show_inside(ui, |ui| {
                self.ui_files_list(ui);
            });

        // Right Side Panel: Tool Configuration Panel
        egui::SidePanel::right("studio_tool_panel")
            .exact_width(370.0)
            .frame(egui::Frame::NONE.fill(Color32::from_rgb(12, 16, 26)).inner_margin(egui::Margin::symmetric(14, 12)))
            .show_inside(ui, |ui| {
                self.ui_tool_panel(ui);
            });

        // Center Panel: Interactive Image Viewer Canvas
        egui::CentralPanel::default()
            .frame(egui::Frame::NONE.fill(Color32::from_rgb(8, 10, 16)))
            .show_inside(ui, |ui| {
                let active_arc = self.images.get(self.active_image_index).cloned();
                let img_ref = active_arc.as_deref();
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
                        if let Some(img) = self.active_image().cloned() {
                            let (px_x, px_y, px_w, px_h) = self.crop_state.pixel_rect(img.width, img.height);
                            if px_w > 8 && px_h > 8 {
                                if let Ok(cropped) = img.crop(px_x, px_y, px_w, px_h) {
                                    self.push_undo("Kuvan rajaus");
                                    self.replace_active_image(cropped);
                                    self.crop_state.is_active = false;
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

    fn ui_files_list(&mut self, ui: &mut Ui) {
        ui.horizontal(|ui| {
            ui.heading(
                RichText::new(format!("📁 Kuvat ({})", self.images.len()))
                    .color(Color32::from_rgb(0, 230, 255))
                    .strong()
                    .size(15.0),
            );
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui
                    .add_enabled(!self.images.is_empty() && !self.is_loading_files && !self.is_stacking, egui::Button::new("🗑").small())
                    .on_hover_text("Tyhjennä kaikki kuvat työtilasta")
                    .clicked()
                {
                    self.clear_all_images();
                }

                if ui
                    .add_enabled(!self.is_loading_files, egui::Button::new(RichText::new("➕ Lisää").color(Color32::WHITE).strong()).small())
                    .on_hover_text("Lisää kuvia (FITS, XISF, TIFF, PNG, RAW)")
                    .clicked()
                {
                    self.open_files_dialog();
                }
            });
        });

        ui.add_space(4.0);
        ui.separator();
        ui.add_space(4.0);

        // If loading files in background
        if self.is_loading_files {
            let frame = egui::Frame::NONE
                .fill(Color32::from_rgb(20, 28, 48))
                .stroke(Stroke::new(1.0_f32, Color32::from_rgb(0, 200, 255)))
                .corner_radius(6.0)
                .inner_margin(egui::Margin::symmetric(8, 6));

            frame.show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.spinner();
                    if let Ok(lock) = self.load_progress.lock() {
                        if let Some(p) = lock.as_ref() {
                            ui.label(RichText::new(format!("Tuodaan ({}/{})...", p.current, p.total)).strong().color(Color32::WHITE));
                        } else {
                            ui.label(RichText::new("Tuodaan kuvia...").strong().color(Color32::WHITE));
                        }
                    }
                });
                if let Ok(lock) = self.load_progress.lock() {
                    if let Some(p) = lock.as_ref() {
                        ui.add(egui::ProgressBar::new(p.fraction).show_percentage());
                    }
                }
                if ui.small_button(RichText::new("⛔ Peruuta").color(Color32::from_rgb(255, 100, 100))).clicked() {
                    self.load_cancel.store(true, Ordering::SeqCst);
                }
            });
            ui.add_space(6.0);
        }

        // If stacking in background
        if self.is_stacking {
            let frame = egui::Frame::NONE
                .fill(Color32::from_rgb(32, 24, 48))
                .stroke(Stroke::new(1.0_f32, Color32::from_rgb(255, 180, 80)))
                .corner_radius(6.0)
                .inner_margin(egui::Margin::symmetric(8, 6));

            frame.show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label(RichText::new("Pinoaminen käynnissä...").color(Color32::from_rgb(255, 215, 80)).strong());
                });
                if let Ok(lock) = self.stacking_progress.lock() {
                    if let Some(p) = lock.as_ref() {
                        ui.label(RichText::new(&p.stage).small().color(Color32::from_rgb(200, 220, 255)));
                        ui.add(egui::ProgressBar::new(p.fraction).show_percentage().animate(true));
                    }
                }
                if ui.small_button(RichText::new("⛔ Peruuta").color(Color32::from_rgb(255, 100, 100))).clicked() {
                    self.stacking_cancel.store(true, Ordering::SeqCst);
                }
            });
            ui.add_space(6.0);
        }

        // List of images
        let mut to_remove: Option<usize> = None;
        let mut to_select: Option<usize> = None;

        egui::ScrollArea::vertical()
            .auto_shrink([false; 2])
            .show(ui, |ui| {
                for (i, img) in self.images.iter().enumerate() {
                    let is_sel = i == self.active_image_index;

                    let badge = if let Some(ref filt) = img.metadata.filter_name {
                        if img.channels == 3 { format!("RGB:{}", filt) } else { format!("Mono:{}", filt) }
                    } else if img.channels == 3 {
                        if let Some(b) = &img.metadata.bayer_pattern { format!("RGB:{}", b) } else { "RGB".to_string() }
                    } else if let Some(b) = &img.metadata.bayer_pattern {
                        format!("CFA:{}", b)
                    } else {
                        "Mono".to_string()
                    };

                    let badge_color = match img.channels {
                        1 => Color32::from_rgb(180, 210, 240),
                        _ => Color32::from_rgb(0, 220, 255),
                    };

                    let bg = if is_sel { Color32::from_rgb(24, 38, 64) } else { Color32::from_rgb(14, 18, 28) };
                    let stroke = if is_sel { Stroke::new(1.2_f32, Color32::from_rgb(0, 230, 255)) } else { Stroke::new(0.8_f32, Color32::from_rgb(30, 40, 60)) };

                    egui::Frame::NONE
                        .fill(bg)
                        .stroke(stroke)
                        .corner_radius(6.0)
                        .inner_margin(egui::Margin::symmetric(8, 6))
                        .show(ui, |ui| {
                            ui.horizontal(|ui| {
                                let prefix = format!("{}. [{}] ", i + 1, badge);
                                ui.label(RichText::new(prefix).color(badge_color).strong().size(11.0));

                                let fname = if img.metadata.file_name.chars().count() > 18 {
                                    format!("{}...", img.metadata.file_name.chars().take(16).collect::<String>())
                                } else {
                                    img.metadata.file_name.clone()
                                };

                                let resp = ui.selectable_label(is_sel, RichText::new(fname).strong().size(12.0))
                                    .on_hover_text(format!("{}\n{} × {} px, {} kanavaa", img.metadata.file_name, img.width, img.height, img.channels));
                                if resp.clicked() {
                                    to_select = Some(i);
                                }

                                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                    if ui.small_button("❌").on_hover_text("Poista tämä kuva listalta").clicked() {
                                        to_remove = Some(i);
                                    }
                                });
                            });

                            ui.horizontal(|ui| {
                                ui.label(RichText::new(format!("{}×{} px", img.width, img.height)).small().color(Color32::from_rgb(150, 175, 205)));
                                if let Some(exp) = img.metadata.exposure_time {
                                    ui.label(RichText::new(format!("• {:.1}s", exp)).small().color(Color32::from_rgb(150, 175, 205)));
                                }
                            });
                        });

                    ui.add_space(2.0);
                }
            });

        if let Some(idx) = to_remove {
            self.remove_image(idx);
        }
        if let Some(idx) = to_select {
            self.select_image(idx);
        }

        // Bottom action if 2 or more images
        if self.images.len() >= 2 && !self.is_stacking {
            ui.add_space(6.0);
            let btn = egui::Button::new(
                RichText::new(format!("🥞 Siirry pinoamiseen ({} kpl)", self.images.len()))
                    .color(Color32::from_rgb(0, 255, 180))
                    .strong()
                    .size(12.0),
            )
            .fill(Color32::from_rgb(18, 48, 42));

            if ui.add_sized([ui.available_width(), 28.0], btn).clicked() {
                self.active_tool = StudioTool::Stacking;
            }
        }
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

            tab_btn(ui, "🥞 Pinoa", StudioTool::Stacking);
            tab_btn(ui, "✨ Venytys", StudioTool::Stretch);
            tab_btn(ui, "🪄 Tausta", StudioTool::Background);
            tab_btn(ui, "🟢 Kohina", StudioTool::Noise);
            tab_btn(ui, "⭐ Tähdet", StudioTool::StarsSharp);
            tab_btn(ui, "ℹ️ Info", StudioTool::Metadata);
        });

        ui.add_space(6.0);
        ui.separator();
        ui.add_space(8.0);

        egui::ScrollArea::vertical().show(ui, |ui| match self.active_tool {
            StudioTool::Stacking => self.ui_tool_stacking(ui),
            StudioTool::Stretch => self.ui_tool_stretch(ui),
            StudioTool::Background => self.ui_tool_background(ui),
            StudioTool::Noise => self.ui_tool_noise(ui),
            StudioTool::StarsSharp => self.ui_tool_stars_sharp(ui),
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
                    ui.label("Venytystekijä:");
                    if ui.add(egui::Slider::new(&mut self.stf.arcsinh_stretch, 1.0..=1000.0).logarithmic(true).show_value(true)).changed() {
                        self.image_id = self.image_id.wrapping_add(1);
                    }
                });
                ui.horizontal(|ui| {
                    ui.label("Musta piste:");
                    if ui.add(egui::Slider::new(&mut self.stf.arcsinh_black, 0.0..=0.2).show_value(true)).changed() {
                        self.image_id = self.image_id.wrapping_add(1);
                    }
                });
            }
            StretchMode::HyperMetric | StretchMode::Ghs => {
                ui.horizontal(|ui| {
                    ui.label("Intensiteetti D:");
                    if ui.add(egui::Slider::new(&mut self.stf.hms_d, 1.0..=500.0).logarithmic(true).show_value(true)).changed() {
                        self.image_id = self.image_id.wrapping_add(1);
                    }
                });
                ui.horizontal(|ui| {
                    ui.label("Pehmennys b:");
                    if ui.add(egui::Slider::new(&mut self.stf.hms_b, 0.001..=0.5).show_value(true)).changed() {
                        self.image_id = self.image_id.wrapping_add(1);
                    }
                });
            }
            StretchMode::Linear => {
                ui.label(RichText::new("Kuva näytetään puhtaassa lineaarisessa raakatilassa ilman venytystä.").color(Color32::from_rgb(100, 240, 160)));
            }
            _ => {}
        }

        ui.add_space(16.0);
        ui.separator();
        ui.add_space(8.0);

        let btn_bake = egui::Button::new(
            RichText::new("✨ Polta venytys pysyväksi pikselidataan")
                .color(Color32::from_rgb(255, 215, 100))
                .strong(),
        )
        .fill(Color32::from_rgb(36, 32, 20));

        if ui.add_sized([ui.available_width(), 36.0], btn_bake).clicked() {
            self.bake_stretch();
        }
    }

    fn ui_tool_background(&mut self, ui: &mut Ui) {
        ui.heading(RichText::new("🪄 Taustakohinan & gradientin poisto (ABE)").color(Color32::from_rgb(80, 220, 255)).strong().size(15.0));
        ui.label(RichText::new("Poistaa valosaasteen aiheuttamat gradientit ja vinjetoinnin mallintamalla taivastaattisen polynomin.").small().color(Color32::from_rgb(180, 205, 235)));
        ui.add_space(12.0);

        ui.horizontal(|ui| {
            ui.label("Polynomin aste:");
            ui.selectable_value(&mut self.bg_degree, 1, "1 (Lineaarinen)");
            ui.selectable_value(&mut self.bg_degree, 2, "2 (Neliöllinen)");
            ui.selectable_value(&mut self.bg_degree, 3, "3 (Kuutiollinen)");
        });

        ui.add_space(6.0);

        ui.horizontal(|ui| {
            ui.label("Laskentatapa:");
            ui.selectable_value(&mut self.bg_mode, ExtractionMode::Subtraction, "Vähennys (Subtraction)");
            ui.selectable_value(&mut self.bg_mode, ExtractionMode::Division, "Jako (Division)");
        });

        ui.add_space(16.0);

        let btn = egui::Button::new(
            RichText::new("🪄 Poista taustagradientti (Suorita ABE)")
                .color(Color32::from_rgb(0, 240, 255))
                .strong(),
        )
        .fill(Color32::from_rgb(18, 42, 60));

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
        ui.heading(RichText::new("🥞 Monikuva-pinoaminen (Stacking)").color(Color32::from_rgb(80, 220, 255)).strong().size(16.0));
        ui.label(RichText::new("Yhdistää osakuvat master-kuvaksi. Kohina vaimenee ja heikot sumut ja yksityiskohdat nousevat esille.").small().color(Color32::from_rgb(180, 205, 235)));
        ui.add_space(10.0);

        let count = self.images.len();
        ui.group(|ui| {
            ui.set_max_width(ui.available_width());
            ui.strong(format!("Pinottavia kuvia työtilassa: {} kpl", count));

            if count < 2 {
                ui.add_space(4.0);
                ui.label(RichText::new("⚠️ Pinoamiseen tarvitaan vähintään 2 osakuvaa.").color(Color32::from_rgb(255, 200, 100)));
                ui.add_space(6.0);
                if ui.add(egui::Button::new(RichText::new("➕ Lisää osakuvia (FITS/XISF/TIFF)").color(Color32::WHITE).strong())).clicked() {
                    self.open_files_dialog();
                }
            } else {
                let ref_w = self.images[0].width;
                let ref_h = self.images[0].height;
                let ref_c = self.images[0].channels;
                let mut mismatch = None;
                for (idx, img) in self.images.iter().enumerate() {
                    if img.width != ref_w || img.height != ref_h || img.channels != ref_c {
                        mismatch = Some((idx + 1, img.metadata.file_name.clone(), img.width, img.height, img.channels));
                        break;
                    }
                }

                if let Some((bad_idx, bad_name, bw, bh, bc)) = mismatch {
                    ui.add_space(4.0);
                    ui.label(
                        RichText::new(format!(
                            "❌ Kokoero havaittu!\nKuva #{}: {} ({}×{}×{}) eroaa referenssikuvasta ({}×{}×{}).\nPoista kuva listalta ❌-napilla.",
                            bad_idx, bad_name, bw, bh, bc, ref_w, ref_h, ref_c
                        ))
                        .color(Color32::from_rgb(255, 90, 90))
                        .small(),
                    );
                } else {
                    ui.add_space(2.0);
                    ui.label(
                        RichText::new(format!("✅ Kaikki {} kuvaa ovat samankokoisia ({} × {} px, {} ch).", count, ref_w, ref_h, ref_c))
                            .color(Color32::from_rgb(0, 240, 180))
                            .small(),
                    );
                }
            }
        });

        // Filter group detection
        let mut filter_counts: BTreeMap<String, usize> = BTreeMap::new();
        for img in &self.images {
            let f = img.metadata.filter_name.clone().unwrap_or_else(|| "Kaikki".to_string());
            *filter_counts.entry(f).or_insert(0) += 1;
        }

        if filter_counts.len() > 1 {
            ui.add_space(8.0);
            ui.group(|ui| {
                ui.set_max_width(ui.available_width());
                ui.strong("🏷 Havaitut suodattimet:");
                let mut parts = Vec::new();
                for (filt, cnt) in &filter_counts {
                    parts.push(format!("{}: {}", filt, cnt));
                }
                ui.label(parts.join("  |  "));

                ui.add_space(4.0);
                ui.horizontal_wrapped(|ui| {
                    ui.label("Pinoa suodatin:");
                    ui.selectable_value(&mut self.selected_stack_filter, None, format!("Kaikki ({})", count));
                    for (filt, cnt) in &filter_counts {
                        ui.selectable_value(&mut self.selected_stack_filter, Some(filt.clone()), format!("{} ({})", filt, cnt));
                    }
                });
            });
        }

        ui.add_space(8.0);
        ui.group(|ui| {
            ui.set_max_width(ui.available_width());
            ui.strong("⚙️ Kohdistus & Asetukset:");
            ui.add_space(4.0);

            ui.checkbox(&mut self.stacking_config.align_stars, "✨ Tähtien automaattinen kohdistus");
            ui.label(RichText::new("Korjaa kentänkiertymän ja jalustan siirtymän tähtien perusteella.").small().color(Color32::from_rgb(140, 170, 205)));

            ui.add_space(2.0);
            ui.checkbox(&mut self.stacking_config.normalize_background, "🌐 Taustataivaan tasoitus");
            ui.label(RichText::new("Tasaa taivaan valoisuuden eri osakuvissa.").small().color(Color32::from_rgb(140, 170, 205)));

            ui.add_space(2.0);
            ui.checkbox(&mut self.stacking_config.auto_crop_borders, "✂️ Automaattinen reunojen rajaus");
            ui.label(RichText::new("Leikkaa automaattisesti pois reunat, joilla ei ole täyttä peittoa.").small().color(Color32::from_rgb(140, 170, 205)));

            ui.add_space(2.0);
            ui.checkbox(&mut self.stacking_config.auto_stretch_after_stack, "⚡ Auto-STF näyttövenytys valmiille masterille");
        });

        ui.add_space(8.0);
        ui.group(|ui| {
            ui.set_max_width(ui.available_width());
            ui.strong("📊 Pinoamismenetelmä:");
            ui.add_space(2.0);

            ui.radio_value(&mut self.stacking_config.method, StackingMethod::SigmaClipping, "Sigma-Clipping (Suositus)");
            ui.radio_value(&mut self.stacking_config.method, StackingMethod::Median, "Mediaani");
            ui.radio_value(&mut self.stacking_config.method, StackingMethod::Average, "Keskiarvo");

            if self.stacking_config.method == StackingMethod::SigmaClipping {
                ui.add_space(4.0);
                ui.separator();
                ui.add_space(4.0);
                ui.horizontal(|ui| {
                    ui.label("Sigma Alaraja:");
                    ui.add(egui::Slider::new(&mut self.stacking_config.sigma_low, 1.0..=5.0).show_value(true));
                });
                ui.horizontal(|ui| {
                    ui.label("Sigma Yläraja:");
                    ui.add(egui::Slider::new(&mut self.stacking_config.sigma_high, 1.0..=5.0).show_value(true));
                });
                ui.label(RichText::new("Yläraja poistaa satelliittivanat ja kosmiset säteet.").small().color(Color32::from_rgb(140, 170, 205)));
            }
        });

        ui.add_space(14.0);

        if self.is_stacking {
            ui.group(|ui| {
                ui.set_max_width(ui.available_width());
                ui.heading(RichText::new("⏳ Pinoaminen käynnissä...").color(Color32::from_rgb(0, 230, 255)));
                if let Ok(lock) = self.stacking_progress.lock() {
                    if let Some(p) = lock.as_ref() {
                        ui.label(RichText::new(&p.stage).strong().color(Color32::from_rgb(255, 215, 80)));
                        ui.label(RichText::new(&p.detail).small().color(Color32::from_rgb(200, 220, 245)));
                        ui.add(egui::ProgressBar::new(p.fraction).show_percentage().animate(true));
                    }
                }
                ui.add_space(6.0);
                if ui.button(RichText::new("⛔ Peruuta pinoaminen").color(Color32::from_rgb(255, 100, 100))).clicked() {
                    self.stacking_cancel.store(true, Ordering::SeqCst);
                    self.status = Some(("Peruutetaan pinoamista...".to_string(), Color32::from_rgb(255, 180, 80)));
                }
            });
        } else {
            let can_stack = count >= 2;
            let btn_text = format!("🚀 Aloita pinoaminen ({} osakuvaa)", count);
            let btn = egui::Button::new(
                RichText::new(btn_text)
                    .color(if can_stack { Color32::from_rgb(0, 255, 180) } else { Color32::GRAY })
                    .strong()
                    .size(15.0),
            )
            .fill(if can_stack { Color32::from_rgb(18, 48, 42) } else { Color32::from_rgb(20, 24, 32) });

            if ui.add_enabled(can_stack, btn).clicked() {
                self.run_stacking();
            }
        }
    }

    fn ui_tool_metadata(&mut self, ui: &mut Ui) {
        ui.heading(RichText::new("ℹ️ Kuvan tekniset tiedot").color(Color32::from_rgb(80, 220, 255)).strong().size(15.0));
        ui.add_space(8.0);

        let Some(img) = self.active_image() else {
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

fn expand_image_paths(paths: Vec<PathBuf>) -> Vec<PathBuf> {
    let mut out = Vec::new();
    let mut stack = paths;
    while let Some(p) = stack.pop() {
        if p.is_dir() {
            if let Ok(entries) = std::fs::read_dir(&p) {
                for entry in entries.flatten() {
                    stack.push(entry.path());
                }
            }
        } else if p.is_file() && is_supported_image(&p) {
            out.push(p);
        }
    }
    out.sort();
    out
}

fn is_supported_image(path: &Path) -> bool {
    let ext = path
        .extension()
        .and_then(|s| s.to_str())
        .unwrap_or("")
        .to_lowercase();
    matches!(
        ext.as_str(),
        "fits" | "fit" | "fts" | "xisf" | "tiff" | "tif" | "png" | "jpg" | "jpeg" | "bmp"
    )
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
        assert!(studio.active_image().is_none());

        // 1. Load Demo Image
        studio.load_demo_image();
        assert!(studio.active_image().is_some());
        let img = studio.active_image().unwrap();
        assert_eq!(img.width, 1280);
        assert_eq!(img.height, 800);
        assert_eq!(img.channels, 3);

        // 2. Auto STF
        studio.apply_auto_stf();
        assert!(studio.stf.enabled);

        // 3. ABE Background Extraction
        studio.apply_background_extraction();
        assert_eq!(studio.undo_stack.len(), 2);

        // 4. SCNR Green Removal
        studio.apply_scnr();
        assert_eq!(studio.undo_stack.len(), 3);

        // 5. Star Reduction
        studio.apply_star_reduction();
        assert_eq!(studio.undo_stack.len(), 4);

        // 6. Sharpening
        studio.apply_sharpening();
        assert_eq!(studio.undo_stack.len(), 5);

        // 7. Undo
        studio.undo();
        assert_eq!(studio.undo_stack.len(), 4);

        // 8. Reset to original
        studio.reset_to_original();
        let cur = studio.active_image().unwrap();
        assert_eq!(cur.width, 1280);
    }

    #[test]
    fn test_image_studio_file_list_and_selection() {
        let mut studio = ImageStudio::default();
        assert_eq!(studio.images.len(), 0);

        let img1 = generate_demo_nebula();
        let mut img2 = generate_demo_nebula();
        img2.metadata.file_name = "Sub_Frame_002.fits".to_string();

        studio.add_images(vec![img1, img2]);
        assert_eq!(studio.images.len(), 2);
        assert_eq!(studio.active_image_index, 1);

        // Select first image
        studio.select_image(0);
        assert_eq!(studio.active_image_index, 0);

        // Remove first image
        studio.remove_image(0);
        assert_eq!(studio.images.len(), 1);
        assert_eq!(studio.active_image_index, 0);
        assert_eq!(studio.active_image().unwrap().metadata.file_name, "Sub_Frame_002.fits");

        // Clear all
        studio.clear_all_images();
        assert_eq!(studio.images.len(), 0);
        assert!(studio.active_image().is_none());
    }

    #[test]
    fn test_image_studio_stacking_setup() {
        let mut studio = ImageStudio::default();
        let img1 = generate_demo_nebula();
        let mut img2 = generate_demo_nebula();
        img2.metadata.file_name = "Sub_02.fits".to_string();

        studio.add_images(vec![img1, img2]);
        assert_eq!(studio.images.len(), 2);

        // Turn off alignment for synthetic demo stack test speed
        studio.stacking_config.align_stars = false;
        studio.run_stacking();
        assert!(studio.is_stacking);
        assert!(studio.stacking_rx.is_some());

        // Wait for worker thread to complete
        let rx = studio.stacking_rx.take().unwrap();
        let (res, duration) = rx.recv().expect("Worker thread should return result");
        assert!(duration.as_secs_f32() >= 0.0);
        let master = res.expect("Stacking should succeed");
        assert_eq!(master.metadata.file_name, "Master_Stack_2_frames.fits");
        assert_eq!(master.width, 1280);
        assert_eq!(master.height, 800);
        assert_eq!(master.channels, 3);
    }
}
