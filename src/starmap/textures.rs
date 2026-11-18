use egui::{
    epaint::Mesh, Color32, ColorImage, Context, FontId, Painter, Pos2, Rect, TextureHandle,
    TextureOptions,
};
use serde::Deserialize;
use std::collections::HashMap;
use super::projection::SkyCamera;

#[derive(Clone, Debug, Deserialize)]
pub struct TextureTileMeta {
    pub target_id: String,
    pub image_file: String,
    pub world_coords: Vec<[f64; 2]>, // 4 points: [[ra1, dec1], [ra2, dec2], [ra3, dec3], [ra4, dec4]]
    pub credits: String,
}

pub struct DsoTextureManager {
    pub meta_tiles: Vec<TextureTileMeta>,
    pub textures: HashMap<String, TextureHandle>,
}

impl DsoTextureManager {
    pub fn new() -> Self {
        let meta_str = include_str!("../../assets/textures/textures_meta.json");
        let meta_tiles: Vec<TextureTileMeta> = serde_json::from_str(meta_str).unwrap_or_default();

        Self {
            meta_tiles,
            textures: HashMap::new(),
        }
    }

    /// Loads the embedded PNG bytes into egui TextureHandles on first render pass
    pub fn ensure_textures_loaded(&mut self, ctx: &Context) {
        if !self.textures.is_empty() {
            return;
        }

        let embedded_images: &[(&str, &[u8])] = &[
            ("m31.png", include_bytes!("../../assets/textures/nebulae/m31.png")),
            ("m42.png", include_bytes!("../../assets/textures/nebulae/m42.png")),
            ("pleiades.png", include_bytes!("../../assets/textures/nebulae/pleiades.png")),
            ("m51-vasey.png", include_bytes!("../../assets/textures/nebulae/m51-vasey.png")),
            ("m8.png", include_bytes!("../../assets/textures/nebulae/m8.png")),
            ("m13.png", include_bytes!("../../assets/textures/nebulae/m13.png")),
            ("m27dumont.png", include_bytes!("../../assets/textures/nebulae/m27dumont.png")),
            ("m57dumont.png", include_bytes!("../../assets/textures/nebulae/m57dumont.png")),
            ("m33.png", include_bytes!("../../assets/textures/nebulae/m33.png")),
            ("m81.png", include_bytes!("../../assets/textures/nebulae/m81.png")),
            ("m1dumont.png", include_bytes!("../../assets/textures/nebulae/m1dumont.png")),
        ];

        for (filename, bytes) in embedded_images {
            if let Ok(dyn_img) = image::load_from_memory(bytes) {
                let rgba = dyn_img.to_rgba8();
                let (w, h) = (rgba.width() as usize, rgba.height() as usize);
                let color_image = ColorImage::from_rgba_unmultiplied([w, h], rgba.as_raw());
                let handle = ctx.load_texture(
                    format!("dso_{}", filename),
                    color_image,
                    TextureOptions::LINEAR,
                );
                self.textures.insert(filename.to_string(), handle);
            }
        }
    }

    /// Renders textures that are in the field of view with smooth zoom fade-in
    pub fn render(
        &self,
        painter: &Painter,
        camera: &SkyCamera,
        rect: Rect,
        enabled: bool,
    ) {
        if !enabled {
            return;
        }

        for tile in &self.meta_tiles {
            if tile.world_coords.len() < 4 {
                continue;
            }

            let handle = match self.textures.get(&tile.image_file) {
                Some(h) => h,
                None => continue,
            };

            // Project 4 corners
            let p0 = camera.project(tile.world_coords[0][0], tile.world_coords[0][1], rect);
            let p1 = camera.project(tile.world_coords[1][0], tile.world_coords[1][1], rect);
            let p2 = camera.project(tile.world_coords[2][0], tile.world_coords[2][1], rect);
            let p3 = camera.project(tile.world_coords[3][0], tile.world_coords[3][1], rect);

            if let (Some(s0), Some(s1), Some(s2), Some(s3)) = (p0, p1, p2, p3) {
                // Check if tile is on screen
                let tile_rect = Rect::from_points(&[s0, s1, s2, s3]);
                if !rect.intersects(tile_rect) {
                    continue;
                }

                // Compute size on screen in pixels
                let width_px = s0.distance(s1);
                let height_px = s1.distance(s2);
                let span_px = width_px.max(height_px);

                // Zoom fade-in curve:
                // Small icons (< 25px) have alpha = 0.
                // As you zoom in (span > 25px up to 120px), realistic photography fades in to full opacity!
                let alpha_ratio = ((span_px - 25.0) / 80.0).clamp(0.0, 1.0);
                if alpha_ratio <= 0.01 {
                    continue;
                }

                let alpha = (255.0 * alpha_ratio) as u8;
                let vert_color = Color32::from_rgba_unmultiplied(255, 255, 255, alpha);

                let mut mesh = Mesh::with_texture(handle.id());
                // Vertices with UVs:
                // Corner 0: (0,0), Corner 1: (1,0), Corner 2: (1,1), Corner 3: (0,1)
                mesh.vertices.push(egui::epaint::Vertex {
                    pos: s0,
                    uv: Pos2::new(0.0, 0.0),
                    color: vert_color,
                });
                mesh.vertices.push(egui::epaint::Vertex {
                    pos: s1,
                    uv: Pos2::new(1.0, 0.0),
                    color: vert_color,
                });
                mesh.vertices.push(egui::epaint::Vertex {
                    pos: s2,
                    uv: Pos2::new(1.0, 1.0),
                    color: vert_color,
                });
                mesh.vertices.push(egui::epaint::Vertex {
                    pos: s3,
                    uv: Pos2::new(0.0, 1.0),
                    color: vert_color,
                });

                mesh.add_triangle(0, 1, 2);
                mesh.add_triangle(0, 2, 3);

                painter.add(egui::Shape::mesh(mesh));

                // Optional subtle credits/label when highly zoomed
                if alpha_ratio > 0.8 && camera.fov_deg < 6.0 {
                    let label_pos = Pos2::new(tile_rect.left(), tile_rect.bottom() + 4.0);
                    painter.text(
                        label_pos,
                        egui::Align2::LEFT_TOP,
                        format!("{} • Kuva: {}", tile.target_id, tile.credits),
                        FontId::proportional(10.0),
                        Color32::from_rgba_unmultiplied(180, 210, 240, 160),
                    );
                }
            }
        }
    }
}
