use crate::core::image::AstroImage;
use rayon::prelude::*;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum RecombinationMode {
    Screen,    // 1 - (1 - Starless) * (1 - Stars * intensity)
    LinearAdd, // (Starless + Stars * intensity)
}

impl RecombinationMode {
    #[allow(dead_code)]
    pub fn label(&self) -> &'static str {
        match self {
            Self::Screen => "Screen Blend (Epälineaarinen / Venytetty - Suositus)",
            Self::LinearAdd => "Linear Add (Lineaarinen summa)",
        }
    }
}

#[derive(Clone, Debug)]
pub struct StarRecombinationConfig {
    pub mode: RecombinationMode,
    pub star_intensity: f32,   // 0.1 ..= 2.0 (default 1.0)
    pub star_saturation: f32,  // 0.2 ..= 2.5 (default 1.0)
    pub starless_weight: f32,  // 0.5 ..= 1.5 (default 1.0)
}

impl Default for StarRecombinationConfig {
    fn default() -> Self {
        Self {
            mode: RecombinationMode::Screen,
            star_intensity: 1.0,
            star_saturation: 1.0,
            starless_weight: 1.0,
        }
    }
}

pub struct StarRecombiner;

impl StarRecombiner {
    /// Recombines a processed starless nebulosity image with an isolated stars image
    /// using mathematically balanced Screen or Linear Add blending.
    pub fn recombine(
        starless: &AstroImage,
        stars: &AstroImage,
        config: &StarRecombinationConfig,
    ) -> Result<AstroImage, String> {
        if starless.width != stars.width || starless.height != stars.height {
            return Err(format!(
                "Kuvien resoluutiot eivät täsmää: Sumukuva ({}×{}) vs Tähtikuva ({}×{})",
                starless.width, starless.height, stars.width, stars.height
            ));
        }

        let width = starless.width;
        let height = starless.height;
        let out_channels = starless.channels.max(stars.channels); // Promotes to RGB if either is RGB

        let mut out = if out_channels == 1 {
            AstroImage::new_mono(width, height, 0.0)
        } else {
            AstroImage::new_rgb(width, height, 0.0)
        };

        let mode = config.mode;
        let star_int = config.star_intensity.max(0.0);
        let star_sat = config.star_saturation.max(0.0);
        let s_weight = config.starless_weight.max(0.0);

        out.data
            .par_chunks_exact_mut(out_channels)
            .enumerate()
            .for_each(|(pix_idx, out_pixel)| {
                // 1. Fetch Starless pixel values
                let (sl_r, sl_g, sl_b) = if starless.channels == 1 {
                    let v = starless.data[pix_idx] * s_weight;
                    (v, v, v)
                } else {
                    let idx = pix_idx * 3;
                    (
                        starless.data[idx] * s_weight,
                        starless.data[idx + 1] * s_weight,
                        starless.data[idx + 2] * s_weight,
                    )
                };

                // 2. Fetch Stars pixel values & optionally adjust saturation
                let (st_r, st_g, st_b) = if stars.channels == 1 {
                    let v = stars.data[pix_idx] * star_int;
                    (v, v, v)
                } else {
                    let idx = pix_idx * 3;
                    let raw_r = (stars.data[idx] * star_int).max(0.0);
                    let raw_g = (stars.data[idx + 1] * star_int).max(0.0);
                    let raw_b = (stars.data[idx + 2] * star_int).max(0.0);

                    if (star_sat - 1.0).abs() > 0.01 {
                        let lum = 0.2126 * raw_r + 0.7152 * raw_g + 0.0722 * raw_b;
                        (
                            (lum + (raw_r - lum) * star_sat).max(0.0),
                            (lum + (raw_g - lum) * star_sat).max(0.0),
                            (lum + (raw_b - lum) * star_sat).max(0.0),
                        )
                    } else {
                        (raw_r, raw_g, raw_b)
                    }
                };

                // 3. Blend function
                let blend_chan = |s: f32, st: f32| -> f32 {
                    match mode {
                        RecombinationMode::Screen => {
                            let s_clamped = s.clamp(0.0, 1.0);
                            let st_clamped = st.clamp(0.0, 1.0);
                            1.0 - (1.0 - s_clamped) * (1.0 - st_clamped)
                        }
                        RecombinationMode::LinearAdd => {
                            (s + st).clamp(0.0, 1.0)
                        }
                    }
                };

                if out_channels == 1 {
                    out_pixel[0] = blend_chan(sl_r, st_r);
                } else {
                    out_pixel[0] = blend_chan(sl_r, st_r);
                    out_pixel[1] = blend_chan(sl_g, st_g);
                    out_pixel[2] = blend_chan(sl_b, st_b);
                }
            });

        out.metadata = starless.metadata.clone();
        let base_name = starless
            .metadata
            .file_name
            .trim_end_matches(".fits")
            .trim_end_matches(".fit")
            .trim_end_matches(".FITS")
            .trim_end_matches(".FIT");
        out.metadata.file_name = format!("{}_StarsRecombined.fits", base_name);

        Ok(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_screen_blend_math() {
        let sl = AstroImage::new_rgb(2, 2, 0.2); // nebula is 0.2 everywhere
        let mut st = AstroImage::new_rgb(2, 2, 0.0); // stars are black everywhere...
        st.data[0] = 0.6; // ...except one red star pixel
        st.data[1] = 0.6;
        st.data[2] = 0.6;

        let cfg = StarRecombinationConfig {
            mode: RecombinationMode::Screen,
            star_intensity: 1.0,
            star_saturation: 1.0,
            starless_weight: 1.0,
        };

        let res = StarRecombiner::recombine(&sl, &st, &cfg).unwrap();

        // Pixel 0 (with star): 1.0 - (1.0 - 0.2) * (1.0 - 0.6) = 1.0 - 0.8 * 0.4 = 1.0 - 0.32 = 0.68
        assert!((res.data[0] - 0.68).abs() < 1e-4);
        assert!((res.data[1] - 0.68).abs() < 1e-4);
        assert!((res.data[2] - 0.68).abs() < 1e-4);

        // Pixel 1 (no star): should remain pure nebula 0.2!
        assert!((res.data[3] - 0.2).abs() < 1e-4);
        assert!((res.data[4] - 0.2).abs() < 1e-4);
        assert!((res.data[5] - 0.2).abs() < 1e-4);
    }
}
