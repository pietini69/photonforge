use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use egui::{Color32, Pos2, RichText, Stroke, Ui, Vec2};

use crate::core::image::AstroImage;
use crate::core::loader::ImageLoader;
use crate::processing::background::{BackgroundExtractor, ExtractionMode};
use crate::processing::canvas::{CropAction, CropAspectRatio, ImageViewer, ManualCropState};
use crate::processing::channel_combination::{ChannelCombiner, ChannelCombinerConfig};
use crate::processing::cosmic_clarity::{
    CcDenoiseMode, CcSharpenMode, CosmicClarityEngine, CosmicClarityProgress,
    CosmicClarityResult, CosmicClarityTask, CosmicClarityTools,
};
use crate::processing::curves::{CurvesChannel, CurvesSet, SplineCurve};
use crate::processing::debayer::{BayerPattern, Debayer};
use crate::processing::histogram::HistogramProcessor;
use crate::processing::mosaic_stitcher::{MosaicStitchConfig, MosaicStitcher};
use crate::processing::pcc::{PhotometricColorCalibrator, PccConfig, PccMode, PccResult, SensorProfile, WhiteReference};
use crate::processing::plate_solve::{AnnotationConfig, AstrometryConfig, AstrometryNetSolver, PlateSolver, SkyObject, WcsSolution};
use crate::processing::scnr::Scnr;
use crate::processing::sharpening::{ImageSharpening, SharpeningConfig, SharpeningMethod};
use crate::processing::stacking::{Stacker, StackingConfig, StackingMethod, StackingProgress};
use crate::processing::star_recombination::{RecombinationMode, StarRecombinationConfig, StarRecombiner};
use crate::processing::star_reduction::StarReduction;
use crate::processing::stf::{StfParameters, StretchMode};
use crate::processing::syqon::{SyQonEngine, SyQonModel, SyQonProgress, SyQonResult, SyQonTask};
use crate::telescope::coordinates::{format_dec, format_ra};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StudioTool {
    Stacking,       // 📚 Pinoa & Mosaiikit
    SyQon,          // 🔬 SyQon Neural AI
    CosmicClarity,  // 💫 Seti Astro Cosmic Clarity AI (External CLI)
    Stars,          // 🌟 Tähdet & Yhdistys (Star Recombination, Star Reduction, Sharpening)
    Colors,         // 🌈 Värit & Kanavat (Channel Combination, PCC/SPCC, Dual-Band, WB, Sat, Debayer)
    Stretch,        // ✨ Venytys & Käyrät (Auto-STF, Curves, Arcsinh, GHS)
    Background,     // ☀ Tausta (ABE)
    Geometry,       // ✂ Rajaus & Kierto (Crop, Rotate 90/180/vapaa, Flip)
    PlateSolve,     // 📐 Astrometria & WCS (Plate Solve, Annotation Overlay)
    Metadata,       // ℹ Info & Otsikot
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StackingSubTab {
    Standard,
    Mosaic,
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
    pub curves_channel: CurvesChannel,
    pub curves_selected_point: Option<usize>,
    pub show_curves_window: bool,

    pub viewer: ImageViewer,
    pub crop_state: ManualCropState,
    pub image_id: usize,
    pub show_original_preview: bool,

    pub active_tool: StudioTool,
    pub status: Option<(String, Color32)>,

    // ABE Background
    pub bg_degree: usize,
    pub bg_mode: ExtractionMode,
    pub bg_deviation: f32,

    // SCNR & Boosts
    pub scnr_amount: f32,
    pub ha_boost: f32,
    pub oiii_boost: f32,
    pub reflection_blue_boost: f32,
    pub reflection_cyan_boost: f32,
    pub reflection_saturation: f32,

    // White Balance & Saturation
    pub wb_r: f32,
    pub wb_g: f32,
    pub wb_b: f32,
    pub saturation_factor: f32,

    // Debayer
    pub selected_bayer_pattern: BayerPattern,

    // Star Reduction & Sharpening
    pub star_red_amount: f32,
    pub star_red_radius: usize,
    pub sharpening_config: SharpeningConfig,

    // Star Recombination
    pub star_recomb_starless_idx: Option<usize>,
    pub star_recomb_stars_idx: Option<usize>,
    pub star_recomb_mode: RecombinationMode,
    pub star_recomb_intensity: f32,
    pub star_recomb_saturation: f32,

    // Channel Combination
    pub channel_r_index: Option<usize>,
    pub channel_g_index: Option<usize>,
    pub channel_b_index: Option<usize>,
    pub channel_l_index: Option<usize>,
    pub channel_combiner_config: ChannelCombinerConfig,

    // PCC / SPCC
    pub pcc_config: PccConfig,
    pub last_pcc_result: Option<PccResult>,

    // Rotation & Flip
    pub rotation_angle: f32,
    pub rotation_auto_crop: bool,

    // Astrometry & Plate Solve
    pub sky_catalog: Vec<SkyObject>,
    pub annotation_config: AnnotationConfig,
    pub wcs_solution: Option<WcsSolution>,
    pub wcs_manual_target_idx: Option<usize>,
    pub astrometry_config: AstrometryConfig,
    pub is_wcs_online_solving: bool,
    pub wcs_online_status: Arc<Mutex<String>>,
    pub wcs_online_cancel: Option<Arc<AtomicBool>>,
    pub wcs_online_rx: Option<std::sync::mpsc::Receiver<Result<WcsSolution, String>>>,
    pub show_astrometry_dialog: bool,

    // SyQon Neural AI Suite
    pub syqon_cli_available: bool,
    pub syqon_cli_version: Option<String>,
    pub syqon_simulate: bool,
    pub is_syqon_running: bool,
    pub syqon_progress: Arc<Mutex<Option<SyQonProgress>>>,
    pub syqon_cancel: Arc<AtomicBool>,
    pub syqon_rx: Option<std::sync::mpsc::Receiver<Result<SyQonResult, String>>>,

    pub syqon_axiom_model: SyQonModel,
    pub syqon_axiom_stretch: String,
    pub syqon_axiom_stars_only: bool,

    pub syqon_parallax_model: SyQonModel,
    pub syqon_parallax_correction: bool,
    pub syqon_parallax_reduction: bool,
    pub syqon_parallax_reduction_level: u32,
    pub syqon_parallax_deblur: bool,
    pub syqon_parallax_deblur_strength: f32,

    pub syqon_prism_model: SyQonModel,
    pub syqon_prism_domain: String,
    pub syqon_prism_application: f32,

    pub syqon_gradient_save: bool,

    // Seti Astro Cosmic Clarity AI (External CLI Bridge)
    pub cc_tools: CosmicClarityTools,
    pub cc_custom_dir: Option<PathBuf>,
    pub is_cc_running: bool,
    pub cc_progress: Arc<Mutex<Option<CosmicClarityProgress>>>,
    pub cc_cancel: Arc<AtomicBool>,
    pub cc_rx: Option<std::sync::mpsc::Receiver<Result<CosmicClarityResult, String>>>,
    pub cc_use_gpu: bool,

    pub cc_sharpen_mode: CcSharpenMode,
    pub cc_stellar_amount: f32,
    pub cc_nonstellar_amount: f32,
    pub cc_nonstellar_strength: f32,
    pub cc_auto_psf: bool,
    pub cc_separate_channels: bool,

    pub cc_denoise_mode: CcDenoiseMode,
    pub cc_denoise_strength: f32,
    pub cc_color_denoise_strength: f32,

    pub cc_superres_scale: u32,

    // Async image loading
    pub is_loading_files: bool,
    pub load_progress: Arc<Mutex<Option<LoadProgress>>>,
    pub load_cancel: Arc<AtomicBool>,
    pub load_rx: Option<std::sync::mpsc::Receiver<Result<Vec<AstroImage>, String>>>,

    // Stacking & Mosaics
    pub stacking_subtab: StackingSubTab,
    pub is_stacking: bool,
    pub stacking_config: StackingConfig,
    pub mosaic_config: MosaicStitchConfig,
    pub stacking_progress: Arc<Mutex<Option<StackingProgress>>>,
    pub stacking_cancel: Arc<AtomicBool>,
    pub stacking_rx: Option<std::sync::mpsc::Receiver<(Result<AstroImage, String>, Duration)>>,
    pub selected_stack_filter: Option<String>,
}

impl Default for ImageStudio {
    fn default() -> Self {
        let syqon_cli_available = SyQonEngine::is_available();
        let syqon_cli_version = SyQonEngine::get_version();
        let cc_tools = CosmicClarityEngine::discover(None);
        let sky_catalog = load_sky_catalog();

        Self {
            images: Vec::new(),
            active_image_index: 0,
            original_image: None,
            undo_stack: Vec::new(),
            redo_stack: Vec::new(),

            stf: StfParameters::default(),
            curves: CurvesSet::default(),
            curves_channel: CurvesChannel::Rgb,
            curves_selected_point: None,
            show_curves_window: false,

            viewer: ImageViewer::default(),
            crop_state: ManualCropState::default(),
            image_id: 1,
            show_original_preview: false,
            active_tool: StudioTool::Stretch,
            status: None,

            bg_degree: 2,
            bg_mode: ExtractionMode::Subtraction,
            bg_deviation: 3.5,

            scnr_amount: 1.0,
            ha_boost: 1.4,
            oiii_boost: 1.3,
            reflection_blue_boost: 1.8,
            reflection_cyan_boost: 1.3,
            reflection_saturation: 1.5,

            wb_r: 1.0,
            wb_g: 1.0,
            wb_b: 1.0,
            saturation_factor: 1.3,

            selected_bayer_pattern: BayerPattern::Grbg,

            star_red_amount: 0.5,
            star_red_radius: 1,
            sharpening_config: SharpeningConfig {
                method: SharpeningMethod::Wavelet,
                wavelet_scale1: 1.1,
                wavelet_scale2: 1.4,
                wavelet_scale3: 1.6,
                wavelet_noise_threshold: 0.003,
                luminance_only: true,
                ..Default::default()
            },

            star_recomb_starless_idx: None,
            star_recomb_stars_idx: None,
            star_recomb_mode: RecombinationMode::Screen,
            star_recomb_intensity: 1.0,
            star_recomb_saturation: 1.0,

            channel_r_index: None,
            channel_g_index: None,
            channel_b_index: None,
            channel_l_index: None,
            channel_combiner_config: ChannelCombinerConfig::default(),

            pcc_config: PccConfig::default(),
            last_pcc_result: None,

            rotation_angle: 0.0,
            rotation_auto_crop: true,

            sky_catalog,
            annotation_config: AnnotationConfig::default(),
            wcs_solution: None,
            wcs_manual_target_idx: None,
            astrometry_config: AstrometryConfig::default(),
            is_wcs_online_solving: false,
            wcs_online_status: Arc::new(Mutex::new(String::new())),
            wcs_online_cancel: None,
            wcs_online_rx: None,
            show_astrometry_dialog: false,

            syqon_cli_available,
            syqon_cli_version,
            syqon_simulate: !syqon_cli_available,
            is_syqon_running: false,
            syqon_progress: Arc::new(Mutex::new(None)),
            syqon_cancel: Arc::new(AtomicBool::new(false)),
            syqon_rx: None,

            syqon_axiom_model: SyQonModel::AxiomMini,
            syqon_axiom_stretch: "auto".to_string(),
            syqon_axiom_stars_only: true,

            syqon_parallax_model: SyQonModel::ParallaxNano,
            syqon_parallax_correction: true,
            syqon_parallax_reduction: true,
            syqon_parallax_reduction_level: 5,
            syqon_parallax_deblur: true,
            syqon_parallax_deblur_strength: 0.5,

            syqon_prism_model: SyQonModel::PrismEssential,
            syqon_prism_domain: "auto".to_string(),
            syqon_prism_application: 0.75,

            syqon_gradient_save: false,

            cc_tools,
            cc_custom_dir: None,
            is_cc_running: false,
            cc_progress: Arc::new(Mutex::new(None)),
            cc_cancel: Arc::new(AtomicBool::new(false)),
            cc_rx: None,
            cc_use_gpu: true,

            cc_sharpen_mode: CcSharpenMode::Both,
            cc_stellar_amount: 0.5,
            cc_nonstellar_amount: 0.5,
            cc_nonstellar_strength: 3.0,
            cc_auto_psf: true,
            cc_separate_channels: false,

            cc_denoise_mode: CcDenoiseMode::Luminance,
            cc_denoise_strength: 0.5,
            cc_color_denoise_strength: 0.5,

            cc_superres_scale: 2,

            is_loading_files: false,
            load_progress: Arc::new(Mutex::new(None)),
            load_cancel: Arc::new(AtomicBool::new(false)),
            load_rx: None,

            stacking_subtab: StackingSubTab::Standard,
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
            mosaic_config: MosaicStitchConfig::default(),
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
        match BackgroundExtractor::extract_with_params(&img, self.bg_degree, self.bg_mode, self.bg_deviation) {
            Ok(processed) => {
                self.replace_active_image(processed);
                if let Some(img_ref) = self.active_image() {
                    self.stf = StfParameters::compute_auto(img_ref, false);
                }
                self.image_id = self.image_id.wrapping_add(1);
                self.status = Some(("☀ Taustakohina ja valosaaste poistettu (ABE).".to_string(), Color32::from_rgb(0, 240, 180)));
            }
            Err(e) => {
                self.status = Some((format!("❌ Taustan poistovirhe: {}", e), Color32::from_rgb(255, 90, 90)));
            }
        }
    }

    /// Executes the 1-Click Astrophotography Magic Polish:
    /// 1. Gentle ABE background extraction (Subtraction, degree 1) to remove gradients
    /// 2. SCNR green noise removal (amount 0.85) to eliminate synthetic green cast
    /// 3. Auto-STF stretch computation
    /// 4. Color Saturation boost (+25%) to bring out vibrant Ha red and OIII teal
    pub fn magic_astro_polish(&mut self) {
        let active_arc = self.images.get(self.active_image_index).cloned();
        let Some(active) = active_arc else { return };

        self.push_undo("✨ Tähtikuvan Pikaparannus (Magic Polish)");
        let mut img = (*active).clone();

        // 1. Gentle ABE Background Extraction
        if let Ok(bg_sub) = BackgroundExtractor::extract(&img, 1, ExtractionMode::Subtraction) {
            img = bg_sub;
        }

        // 2. SCNR Green Noise Neutralization
        if img.is_rgb() {
            if let Ok(scnr_img) = Scnr::remove_green(&img, 0.85) {
                img = scnr_img;
            }
        }

        // 3. Auto-STF stretch computation
        self.stf = StfParameters::compute_auto(&img, false);

        // 4. Color Saturation boost (+25%)
        if img.is_rgb() {
            let sat_mult = 1.25_f32;
            let pixels = img.width * img.height;
            for i in 0..pixels {
                let r = img.data[i];
                let g = img.data[pixels + i];
                let b = img.data[2 * pixels + i];
                let gray = 0.2126 * r + 0.7152 * g + 0.0722 * b;
                img.data[i] = (gray + (r - gray) * sat_mult).clamp(0.0, 1.0);
                img.data[pixels + i] = (gray + (g - gray) * sat_mult).clamp(0.0, 1.0);
                img.data[2 * pixels + i] = (gray + (b - gray) * sat_mult).clamp(0.0, 1.0);
            }
        }

        let new_arc = Arc::new(img);
        self.images[self.active_image_index] = new_arc;
        self.image_id = self.image_id.wrapping_add(1);
        self.status = Some((
            "✨ Tähtikuvan Pikaparannus suoritettu (ABE + SCNR + Auto-STF + Värit)!".to_string(),
            Color32::from_rgb(0, 255, 200),
        ));
    }

    pub fn apply_scnr(&mut self) {
        let Some(img) = self.active_image().cloned() else { return };
        self.push_undo("SCNR vihreän kohinan poisto");
        match Scnr::remove_green(&img, self.scnr_amount) {
            Ok(processed) => {
                self.replace_active_image(processed);
                self.image_id = self.image_id.wrapping_add(1);
                self.status = Some(("● SCNR vihreän kohinan poisto suoritettu.".to_string(), Color32::from_rgb(0, 240, 180)));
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
        match ImageSharpening::sharpen(&img, &self.sharpening_config) {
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

    pub fn run_pcc(&mut self) {
        let Some(img) = self.active_image().cloned() else { return };
        match PhotometricColorCalibrator::calibrate(&img, &self.pcc_config) {
            Ok(res) => {
                let tag = match self.pcc_config.mode {
                    PccMode::Pcc => "PCC",
                    PccMode::Spcc => "SPCC",
                };
                self.push_undo(&format!("Fotometrinen värikalibrointi ({})", tag));
                let mut calibrated = res.image.clone();
                calibrated.metadata.file_name = format!("{}_{}.fits", img.metadata.file_name.trim_end_matches(".fits"), tag);
                self.images.push(Arc::new(calibrated));
                self.active_image_index = self.images.len() - 1;
                self.image_id = self.image_id.wrapping_add(1);
                if let Some(i) = self.active_image() {
                    self.stf = StfParameters::compute_auto(i, false);
                }
                self.status = Some((
                    format!(
                        "🎯 {} valmis: R={:.3}×, G=1.000, B={:.3}× | {} tähteä (RMS {:.3}, T={:.0} K)",
                        tag, res.k_r, res.k_b, res.valid_stars, res.fit_rms, res.mean_star_temp_k
                    ),
                    Color32::from_rgb(0, 255, 180),
                ));
                self.last_pcc_result = Some(res);
            }
            Err(e) => {
                self.status = Some((format!("❌ PCC-virhe: {}", e), Color32::from_rgb(255, 90, 90)));
            }
        }
    }

    pub fn run_color_balance(&mut self) {
        let Some(img) = self.active_image().cloned() else { return };
        match HistogramProcessor::color_balance(&img, self.wb_r, self.wb_g, self.wb_b) {
            Ok(mut balanced) => {
                self.push_undo("Valkotasapainon säätö");
                balanced.metadata.file_name = format!("{}_ColorBal.fits", img.metadata.file_name.trim_end_matches(".fits"));
                self.images.push(Arc::new(balanced));
                self.active_image_index = self.images.len() - 1;
                self.image_id = self.image_id.wrapping_add(1);
                if let Some(i) = self.active_image() {
                    self.stf = StfParameters::compute_auto(i, false);
                }
                self.status = Some((format!("⚖ Valkotasapaino säädetty (R:{:.2}, G:{:.2}, B:{:.2}).", self.wb_r, self.wb_g, self.wb_b), Color32::from_rgb(0, 240, 180)));
            }
            Err(e) => {
                self.status = Some((format!("❌ Valkotasapainovirhe: {}", e), Color32::from_rgb(255, 90, 90)));
            }
        }
    }

    pub fn run_saturation(&mut self) {
        let Some(img) = self.active_image().cloned() else { return };
        match HistogramProcessor::adjust_saturation(&img, self.saturation_factor) {
            Ok(mut sat) => {
                self.push_undo("Värikylläisyyden säätö");
                sat.metadata.file_name = format!("{}_Sat.fits", img.metadata.file_name.trim_end_matches(".fits"));
                self.images.push(Arc::new(sat));
                self.active_image_index = self.images.len() - 1;
                self.image_id = self.image_id.wrapping_add(1);
                self.status = Some((format!("🎨 Värikylläisyys säädetty ({:.1}x).", self.saturation_factor), Color32::from_rgb(0, 240, 180)));
            }
            Err(e) => {
                self.status = Some((format!("❌ Kylläisyysvirhe: {}", e), Color32::from_rgb(255, 90, 90)));
            }
        }
    }

    pub fn run_dual_band_boost(&mut self) {
        let Some(img) = self.active_image().cloned() else { return };
        match HistogramProcessor::dual_band_boost(&img, self.ha_boost, self.oiii_boost) {
            Ok(mut boosted) => {
                self.push_undo("Dual-Band korostus");
                boosted.metadata.file_name = format!("{}_DualBand.fits", img.metadata.file_name.trim_end_matches(".fits"));
                self.images.push(Arc::new(boosted));
                self.active_image_index = self.images.len() - 1;
                self.image_id = self.image_id.wrapping_add(1);
                if let Some(i) = self.active_image() {
                    self.stf = StfParameters::compute_auto(i, false);
                }
                self.status = Some((format!("⚡ Dual-Band korostettu (Ha: {:.2}x, [OIII]: {:.2}x).", self.ha_boost, self.oiii_boost), Color32::from_rgb(0, 240, 180)));
            }
            Err(e) => {
                self.status = Some((format!("❌ Dual-band virhe: {}", e), Color32::from_rgb(255, 90, 90)));
            }
        }
    }

    pub fn run_reflection_boost(&mut self) {
        let Some(img) = self.active_image().cloned() else { return };
        match HistogramProcessor::reflection_nebula_boost(&img, self.reflection_blue_boost, self.reflection_cyan_boost, self.reflection_saturation) {
            Ok(mut boosted) => {
                self.push_undo("Heijastussumun korostus");
                boosted.metadata.file_name = format!("{}_ReflBoost.fits", img.metadata.file_name.trim_end_matches(".fits"));
                self.images.push(Arc::new(boosted));
                self.active_image_index = self.images.len() - 1;
                self.image_id = self.image_id.wrapping_add(1);
                if let Some(i) = self.active_image() {
                    self.stf = StfParameters::compute_auto(i, false);
                }
                self.status = Some((format!("🌌 Heijastussumu korostettu (Sininen: {:.1}x).", self.reflection_blue_boost), Color32::from_rgb(0, 240, 180)));
            }
            Err(e) => {
                self.status = Some((format!("❌ Heijastussumuvirhe: {}", e), Color32::from_rgb(255, 90, 90)));
            }
        }
    }

    pub fn run_manual_debayer(&mut self) {
        let Some(img) = self.active_image().cloned() else { return };
        if img.channels != 1 {
            self.status = Some(("Kuva on jo 3-kanavainen RGB.".to_string(), Color32::from_rgb(255, 180, 80)));
            return;
        }

        let pattern = self.selected_bayer_pattern.flipped_vertical(img.height);
        match Debayer::debayer(&img, pattern) {
            Ok(mut debayered) => {
                self.push_undo("Bayer-purku");
                debayered.metadata.file_name = format!("{}_RGB.fits", img.metadata.file_name.trim_end_matches(".fits"));
                self.images.push(Arc::new(debayered));
                self.active_image_index = self.images.len() - 1;
                self.image_id = self.image_id.wrapping_add(1);
                if let Some(i) = self.active_image() {
                    self.stf = StfParameters::compute_auto(i, false);
                }
                self.status = Some((format!("● Bayer-purku suoritettu (kuvio: {}).", self.selected_bayer_pattern.to_str()), Color32::from_rgb(0, 240, 180)));
            }
            Err(e) => {
                self.status = Some((format!("❌ Debayer-virhe: {}", e), Color32::from_rgb(255, 90, 90)));
            }
        }
    }

    pub fn run_star_recombination(&mut self) {
        let (Some(sl_idx), Some(st_idx)) = (self.star_recomb_starless_idx, self.star_recomb_stars_idx) else {
            self.status = Some(("Valitse sekä sumukuva (Starless) että tähtikuva (Stars).".to_string(), Color32::from_rgb(255, 180, 80)));
            return;
        };

        if sl_idx >= self.images.len() || st_idx >= self.images.len() {
            self.status = Some(("Virheellinen kuvan indeksi.".to_string(), Color32::from_rgb(255, 90, 90)));
            return;
        }

        let starless = self.images[sl_idx].clone();
        let stars = self.images[st_idx].clone();

        let cfg = StarRecombinationConfig {
            mode: self.star_recomb_mode,
            star_intensity: self.star_recomb_intensity,
            star_saturation: self.star_recomb_saturation,
            starless_weight: 1.0,
        };

        match StarRecombiner::recombine(&starless, &stars, &cfg) {
            Ok(mut res_img) => {
                self.push_undo("Tähtien ja sumun yhdistys (Screen Blend)");
                res_img.metadata.file_name = format!("{}_Recombined.fits", starless.metadata.file_name.trim_end_matches(".fits"));
                self.images.push(Arc::new(res_img));
                self.active_image_index = self.images.len() - 1;
                self.image_id = self.image_id.wrapping_add(1);
                if let Some(i) = self.active_image() {
                    self.stf = StfParameters::compute_auto(i, false);
                }
                self.status = Some(("🌟 Tähtien ja sumun Screen Blend -yhdistys valmis!".to_string(), Color32::from_rgb(0, 255, 180)));
            }
            Err(e) => {
                self.status = Some((format!("❌ Tähtien yhdistysvirhe: {}", e), Color32::from_rgb(255, 90, 90)));
            }
        }
    }

    pub fn run_channel_combination(&mut self) {
        let (Some(r_idx), Some(g_idx), Some(b_idx)) = (self.channel_r_index, self.channel_g_index, self.channel_b_index) else {
            self.status = Some(("Valitse vähintään R-, G- ja B-kanavat.".to_string(), Color32::from_rgb(255, 180, 80)));
            return;
        };

        let r_img = match self.images.get(r_idx) {
            Some(arc) => Arc::clone(arc),
            None => return,
        };
        let g_img = match self.images.get(g_idx) {
            Some(arc) => Arc::clone(arc),
            None => return,
        };
        let b_img = match self.images.get(b_idx) {
            Some(arc) => Arc::clone(arc),
            None => return,
        };
        let l_img = self.channel_l_index.and_then(|idx| self.images.get(idx).cloned());

        self.push_undo("Kanavayhdistys (LRGB/SHO)");

        match ChannelCombiner::combine(
            &r_img,
            &g_img,
            &b_img,
            l_img.as_deref(),
            &self.channel_combiner_config,
        ) {
            Ok(mut composite) => {
                let r_filt = r_img.metadata.filter_name.as_deref().unwrap_or("R");
                let g_filt = g_img.metadata.filter_name.as_deref().unwrap_or("G");
                let b_filt = b_img.metadata.filter_name.as_deref().unwrap_or("B");

                let name = if l_img.is_some() {
                    "Composite_LRGB.fits".to_string()
                } else if r_filt == "SII" && g_filt == "Ha" && b_filt == "OIII" {
                    "Composite_SHO.fits".to_string()
                } else if r_filt == "Ha" && (g_filt == "OIII" || b_filt == "OIII") {
                    "Composite_HOO.fits".to_string()
                } else {
                    "Composite_RGB.fits".to_string()
                };

                composite.metadata.file_name = name;
                self.images.push(Arc::new(composite));
                self.active_image_index = self.images.len() - 1;
                self.image_id = self.image_id.wrapping_add(1);
                if let Some(i) = self.active_image() {
                    self.stf = StfParameters::compute_auto(i, false);
                }
                self.viewer.reset_view();
                self.status = Some(("🌈 Kanavat yhdistetty onnistuneesti värikuvaksi!".to_string(), Color32::from_rgb(0, 255, 180)));
            }
            Err(e) => {
                self.status = Some((format!("❌ Kanavayhdistysvirhe: {}", e), Color32::from_rgb(255, 90, 90)));
            }
        }
    }

    pub fn apply_palette_preset(&mut self, preset: &str) {
        match preset {
            "LRGB" => {
                self.channel_r_index = self.find_image_by_filter(&["R", "RED"]);
                self.channel_g_index = self.find_image_by_filter(&["G", "GREEN"]);
                self.channel_b_index = self.find_image_by_filter(&["B", "BLUE"]);
                self.channel_l_index = self.find_image_by_filter(&["L", "LUM", "LUMINANCE", "CLEAR"]);
                self.status = Some(("🔭 Asetettu LRGB-paletti.".to_string(), Color32::from_rgb(0, 230, 255)));
            }
            "SHO" => {
                self.channel_r_index = self.find_image_by_filter(&["SII", "S2"]);
                self.channel_g_index = self.find_image_by_filter(&["HA", "HALPHA"]);
                self.channel_b_index = self.find_image_by_filter(&["OIII", "O3"]);
                self.channel_l_index = None;
                self.status = Some(("🌌 Asetettu SHO (Hubble) -paletti: R=SII, G=Ha, B=OIII.".to_string(), Color32::from_rgb(255, 200, 100)));
            }
            "HOO" => {
                self.channel_r_index = self.find_image_by_filter(&["HA", "HALPHA"]);
                let oiii_idx = self.find_image_by_filter(&["OIII", "O3"]);
                self.channel_g_index = oiii_idx;
                self.channel_b_index = oiii_idx;
                self.channel_l_index = None;
                self.status = Some(("🔴 Asetettu HOO (Bicolor) -paletti: R=Ha, G=OIII, B=OIII.".to_string(), Color32::from_rgb(100, 230, 255)));
            }
            "HSO" => {
                self.channel_r_index = self.find_image_by_filter(&["HA", "HALPHA"]);
                self.channel_g_index = self.find_image_by_filter(&["SII", "S2"]);
                self.channel_b_index = self.find_image_by_filter(&["OIII", "O3"]);
                self.channel_l_index = None;
                self.status = Some(("⚡ Asetettu HSO-paletti: R=Ha, G=SII, B=OIII.".to_string(), Color32::from_rgb(0, 240, 180)));
            }
            _ => {}
        }
    }

    pub fn find_image_by_filter(&self, targets: &[&str]) -> Option<usize> {
        for (i, img) in self.images.iter().enumerate() {
            if let Some(f) = &img.metadata.filter_name {
                let f_up = f.to_uppercase();
                for &t in targets {
                    if f_up == t || f_up.contains(t) {
                        return Some(i);
                    }
                }
            }
            let fname_up = img.metadata.file_name.to_uppercase();
            for &t in targets {
                if fname_up.contains(t) {
                    return Some(i);
                }
            }
        }
        None
    }

    pub fn start_syqon_task(&mut self, task: SyQonTask) {
        let active = match self.active_image() {
            Some(img) => img.clone(),
            None => {
                self.status = Some(("Ei valittua kuvaa SyQon AI -käsittelylle.".to_string(), Color32::from_rgb(255, 180, 80)));
                return;
            }
        };

        if self.is_syqon_running {
            return;
        }

        self.syqon_cancel.store(false, Ordering::SeqCst);
        let progress_arc = Arc::clone(&self.syqon_progress);
        *progress_arc.lock().unwrap() = Some(SyQonProgress {
            stage: "Valmistellaan".to_string(),
            detail: "Käynnistetään SyQon Neural AI...".to_string(),
            fraction: 0.05,
        });

        let cancel_token = Arc::clone(&self.syqon_cancel);
        let simulate = self.syqon_simulate || !self.syqon_cli_available;
        let (tx, rx) = std::sync::mpsc::channel();
        self.syqon_rx = Some(rx);
        self.is_syqon_running = true;

        let on_progress = Arc::new(move |p: SyQonProgress| {
            if let Ok(mut lock) = progress_arc.lock() {
                *lock = Some(p);
            }
        });

        std::thread::spawn(move || {
            let res = SyQonEngine::run(
                &active,
                &task,
                Some(on_progress),
                cancel_token,
                simulate,
            );
            let _ = tx.send(res);
        });
    }

    pub fn start_cosmic_clarity_task(&mut self, task: CosmicClarityTask) {
        let active = match self.active_image() {
            Some(img) => img.clone(),
            None => {
                self.status = Some((
                    "Ei valittua kuvaa Cosmic Clarity AI -käsittelylle.".to_string(),
                    Color32::from_rgb(255, 180, 80),
                ));
                return;
            }
        };

        if self.is_cc_running || self.is_syqon_running {
            return;
        }

        if !self.cc_tools.any_available() {
            self.status = Some((
                "Cosmic Clarity Suitea ei löytynyt. Valitse asennuskansio ensin.".to_string(),
                Color32::from_rgb(255, 160, 80),
            ));
            return;
        }

        self.cc_cancel.store(false, Ordering::SeqCst);
        let progress_arc = Arc::clone(&self.cc_progress);
        *progress_arc.lock().unwrap() = Some(CosmicClarityProgress {
            stage: "Cosmic Clarity AI".to_string(),
            detail: "Käynnistetään Seti Astro Cosmic Clarity...".to_string(),
            fraction: 0.04,
        });

        let cancel_token = Arc::clone(&self.cc_cancel);
        let tools = self.cc_tools.clone();
        let (tx, rx) = std::sync::mpsc::channel();
        self.cc_rx = Some(rx);
        self.is_cc_running = true;

        let on_progress = Arc::new(move |p: CosmicClarityProgress| {
            if let Ok(mut lock) = progress_arc.lock() {
                *lock = Some(p);
            }
        });

        std::thread::spawn(move || {
            let res = CosmicClarityEngine::run(
                &active,
                &task,
                &tools,
                Some(on_progress),
                cancel_token,
            );
            let _ = tx.send(res);
        });
    }

    pub fn rotate_active_90_cw(&mut self) {
        let Some(img) = self.active_image().cloned() else { return };
        self.push_undo("Pyöritys 90° CW");
        let rotated = img.rotate_90_cw();
        self.replace_active_image(rotated);
        self.viewer.reset_view();
        self.status = Some(("↷ Pyöritetty 90° myötäpäivään.".to_string(), Color32::from_rgb(0, 240, 180)));
    }

    pub fn rotate_active_90_ccw(&mut self) {
        let Some(img) = self.active_image().cloned() else { return };
        self.push_undo("Pyöritys 90° CCW");
        let rotated = img.rotate_90_ccw();
        self.replace_active_image(rotated);
        self.viewer.reset_view();
        self.status = Some(("↶ Pyöritetty 90° vastapäivään.".to_string(), Color32::from_rgb(0, 240, 180)));
    }

    pub fn rotate_active_180(&mut self) {
        let Some(img) = self.active_image().cloned() else { return };
        self.push_undo("Pyöritys 180°");
        let rotated = img.rotate_180();
        self.replace_active_image(rotated);
        self.viewer.reset_view();
        self.status = Some(("↻ Pyöritetty 180°.".to_string(), Color32::from_rgb(0, 240, 180)));
    }

    pub fn flip_active_horizontal(&mut self) {
        let Some(img) = self.active_image().cloned() else { return };
        self.push_undo("Peilaa vaakasuunnassa");
        let flipped = img.flip_horizontal();
        self.replace_active_image(flipped);
        self.viewer.reset_view();
        self.status = Some(("⇄ Peilattu vaakasuunnassa.".to_string(), Color32::from_rgb(0, 240, 180)));
    }

    pub fn flip_active_vertical(&mut self) {
        let Some(img) = self.active_image().cloned() else { return };
        self.push_undo("Peilaa pystysuunnassa");
        let flipped = img.flip_vertical();
        self.replace_active_image(flipped);
        self.viewer.reset_view();
        self.status = Some(("⇅ Peilattu pystysuunnassa.".to_string(), Color32::from_rgb(0, 240, 180)));
    }

    pub fn rotate_active_arbitrary(&mut self, angle: f32, auto_crop: bool) {
        let Some(img) = self.active_image().cloned() else { return };
        self.push_undo(&format!("Vapaa pyöritys {:.1}°", angle));
        match img.rotate_arbitrary(angle, auto_crop) {
            Ok(rotated) => {
                self.replace_active_image(rotated);
                self.viewer.reset_view();
                self.status = Some((format!("🔄 Pyöritetty {:.1}° (auto-crop: {}).", angle, auto_crop), Color32::from_rgb(0, 240, 180)));
            }
            Err(e) => {
                self.status = Some((format!("❌ Pyöritysvirhe: {}", e), Color32::from_rgb(255, 90, 90)));
            }
        }
    }

    pub fn run_auto_crop(&mut self) {
        let Some(img) = self.active_image().cloned() else { return };
        match img.auto_crop() {
            Ok(cropped) => {
                self.push_undo("Automaattinen rajaus (Auto-Crop)");
                self.replace_active_image(cropped);
                self.viewer.reset_view();
                self.status = Some(("✂ Mustat reunat rajattu automaattisesti.".to_string(), Color32::from_rgb(0, 240, 180)));
            }
            Err(e) => {
                self.status = Some((format!("❌ Auto-crop virhe: {}", e), Color32::from_rgb(255, 90, 90)));
            }
        }
    }

    pub fn solve_active_image_wcs_local(&mut self) {
        let Some(img) = self.active_image().cloned() else {
            self.status = Some(("Avaa kuva ennen tähtikentän tunnistusta.".to_string(), Color32::from_rgb(255, 180, 80)));
            return;
        };

        let fallback: Option<(f64, f64, &str)> = if let Some(idx) = self.wcs_manual_target_idx {
            self.sky_catalog.get(idx).map(|o| (o.ra_hours, o.dec_deg, o.name.as_str()))
        } else {
            None
        };

        let mut sol = PlateSolver::solve(&img, &self.sky_catalog, fallback);
        sol.populate_catalog_objects(&self.sky_catalog);

        let (fov_w, fov_h) = sol.fov_deg();
        self.status = Some((
            format!(
                "📐 Plate Solve valmis: {} {} | FOV {:.2}°×{:.2}° | {} tähteä, {} DSO-kohdetta ({})",
                format_ra(sol.center_ra_hours),
                format_dec(sol.center_dec_deg),
                fov_w,
                fov_h,
                sol.detected_stars.len(),
                sol.matched_objects.len(),
                sol.solver_source
            ),
            Color32::from_rgb(0, 240, 255),
        ));
        self.wcs_solution = Some(sol);
        self.annotation_config.enabled = true;
    }

    pub fn solve_active_image_wcs_online(&mut self) {
        if self.is_wcs_online_solving {
            return;
        }

        let Some(img) = self.active_image().cloned() else {
            self.status = Some(("Avaa kuva ensin verkkopohjaista Plate Solvea varten.".to_string(), Color32::from_rgb(255, 180, 80)));
            return;
        };

        if self.astrometry_config.api_key.trim().is_empty() {
            self.show_astrometry_dialog = true;
            self.status = Some(("Syötä Astrometry.net API-avain aloittaaksesi verkkoratkaisun.".to_string(), Color32::from_rgb(255, 200, 100)));
            return;
        }

        let fallback = if let Some(idx) = self.wcs_manual_target_idx {
            self.sky_catalog.get(idx).map(|o| (o.ra_hours, o.dec_deg, format!("{} – {}", o.id, o.name)))
        } else {
            None
        };

        let (tx, rx) = std::sync::mpsc::channel();
        self.wcs_online_rx = Some(rx);
        self.is_wcs_online_solving = true;

        let status_arc = Arc::new(Mutex::new("Valmistellaan kuvaa Astrometry.nettiin...".to_string()));
        self.wcs_online_status = Arc::clone(&status_arc);

        let cancel_arc = Arc::new(AtomicBool::new(false));
        self.wcs_online_cancel = Some(Arc::clone(&cancel_arc));

        let img_clone = img;
        let cfg_clone = self.astrometry_config.clone();
        let cat_clone = self.sky_catalog.clone();

        self.status = Some(("🌐 Aloitetaan kentän verkkoratkaisu (Astrometry.net)...".to_string(), Color32::from_rgb(0, 230, 255)));

        std::thread::spawn(move || {
            let status_sink = Arc::clone(&status_arc);
            let on_status: Option<Arc<dyn Fn(&str) + Send + Sync>> = Some(Arc::new(move |msg: &str| {
                if let Ok(mut lock) = status_sink.lock() {
                    *lock = msg.to_string();
                }
            }));

            let res = AstrometryNetSolver::solve_online(
                &img_clone,
                &cfg_clone,
                &cat_clone,
                fallback.as_ref().map(|(r, d, n)| (*r, *d, n.as_str())),
                Some(cancel_arc),
                on_status,
            );
            let _ = tx.send(res);
        });
    }

    pub fn cancel_wcs_online_solve(&mut self) {
        if let Some(cancel) = &self.wcs_online_cancel {
            cancel.store(true, Ordering::SeqCst);
        }
        self.is_wcs_online_solving = false;
        self.status = Some(("Astrometry.net verkkoratkaisu peruutettu.".to_string(), Color32::from_rgb(255, 180, 80)));
    }

    pub fn apply_curves_to_active_image(&mut self) {
        let Some(img) = self.active_image().cloned() else { return };
        if self.curves.is_identity() {
            self.status = Some(("Käyrät ovat suoria (ei muutoksia sovellettavaksi).".to_string(), Color32::from_rgb(255, 180, 80)));
            return;
        }

        self.push_undo("Käyrämuunnos");
        let processed = self.curves.apply_to_image(&img);
        self.replace_active_image(processed);
        self.curves.reset_all();
        self.image_id = self.image_id.wrapping_add(1);
        self.status = Some(("✨ Käyrämuunnos sovellettu pysyvästi kuvaan.".to_string(), Color32::from_rgb(0, 240, 180)));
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

        let scale = self.stacking_config.drizzle_scale.clamp(1, 4);
        let drizzle_str = if scale > 1 { format!(" ({}x Drizzle)", scale) } else { "".to_string() };
        self.status = Some((
            format!("⏳ Pinotaan {} osakuvaa taustalla{}...", total_frames, drizzle_str),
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
                let drizzle_tag = if config.drizzle_scale > 1 { format!("_{}xDrizzle", config.drizzle_scale) } else { "".to_string() };
                if let Some(ref f) = filt_tag {
                    img.metadata.file_name = format!("Master_Stack_{}_{}frames{}.fits", f, total_frames, drizzle_tag);
                    img.metadata.filter_name = Some(f.clone());
                } else {
                    img.metadata.file_name = format!("Master_Stack_{}_frames{}.fits", total_frames, drizzle_tag);
                }
                img
            });
            let _ = tx.send((res_with_name, duration));
        });
    }

    pub fn run_mosaic_stitching(&mut self) {
        if self.images.len() < 2 {
            self.status = Some(("Mosaiikin yhdistämiseen tarvitaan vähintään kaksi kuvaa.".to_string(), Color32::from_rgb(255, 180, 80)));
            return;
        }

        if self.is_stacking {
            return;
        }

        self.is_stacking = true;
        self.stacking_cancel.store(false, Ordering::SeqCst);

        let progress_arc = Arc::clone(&self.stacking_progress);
        *progress_arc.lock().unwrap() = Some(StackingProgress {
            stage: "Alustetaan mosaiikkia".to_string(),
            detail: format!("Valmistellaan {} paneelia yhdistämiseen", self.images.len()),
            fraction: 0.0,
        });

        self.status = Some((format!("⏳ Yhdistetään {} mosaiikkipaneelia taustalla...", self.images.len()), Color32::from_rgb(0, 230, 255)));

        let panels = self.images.clone();
        let config = self.mosaic_config.clone();
        let cancel_token = Arc::clone(&self.stacking_cancel);

        let (tx, rx) = std::sync::mpsc::channel();
        self.stacking_rx = Some(rx);

        let start = Instant::now();

        std::thread::spawn(move || {
            let on_progress = {
                let progress_arc = Arc::clone(&progress_arc);
                Box::new(move |p: crate::processing::mosaic_stitcher::MosaicStitchProgress| {
                    if let Ok(mut lock) = progress_arc.lock() {
                        *lock = Some(StackingProgress {
                            stage: p.stage,
                            detail: p.detail,
                            fraction: p.fraction,
                        });
                    }
                })
            };

            let res = MosaicStitcher::stitch(&panels, &config, Some(on_progress), cancel_token);
            let duration = start.elapsed();
            let res_with_name = res.map(|mut img| {
                img.metadata.file_name = format!("Master_Mosaic_{}_panels.fits", panels.len());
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
                            let scale = self.stacking_config.drizzle_scale.clamp(1, 4);
                            let drizzle_str = if scale > 1 { format!(" [{}x Drizzle]", scale) } else { "".to_string() };
                            self.status = Some((
                                format!("🎉 Pinoaminen valmis! {} kuvaa yhdistetty master-kuvaksi{} (kesto: {:.1} s).", total_stacked, drizzle_str, duration.as_secs_f32()),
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

        // Poll background SyQon AI completion
        if self.is_syqon_running {
            ui.ctx().request_repaint();
            if let Some(rx) = &self.syqon_rx {
                if let Ok(result) = rx.try_recv() {
                    self.is_syqon_running = false;
                    self.syqon_rx = None;
                    if let Ok(mut lock) = self.syqon_progress.lock() {
                        *lock = None;
                    }
                    match result {
                        Ok(syq_res) => {
                            self.push_undo(&syq_res.description);
                            let desc = syq_res.description.clone();
                            self.images.push(Arc::new(syq_res.primary));
                            self.active_image_index = self.images.len() - 1;
                            if let Some(sec) = syq_res.secondary {
                                self.images.push(Arc::new(sec));
                            }
                            self.image_id = self.image_id.wrapping_add(1);
                            if let Some(img_arc) = self.images.get(self.active_image_index).cloned() {
                                self.original_image = Some((*img_arc).clone());
                                self.stf = StfParameters::compute_auto(&img_arc, false);
                            }
                            self.viewer.reset_view();
                            self.status = Some((format!("✨ {}", desc), Color32::from_rgb(0, 255, 180)));
                        }
                        Err(e) => {
                            self.status = Some((format!("❌ SyQon AI -virhe: {}", e), Color32::from_rgb(255, 90, 90)));
                        }
                    }
                }
            }
        }

        // Poll background Cosmic Clarity AI completion
        if self.is_cc_running {
            ui.ctx().request_repaint();
            if let Some(rx) = &self.cc_rx {
                if let Ok(result) = rx.try_recv() {
                    self.is_cc_running = false;
                    self.cc_rx = None;
                    if let Ok(mut lock) = self.cc_progress.lock() {
                        *lock = None;
                    }
                    match result {
                        Ok(cc_res) => {
                            self.push_undo(&cc_res.description);
                            let desc = cc_res.description.clone();
                            self.images.push(Arc::new(cc_res.primary));
                            self.active_image_index = self.images.len() - 1;
                            if let Some(sec) = cc_res.secondary {
                                self.images.push(Arc::new(sec));
                            }
                            self.image_id = self.image_id.wrapping_add(1);
                            if let Some(img_arc) = self.images.get(self.active_image_index).cloned() {
                                self.original_image = Some((*img_arc).clone());
                                self.stf = StfParameters::compute_auto(&img_arc, false);
                            }
                            self.viewer.reset_view();
                            self.status = Some((format!("💫 {}", desc), Color32::from_rgb(0, 255, 190)));
                        }
                        Err(e) => {
                            self.status = Some((format!("❌ Cosmic Clarity -virhe: {}", e), Color32::from_rgb(255, 90, 90)));
                        }
                    }
                }
            }
        }

        // Poll background Astrometry.net online plate solving
        if self.is_wcs_online_solving {
            ui.ctx().request_repaint();
            if let Some(rx) = &self.wcs_online_rx {
                if let Ok(result) = rx.try_recv() {
                    self.is_wcs_online_solving = false;
                    self.wcs_online_rx = None;
                    self.wcs_online_cancel = None;
                    match result {
                        Ok(mut sol) => {
                            sol.populate_catalog_objects(&self.sky_catalog);
                            let (fov_w, fov_h) = sol.fov_deg();
                            self.status = Some((
                                format!(
                                    "📐 Astrometry.net Plate Solve valmis: FOV {:.2}°×{:.2}° | {} tähteä, {} DSO-kohdetta ({})",
                                    fov_w, fov_h, sol.detected_stars.len(), sol.matched_objects.len(), sol.solver_source
                                ),
                                Color32::from_rgb(0, 240, 255),
                            ));
                            self.wcs_solution = Some(sol);
                            self.annotation_config.enabled = true;
                        }
                        Err(e) => {
                            self.status = Some((format!("❌ Astrometry.net -virhe: {}", e), Color32::from_rgb(255, 90, 90)));
                        }
                    }
                }
            }
        }

        // Astrometry.net API Settings Dialog
        if self.show_astrometry_dialog {
            let mut open = self.show_astrometry_dialog;
            egui::Window::new("⚙ Astrometry.net API-asetukset")
                .open(&mut open)
                .resizable(false)
                .show(ui.ctx(), |ui| {
                    ui.label("Astrometry.net mahdollistaa kuvan sokean verkkotunnistuksen (Blind Plate Solve).");
                    ui.add_space(6.0);
                    ui.horizontal(|ui| {
                        ui.label("API-avain:");
                        ui.text_edit_singleline(&mut self.astrometry_config.api_key);
                    });
                    ui.add_space(4.0);
                    ui.label(RichText::new("Hanki ilmainen API-avain rekisteröitymällä osoitteessa nova.astrometry.net.").small().color(Color32::from_rgb(160, 185, 220)));
                    if ui.button("🌐 Avaa nova.astrometry.net").clicked() {
                        ui.ctx().open_url(egui::OpenUrl::new_tab("https://nova.astrometry.net"));
                    }
                });
            self.show_astrometry_dialog = open;
        }

        // Floating Curves Window
        if self.show_curves_window {
            let mut open = self.show_curves_window;
            egui::Window::new("📈 PCHIP Käyrätyökalu")
                .open(&mut open)
                .default_width(340.0)
                .show(ui.ctx(), |ui| {
                    self.ui_curves_editor(ui);
                });
            self.show_curves_window = open;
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
                RichText::new("Ammattitason osakuvien pinoaminen, SyQon AI -työkalut, taustakohinan poisto ja histogrammin venytys.")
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
                    RichText::new("📚 Monikuva-pinoaminen (Tuo osakuvat listaan)")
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
                    RichText::new("💡 Vinkki: Kuvat ladataan rinnakkaisesti taustalla. Voit myös raahata tiedostoja suoraan ikkunaan!")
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

                    // Magic Astro Polish 1-click button
                    let magic_btn = egui::Button::new(
                        RichText::new("✨ Tähtikuvan Pikaparannus")
                            .color(Color32::from_rgb(0, 255, 230))
                            .strong()
                    )
                    .fill(Color32::from_rgb(18, 42, 60))
                    .stroke(Stroke::new(1.2_f32, Color32::from_rgb(0, 230, 255)));

                    if ui.add(magic_btn)
                        .on_hover_text("Automaattinen 1-klikkauksen käsittelyketju:\n• ABE taustangradientin tasoitus\n• SCNR vihreän sensorikohinan poisto\n• Auto-STF histogrammivenytys\n• Värikylläisyyden korostus (+25%)")
                        .clicked()
                    {
                        self.magic_astro_polish();
                    }

                    // Before/After comparison toggle
                    if self.original_image.is_some() {
                        let compare_text = if self.show_original_preview {
                            "👁 Näytä käsitelty"
                        } else {
                            "👁 Vertaa alkuperäiseen"
                        };
                        let compare_color = if self.show_original_preview {
                            Color32::from_rgb(255, 215, 80)
                        } else {
                            Color32::from_rgb(200, 230, 255)
                        };
                        if ui.add(egui::Button::new(RichText::new(compare_text).color(compare_color).strong()))
                            .on_hover_text("Vertaile käsiteltyä kuvaa muokkaamattomaan alkuperäiseen")
                            .clicked()
                        {
                            self.show_original_preview = !self.show_original_preview;
                            self.image_id = self.image_id.wrapping_add(1);
                        }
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

                    // Status Pill (Right-aligned, safely truncated, no collision)
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if let Some((msg, color)) = &self.status {
                            let avail = ui.available_width().max(0.0);
                            if avail > 60.0 {
                                egui::Frame::NONE
                                    .fill(Color32::from_rgba_unmultiplied(16, 22, 34, 230))
                                    .stroke(Stroke::new(1.0_f32, Color32::from_rgba_unmultiplied(color.r(), color.g(), color.b(), 130)))
                                    .corner_radius(6.0)
                                    .inner_margin(egui::Margin::symmetric(10, 4))
                                    .show(ui, |ui| {
                                        ui.add(
                                            egui::Label::new(
                                                RichText::new(msg)
                                                    .color(*color)
                                                    .strong()
                                                    .size(12.5)
                                            )
                                            .truncate()
                                        )
                                        .on_hover_text(msg);
                                    });
                            }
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
            .exact_width(380.0)
            .frame(egui::Frame::NONE.fill(Color32::from_rgb(12, 16, 26)).inner_margin(egui::Margin::symmetric(14, 12)))
            .show_inside(ui, |ui| {
                self.ui_tool_panel(ui);
            });

        // Center Panel: Interactive Image Viewer Canvas
        egui::CentralPanel::default()
            .frame(egui::Frame::NONE.fill(Color32::from_rgb(8, 10, 16)))
            .show_inside(ui, |ui| {
                let active_arc = if self.show_original_preview && self.original_image.is_some() {
                    self.original_image.as_ref().map(|img| Arc::new(img.clone()))
                } else {
                    self.images.get(self.active_image_index).cloned()
                };
                let img_ref = active_arc.as_deref();

                let annotation = if self.annotation_config.enabled {
                    self.wcs_solution.as_ref().map(|sol| (&self.annotation_config, sol))
                } else {
                    None
                };

                let (probe, crop_action) = self.viewer.show(
                    ui,
                    img_ref,
                    &self.stf,
                    self.image_id,
                    Some(&self.curves),
                    Some(&mut self.crop_state),
                    annotation,
                );

                if self.show_original_preview {
                    ui.painter().text(
                        egui::pos2(ui.available_rect_before_wrap().left() + 15.0, ui.available_rect_before_wrap().top() + 15.0),
                        egui::Align2::LEFT_TOP,
                        "👁 ESITETÄÄN ALKUPERÄISTÄ KUVAA (RAAKA)",
                        egui::FontId::proportional(14.0),
                        Color32::from_rgb(255, 215, 80),
                    );
                }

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
                                    self.status = Some((format!("✂ Rajattu kokoon {} × {} px", px_w, px_h), Color32::from_rgb(0, 240, 180)));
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

                // Pixel Probe floating bar at bottom of central canvas
                if let Some((px, py, vals)) = probe {
                    let probe_txt = if vals.len() >= 3 {
                        format!("📍 X: {}, Y: {} | R: {:.3}, G: {:.3}, B: {:.3} | ADU: {:.0}", px, py, vals[0], vals[1], vals[2], vals[0] * 65535.0)
                    } else if !vals.is_empty() {
                        format!("📍 X: {}, Y: {} | M: {:.3} | ADU: {:.0}", px, py, vals[0], vals[0] * 65535.0)
                    } else {
                        String::new()
                    };

                    if !probe_txt.is_empty() {
                        let probe_pos = egui::pos2(ui.max_rect().min.x + 16.0, ui.max_rect().max.y - 48.0);
                        egui::Area::new(egui::Id::new("probe_area"))
                            .fixed_pos(probe_pos)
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

                // Floating Zoom Controls bar at bottom-right of central canvas
                if self.active_image().is_some() {
                    let zoom_pos = egui::pos2(ui.max_rect().max.x - 275.0, ui.max_rect().max.y - 48.0);
                    egui::Area::new(egui::Id::new("canvas_zoom_pill"))
                        .fixed_pos(zoom_pos)
                        .show(ui.ctx(), |ui| {
                            egui::Frame::NONE
                                .fill(Color32::from_rgba_unmultiplied(10, 14, 22, 230))
                                .stroke(Stroke::new(1.0_f32, Color32::from_rgb(32, 45, 68)))
                                .corner_radius(6.0)
                                .inner_margin(egui::Margin::symmetric(10, 5))
                                .show(ui, |ui| {
                                    ui.horizontal(|ui| {
                                        if ui.small_button("🔍 Sovita").on_hover_text("Sovita kuva näyttöön").clicked() {
                                            self.viewer.reset_view();
                                        }
                                        if ui.small_button("1:1").on_hover_text("Todellinen pikselikoko (100%)").clicked() {
                                            self.viewer.set_1_to_1();
                                        }
                                        if ui.small_button("50%").clicked() {
                                            self.viewer.set_zoom(0.5);
                                        }
                                        if ui.small_button("200%").clicked() {
                                            self.viewer.set_zoom(2.0);
                                        }
                                        ui.separator();
                                        if ui.small_button("−").on_hover_text("Loitonna kuvaa").clicked() {
                                            self.viewer.set_zoom((self.viewer.zoom * 0.8).clamp(0.02, 50.0));
                                        }
                                        ui.label(
                                            RichText::new(format!("{:.0}%", self.viewer.zoom * 100.0))
                                                .monospace()
                                                .strong()
                                                .color(Color32::from_rgb(0, 240, 255))
                                                .size(12.0),
                                        );
                                        if ui.small_button("+").on_hover_text("Lähennä kuvaa").clicked() {
                                            self.viewer.set_zoom((self.viewer.zoom * 1.25).clamp(0.02, 50.0));
                                        }
                                    });
                                });
                        });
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
                    .add_enabled(!self.images.is_empty() && !self.is_loading_files && !self.is_stacking && !self.is_syqon_running && !self.is_cc_running, egui::Button::new("🗑").small())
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

        // If SyQon running in background
        if self.is_syqon_running {
            let frame = egui::Frame::NONE
                .fill(Color32::from_rgb(18, 36, 48))
                .stroke(Stroke::new(1.0_f32, Color32::from_rgb(120, 230, 200)))
                .corner_radius(6.0)
                .inner_margin(egui::Margin::symmetric(8, 6));

            frame.show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label(RichText::new("SyQon AI käynnissä...").color(Color32::from_rgb(120, 230, 200)).strong());
                });
                if let Ok(lock) = self.syqon_progress.lock() {
                    if let Some(p) = lock.as_ref() {
                        ui.label(RichText::new(&p.stage).small().color(Color32::from_rgb(200, 240, 230)));
                        ui.add(egui::ProgressBar::new(p.fraction).show_percentage().animate(true));
                    }
                }
                if ui.small_button(RichText::new("⛔ Peruuta").color(Color32::from_rgb(255, 100, 100))).clicked() {
                    self.syqon_cancel.store(true, Ordering::SeqCst);
                }
            });
            ui.add_space(6.0);
        }

        // If Cosmic Clarity AI running in background
        if self.is_cc_running {
            let frame = egui::Frame::NONE
                .fill(Color32::from_rgb(24, 24, 52))
                .stroke(Stroke::new(1.0_f32, Color32::from_rgb(170, 140, 255)))
                .corner_radius(6.0)
                .inner_margin(egui::Margin::symmetric(8, 6));

            frame.show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label(RichText::new("Cosmic Clarity AI käynnissä...").color(Color32::from_rgb(190, 165, 255)).strong());
                });
                if let Ok(lock) = self.cc_progress.lock() {
                    if let Some(p) = lock.as_ref() {
                        ui.label(RichText::new(&p.stage).small().color(Color32::from_rgb(225, 215, 255)));
                        if !p.detail.is_empty() {
                            ui.label(RichText::new(&p.detail).small().color(Color32::from_rgb(165, 185, 220)));
                        }
                        ui.add(egui::ProgressBar::new(p.fraction).show_percentage().animate(true));
                    }
                }
                if ui.small_button(RichText::new("⛔ Peruuta").color(Color32::from_rgb(255, 100, 100))).clicked() {
                    self.cc_cancel.store(true, Ordering::SeqCst);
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
                RichText::new(format!("📚 Siirry pinoamiseen ({} kpl)", self.images.len()))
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
        ui.heading(RichText::new("🛠 Käsittelytyökalut").color(Color32::from_rgb(0, 230, 255)).strong().size(17.0));
        ui.add_space(4.0);

        // Tool Selector Tabs
        ui.horizontal_wrapped(|ui| {
            let mut tab_btn = |ui: &mut Ui, label: &str, tool: StudioTool| {
                let is_sel = self.active_tool == tool;
                let col = if is_sel { Color32::from_rgb(0, 240, 255) } else { Color32::from_rgb(205, 225, 250) };
                let bg = if is_sel { Color32::from_rgba_unmultiplied(0, 200, 255, 35) } else { Color32::from_rgb(18, 24, 36) };
                let stroke = if is_sel { Stroke::new(1.2_f32, Color32::from_rgb(0, 230, 255)) } else { Stroke::new(0.8_f32, Color32::from_rgb(35, 45, 65)) };
                if ui.add(egui::Button::new(RichText::new(label).color(col).strong().size(11.5)).fill(bg).stroke(stroke)).clicked() {
                    self.active_tool = tool;
                }
            };

            tab_btn(ui, "📚 Pinoa", StudioTool::Stacking);
            tab_btn(ui, "🔬 SyQon AI", StudioTool::SyQon);
            tab_btn(ui, "💫 Cosmic Clarity", StudioTool::CosmicClarity);
            tab_btn(ui, "🌟 Tähdet", StudioTool::Stars);
            tab_btn(ui, "🌈 Värit", StudioTool::Colors);
            tab_btn(ui, "✨ Venytys", StudioTool::Stretch);
            tab_btn(ui, "☀ Tausta", StudioTool::Background);
            tab_btn(ui, "✂ Geometria", StudioTool::Geometry);
            tab_btn(ui, "📐 Astrometria", StudioTool::PlateSolve);
            tab_btn(ui, "ℹ Info", StudioTool::Metadata);
        });

        ui.add_space(6.0);
        ui.separator();
        ui.add_space(8.0);

        egui::ScrollArea::vertical().show(ui, |ui| match self.active_tool {
            StudioTool::Stacking => self.ui_tool_stacking(ui),
            StudioTool::SyQon => self.ui_tool_syqon(ui),
            StudioTool::CosmicClarity => self.ui_tool_cosmic_clarity(ui),
            StudioTool::Stars => self.ui_tool_stars(ui),
            StudioTool::Colors => self.ui_tool_colors(ui),
            StudioTool::Stretch => self.ui_tool_stretch(ui),
            StudioTool::Background => self.ui_tool_background(ui),
            StudioTool::Geometry => self.ui_tool_geometry(ui),
            StudioTool::PlateSolve => self.ui_tool_platesolve(ui),
            StudioTool::Metadata => self.ui_tool_metadata(ui),
        });
    }

    fn ui_tool_stacking(&mut self, ui: &mut Ui) {
        ui.horizontal(|ui| {
            ui.selectable_value(&mut self.stacking_subtab, StackingSubTab::Standard, "🌌 Pinoaminen");
            ui.selectable_value(&mut self.stacking_subtab, StackingSubTab::Mosaic, "🖼 Mosaiikit");
        });
        ui.separator();
        ui.add_space(6.0);

        match self.stacking_subtab {
            StackingSubTab::Standard => self.ui_stacking_subtab_standard(ui),
            StackingSubTab::Mosaic => self.ui_stacking_subtab_mosaic(ui),
        }
    }

    fn ui_stacking_subtab_standard(&mut self, ui: &mut Ui) {
        ui.heading(RichText::new("📚 Monikuva-pinoaminen (Stacking)").color(Color32::from_rgb(80, 220, 255)).strong().size(15.5));
        ui.label(RichText::new("Yhdistää osakuvat master-kuvaksi. Kohina vaimenee ja heikot sumut ja yksityiskohdat nousevat esille.").small().color(Color32::from_rgb(180, 205, 235)));
        ui.add_space(8.0);

        let count = self.images.len();
        ui.group(|ui| {
            ui.set_max_width(ui.available_width());
            ui.strong(format!("Pinottavia kuvia työtilassa: {} kpl", count));

            if count < 2 {
                ui.add_space(4.0);
                ui.label(RichText::new("⚠ Pinoamiseen tarvitaan vähintään 2 osakuvaa.").color(Color32::from_rgb(255, 200, 100)));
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
            ui.strong("⚙ Kohdistus & Asetukset:");
            ui.add_space(4.0);

            ui.checkbox(&mut self.stacking_config.align_stars, "✨ Tähtien automaattinen kohdistus");
            ui.label(RichText::new("Korjaa kentänkiertymän ja jalustan siirtymän tähtien perusteella.").small().color(Color32::from_rgb(140, 170, 205)));

            ui.add_space(2.0);
            ui.checkbox(&mut self.stacking_config.normalize_background, "🌐 Taustataivaan tasoitus");
            ui.label(RichText::new("Tasaa taivaan valoisuuden eri osakuvissa.").small().color(Color32::from_rgb(140, 170, 205)));

            ui.add_space(2.0);
            ui.checkbox(&mut self.stacking_config.auto_crop_borders, "✂ Automaattinen reunojen rajaus");
            ui.label(RichText::new("Leikkaa automaattisesti pois reunat, joilla ei ole täyttä peittoa.").small().color(Color32::from_rgb(140, 170, 205)));

            ui.add_space(2.0);
            ui.checkbox(&mut self.stacking_config.auto_stretch_after_stack, "⚡ Auto-STF näyttövenytys valmiille masterille");
        });

        ui.add_space(8.0);
        ui.group(|ui| {
            ui.set_max_width(ui.available_width());
            ui.strong("🔍 Resoluution skaalaus (Drizzle):");
            ui.add_space(3.0);
            ui.label(
                RichText::new("Drizzle rekonstruoi dither-alipikselisiirtymistä korkeamman resoluution ja pyöreämmät tähdet.")
                    .small()
                    .color(Color32::from_rgb(140, 170, 205)),
            );
            ui.add_space(4.0);

            ui.horizontal_wrapped(|ui| {
                ui.selectable_value(&mut self.stacking_config.drizzle_scale, 1, "1x (Normaali)");
                ui.selectable_value(&mut self.stacking_config.drizzle_scale, 2, "✨ 2x Drizzle");
                ui.selectable_value(&mut self.stacking_config.drizzle_scale, 3, "✨ 3x Drizzle");
                ui.selectable_value(&mut self.stacking_config.drizzle_scale, 4, "✨ 4x Drizzle");
            });

            if self.stacking_config.drizzle_scale > 1 {
                ui.add_space(4.0);
                let scale = self.stacking_config.drizzle_scale;
                let dim_text = if !self.images.is_empty() {
                    let w = self.images[0].width * scale;
                    let h = self.images[0].height * scale;
                    format!("Tulos: {} × {} px ({}× pikselimäärä)", w, h, scale * scale)
                } else {
                    format!("{}× pikselimäärä", scale * scale)
                };
                ui.label(
                    RichText::new(format!("🔍 {}x Drizzle valittu • {}", scale, dim_text))
                        .small()
                        .strong()
                        .color(Color32::from_rgb(0, 240, 220)),
                );
            }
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
            let scale = self.stacking_config.drizzle_scale.clamp(1, 4);
            let btn_text = if scale > 1 {
                format!("🚀 Aloita pinoaminen ({} osakuvaa, {}x Drizzle)", count, scale)
            } else {
                format!("🚀 Aloita pinoaminen ({} osakuvaa)", count)
            };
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

    fn ui_stacking_subtab_mosaic(&mut self, ui: &mut Ui) {
        ui.heading(RichText::new("🖼 Mosaiikkien yhdistäminen").color(Color32::from_rgb(80, 220, 255)).strong().size(15.5));
        ui.label(RichText::new("Yhdistää eri taivaanaloihin osoittavat paneelit laajaksi yhdistelmäkuvaksi tähtikohdistuksen ja saumahäivytyksen avulla.").small().color(Color32::from_rgb(180, 205, 235)));
        ui.add_space(8.0);

        ui.group(|ui| {
            ui.set_max_width(ui.available_width());
            ui.strong(format!("Valmiit paneelit työtilassa: {} kpl", self.images.len()));
            if self.images.is_empty() {
                ui.label(RichText::new("Tuo mosaiikkipaneelit '➕ Lisää kuvia' -painikkeella.").color(Color32::from_rgb(255, 200, 100)));
            } else {
                for (idx, img) in self.images.iter().enumerate() {
                    ui.label(format!("• {}. {} ({} × {} px)", idx + 1, img.metadata.file_name, img.width, img.height));
                }
            }
        });

        ui.add_space(8.0);
        ui.group(|ui| {
            ui.set_max_width(ui.available_width());
            ui.strong("⚙ Yhdistämisasetukset:");
            ui.add_space(4.0);

            ui.add(egui::Slider::new(&mut self.mosaic_config.feather_radius_px, 10.0..=120.0).prefix("Sauman häivytys: ").suffix(" px"));
            ui.label(RichText::new("Pehmentää paneelien väliset saumat liukuvasti.").small().color(Color32::from_rgb(140, 170, 200)));

            ui.add_space(4.0);
            ui.checkbox(&mut self.mosaic_config.normalize_background, "🌐 Taustataivaan tasoitus");
            ui.label(RichText::new("Tasaa valoisuuserot eri paneelien välillä.").small().color(Color32::from_rgb(140, 170, 200)));

            ui.add_space(4.0);
            ui.checkbox(&mut self.mosaic_config.auto_crop, "✂ Automaattinen rajaus");
        });

        ui.add_space(14.0);
        let can_mosaic = self.images.len() >= 2 && !self.is_stacking;
        let btn = egui::Button::new(
            RichText::new(format!("🖼 Yhdistä mosaiikkiruudut ({} paneelia)", self.images.len()))
                .color(if can_mosaic { Color32::from_rgb(0, 255, 180) } else { Color32::GRAY })
                .strong()
                .size(15.0),
        )
        .fill(if can_mosaic { Color32::from_rgb(18, 48, 42) } else { Color32::from_rgb(20, 24, 32) });

        if ui.add_enabled(can_mosaic, btn).clicked() {
            self.run_mosaic_stitching();
        }
    }

    fn ui_tool_syqon(&mut self, ui: &mut Ui) {
        ui.horizontal(|ui| {
            ui.heading(RichText::new("🔬 SyQon Neural AI Suite").color(Color32::from_rgb(120, 230, 255)).strong().size(16.0));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if self.syqon_cli_available {
                    let ver = self.syqon_cli_version.as_deref().unwrap_or("v1.0");
                    ui.label(RichText::new(format!("● {}", ver)).color(Color32::from_rgb(80, 255, 120)).small().strong())
                        .on_hover_text("SyQon CLI havaittu järjestelmästä.");
                } else if self.syqon_simulate {
                    ui.label(RichText::new("● Simulaatio").color(Color32::from_rgb(255, 200, 80)).small().strong());
                } else {
                    ui.label(RichText::new("○ Ei asennettu").color(Color32::from_rgb(255, 160, 100)).small())
                        .on_hover_text("SyQon Studioa ei löytynyt vakiopoluista.");
                }
            });
        });

        ui.label(RichText::new("Paikalliset neuroverkkomallit tähtien poistoon, optiikan tähtikorjaukseen ja syvään kohinanpoistoon.").small().color(Color32::from_rgb(180, 205, 235)));
        ui.add_space(8.0);

        if !self.syqon_cli_available && !self.syqon_simulate {
            ui.group(|ui| {
                ui.set_max_width(ui.available_width());
                ui.label(RichText::new("SyQon tarjoaa ilmaiset paikalliset tekoälymallit tähtitieteen harrastajille.").small());
                ui.add_space(4.0);
                ui.horizontal(|ui| {
                    if ui.button(RichText::new("🌐 Lataa ilmainen SyQon Studio").color(Color32::from_rgb(0, 230, 255)).strong()).clicked() {
                        ui.ctx().open_url(egui::OpenUrl::new_tab("https://syqon.eu"));
                    }
                    if ui.button("🔄 Tarkista asennus").clicked() {
                        self.syqon_cli_available = SyQonEngine::is_available();
                        self.syqon_cli_version = SyQonEngine::get_version();
                    }
                });
                ui.add_space(2.0);
                ui.checkbox(&mut self.syqon_simulate, "🔬 Testaa simulaatiotilassa (ilman ulkoista binääriä)");
            });
            ui.add_space(8.0);
        }

        let is_ready = self.active_image().is_some() && (self.syqon_cli_available || self.syqon_simulate) && !self.is_syqon_running;

        // Interactive GUI Editor
        let gui_btn = egui::Button::new(
            RichText::new("⇱ Avaa SyQon Studio -editori")
                .color(if is_ready { Color32::from_rgb(120, 230, 200) } else { Color32::GRAY })
                .strong(),
        )
        .fill(Color32::from_rgb(20, 36, 40));

        if ui.add_sized([ui.available_width(), 28.0], gui_btn).on_hover_text("Avaa kuvan SyQonin kelluvassa GUI-editorissa.").clicked() {
            self.start_syqon_task(SyQonTask::InteractiveGui);
        }

        ui.add_space(8.0);

        // 1. Axiom Star Separation
        ui.collapsing("✨ Axiom: Tähtien poisto ja erottelu", |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.label("Malli:");
                ui.radio_value(&mut self.syqon_axiom_model, SyQonModel::AxiomMini, "Axiom Mini (Ilmainen)");
                ui.radio_value(&mut self.syqon_axiom_model, SyQonModel::AxiomV3, "Axiom V3 (Lisenssi)");
            });
            ui.horizontal_wrapped(|ui| {
                ui.label("Venytystila:");
                ui.selectable_value(&mut self.syqon_axiom_stretch, "auto".to_string(), "Auto");
                ui.selectable_value(&mut self.syqon_axiom_stretch, "identity".to_string(), "Ei venytystä");
            });
            ui.checkbox(&mut self.syqon_axiom_stars_only, "🌟 Erottele tähdet omaksi kuvakseen (Stars-only)");
            ui.add_space(6.0);

            let btn = egui::Button::new(RichText::new("🚀 Poista tähdet (Axiom)").color(Color32::from_rgb(100, 255, 160)).strong()).fill(Color32::from_rgb(18, 44, 32));
            if ui.add_sized([ui.available_width(), 26.0], btn).clicked() {
                let task = SyQonTask::StarSeparation {
                    model: self.syqon_axiom_model,
                    stretch: self.syqon_axiom_stretch.clone(),
                    generate_stars_only: self.syqon_axiom_stars_only,
                };
                self.start_syqon_task(task);
            }
        });

        ui.add_space(6.0);

        // 2. Parallax Stellar Correction
        ui.collapsing("🔭 Parallax: Tähtien korjaus ja deblur", |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.label("Malli:");
                ui.radio_value(&mut self.syqon_parallax_model, SyQonModel::ParallaxNano, "Nano (Ilmainen)");
                ui.radio_value(&mut self.syqon_parallax_model, SyQonModel::ParallaxAesthetics, "Aesthetics");
            });
            ui.checkbox(&mut self.syqon_parallax_correction, "🛡 Korjaa optiikan tähtivääristymät");
            ui.checkbox(&mut self.syqon_parallax_reduction, "✨ Pienennä tähtiä");
            if self.syqon_parallax_reduction {
                ui.add(egui::Slider::new(&mut self.syqon_parallax_reduction_level, 0..=10).prefix("Taso: "));
            }
            ui.checkbox(&mut self.syqon_parallax_deblur, "🔍 Terävöitä kohteita (Deblur)");
            if self.syqon_parallax_deblur {
                ui.add(egui::Slider::new(&mut self.syqon_parallax_deblur_strength, 0.0..=1.0).prefix("Voimakkuus: "));
            }
            ui.add_space(6.0);

            let btn = egui::Button::new(RichText::new("🚀 Suorita Parallax-parannus").color(Color32::from_rgb(100, 255, 160)).strong()).fill(Color32::from_rgb(18, 44, 32));
            if ui.add_sized([ui.available_width(), 26.0], btn).clicked() {
                let task = SyQonTask::Parallax {
                    model: self.syqon_parallax_model,
                    correction: self.syqon_parallax_correction,
                    reduction: self.syqon_parallax_reduction,
                    reduction_level: self.syqon_parallax_reduction_level,
                    deblur: self.syqon_parallax_deblur,
                    deblur_strength: self.syqon_parallax_deblur_strength,
                };
                self.start_syqon_task(task);
            }
        });

        ui.add_space(6.0);

        // 3. Prism Denoise
        ui.collapsing("🌊 Prism: Syvä tekoälykohinanpoisto", |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.label("Malli:");
                ui.radio_value(&mut self.syqon_prism_model, SyQonModel::PrismEssential, "Prism Essential (Ilmainen)");
                ui.radio_value(&mut self.syqon_prism_model, SyQonModel::PrismMax, "Prism Max");
            });
            ui.horizontal_wrapped(|ui| {
                ui.label("Dynaaminen alue:");
                ui.selectable_value(&mut self.syqon_prism_domain, "auto".to_string(), "Auto");
                ui.selectable_value(&mut self.syqon_prism_domain, "linear".to_string(), "Lineaarinen");
                ui.selectable_value(&mut self.syqon_prism_domain, "nonlinear".to_string(), "Epälineaarinen");
            });
            ui.add(egui::Slider::new(&mut self.syqon_prism_application, 0.1..=1.0).prefix("Voimakkuus: "));
            ui.add_space(6.0);

            let btn = egui::Button::new(RichText::new("🚀 Suorita Prism-kohinanpoisto").color(Color32::from_rgb(100, 255, 160)).strong()).fill(Color32::from_rgb(18, 44, 32));
            if ui.add_sized([ui.available_width(), 26.0], btn).clicked() {
                let task = SyQonTask::Denoise {
                    model: self.syqon_prism_model,
                    domain: self.syqon_prism_domain.clone(),
                    application: self.syqon_prism_application,
                };
                self.start_syqon_task(task);
            }
        });

        ui.add_space(6.0);

        // 4. Deep Gradient
        ui.collapsing("🌌 Deep Gradient: Tekoälytaustatasaus", |ui| {
            ui.label("Poistaa valosaasteen ja vinjetoinnin tekoälymallilla.");
            ui.checkbox(&mut self.syqon_gradient_save, "Tallenna taustagradientti erillisenä kuvana");
            ui.add_space(6.0);

            let btn = egui::Button::new(RichText::new("🚀 Poista taustagradientti tekoälyllä").color(Color32::from_rgb(100, 255, 160)).strong()).fill(Color32::from_rgb(18, 44, 32));
            if ui.add_sized([ui.available_width(), 26.0], btn).clicked() {
                let task = SyQonTask::Gradient {
                    save_gradient: self.syqon_gradient_save,
                };
                self.start_syqon_task(task);
            }
        });
    }

    fn ui_tool_cosmic_clarity(&mut self, ui: &mut Ui) {
        ui.horizontal(|ui| {
            ui.heading(
                RichText::new("💫 Cosmic Clarity AI")
                    .color(Color32::from_rgb(185, 155, 255))
                    .strong()
                    .size(16.0),
            );
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let count = self.cc_tools.tool_count();
                if count > 0 {
                    ui.label(
                        RichText::new(format!("● {}/5 työkalua", count))
                            .color(Color32::from_rgb(80, 255, 140))
                            .small()
                            .strong(),
                    )
                    .on_hover_text("Käyttäjän asentama Seti Astro Cosmic Clarity Suite havaittu.");
                } else {
                    ui.label(
                        RichText::new("○ Ei asennettu")
                            .color(Color32::from_rgb(255, 160, 100))
                            .small(),
                    );
                }
            });
        });

        ui.label(
            RichText::new(
                "Ulkoinen CLI-silta käyttäjän asentamaan Seti Astro Cosmic Clarity -pakettiin (terävöitys, kohinanpoisto, super-resoluutio, DarkStar & satelliitit).",
            )
            .small()
            .color(Color32::from_rgb(180, 205, 235)),
        );
        ui.add_space(6.0);

        // Installation folder & attribution card
        ui.group(|ui| {
            ui.set_max_width(ui.available_width());
            if let Some(dir) = &self.cc_tools.suite_dir {
                ui.label(
                    RichText::new(format!("📂 {}", dir.display()))
                        .small()
                        .monospace()
                        .color(Color32::from_rgb(150, 235, 195)),
                );
            } else {
                ui.label(
                    RichText::new("Kansiota ei löytynyt (/Volumes/Sky/CosmicClaritySuite_applesilicon). Valitse asennuskansio alta.")
                        .small()
                        .color(Color32::from_rgb(255, 200, 120)),
                );
            }
            ui.add_space(4.0);
            ui.horizontal_wrapped(|ui| {
                if ui.button("📂 Valitse kansio...").clicked() {
                    if let Some(dir) = rfd::FileDialog::new()
                        .set_title("Valitse Seti Astro Cosmic Clarity Suite -kansio")
                        .pick_folder()
                    {
                        self.cc_tools = CosmicClarityEngine::inspect_dir(&dir);
                        self.cc_custom_dir = Some(dir);
                        if !self.cc_tools.any_available() {
                            self.status = Some((
                                "Valitusta kansiosta ei löytynyt Cosmic Clarity -ohjelmia.".to_string(),
                                Color32::from_rgb(255, 170, 80),
                            ));
                        }
                    }
                }
                if ui.button("🔄 Skannaa").clicked() {
                    self.cc_tools = CosmicClarityEngine::discover(self.cc_custom_dir.as_deref());
                }
                if ui
                    .button(RichText::new("🌐 setiastro.com").color(Color32::from_rgb(0, 225, 255)))
                    .on_hover_text("Powered by Seti Astro Cosmic Clarity (https://www.setiastro.com)")
                    .clicked()
                {
                    ui.ctx().open_url(egui::OpenUrl::new_tab("https://www.setiastro.com"));
                }
            });
            ui.add_space(2.0);
            ui.checkbox(
                &mut self.cc_use_gpu,
                "⚡ Käytä Apple Silicon MPS / GPU -kiihdytystä",
            );
        });

        ui.add_space(8.0);
        let has_img = self.active_image().is_some();
        let busy = self.is_cc_running || self.is_syqon_running;

        // 1. Sharpen AI
        egui::CollapsingHeader::new("✨ Sharpen AI (Tähtien & sumun terävöitys)")
            .default_open(true)
            .show(ui, |ui| {
                let avail = self.cc_tools.sharpen_bin.is_some();
                ui.horizontal_wrapped(|ui| {
                    ui.label("Tila:");
                    ui.selectable_value(&mut self.cc_sharpen_mode, CcSharpenMode::Both, "Molemmat");
                    ui.selectable_value(&mut self.cc_sharpen_mode, CcSharpenMode::StellarOnly, "Vain tähdet");
                    ui.selectable_value(&mut self.cc_sharpen_mode, CcSharpenMode::NonStellarOnly, "Vain sumu");
                });
                ui.add(
                    egui::Slider::new(&mut self.cc_stellar_amount, 0.0..=1.0)
                        .text("Tähtien määrä"),
                );
                ui.add(
                    egui::Slider::new(&mut self.cc_nonstellar_amount, 0.0..=1.0)
                        .text("Sumun määrä"),
                );
                ui.add(
                    egui::Slider::new(&mut self.cc_nonstellar_strength, 1.0..=8.0)
                        .text("PSF-voimakkuus"),
                );
                ui.checkbox(&mut self.cc_auto_psf, "Automaattinen PSF-tunnistus");
                ui.checkbox(&mut self.cc_separate_channels, "Terävöitä RGB-kanavat erikseen");
                ui.add_space(6.0);

                let enabled = has_img && avail && !busy;
                let btn = egui::Button::new(
                    RichText::new("🚀 Suorita Cosmic Clarity Sharpen")
                        .color(if enabled { Color32::from_rgb(120, 255, 190) } else { Color32::GRAY })
                        .strong(),
                )
                .fill(Color32::from_rgb(20, 44, 38));
                if ui.add_enabled_ui(enabled, |ui| ui.add_sized([ui.available_width(), 26.0], btn)).inner.clicked() {
                    self.start_cosmic_clarity_task(CosmicClarityTask::Sharpen {
                        mode: self.cc_sharpen_mode,
                        stellar_amount: self.cc_stellar_amount,
                        nonstellar_amount: self.cc_nonstellar_amount,
                        nonstellar_strength: self.cc_nonstellar_strength,
                        auto_detect_psf: self.cc_auto_psf,
                        separate_channels: self.cc_separate_channels,
                        use_gpu: self.cc_use_gpu,
                    });
                }
            });

        ui.add_space(4.0);

        // 2. Denoise AI
        egui::CollapsingHeader::new("⚡ Denoise AI (Syvä kohinanpoisto)")
            .default_open(true)
            .show(ui, |ui| {
                let avail = self.cc_tools.denoise_bin.is_some();
                ui.horizontal_wrapped(|ui| {
                    ui.label("Tila:");
                    ui.selectable_value(&mut self.cc_denoise_mode, CcDenoiseMode::Luminance, "Luminanssi");
                    ui.selectable_value(&mut self.cc_denoise_mode, CcDenoiseMode::Full, "Täysi RGB");
                    ui.selectable_value(&mut self.cc_denoise_mode, CcDenoiseMode::Separate, "Erillinen");
                });
                ui.add(
                    egui::Slider::new(&mut self.cc_denoise_strength, 0.0..=1.0)
                        .text("Luminanssikohina"),
                );
                ui.add(
                    egui::Slider::new(&mut self.cc_color_denoise_strength, 0.0..=1.0)
                        .text("Värikohina"),
                );
                ui.add_space(6.0);

                let enabled = has_img && avail && !busy;
                let btn = egui::Button::new(
                    RichText::new("🚀 Suorita Cosmic Clarity Denoise")
                        .color(if enabled { Color32::from_rgb(120, 235, 255) } else { Color32::GRAY })
                        .strong(),
                )
                .fill(Color32::from_rgb(18, 36, 52));
                if ui.add_enabled_ui(enabled, |ui| ui.add_sized([ui.available_width(), 26.0], btn)).inner.clicked() {
                    self.start_cosmic_clarity_task(CosmicClarityTask::Denoise {
                        mode: self.cc_denoise_mode,
                        strength: self.cc_denoise_strength,
                        color_strength: self.cc_color_denoise_strength,
                        use_gpu: self.cc_use_gpu,
                    });
                }
            });

        ui.add_space(4.0);

        // 3. Super-Resolution AI
        ui.collapsing("🔍 Super-Resolution AI (2x / 3x / 4x suurennos)", |ui| {
            let avail = self.cc_tools.superres_bin.is_some();
            ui.horizontal(|ui| {
                ui.label("Kerroin:");
                ui.selectable_value(&mut self.cc_superres_scale, 2, "2x");
                ui.selectable_value(&mut self.cc_superres_scale, 3, "3x");
                ui.selectable_value(&mut self.cc_superres_scale, 4, "4x");
            });
            ui.add_space(4.0);
            let enabled = has_img && avail && !busy;
            let btn = egui::Button::new(
                RichText::new(format!("🚀 Suurenna kuva {}x (SuperRes)", self.cc_superres_scale))
                    .color(if enabled { Color32::from_rgb(200, 175, 255) } else { Color32::GRAY })
                    .strong(),
            )
            .fill(Color32::from_rgb(34, 24, 54));
            if ui.add_enabled_ui(enabled, |ui| ui.add_sized([ui.available_width(), 26.0], btn)).inner.clicked() {
                self.start_cosmic_clarity_task(CosmicClarityTask::SuperRes {
                    scale: self.cc_superres_scale,
                });
            }
        });

        ui.add_space(4.0);

        // 4. DarkStar (Star Removal)
        ui.collapsing("🌟 DarkStar AI (Tähtien poisto & erottelu)", |ui| {
            let avail = self.cc_tools.darkstar_bin.is_some();
            ui.label(
                RichText::new("Poistaa tähdet syvän taivaan kuvasta ja tuo tähdettömän + tähtikuvan työtilaan.")
                    .small()
                    .color(Color32::from_rgb(175, 195, 220)),
            );
            ui.add_space(4.0);
            let enabled = has_img && avail && !busy;
            let btn = egui::Button::new(
                RichText::new("🚀 Suorita DarkStar (Poista tähdet)")
                    .color(if enabled { Color32::from_rgb(255, 215, 120) } else { Color32::GRAY })
                    .strong(),
            )
            .fill(Color32::from_rgb(48, 36, 18));
            if ui.add_enabled_ui(enabled, |ui| ui.add_sized([ui.available_width(), 26.0], btn)).inner.clicked() {
                self.start_cosmic_clarity_task(CosmicClarityTask::DarkStar {
                    use_gpu: self.cc_use_gpu,
                });
            }
        });

        ui.add_space(4.0);

        // 5. Satellite Trail Removal
        ui.collapsing("📡 Satellite AI (Satelliittivanojen poisto)", |ui| {
            let avail = self.cc_tools.satellite_bin.is_some();
            ui.label(
                RichText::new("Tunnistaa ja poistaa satelliittien sekä lentokoneiden valovanat.")
                    .small()
                    .color(Color32::from_rgb(175, 195, 220)),
            );
            ui.add_space(4.0);
            let enabled = has_img && avail && !busy;
            let btn = egui::Button::new(
                RichText::new("🚀 Poista satelliittivanat")
                    .color(if enabled { Color32::from_rgb(140, 225, 255) } else { Color32::GRAY })
                    .strong(),
            )
            .fill(Color32::from_rgb(20, 38, 48));
            if ui.add_enabled_ui(enabled, |ui| ui.add_sized([ui.available_width(), 26.0], btn)).inner.clicked() {
                self.start_cosmic_clarity_task(CosmicClarityTask::Satellite {
                    use_gpu: self.cc_use_gpu,
                });
            }
        });

        ui.add_space(8.0);
        ui.label(
            RichText::new("Powered by Seti Astro Cosmic Clarity (setiastro.com) — ulkoinen työkalu, ei sisällä mallipainoja.")
                .small()
                .color(Color32::from_rgb(130, 150, 175)),
        );
    }

    fn ui_tool_stars(&mut self, ui: &mut Ui) {
        ui.heading(RichText::new("🌟 Tähdet & Yhdistys").color(Color32::from_rgb(80, 220, 255)).strong().size(15.5));
        ui.label(RichText::new("Yhdistä tähdet ja sumu Screen Blend -sekoituksella, pienennä tähtiä tai terävöitä hienosäikeitä.").small().color(Color32::from_rgb(180, 205, 235)));
        ui.add_space(8.0);

        // Auto-detect defaults for recombination if not set
        if !self.images.is_empty() {
            if self.star_recomb_starless_idx.map_or(true, |i| i >= self.images.len()) {
                self.star_recomb_starless_idx = Some(self.active_image_index);
            }
            if self.star_recomb_stars_idx.map_or(true, |i| i >= self.images.len()) {
                self.star_recomb_stars_idx = None;
                for (i, img) in self.images.iter().enumerate() {
                    let fn_lower = img.metadata.file_name.to_lowercase();
                    if fn_lower.contains("stars") && !fn_lower.contains("starless") {
                        self.star_recomb_stars_idx = Some(i);
                        break;
                    }
                }
            }
        }

        // Section 1: Star Recombination
        ui.group(|ui| {
            ui.set_max_width(ui.available_width());
            ui.strong("🌟 Tähtien ja sumun yhdistys (Screen Blend):");
            ui.label(RichText::new("Yhdistää tähdettömän sumukuvan ja erotetun tähtikuvan ilman saturoitumista.").small().color(Color32::from_rgb(150, 180, 210)));
            ui.add_space(6.0);

            ui.label(RichText::new("1. Sumukuva (Starless):").small());
            render_image_combo(&self.images, ui, "starless_combo", &mut self.star_recomb_starless_idx);

            ui.add_space(4.0);
            ui.label(RichText::new("2. Tähtikuva (Stars):").small());
            render_image_combo(&self.images, ui, "stars_combo", &mut self.star_recomb_stars_idx);

            ui.add_space(6.0);
            ui.horizontal(|ui| {
                ui.label("Sekoitus:");
                ui.selectable_value(&mut self.star_recomb_mode, RecombinationMode::Screen, "Screen Blend");
                ui.selectable_value(&mut self.star_recomb_mode, RecombinationMode::LinearAdd, "Linear Add");
            });

            ui.add(egui::Slider::new(&mut self.star_recomb_intensity, 0.2..=2.0).prefix("Tähtien kirkkaus: "));
            ui.add(egui::Slider::new(&mut self.star_recomb_saturation, 0.5..=2.5).prefix("Tähtien kylläisyys: "));
            ui.add_space(6.0);

            let can_recomb = self.star_recomb_starless_idx.is_some()
                && self.star_recomb_stars_idx.is_some()
                && self.star_recomb_starless_idx != self.star_recomb_stars_idx;

            let btn = egui::Button::new(RichText::new("🚀 Yhdistä tähdet ja sumu").color(Color32::from_rgb(100, 255, 160)).strong()).fill(Color32::from_rgb(18, 44, 32));
            if ui.add_enabled(can_recomb, btn).clicked() {
                self.run_star_recombination();
            }
        });

        ui.add_space(8.0);

        // Section 2: Star Reduction
        ui.group(|ui| {
            ui.set_max_width(ui.available_width());
            ui.strong("✨ Tähtien pienennys (Star Reduction):");
            ui.label(RichText::new("Kutistaa tähtien halokehiä tuoden taustan sumurakenteet paremmin esiin.").small().color(Color32::from_rgb(150, 180, 210)));
            ui.add_space(6.0);

            ui.add(egui::Slider::new(&mut self.star_red_amount, 0.05..=1.0).prefix("Voimakkuus: "));
            ui.horizontal(|ui| {
                ui.label("Säde:");
                ui.selectable_value(&mut self.star_red_radius, 1, "Pienet");
                ui.selectable_value(&mut self.star_red_radius, 2, "Keskikokoiset");
                ui.selectable_value(&mut self.star_red_radius, 3, "Suuret");
            });
            ui.add_space(6.0);

            let btn = egui::Button::new(RichText::new("✨ Pienennä tähtiä").strong());
            if ui.add_sized([ui.available_width(), 26.0], btn).clicked() {
                self.apply_star_reduction();
            }
        });

        ui.add_space(8.0);

        // Section 3: Sharpening
        ui.group(|ui| {
            ui.set_max_width(ui.available_width());
            ui.strong("🔍 Kuvan tarkennus & terävöitys:");
            ui.label(RichText::new("Korostaa sumujen ja galaksien tomukaistoja.").small().color(Color32::from_rgb(150, 180, 210)));
            ui.add_space(4.0);

            ui.horizontal_wrapped(|ui| {
                ui.label("Pika-asetukset:");
                if ui.small_button("🌙 Kuu/Planeetat").clicked() {
                    self.sharpening_config.method = SharpeningMethod::Wavelet;
                    self.sharpening_config.wavelet_scale1 = 1.8;
                    self.sharpening_config.wavelet_scale2 = 2.0;
                    self.sharpening_config.wavelet_scale3 = 1.2;
                    self.sharpening_config.luminance_only = true;
                }
                if ui.small_button("🌀 Galaksit").clicked() {
                    self.sharpening_config.method = SharpeningMethod::Wavelet;
                    self.sharpening_config.wavelet_scale1 = 1.2;
                    self.sharpening_config.wavelet_scale2 = 1.6;
                    self.sharpening_config.wavelet_scale3 = 1.3;
                    self.sharpening_config.luminance_only = true;
                }
                if ui.small_button("🌌 Sumut").clicked() {
                    self.sharpening_config.method = SharpeningMethod::Wavelet;
                    self.sharpening_config.wavelet_scale1 = 1.1;
                    self.sharpening_config.wavelet_scale2 = 1.4;
                    self.sharpening_config.wavelet_scale3 = 1.6;
                    self.sharpening_config.luminance_only = true;
                }
                if ui.small_button("🔍 Kevyt USM").clicked() {
                    self.sharpening_config.method = SharpeningMethod::UnsharpMask;
                    self.sharpening_config.usm_radius = 1.2;
                    self.sharpening_config.usm_amount = 0.8;
                    self.sharpening_config.luminance_only = true;
                }
            });

            ui.add_space(4.0);
            ui.horizontal(|ui| {
                ui.label("Menetelmä:");
                ui.radio_value(&mut self.sharpening_config.method, SharpeningMethod::Wavelet, "Wavelet (À Trous)");
                ui.radio_value(&mut self.sharpening_config.method, SharpeningMethod::UnsharpMask, "Unsharp Mask");
            });

            match self.sharpening_config.method {
                SharpeningMethod::Wavelet => {
                    ui.add(egui::Slider::new(&mut self.sharpening_config.wavelet_scale1, 0.0..=3.0).prefix("Scale 1 (1 px): "));
                    ui.add(egui::Slider::new(&mut self.sharpening_config.wavelet_scale2, 0.0..=3.0).prefix("Scale 2 (2 px): "));
                    ui.add(egui::Slider::new(&mut self.sharpening_config.wavelet_scale3, 0.0..=3.0).prefix("Scale 3 (4 px): "));
                }
                SharpeningMethod::UnsharpMask => {
                    ui.add(egui::Slider::new(&mut self.sharpening_config.usm_radius, 0.5..=6.0).prefix("Säde (px): "));
                    ui.add(egui::Slider::new(&mut self.sharpening_config.usm_amount, 0.1..=3.0).prefix("Voimakkuus: "));
                }
            }

            ui.checkbox(&mut self.sharpening_config.luminance_only, "Vain luminanssi (säilyttää värit)");
            ui.add_space(6.0);

            let btn = egui::Button::new(RichText::new("🔍 Suorita terävöitys").strong());
            if ui.add_sized([ui.available_width(), 26.0], btn).clicked() {
                self.apply_sharpening();
            }
        });
    }

    fn ui_tool_colors(&mut self, ui: &mut Ui) {
        ui.heading(RichText::new("🌈 Värit & Kanavat").color(Color32::from_rgb(80, 220, 255)).strong().size(15.5));
        ui.label(RichText::new("Monikanavayhdistys (LRGB/SHO), fotometrinen värikalibrointi (PCC/SPCC), sumukorostukset ja debayering.").small().color(Color32::from_rgb(180, 205, 235)));
        ui.add_space(8.0);

        // 1. Channel Combination
        ui.group(|ui| {
            ui.set_max_width(ui.available_width());
            ui.strong("🌈 Kanavayhdistys (LRGB & SHO / HOO / HSO):");
            ui.horizontal_wrapped(|ui| {
                if ui.button(RichText::new("🔭 LRGB").strong()).clicked() {
                    self.apply_palette_preset("LRGB");
                }
                if ui.button(RichText::new("🌌 SHO").color(Color32::from_rgb(255, 200, 100)).strong()).clicked() {
                    self.apply_palette_preset("SHO");
                }
                if ui.button(RichText::new("🔴 HOO").color(Color32::from_rgb(100, 230, 255)).strong()).clicked() {
                    self.apply_palette_preset("HOO");
                }
                if ui.button(RichText::new("⚡ HSO").strong()).clicked() {
                    self.apply_palette_preset("HSO");
                }
            });

            ui.add_space(4.0);
            ui.horizontal(|ui| {
                ui.label(RichText::new("🔴 R:").color(Color32::from_rgb(255, 90, 90)).strong());
                render_image_combo(&self.images, ui, "comb_r", &mut self.channel_r_index);
            });
            ui.horizontal(|ui| {
                ui.label(RichText::new("● G:").color(Color32::from_rgb(100, 255, 120)).strong());
                render_image_combo(&self.images, ui, "comb_g", &mut self.channel_g_index);
            });
            ui.horizontal(|ui| {
                ui.label(RichText::new("🔵 B:").color(Color32::from_rgb(100, 200, 255)).strong());
                render_image_combo(&self.images, ui, "comb_b", &mut self.channel_b_index);
            });
            ui.horizontal(|ui| {
                ui.label(RichText::new("⚪ L:").color(Color32::WHITE).strong());
                render_image_combo(&self.images, ui, "comb_l", &mut self.channel_l_index);
            });

            ui.add_space(4.0);
            ui.checkbox(&mut self.channel_combiner_config.linear_fit, "Tasapainota kanavat (Linear Fit)");
            ui.checkbox(&mut self.channel_combiner_config.align_stars, "Kohdista kanavat tähtien perusteella");
            ui.add_space(6.0);

            let can_comb = self.channel_r_index.is_some() && self.channel_g_index.is_some() && self.channel_b_index.is_some();
            let btn = egui::Button::new(RichText::new("🌈 Yhdistä kanavat värikuvaksi").color(Color32::from_rgb(100, 255, 160)).strong()).fill(Color32::from_rgb(18, 44, 32));
            if ui.add_enabled(can_comb, btn).clicked() {
                self.run_channel_combination();
            }
        });

        ui.add_space(8.0);

        // 2. Photometric Color Calibration (PCC / SPCC)
        ui.group(|ui| {
            ui.set_max_width(ui.available_width());
            ui.strong("🎯 Fotometrinen värikalibrointi (PCC / SPCC):");
            ui.label(RichText::new("Kalibroi värit fysikaalisesti tähtien spektrien ja mustan kappaleen säteilyn avulla.").small().color(Color32::from_rgb(150, 180, 210)));
            ui.add_space(4.0);

            ui.horizontal(|ui| {
                ui.label("Menetelmä:");
                ui.radio_value(&mut self.pcc_config.mode, PccMode::Spcc, "SPCC (Spektrofotometrinen)");
                ui.radio_value(&mut self.pcc_config.mode, PccMode::Pcc, "PCC (Fotometrinen)");
            });

            ui.horizontal(|ui| {
                ui.label("Valkopiste:");
                egui::ComboBox::from_id_salt("pcc_wref")
                    .selected_text(self.pcc_config.white_reference.label())
                    .show_ui(ui, |ui| {
                        for w in [WhiteReference::AverageSpiralGalaxy, WhiteReference::G2VStar, WhiteReference::A0VVega, WhiteReference::EllipticalGalaxy] {
                            ui.selectable_value(&mut self.pcc_config.white_reference, w, w.label());
                        }
                    });
            });

            if self.pcc_config.mode == PccMode::Spcc {
                ui.horizontal(|ui| {
                    ui.label("Kennoprofiili:");
                    egui::ComboBox::from_id_salt("pcc_sensor")
                        .selected_text(self.pcc_config.sensor.label())
                        .show_ui(ui, |ui| {
                            for s in [SensorProfile::SeestarS50Imx462, SensorProfile::SeestarS30Imx662, SensorProfile::SonyImx585, SensorProfile::GenericOsc] {
                                ui.selectable_value(&mut self.pcc_config.sensor, s, s.label());
                            }
                        });
                });

                if let Some(img) = self.active_image() {
                    let meta = img.metadata.clone();
                    if ui.small_button("🔍 Tunnista kenno & suodin FITS-otsikosta").clicked() {
                        self.status = Some((self.pcc_config.auto_detect_from_metadata(&meta), Color32::from_rgb(0, 240, 255)));
                    }
                }
            }

            ui.checkbox(&mut self.pcc_config.neutralize_background, "🌐 Neutraloi taustataivas");
            ui.add_space(6.0);

            let btn = egui::Button::new(RichText::new("🎯 Suorita fotometrinen värikalibrointi").color(Color32::from_rgb(100, 255, 160)).strong()).fill(Color32::from_rgb(18, 44, 32));
            if ui.add_sized([ui.available_width(), 26.0], btn).clicked() {
                self.run_pcc();
            }

            if let Some(res) = &self.last_pcc_result {
                ui.add_space(4.0);
                ui.label(RichText::new(format!("⭐ Tähtiotos: {} kpl (RMS {:.3})", res.valid_stars, res.fit_rms)).small().color(Color32::from_rgb(140, 220, 255)));
                ui.label(RichText::new(format!("⚖ Kertoimet: R={:.3}×  G=1.000  B={:.3}×  (T ≈ {:.0} K)", res.k_r, res.k_b, res.mean_star_temp_k)).small().color(Color32::from_rgb(180, 240, 190)));
            }
        });

        ui.add_space(8.0);

        // 3. White Balance & Saturation
        ui.group(|ui| {
            ui.set_max_width(ui.available_width());
            ui.strong("⚖ Valkotasapaino & Värikylläisyys:");
            ui.add(egui::Slider::new(&mut self.wb_r, 0.5..=2.0).prefix("Punainen (R): "));
            ui.add(egui::Slider::new(&mut self.wb_g, 0.5..=2.0).prefix("Vihreä (G): "));
            ui.add(egui::Slider::new(&mut self.wb_b, 0.5..=2.0).prefix("Sininen (B): "));

            ui.horizontal(|ui| {
                if ui.button("Aseta väritasapaino").clicked() {
                    self.run_color_balance();
                }
                if ui.button("Palauta 1.0").clicked() {
                    self.wb_r = 1.0;
                    self.wb_g = 1.0;
                    self.wb_b = 1.0;
                }
            });

            ui.add_space(4.0);
            ui.add(egui::Slider::new(&mut self.saturation_factor, 0.5..=3.0).prefix("Värikylläisyys: "));
            if ui.button("🎨 Säädä värikylläisyyttä").clicked() {
                self.run_saturation();
            }
        });

        ui.add_space(8.0);

        // 4. Dual-Band & Reflection Boost
        ui.group(|ui| {
            ui.set_max_width(ui.available_width());
            ui.strong("⚡ Kapeakaista & Heijastussumujen korostus:");

            ui.label(RichText::new("Kaksoiskaistasuotimille (Ha punainen sumu, [OIII] syaani ydin):").small());
            ui.add(egui::Slider::new(&mut self.ha_boost, 0.8..=2.5).prefix("H-alfa: "));
            ui.add(egui::Slider::new(&mut self.oiii_boost, 0.8..=2.5).prefix("[OIII]: "));
            if ui.button("🚀 Korosta kapeakaistavärejä").clicked() {
                self.run_dual_band_boost();
            }

            ui.add_space(6.0);
            ui.label(RichText::new("Heijastussumuille (Plejadit M45, Iris, pöly):").small());
            ui.add(egui::Slider::new(&mut self.reflection_blue_boost, 1.0..=4.0).prefix("Sininen (B): "));
            ui.add(egui::Slider::new(&mut self.reflection_cyan_boost, 1.0..=2.5).prefix("Syaani (G): "));
            if ui.button("🌌 Korosta heijastussumua").clicked() {
                self.run_reflection_boost();
            }
        });

        ui.add_space(8.0);

        // 5. SCNR & Debayer
        ui.group(|ui| {
            ui.set_max_width(ui.available_width());
            ui.strong("● SCNR vihreän poisto & Debayering:");
            ui.add(egui::Slider::new(&mut self.scnr_amount, 0.0..=1.0).prefix("SCNR poisto: "));
            if ui.button("● Poista vihreä huntu (SCNR)").clicked() {
                self.apply_scnr();
            }

            ui.add_space(6.0);
            ui.horizontal(|ui| {
                ui.label("Bayer-kuvio:");
                ui.radio_value(&mut self.selected_bayer_pattern, BayerPattern::Grbg, "GRBG (Seestar)");
                ui.radio_value(&mut self.selected_bayer_pattern, BayerPattern::Rggb, "RGGB (ZWO)");
                ui.radio_value(&mut self.selected_bayer_pattern, BayerPattern::Bggr, "BGGR");
            });
            if ui.button("🚀 Pura Bayer-värit (Debayer)").clicked() {
                self.run_manual_debayer();
            }
        });
    }

    fn ui_tool_stretch(&mut self, ui: &mut Ui) {
        ui.heading(RichText::new("✨ Histogrammin venytys & Käyrät").color(Color32::from_rgb(80, 220, 255)).strong().size(15.5));
        ui.label(RichText::new("Reaaliaikainen näyttövenytys (Auto-STF, Arcsinh, GHS) ja PCHIP-käyrätyökalu.").small().color(Color32::from_rgb(180, 205, 235)));
        ui.add_space(8.0);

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
            if ui.add(egui::Button::new(RichText::new("📏 Lineaarinen").strong())).clicked() {
                self.stf.set_linear();
                self.image_id = self.image_id.wrapping_add(1);
            }
            if ui.button("📈 Käyräikkuna").clicked() {
                self.show_curves_window = true;
            }
        });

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

        ui.add_space(8.0);

        match self.stf.mode {
            StretchMode::AutoStf | StretchMode::ManualMtf => {
                ui.checkbox(&mut self.stf.linked_channels, "Linkitä värikanavat (Linked)");
                ui.add_space(4.0);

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
                ui.label(RichText::new("Kuva näytetään lineaarisessa raakatilassa.").color(Color32::from_rgb(100, 240, 160)));
            }
            _ => {}
        }

        ui.add_space(10.0);
        let btn_bake = egui::Button::new(
            RichText::new("✨ Polta venytys pysyväksi pikselidataan")
                .color(Color32::from_rgb(255, 215, 100))
                .strong(),
        )
        .fill(Color32::from_rgb(36, 32, 20));

        if ui.add_sized([ui.available_width(), 32.0], btn_bake).clicked() {
            self.bake_stretch();
        }

        ui.add_space(10.0);
        ui.separator();
        ui.add_space(6.0);

        // Embedded Curves Editor
        ui.heading(RichText::new("📈 PCHIP Käyrätyökalu").color(Color32::from_rgb(80, 220, 255)).strong().size(15.0));
        self.ui_curves_editor(ui);
    }

    fn ui_curves_editor(&mut self, ui: &mut Ui) {
        ui.horizontal_wrapped(|ui| {
            ui.label(RichText::new("Kanava:").strong());
            for &ch in &[
                CurvesChannel::Rgb,
                CurvesChannel::Red,
                CurvesChannel::Green,
                CurvesChannel::Blue,
                CurvesChannel::Saturation,
            ] {
                let (r, g, b) = ch.color_rgb();
                let is_active = self.curves_channel == ch;
                let has_mod = !self.curves.get_curve(ch).is_identity();
                let label = if has_mod {
                    format!("{} *", ch.name())
                } else {
                    ch.name().to_string()
                };

                let btn_text = if is_active {
                    RichText::new(label).color(Color32::from_rgb(r, g, b)).strong()
                } else {
                    RichText::new(label).color(Color32::from_rgb(r / 2 + 50, g / 2 + 50, b / 2 + 50))
                };

                if ui.selectable_label(is_active, btn_text).clicked() {
                    self.curves_channel = ch;
                    self.curves_selected_point = None;
                }
            }
        });

        ui.add_space(4.0);

        // Curve plot area
        let avail_w = ui.available_width().max(180.0);
        let plot_w = avail_w.clamp(200.0, 360.0);
        let plot_size = Vec2::new(plot_w, (plot_w * 0.85).clamp(180.0, 280.0));
        let (response, painter) = ui.allocate_painter(plot_size, egui::Sense::click_and_drag());
        let rect = response.rect;

        // Background
        painter.rect_filled(rect, 4.0, Color32::from_rgb(14, 17, 24));
        painter.rect_stroke(rect, 4.0, Stroke::new(1.0_f32, Color32::from_rgb(40, 48, 65)), egui::StrokeKind::Inside);

        // Grid lines (25%, 50%, 75%)
        let grid_color = Color32::from_rgb(32, 38, 52);
        for frac in [0.25f32, 0.50, 0.75] {
            let x = rect.left() + frac * rect.width();
            painter.line_segment([Pos2::new(x, rect.top()), Pos2::new(x, rect.bottom())], Stroke::new(1.0_f32, grid_color));
            let y = rect.bottom() - frac * rect.height();
            painter.line_segment([Pos2::new(rect.left(), y), Pos2::new(rect.right(), y)], Stroke::new(1.0_f32, grid_color));
        }

        // Diagonal reference line
        painter.line_segment([Pos2::new(rect.left(), rect.bottom()), Pos2::new(rect.right(), rect.top())], Stroke::new(1.0_f32, Color32::from_rgb(55, 62, 78)));

        // Underlying histogram preview
        if let Some(img) = self.active_image() {
            let hist = compute_preview_histogram(img, self.curves_channel);
            let bar_w = rect.width() / 64.0;
            for b in 0..64 {
                let h = hist[b] * rect.height() * 0.75;
                let x0 = rect.left() + b as f32 * bar_w;
                let x1 = x0 + bar_w;
                let y_top = rect.bottom() - h;
                painter.rect_filled(egui::Rect::from_min_max(Pos2::new(x0, y_top), Pos2::new(x1, rect.bottom())), 0.0, Color32::from_rgba_unmultiplied(75, 95, 130, 45));
            }
        }

        // Active curve
        let (r, g, b) = self.curves_channel.color_rgb();
        let active_color = Color32::from_rgb(r, g, b);
        let active_curve = self.curves.get_curve(self.curves_channel);
        let steps = 100;
        let mut curve_pts = Vec::with_capacity(steps + 1);
        for i in 0..=steps {
            let x_norm = i as f32 / steps as f32;
            let y_norm = active_curve.evaluate_pchip(x_norm);
            curve_pts.push(Pos2::new(rect.left() + x_norm * rect.width(), rect.bottom() - y_norm * rect.height()));
        }
        painter.add(egui::Shape::line(curve_pts, Stroke::new(2.5_f32, active_color)));

        // Control points
        let current_points = self.curves.get_curve(self.curves_channel).points.clone();
        for (i, p) in current_points.iter().enumerate() {
            let pt_center = Pos2::new(rect.left() + p.x * rect.width(), rect.bottom() - p.y * rect.height());
            let is_sel = self.curves_selected_point == Some(i);
            let radius = if is_sel { 6.5 } else { 4.5 };
            let fill = if is_sel { Color32::WHITE } else { active_color };
            painter.circle(pt_center, radius, fill, Stroke::new(1.5_f32, Color32::from_rgb(14, 17, 24)));
        }

        // Mouse interaction
        let channel = self.curves_channel;
        let curve = self.curves.get_curve_mut(channel);
        if let Some(mouse_pos) = response.interact_pointer_pos() {
            let norm_x = ((mouse_pos.x - rect.left()) / rect.width()).clamp(0.0, 1.0);
            let norm_y = ((rect.bottom() - mouse_pos.y) / rect.height()).clamp(0.0, 1.0);

            if response.dragged() {
                if let Some(sel_idx) = self.curves_selected_point {
                    if sel_idx == 0 {
                        curve.points[0].y = norm_y;
                    } else if sel_idx == curve.points.len() - 1 {
                        curve.points[sel_idx].y = norm_y;
                    } else {
                        let min_x = curve.points[sel_idx - 1].x + 0.02;
                        let max_x = curve.points[sel_idx + 1].x - 0.02;
                        curve.points[sel_idx].x = norm_x.clamp(min_x, max_x);
                        curve.points[sel_idx].y = norm_y;
                    }
                    self.image_id = self.image_id.wrapping_add(1);
                }
            } else if response.clicked() {
                let mut clicked_idx = None;
                for (i, p) in curve.points.iter().enumerate() {
                    let px_pos = Pos2::new(rect.left() + p.x * rect.width(), rect.bottom() - p.y * rect.height());
                    if mouse_pos.distance(px_pos) < 12.0 {
                        clicked_idx = Some(i);
                        break;
                    }
                }
                if let Some(idx) = clicked_idx {
                    self.curves_selected_point = Some(idx);
                } else if norm_x > 0.05 && norm_x < 0.95 {
                    let new_idx = curve.add_point(norm_x, norm_y);
                    self.curves_selected_point = Some(new_idx);
                    self.image_id = self.image_id.wrapping_add(1);
                }
            }
        }

        ui.add_space(4.0);

        // Presets & actions
        ui.horizontal_wrapped(|ui| {
            if ui.small_button("S-käyrä").clicked() {
                *self.curves.get_curve_mut(self.curves_channel) = SplineCurve::preset_s_curve();
                self.image_id = self.image_id.wrapping_add(1);
            }
            if ui.small_button("Keskisävyt").clicked() {
                *self.curves.get_curve_mut(self.curves_channel) = SplineCurve::preset_lift_midtones();
                self.image_id = self.image_id.wrapping_add(1);
            }
            if ui.small_button("Kontrasti").clicked() {
                *self.curves.get_curve_mut(self.curves_channel) = SplineCurve::preset_high_contrast();
                self.image_id = self.image_id.wrapping_add(1);
            }
            if ui.small_button("Kylläisyys").clicked() {
                *self.curves.get_curve_mut(self.curves_channel) = SplineCurve::preset_saturation_boost();
                self.image_id = self.image_id.wrapping_add(1);
            }
            if ui.small_button("↺ Suorista").clicked() {
                self.curves.get_curve_mut(self.curves_channel).reset();
                self.curves_selected_point = None;
                self.image_id = self.image_id.wrapping_add(1);
            }
        });

        ui.add_space(6.0);
        let btn_apply = egui::Button::new(RichText::new("✨ Sovella käyrä kuvaan").color(Color32::from_rgb(0, 240, 180)).strong());
        if ui.add_sized([ui.available_width(), 26.0], btn_apply).clicked() {
            self.apply_curves_to_active_image();
        }
    }

    fn ui_tool_background(&mut self, ui: &mut Ui) {
        ui.heading(RichText::new("☀ Taustakohinan & gradientin poisto (ABE)").color(Color32::from_rgb(80, 220, 255)).strong().size(15.5));
        ui.label(RichText::new("Poistaa valosaasteen aiheuttamat gradientit ja vinjetoinnin mallintamalla taivastaattisen polynomin.").small().color(Color32::from_rgb(180, 205, 235)));
        ui.add_space(10.0);

        ui.horizontal(|ui| {
            ui.label("Polynomin aste:");
            ui.selectable_value(&mut self.bg_degree, 1, "1 (Lin)");
            ui.selectable_value(&mut self.bg_degree, 2, "2 (Kaari)");
            ui.selectable_value(&mut self.bg_degree, 3, "3 (Syvä)");
            ui.selectable_value(&mut self.bg_degree, 4, "4 (Korkea)");
        });

        ui.add_space(4.0);
        ui.horizontal(|ui| {
            ui.label("Laskentatapa:");
            ui.selectable_value(&mut self.bg_mode, ExtractionMode::Subtraction, "Vähennys (Valosaaste)");
            ui.selectable_value(&mut self.bg_mode, ExtractionMode::Division, "Jako (Vinjetointi)");
        });

        ui.add_space(4.0);
        ui.add(egui::Slider::new(&mut self.bg_deviation, 1.5..=6.0).prefix("Toleranssi: "));

        ui.add_space(14.0);
        let btn = egui::Button::new(
            RichText::new("☀ Poista taustagradientti (Suorita ABE)")
                .color(Color32::from_rgb(0, 240, 255))
                .strong(),
        )
        .fill(Color32::from_rgb(18, 42, 60));

        if ui.add_sized([ui.available_width(), 32.0], btn).clicked() {
            self.apply_background_extraction();
        }
    }

    fn ui_tool_geometry(&mut self, ui: &mut Ui) {
        ui.heading(RichText::new("✂ Rajaus, Kierto & Peilaus").color(Color32::from_rgb(80, 220, 255)).strong().size(15.5));
        ui.label(RichText::new("Interaktiivinen rajaustila kuvasuhteilla, mustien reunojen automaattinen poisto ja kuvan pyöritys.").small().color(Color32::from_rgb(180, 205, 235)));
        ui.add_space(8.0);

        // Crop section
        ui.group(|ui| {
            ui.set_max_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.strong("✂ Kuvan rajaus (Crop):");
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let toggle_txt = if self.crop_state.is_active { "Rajaus PÄÄLLÄ" } else { "Kytke rajaustila" };
                    if ui.selectable_label(self.crop_state.is_active, toggle_txt).clicked() {
                        self.crop_state.is_active = !self.crop_state.is_active;
                        if self.crop_state.is_active {
                            self.crop_state.reset_to_full();
                        }
                    }
                });
            });

            if self.crop_state.is_active {
                ui.colored_label(Color32::from_rgb(100, 255, 150), "💡 Raahaa rajauslaatikkoa kuvassa:");
                ui.horizontal_wrapped(|ui| {
                    ui.label("Kuvasuhde:");
                    for ar in [CropAspectRatio::Free, CropAspectRatio::Square1x1, CropAspectRatio::Wide16x9, CropAspectRatio::Standard4x3, CropAspectRatio::Photo3x2] {
                        if ui.selectable_label(self.crop_state.aspect_ratio == ar, ar.label()).clicked() {
                            self.crop_state.aspect_ratio = ar;
                            if let Some(target_ar) = ar.ratio() {
                                if let Some(img) = self.active_image() {
                                    let norm_ar = target_ar * (img.height as f32 / img.width as f32);
                                    self.crop_state.w = (self.crop_state.h * norm_ar).clamp(0.02, 1.0 - self.crop_state.x);
                                }
                            }
                        }
                    }
                });

                ui.add_space(4.0);
                ui.horizontal(|ui| {
                    if ui.button(RichText::new("✂ Käytä rajaus").color(Color32::from_rgb(100, 255, 150)).strong()).clicked() {
                        if let Some(img) = self.active_image().cloned() {
                            let (px_x, px_y, px_w, px_h) = self.crop_state.pixel_rect(img.width, img.height);
                            if px_w > 8 && px_h > 8 {
                                if let Ok(cropped) = img.crop(px_x, px_y, px_w, px_h) {
                                    self.push_undo("Kuvan rajaus");
                                    self.replace_active_image(cropped);
                                    self.crop_state.is_active = false;
                                    self.viewer.reset_view();
                                    self.status = Some((format!("✂ Rajattu kokoon {} × {} px", px_w, px_h), Color32::from_rgb(0, 240, 180)));
                                }
                            }
                        }
                    }
                    if ui.button(RichText::new("❌ Peruuta").color(Color32::from_rgb(255, 120, 120))).clicked() {
                        self.crop_state.is_active = false;
                    }
                    if ui.button("↺ Koko kuva").clicked() {
                        self.crop_state.reset_to_full();
                    }
                });
            } else {
                let btn = egui::Button::new("✂ Avaa interaktiivinen rajaus").fill(Color32::from_rgb(20, 36, 50));
                if ui.add_sized([ui.available_width(), 26.0], btn).clicked() {
                    self.crop_state.is_active = true;
                    self.crop_state.reset_to_full();
                }
            }

            ui.add_space(4.0);
            ui.separator();
            ui.add_space(4.0);

            if ui.button("✂ Rajaa mustat reunat automaattisesti (Auto-Crop)").clicked() {
                self.run_auto_crop();
            }
        });

        ui.add_space(8.0);

        // Rotate & Flip section
        ui.group(|ui| {
            ui.set_max_width(ui.available_width());
            ui.strong("🔄 Käännä ja peilaa:");
            ui.add_space(4.0);

            ui.horizontal_wrapped(|ui| {
                if ui.button("↷ 90° CW").clicked() {
                    self.rotate_active_90_cw();
                }
                if ui.button("↶ 90° CCW").clicked() {
                    self.rotate_active_90_ccw();
                }
                if ui.button("↻ 180°").clicked() {
                    self.rotate_active_180();
                }
                if ui.button("⇄ Peilaa V").clicked() {
                    self.flip_active_horizontal();
                }
                if ui.button("⇅ Peilaa P").clicked() {
                    self.flip_active_vertical();
                }
            });

            ui.add_space(6.0);
            ui.label(RichText::new("Vapaa kiertokulma:").small());
            ui.add(egui::Slider::new(&mut self.rotation_angle, -180.0..=180.0).suffix("°").step_by(0.1));
            ui.horizontal_wrapped(|ui| {
                if ui.small_button("-90°").clicked() { self.rotation_angle = -90.0; }
                if ui.small_button("-45°").clicked() { self.rotation_angle = -45.0; }
                if ui.small_button("0.0°").clicked() { self.rotation_angle = 0.0; }
                if ui.small_button("+45°").clicked() { self.rotation_angle = 45.0; }
                if ui.small_button("+90°").clicked() { self.rotation_angle = 90.0; }
            });

            ui.checkbox(&mut self.rotation_auto_crop, "✂ Rajaa mustat reunat automaattisesti");
            ui.add_space(4.0);

            let btn = egui::Button::new(RichText::new("🔄 Sovella vapaa pyöritys").color(Color32::from_rgb(100, 255, 160)).strong());
            if ui.add_sized([ui.available_width(), 26.0], btn).clicked() {
                let angle = self.rotation_angle;
                let crop = self.rotation_auto_crop;
                self.rotate_active_arbitrary(angle, crop);
            }
        });
    }

    fn ui_tool_platesolve(&mut self, ui: &mut Ui) {
        ui.horizontal(|ui| {
            ui.heading(RichText::new("📐 Astrometria & WCS-koordinaatit").color(Color32::from_rgb(80, 220, 255)).strong().size(15.5));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let lbl = if self.annotation_config.enabled {
                    RichText::new("● PÄÄLLÄ").color(Color32::from_rgb(80, 255, 140)).strong()
                } else {
                    RichText::new("○ POIS").color(Color32::from_rgb(160, 175, 195))
                };
                if ui.selectable_label(self.annotation_config.enabled, lbl).clicked() {
                    self.annotation_config.enabled = !self.annotation_config.enabled;
                }
            });
        });

        ui.label(RichText::new("Ratkaisee tähtikentän koordinaatit ja piirtää kuvan päälle RA/Dec-koordinaatiston, Messier/NGC-kohteet ja kompassin.").small().color(Color32::from_rgb(180, 205, 235)));
        ui.add_space(8.0);

        ui.group(|ui| {
            ui.set_max_width(ui.available_width());
            ui.strong("⚙ Näytettävät tasot:");
            ui.checkbox(&mut self.annotation_config.show_grid, "🌐 RA / Dec -koordinaattiruudukko");
            ui.checkbox(&mut self.annotation_config.show_dso_objects, "🌀 DSO-kohteet (M / NGC / IC)");
            ui.checkbox(&mut self.annotation_config.show_detected_stars, "⭐ Tunnistetut tähdet");
            ui.checkbox(&mut self.annotation_config.show_compass, "📐 Pohjois-/Itä-kompassiruusu (N/E)");
        });

        ui.add_space(8.0);

        ui.group(|ui| {
            ui.set_max_width(ui.available_width());
            ui.strong("🔍 Ratkaise kuvan kenttä:");
            ui.add_space(4.0);

            // Online Solve
            if self.is_wcs_online_solving {
                ui.horizontal(|ui| {
                    ui.spinner();
                    let st = self.wcs_online_status.lock().map(|s| s.clone()).unwrap_or_default();
                    ui.label(RichText::new(st).color(Color32::from_rgb(100, 225, 255)).strong());
                });
                if ui.small_button(RichText::new("❌ Peruuta verkkoratkaisu").color(Color32::from_rgb(255, 120, 120))).clicked() {
                    self.cancel_wcs_online_solve();
                }
            } else {
                ui.horizontal(|ui| {
                    let btn = egui::Button::new(RichText::new("🌐 Ratkaise verkossa (Astrometry.net)").color(Color32::from_rgb(110, 235, 255)).strong());
                    if ui.add_sized([ui.available_width() - 36.0, 26.0], btn).clicked() {
                        self.solve_active_image_wcs_online();
                    }
                    if ui.button("⚙").on_hover_text("API-avain").clicked() {
                        self.show_astrometry_dialog = true;
                    }
                });

                ui.add_space(4.0);
                let local_btn = egui::Button::new(RichText::new("📐 Nopea paikallinen sovitus").color(Color32::from_rgb(200, 220, 240)));
                if ui.add_sized([ui.available_width(), 24.0], local_btn).clicked() {
                    self.solve_active_image_wcs_local();
                }
            }
        });

        if let Some(sol) = &self.wcs_solution {
            let (fov_w, fov_h) = sol.fov_deg();
            ui.add_space(8.0);
            ui.group(|ui| {
                ui.set_max_width(ui.available_width());
                ui.strong("📍 WCS-ratkaisun tiedot:");
                ui.label(format!("Keskipiste: {} {}", format_ra(sol.center_ra_hours), format_dec(sol.center_dec_deg)));
                ui.label(format!("Näkökenttä (FOV): {:.2}° × {:.2}°", fov_w, fov_h));
                ui.label(format!("Pikseliskaala: {:.2} \"/px", sol.arcsec_per_px));
                ui.label(format!("Tunnistettu: {} tähteä, {} DSO-kohdetta", sol.detected_stars.len(), sol.matched_objects.len()));
                ui.label(RichText::new(format!("Lähde: {}", sol.solver_source)).small().color(Color32::from_rgb(140, 220, 255)));
            });
        }
    }

    fn ui_tool_metadata(&mut self, ui: &mut Ui) {
        ui.heading(RichText::new("ℹ Kuvan tekniset tiedot").color(Color32::from_rgb(80, 220, 255)).strong().size(15.5));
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

fn render_image_combo(images: &[Arc<AstroImage>], ui: &mut Ui, id: &str, selected: &mut Option<usize>) {
    let text = match selected {
        Some(idx) if *idx < images.len() => {
            format!("{}. {}", *idx + 1, images[*idx].metadata.file_name)
        }
        _ => "-- Ei valittu --".to_string(),
    };
    let combo_w = (ui.available_width() - 8.0).max(180.0);
    egui::ComboBox::from_id_salt(id)
        .selected_text(text)
        .width(combo_w)
        .show_ui(ui, |ui| {
            ui.selectable_value(selected, None, "-- Ei valittu --");
            for (i, img) in images.iter().enumerate() {
                let label = format!("{}. {}", i + 1, img.metadata.file_name);
                ui.selectable_value(selected, Some(i), label);
            }
        });
}

fn compute_preview_histogram(img: &AstroImage, channel: CurvesChannel) -> [f32; 64] {
    let mut hist = [0u32; 64];
    let total_pixels = img.width * img.height;
    if total_pixels == 0 {
        return [0.0; 64];
    }
    let step = (total_pixels / 30000).max(1);
    let ch_idx = match channel {
        CurvesChannel::Red => 0,
        CurvesChannel::Green => 1.min(img.channels - 1),
        CurvesChannel::Blue => 2.min(img.channels - 1),
        _ => 0,
    };
    let is_rgb = img.channels == 3;
    for i in (0..total_pixels).step_by(step) {
        let val = if is_rgb && (channel == CurvesChannel::Rgb || channel == CurvesChannel::Saturation) {
            let r = img.data[i * 3];
            let g = img.data[i * 3 + 1];
            let b = img.data[i * 3 + 2];
            0.2126 * r + 0.7152 * g + 0.0722 * b
        } else {
            let idx = i * img.channels + ch_idx;
            if idx < img.data.len() {
                img.data[idx]
            } else {
                0.0
            }
        };
        let bin = ((val.clamp(0.0, 1.0) * 63.0) as usize).min(63);
        hist[bin] += 1;
    }
    let mut normalized = [0.0f32; 64];
    let max = *hist.iter().max().unwrap_or(&1).max(&1) as f32;
    for b in 0..64 {
        normalized[b] = hist[b] as f32 / max;
    }
    normalized
}

pub fn load_sky_catalog() -> Vec<SkyObject> {
    crate::starmap::catalog::load_default_catalog()
        .into_iter()
        .map(|c| SkyObject {
            id: c.id,
            name: c.name,
            constellation: c.constellation,
            obj_type: c.obj_type,
            ra_hours: c.ra_deg / 15.0,
            dec_deg: c.dec_deg,
            magnitude: c.magnitude,
            size_arcmin: c.size_arcmin,
            filter_recommendation: c.filter,
        })
        .collect()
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
pub(crate) fn generate_demo_nebula() -> AstroImage {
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

        studio.stacking_config.align_stars = false;
        studio.run_stacking();
        assert!(studio.is_stacking);
        assert!(studio.stacking_rx.is_some());

        let rx = studio.stacking_rx.take().unwrap();
        let (res, duration) = rx.recv().expect("Worker thread should return result");
        assert!(duration.as_secs_f32() >= 0.0);
        let master = res.expect("Stacking should succeed");
        assert_eq!(master.metadata.file_name, "Master_Stack_2_frames.fits");
        assert_eq!(master.width, 1280);
        assert_eq!(master.height, 800);
        assert_eq!(master.channels, 3);
    }

    #[test]
    fn test_image_studio_drizzle_stacking() {
        let mut studio = ImageStudio::default();
        let img1 = generate_demo_nebula();
        let mut img2 = generate_demo_nebula();
        img2.metadata.file_name = "Sub_02.fits".to_string();

        studio.add_images(vec![img1, img2]);
        studio.stacking_config.align_stars = false;
        studio.stacking_config.auto_crop_borders = false;
        studio.stacking_config.drizzle_scale = 2;
        studio.run_stacking();
        assert!(studio.is_stacking);

        let rx = studio.stacking_rx.take().unwrap();
        let (res, duration) = rx.recv().expect("Worker thread should return result");
        assert!(duration.as_secs_f32() >= 0.0);
        let master = res.expect("Stacking should succeed");
        assert_eq!(master.metadata.file_name, "Master_Stack_2_frames_2xDrizzle.fits");
        assert_eq!(master.width, 2560);
        assert_eq!(master.height, 1600);
        assert_eq!(master.channels, 3);
    }

    #[test]
    fn test_syqon_simulation_run() {
        let mut studio = ImageStudio::default();
        studio.load_demo_image();
        studio.syqon_simulate = true;

        studio.start_syqon_task(SyQonTask::StarSeparation {
            model: SyQonModel::AxiomMini,
            stretch: "auto".to_string(),
            generate_stars_only: true,
        });

        assert!(studio.is_syqon_running);
        assert!(studio.syqon_rx.is_some());

        let rx = studio.syqon_rx.take().unwrap();
        let res = rx.recv().expect("Simulation worker should return result");
        let syq_res = res.expect("Simulation should succeed");
        assert!(syq_res.secondary.is_some());
    }
}
