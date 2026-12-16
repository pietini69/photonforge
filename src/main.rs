pub mod i18n;
pub mod core;
pub mod processing;
mod app;
mod starmap;
mod telescope;

use app::PhotonForgeV2App;

fn main() -> eframe::Result<()> {
    env_logger::init();

    let native_options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("PhotonForge v2 – Pro Astrophotography & Planetarium")
            .with_inner_size([1280.0, 840.0])
            .with_min_inner_size([960.0, 600.0]),
        ..Default::default()
    };

    eframe::run_native(
        "PhotonForge v2",
        native_options,
        Box::new(|cc| {
            let mut fonts = egui::FontDefinitions::default();
            if let Some(prop) = fonts.families.get_mut(&egui::FontFamily::Proportional) {
                prop.push("Hack".to_owned());
            }
            cc.egui_ctx.set_fonts(fonts);
            Ok(Box::new(PhotonForgeV2App::default()))
        }),
    )
}
