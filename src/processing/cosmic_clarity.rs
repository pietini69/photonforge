//! External CLI bridge for user-installed Seti Astro Cosmic Clarity Suite (https://www.setiastro.com).
//! PhotonForge does NOT bundle or redistribute any Cosmic Clarity binaries or neural network weights.
//! It strictly invokes the official executables installed by the user on their own system.

use crate::core::fits::FitsParser;
use crate::core::image::AstroImage;
use crate::core::loader::ImageLoader;
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CcSharpenMode {
    Both,
    StellarOnly,
    NonStellarOnly,
}

impl CcSharpenMode {
    pub fn cli_value(&self) -> &'static str {
        match self {
            Self::Both => "Both",
            Self::StellarOnly => "Stellar Only",
            Self::NonStellarOnly => "Non-Stellar Only",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CcDenoiseMode {
    Luminance,
    Full,
    Separate,
}

impl CcDenoiseMode {
    pub fn cli_value(&self) -> &'static str {
        match self {
            Self::Luminance => "luminance",
            Self::Full => "full",
            Self::Separate => "separate",
        }
    }
}

#[derive(Debug, Clone)]
pub enum CosmicClarityTask {
    Sharpen {
        mode: CcSharpenMode,
        stellar_amount: f32,
        nonstellar_amount: f32,
        nonstellar_strength: f32, // 1.0..=8.0
        auto_detect_psf: bool,
        separate_channels: bool,
        use_gpu: bool,
    },
    Denoise {
        mode: CcDenoiseMode,
        strength: f32,       // 0.0..=1.0
        color_strength: f32, // 0.0..=1.0
        use_gpu: bool,
    },
    SuperRes {
        scale: u32, // 2, 3, or 4
    },
    DarkStar {
        use_gpu: bool,
    },
    Satellite {
        use_gpu: bool,
    },
}

#[derive(Debug, Clone)]
pub struct CosmicClarityProgress {
    pub stage: String,
    pub detail: String,
    pub fraction: f32,
}

pub struct CosmicClarityResult {
    pub primary: AstroImage,
    pub secondary: Option<AstroImage>, // e.g. stars_only from DarkStar
    pub description: String,
}

#[derive(Debug, Clone, Default)]
pub struct CosmicClarityTools {
    pub suite_dir: Option<PathBuf>,
    pub sharpen_bin: Option<PathBuf>,
    pub denoise_bin: Option<PathBuf>,
    pub superres_bin: Option<PathBuf>,
    pub darkstar_bin: Option<PathBuf>,
    pub satellite_bin: Option<PathBuf>,
}

impl CosmicClarityTools {
    pub fn any_available(&self) -> bool {
        self.sharpen_bin.is_some()
            || self.denoise_bin.is_some()
            || self.superres_bin.is_some()
            || self.darkstar_bin.is_some()
            || self.satellite_bin.is_some()
    }

    pub fn tool_count(&self) -> usize {
        [
            &self.sharpen_bin,
            &self.denoise_bin,
            &self.superres_bin,
            &self.darkstar_bin,
            &self.satellite_bin,
        ]
        .iter()
        .filter(|b| b.is_some())
        .count()
    }
}

/// RAII guard that temporarily moves pre-existing files in `<suite>/input` out of the way
/// so Cosmic Clarity only processes PhotonForge's single exported FITS file, then restores them.
struct InputFolderGuard {
    input_dir: PathBuf,
    stash_dir: PathBuf,
    stashed_files: Vec<PathBuf>,
    temp_input: PathBuf,
}

impl InputFolderGuard {
    fn new(input_dir: &Path, stem: &str) -> Result<Self, String> {
        fs::create_dir_all(input_dir)
            .map_err(|e| format!("Could not create Cosmic Clarity input folder: {}", e))?;

        let stash_dir = input_dir.join(format!(".pf_stash_{}", stem));
        let mut stashed_files = Vec::new();

        if let Ok(entries) = fs::read_dir(input_dir) {
            for entry in entries.flatten() {
                let p = entry.path();
                if p.is_file() {
                    let fname = entry.file_name();
                    let name_str = fname.to_string_lossy();
                    if name_str.starts_with('.') {
                        continue;
                    }
                    if stashed_files.is_empty() {
                        let _ = fs::create_dir_all(&stash_dir);
                    }
                    let dst = stash_dir.join(&fname);
                    if fs::rename(&p, &dst).is_ok() {
                        stashed_files.push(dst);
                    }
                }
            }
        }

        let temp_input = input_dir.join(format!("{}.fit", stem));
        Ok(Self {
            input_dir: input_dir.to_path_buf(),
            stash_dir,
            stashed_files,
            temp_input,
        })
    }
}

impl Drop for InputFolderGuard {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.temp_input);
        for stashed in &self.stashed_files {
            if let Some(fname) = stashed.file_name() {
                let _ = fs::rename(stashed, self.input_dir.join(fname));
            }
        }
        let _ = fs::remove_dir(&self.stash_dir);
    }
}

pub struct CosmicClarityEngine;

impl CosmicClarityEngine {
    fn find_executable(dir: &Path, candidates: &[&str]) -> Option<PathBuf> {
        for name in candidates {
            let p = dir.join(name);
            if p.is_file() {
                return Some(p);
            }
        }
        // Case-insensitive fallback scan inside `dir`
        if let Ok(entries) = fs::read_dir(dir) {
            let lowered: Vec<String> = candidates.iter().map(|s| s.to_lowercase()).collect();
            for entry in entries.flatten() {
                let p = entry.path();
                if p.is_file() {
                    let fname = entry.file_name().to_string_lossy().to_lowercase();
                    if lowered.contains(&fname) {
                        return Some(p);
                    }
                }
            }
        }
        None
    }

    pub fn inspect_dir(dir: &Path) -> CosmicClarityTools {
        if !dir.is_dir() {
            return CosmicClarityTools::default();
        }
        let sharpen_bin = Self::find_executable(
            dir,
            &[
                "SetiAstroCosmicClaritymac",
                "SetiAstroCosmicClarity.exe",
                "SetiAstroCosmicClarity",
                "setiastrocosmicclarity",
            ],
        );
        let denoise_bin = Self::find_executable(
            dir,
            &[
                "SetiAstroCosmicClarity_denoisemac",
                "SetiAstroCosmicClarity_denoise.exe",
                "SetiAstroCosmicClarity_denoise",
                "setiastrocosmicclarity_denoise",
            ],
        );
        let superres_bin = Self::find_executable(
            dir,
            &[
                "setiastrocosmicclarity_superres",
                "setiastrocosmicclarity_superres.exe",
                "SetiAstroCosmicClarity_superres",
                "SetiAstroCosmicClarity_superresmac",
            ],
        );
        let darkstar_bin = Self::find_executable(
            dir,
            &[
                "setiastrocosmicclarity_darkstar",
                "setiastrocosmicclarity_darkstar.exe",
                "SetiAstroCosmicClarity_darkstar",
                "SetiAstroCosmicClarity_darkstarmac",
            ],
        );
        let satellite_bin = Self::find_executable(
            dir,
            &[
                "SetiAstroCosmicClarity_satellite",
                "SetiAstroCosmicClarity_satellite.exe",
                "setiastrocosmicclarity_satellite",
                "SetiAstroCosmicClarity_satellitemac",
            ],
        );

        let tools = CosmicClarityTools {
            suite_dir: Some(dir.to_path_buf()),
            sharpen_bin,
            denoise_bin,
            superres_bin,
            darkstar_bin,
            satellite_bin,
        };
        if tools.any_available() {
            tools
        } else {
            CosmicClarityTools::default()
        }
    }

    /// Discovers a user-installed Cosmic Clarity Suite directory automatically.
    pub fn discover(custom_dir: Option<&Path>) -> CosmicClarityTools {
        if let Some(dir) = custom_dir {
            let t = Self::inspect_dir(dir);
            if t.any_available() {
                return t;
            }
        }

        if let Ok(env_dir) = std::env::var("COSMIC_CLARITY_DIR") {
            let t = Self::inspect_dir(Path::new(&env_dir));
            if t.any_available() {
                return t;
            }
        }

        let mut candidates: Vec<PathBuf> = vec![
            PathBuf::from("/Volumes/Sky/CosmicClaritySuite_applesilicon"),
            PathBuf::from("/Applications/CosmicClaritySuite_applesilicon"),
            PathBuf::from("/Applications/CosmicClaritySuite"),
            PathBuf::from("/Applications/CosmicClarity"),
        ];

        if let Ok(home) = std::env::var("HOME") {
            let h = PathBuf::from(home);
            candidates.push(h.join("Applications/CosmicClaritySuite_applesilicon"));
            candidates.push(h.join("Applications/CosmicClaritySuite"));
            candidates.push(h.join("CosmicClaritySuite_applesilicon"));
            candidates.push(h.join("CosmicClaritySuite"));
        }

        #[cfg(target_os = "windows")]
        {
            if let Ok(local) = std::env::var("LOCALAPPDATA") {
                candidates.push(PathBuf::from(&local).join("CosmicClaritySuite"));
            }
            candidates.push(PathBuf::from(r"C:\CosmicClaritySuite"));
            candidates.push(PathBuf::from(r"C:\Program Files\CosmicClaritySuite"));
        }

        for dir in candidates {
            let t = Self::inspect_dir(&dir);
            if t.any_available() {
                return t;
            }
        }

        CosmicClarityTools::default()
    }

    pub fn parse_progress_line(line: &str) -> Option<(String, f32)> {
        let trimmed = line.trim();
        if let Some(pct_idx) = trimmed.find('%') {
            let before = &trimmed[..pct_idx];
            if let Some(token) = before.split_whitespace().last() {
                let clean = token.trim_matches(|c: char| !c.is_ascii_digit() && c != '.');
                if let Ok(num) = clean.parse::<f32>() {
                    let frac = (num / 100.0).clamp(0.0, 1.0);
                    return Some((trimmed.chars().take(64).collect(), frac));
                }
            }
        }
        None
    }

    fn stream_lines<R: Read>(
        mut reader: R,
        cancel_token: Arc<AtomicBool>,
        mut on_line: impl FnMut(&str),
    ) {
        let mut buf = [0u8; 1024];
        let mut line_bytes = Vec::new();
        while !cancel_token.load(Ordering::SeqCst) {
            match reader.read(&mut buf) {
                Ok(0) => break,
                Ok(n) => {
                    for &b in &buf[..n] {
                        if b == b'\r' || b == b'\n' {
                            if !line_bytes.is_empty() {
                                let s = String::from_utf8_lossy(&line_bytes);
                                let trimmed = s.trim();
                                if !trimmed.is_empty() {
                                    on_line(trimmed);
                                }
                                line_bytes.clear();
                            }
                        } else {
                            line_bytes.push(b);
                        }
                    }
                }
                Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
                Err(_) => break,
            }
        }
        if !line_bytes.is_empty() {
            let s = String::from_utf8_lossy(&line_bytes);
            let trimmed = s.trim();
            if !trimmed.is_empty() {
                on_line(trimmed);
            }
        }
    }

    fn find_matching_outputs(dir: &Path, stem: &str) -> Vec<PathBuf> {
        let mut found = Vec::new();
        if let Ok(entries) = fs::read_dir(dir) {
            for entry in entries.flatten() {
                let p = entry.path();
                if !p.is_file() {
                    continue;
                }
                let name = entry.file_name().to_string_lossy().to_string();
                let low = name.to_lowercase();
                if name.contains(stem)
                    && (low.ends_with(".fit")
                        || low.ends_with(".fits")
                        || low.ends_with(".tif")
                        || low.ends_with(".tiff")
                        || low.ends_with(".png"))
                {
                    found.push(p);
                }
            }
        }
        found.sort();
        found
    }

    fn run_command_with_progress(
        mut cmd: Command,
        stage_label: &str,
        on_progress: Option<Arc<dyn Fn(CosmicClarityProgress) + Send + Sync>>,
        cancel_token: Arc<AtomicBool>,
    ) -> Result<(), String> {
        cmd.stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());

        let mut child = cmd
            .spawn()
            .map_err(|e| format!("Cosmic Clarity -binäärin käynnistys epäonnistui: {}", e))?;

        let stdout = child.stdout.take();
        let stderr = child.stderr.take();
        let last_err = Arc::new(std::sync::Mutex::new(String::new()));

        let stage_out = stage_label.to_string();
        let prog_out = on_progress.clone();
        let cancel_out = Arc::clone(&cancel_token);
        let h_out = stdout.map(|out| {
            std::thread::spawn(move || {
                Self::stream_lines(out, cancel_out, |line| {
                    if let Some(cb) = &prog_out {
                        if let Some((detail, frac)) = Self::parse_progress_line(line) {
                            cb(CosmicClarityProgress {
                                stage: stage_out.clone(),
                                detail,
                                fraction: 0.12 + frac * 0.78,
                            });
                        } else {
                            cb(CosmicClarityProgress {
                                stage: stage_out.clone(),
                                detail: line.chars().take(72).collect(),
                                fraction: 0.35,
                            });
                        }
                    }
                });
            })
        });

        let stage_err = stage_label.to_string();
        let prog_err = on_progress.clone();
        let cancel_err = Arc::clone(&cancel_token);
        let last_err_clone = Arc::clone(&last_err);
        let h_err = stderr.map(|err| {
            std::thread::spawn(move || {
                Self::stream_lines(err, cancel_err, |line| {
                    if let Ok(mut le) = last_err_clone.lock() {
                        *le = line.to_string();
                    }
                    if let Some(cb) = &prog_err {
                        if let Some((detail, frac)) = Self::parse_progress_line(line) {
                            cb(CosmicClarityProgress {
                                stage: stage_err.clone(),
                                detail,
                                fraction: 0.12 + frac * 0.78,
                            });
                        }
                    }
                });
            })
        });

        let status = loop {
            if cancel_token.load(Ordering::SeqCst) {
                let _ = child.kill();
                let _ = child.wait();
                return Err("Cosmic Clarity -käsittely peruutettu.".to_string());
            }
            match child.try_wait() {
                Ok(Some(st)) => break st,
                Ok(None) => std::thread::sleep(std::time::Duration::from_millis(80)),
                Err(e) => return Err(format!("Cosmic Clarity -prosessivirhe: {}", e)),
            }
        };

        if let Some(h) = h_out {
            let _ = h.join();
        }
        if let Some(h) = h_err {
            let _ = h.join();
        }

        if !status.success() {
            #[cfg(unix)]
            {
                use std::os::unix::process::ExitStatusExt;
                if status.signal() == Some(9) {
                    return Err(
                        "macOS esti Cosmic Clarity -binäärin käynnistyksen (Gatekeeper / karanteeni). Salli binääri Asetukset → Yksityisyys ja suojaus -kohdasta ja kokeile uudelleen."
                            .to_string(),
                    );
                }
            }
            let detail = last_err.lock().map(|s| s.clone()).unwrap_or_default();
            return Err(format!(
                "Cosmic Clarity palautti virheen ({}){}",
                status,
                if detail.is_empty() {
                    String::new()
                } else {
                    format!(": {}", detail)
                }
            ));
        }
        Ok(())
    }

    pub fn run(
        input: &AstroImage,
        task: &CosmicClarityTask,
        tools: &CosmicClarityTools,
        on_progress: Option<Arc<dyn Fn(CosmicClarityProgress) + Send + Sync>>,
        cancel_token: Arc<AtomicBool>,
    ) -> Result<CosmicClarityResult, String> {
        let suite_dir = tools
            .suite_dir
            .as_ref()
            .ok_or_else(|| "Cosmic Clarity Suite -kansiota ei löytynyt.".to_string())?;

        let ts = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_millis())
            .unwrap_or(0);
        let stem = format!("pf_cc_{}", ts);

        let report = |stage: &str, detail: &str, fraction: f32| {
            if let Some(cb) = &on_progress {
                cb(CosmicClarityProgress {
                    stage: stage.to_string(),
                    detail: detail.to_string(),
                    fraction,
                });
            }
        };

        // Super-Resolution uses explicit --input and --output_dir (fully isolated in temp dir)
        if let CosmicClarityTask::SuperRes { scale } = task {
            let bin = tools
                .superres_bin
                .as_ref()
                .ok_or_else(|| "Cosmic Clarity Super-Resolution -binääriä ei löytynyt.".to_string())?;

            let work_dir = std::env::temp_dir().join(format!("pf_cc_sr_{}", ts));
            let out_dir = work_dir.join("out");
            fs::create_dir_all(&out_dir)
                .map_err(|e| format!("Väliaikaiskansion luonti epäonnistui: {}", e))?;
            let in_path = work_dir.join(format!("{}.fit", stem));

            report("Cosmic Clarity SuperRes", "Tallennetaan 32-bit FITS...", 0.06);
            FitsParser::write_file(input, &in_path)
                .map_err(|e| format!("FITS-kirjoitus epäonnistui: {}", e))?;

            report("Cosmic Clarity SuperRes", &format!("Ajetaan {}x AI-suurennos...", scale), 0.12);
            let mut cmd = Command::new(bin);
            cmd.current_dir(suite_dir)
                .arg("--input")
                .arg(&in_path)
                .arg("--output_dir")
                .arg(&out_dir)
                .arg("--scale")
                .arg(scale.to_string())
                .arg("--model_dir")
                .arg(suite_dir);

            let run_res = Self::run_command_with_progress(
                cmd,
                "Cosmic Clarity SuperRes",
                on_progress.clone(),
                cancel_token,
            );
            if let Err(e) = run_res {
                let _ = fs::remove_dir_all(&work_dir);
                return Err(e);
            }

            report("Cosmic Clarity SuperRes", "Ladataan suurennettua kuvaa...", 0.93);
            let outputs = Self::find_matching_outputs(&out_dir, &stem);
            let out_file = outputs
                .first()
                .ok_or_else(|| "Cosmic Clarity SuperRes ei tuottanut tulostiedostoa.".to_string())?;

            let mut primary = ImageLoader::load_file(out_file)?;
            let orig_name = input.metadata.file_name.trim_end_matches(".fits").trim_end_matches(".fit");
            primary.metadata = input.metadata.clone();
            primary.metadata.file_name = format!("{}_CC_SR{}x.fits", orig_name, scale);

            let _ = fs::remove_dir_all(&work_dir);
            report("Valmis", "Super-Resolution valmis!", 1.0);
            return Ok(CosmicClarityResult {
                primary,
                secondary: None,
                description: format!("Cosmic Clarity AI Super-Resolution {}x", scale),
            });
        }

        // Standard input/output folder workflow (Sharpen, Denoise, DarkStar, Satellite)
        let input_dir = suite_dir.join("input");
        let output_dir = suite_dir.join("output");
        fs::create_dir_all(&output_dir)
            .map_err(|e| format!("Output-kansion luonti epäonnistui: {}", e))?;

        let guard = InputFolderGuard::new(&input_dir, &stem)?;
        report("Cosmic Clarity AI", "Tallennetaan 32-bit FITS...", 0.06);
        FitsParser::write_file(input, &guard.temp_input)
            .map_err(|e| format!("FITS-kirjoitus epäonnistui: {}", e))?;

        let (bin, cmd, stage, suffix, desc) = match task {
            CosmicClarityTask::Sharpen {
                mode,
                stellar_amount,
                nonstellar_amount,
                nonstellar_strength,
                auto_detect_psf,
                separate_channels,
                use_gpu,
            } => {
                let b = tools
                    .sharpen_bin
                    .as_ref()
                    .ok_or_else(|| "Cosmic Clarity Sharpen -binääriä ei löytynyt.".to_string())?;
                let mut c = Command::new(b);
                c.current_dir(suite_dir)
                    .arg("--sharpening_mode")
                    .arg(mode.cli_value())
                    .arg("--stellar_amount")
                    .arg(format!("{:.2}", stellar_amount.clamp(0.0, 1.0)))
                    .arg("--nonstellar_amount")
                    .arg(format!("{:.2}", nonstellar_amount.clamp(0.0, 1.0)))
                    .arg("--nonstellar_strength")
                    .arg(format!("{:.1}", nonstellar_strength.clamp(1.0, 8.0)));
                if *auto_detect_psf {
                    c.arg("--auto_detect_psf");
                }
                if *separate_channels {
                    c.arg("--sharpen_channels_separately");
                }
                if !use_gpu {
                    c.arg("--disable_gpu");
                }
                (
                    b,
                    c,
                    "Cosmic Clarity Sharpen",
                    "CC_Sharpen",
                    format!("Cosmic Clarity AI Sharpen ({})", mode.cli_value()),
                )
            }
            CosmicClarityTask::Denoise {
                mode,
                strength,
                color_strength,
                use_gpu,
            } => {
                let b = tools
                    .denoise_bin
                    .as_ref()
                    .ok_or_else(|| "Cosmic Clarity Denoise -binääriä ei löytynyt.".to_string())?;
                let mut c = Command::new(b);
                c.current_dir(suite_dir)
                    .arg("--denoise_mode")
                    .arg(mode.cli_value())
                    .arg("--denoise_strength")
                    .arg(format!("{:.2}", strength.clamp(0.0, 1.0)))
                    .arg("--color_denoise_strength")
                    .arg(format!("{:.2}", color_strength.clamp(0.0, 1.0)));
                if !use_gpu {
                    c.arg("--disable_gpu");
                }
                (
                    b,
                    c,
                    "Cosmic Clarity Denoise",
                    "CC_Denoise",
                    format!("Cosmic Clarity AI Denoise ({:.0}%)", strength * 100.0),
                )
            }
            CosmicClarityTask::DarkStar { use_gpu } => {
                let b = tools
                    .darkstar_bin
                    .as_ref()
                    .ok_or_else(|| "Cosmic Clarity DarkStar -binääriä ei löytynyt.".to_string())?;
                let mut c = Command::new(b);
                c.current_dir(suite_dir);
                if !use_gpu {
                    c.arg("--disable_gpu");
                }
                (
                    b,
                    c,
                    "Cosmic Clarity DarkStar",
                    "CC_Starless",
                    "Cosmic Clarity DarkStar (AI Star Removal)".to_string(),
                )
            }
            CosmicClarityTask::Satellite { use_gpu } => {
                let b = tools
                    .satellite_bin
                    .as_ref()
                    .ok_or_else(|| "Cosmic Clarity Satellite -binääriä ei löytynyt.".to_string())?;
                let mut c = Command::new(b);
                c.current_dir(suite_dir);
                if !use_gpu {
                    c.arg("--disable_gpu");
                }
                (
                    b,
                    c,
                    "Cosmic Clarity Satellite",
                    "CC_SatClean",
                    "Cosmic Clarity AI Satellite Removal".to_string(),
                )
            }
            CosmicClarityTask::SuperRes { .. } => unreachable!(),
        };

        let _ = bin;
        report(stage, "Käynnistetään Seti Astro Cosmic Clarity AI...", 0.12);
        Self::run_command_with_progress(cmd, stage, on_progress.clone(), cancel_token)?;

        report(stage, "Ladataan käsiteltyä kuvaa PhotonForgeen...", 0.92);
        let outputs = Self::find_matching_outputs(&output_dir, &stem);
        if outputs.is_empty() {
            return Err(format!(
                "{} päättyi ilman tulostiedostoa kansiossa {}",
                stage,
                output_dir.display()
            ));
        }

        // For DarkStar, separate starless (primary) and stars_only (secondary) if both were written
        let mut primary_path = outputs[0].clone();
        let mut secondary_path: Option<PathBuf> = None;
        if outputs.len() >= 2 {
            for p in &outputs {
                let low = p.file_name().unwrap_or_default().to_string_lossy().to_lowercase();
                if low.contains("starless") {
                    primary_path = p.clone();
                } else if low.contains("stars_only") || low.contains("stars") {
                    secondary_path = Some(p.clone());
                }
            }
        }

        let orig_name = input
            .metadata
            .file_name
            .trim_end_matches(".fits")
            .trim_end_matches(".fit");

        let mut primary = ImageLoader::load_file(&primary_path)?;
        primary.metadata = input.metadata.clone();
        primary.metadata.file_name = format!("{}_{}.fits", orig_name, suffix);

        let secondary = if let Some(sec_p) = &secondary_path {
            if let Ok(mut sec_img) = ImageLoader::load_file(sec_p) {
                sec_img.metadata = input.metadata.clone();
                sec_img.metadata.file_name = format!("{}_CC_StarsOnly.fits", orig_name);
                Some(sec_img)
            } else {
                None
            }
        } else {
            None
        };

        // Clean up PhotonForge's temporary output files
        for p in &outputs {
            let _ = fs::remove_file(p);
        }
        drop(guard);

        report("Valmis", &desc, 1.0);
        Ok(CosmicClarityResult {
            primary,
            secondary,
            description: desc,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_progress_line_parser() {
        let p1 = CosmicClarityEngine::parse_progress_line("Sharpening tiles: 45%");
        assert!(p1.is_some());
        assert!((p1.unwrap().1 - 0.45).abs() < 0.01);

        let p2 = CosmicClarityEngine::parse_progress_line("100% done");
        assert!(p2.is_some());
        assert!((p2.unwrap().1 - 1.0).abs() < 0.01);

        assert!(CosmicClarityEngine::parse_progress_line("Loading model...").is_none());
    }

    #[test]
    fn test_enum_cli_values() {
        assert_eq!(CcSharpenMode::Both.cli_value(), "Both");
        assert_eq!(CcSharpenMode::StellarOnly.cli_value(), "Stellar Only");
        assert_eq!(CcSharpenMode::NonStellarOnly.cli_value(), "Non-Stellar Only");
        assert_eq!(CcDenoiseMode::Luminance.cli_value(), "luminance");
        assert_eq!(CcDenoiseMode::Full.cli_value(), "full");
        assert_eq!(CcDenoiseMode::Separate.cli_value(), "separate");
    }
}
