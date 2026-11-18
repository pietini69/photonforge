use egui::{Pos2, Rect};
use std::f64::consts::PI;

#[derive(Clone, Copy, Debug)]
pub struct SkyCamera {
    pub center_ra_deg: f64,
    pub center_dec_deg: f64,
    pub fov_deg: f64,
}

impl Default for SkyCamera {
    fn default() -> Self {
        Self {
            center_ra_deg: 84.0,  // Orion region
            center_dec_deg: 5.0,
            fov_deg: 50.0,
        }
    }
}

impl SkyCamera {
    pub fn new(center_ra_deg: f64, center_dec_deg: f64, fov_deg: f64) -> Self {
        Self {
            center_ra_deg: ((center_ra_deg % 360.0) + 360.0) % 360.0,
            center_dec_deg: center_dec_deg.clamp(-89.9, 89.9),
            fov_deg: fov_deg.clamp(0.05, 120.0),
        }
    }

    /// Calculates scale in pixels per radian for a given viewport rect
    pub fn scale_px_per_rad(&self, rect: Rect) -> f64 {
        let min_dim = rect.width().min(rect.height()) as f64;
        let fov_rad = self.fov_deg.to_radians();
        min_dim / fov_rad
    }

    /// Projects an (RA_deg, Dec_deg) sky coordinate into screen coordinates Pos2.
    /// Returns None if the point is behind the celestial hemisphere.
    pub fn project(&self, ra_deg: f64, dec_deg: f64, rect: Rect) -> Option<Pos2> {
        let ra_rad = ra_deg.to_radians();
        let dec_rad = dec_deg.to_radians();
        let c_ra_rad = self.center_ra_deg.to_radians();
        let c_dec_rad = self.center_dec_deg.to_radians();

        let delta_ra = ra_rad - c_ra_rad;

        // Gnomonic / stereographic tangent projection
        let cos_c = c_dec_rad.sin() * dec_rad.sin() + c_dec_rad.cos() * dec_rad.cos() * delta_ra.cos();
        if cos_c <= 0.05 {
            return None; // Point is near or beyond the 90° hemisphere horizon
        }

        let k = 1.0 / cos_c;
        let x_tan = k * dec_rad.cos() * delta_ra.sin();
        let y_tan = k * (c_dec_rad.cos() * dec_rad.sin() - c_dec_rad.sin() * dec_rad.cos() * delta_ra.cos());

        let scale = self.scale_px_per_rad(rect);
        let center = rect.center();

        // East is to the left on the sky map (-x), North is up (-y)
        let screen_x = center.x - (x_tan * scale) as f32;
        let screen_y = center.y - (y_tan * scale) as f32;

        Some(Pos2::new(screen_x, screen_y))
    }

    /// Unprojects screen coordinates Pos2 back to sky coordinates (RA_deg, Dec_deg)
    pub fn unproject(&self, screen_pos: Pos2, rect: Rect) -> (f64, f64) {
        let center = rect.center();
        let scale = self.scale_px_per_rad(rect);

        let x_tan = -((screen_pos.x - center.x) as f64) / scale;
        let y_tan = -((screen_pos.y - center.y) as f64) / scale;

        let rho = (x_tan * x_tan + y_tan * y_tan).sqrt();
        if rho < 1e-7 {
            return (self.center_ra_deg, self.center_dec_deg);
        }

        let c = rho.atan();
        let c_dec_rad = self.center_dec_deg.to_radians();
        let c_ra_rad = self.center_ra_deg.to_radians();

        let sin_dec = c.cos() * c_dec_rad.sin() + (y_tan * c.sin() * c_dec_rad.cos()) / rho;
        let dec_rad = sin_dec.clamp(-1.0, 1.0).asin();

        let y_term = x_tan * c.sin();
        let x_term = rho * c_dec_rad.cos() * c.cos() - y_tan * c_dec_rad.sin() * c.sin();
        let delta_ra = y_term.atan2(x_term);

        let mut ra_rad = c_ra_rad + delta_ra;
        while ra_rad < 0.0 {
            ra_rad += 2.0 * PI;
        }
        while ra_rad >= 2.0 * PI {
            ra_rad -= 2.0 * PI;
        }

        (ra_rad.to_degrees(), dec_rad.to_degrees())
    }

    /// Pan the camera by screen delta (dx, dy)
    pub fn pan(&mut self, dx: f32, dy: f32, rect: Rect) {
        let scale = self.scale_px_per_rad(rect);
        let deg_per_px = (1.0 / scale).to_degrees();

        // Moving right (dx > 0) moves camera to the West (+RA in astronomy view)
        let cos_dec = self.center_dec_deg.to_radians().cos().max(0.05);
        self.center_ra_deg += (dx as f64) * deg_per_px / cos_dec;
        self.center_dec_deg -= (dy as f64) * deg_per_px;

        self.center_ra_deg = ((self.center_ra_deg % 360.0) + 360.0) % 360.0;
        self.center_dec_deg = self.center_dec_deg.clamp(-89.5, 89.5);
    }

    /// Zoom in/out by a zoom factor (e.g. 0.9 for zoom in, 1.1 for zoom out)
    pub fn zoom(&mut self, factor: f32) {
        self.fov_deg = (self.fov_deg * (factor as f64)).clamp(0.05, 120.0);
    }
}
