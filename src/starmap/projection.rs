use egui::{Pos2, Rect};
use std::f64::consts::PI;
use super::coordinates::{
    alt_az_to_ra_dec_fast, ra_dec_to_alt_az_fast, DEFAULT_LATITUDE_DEG, DEFAULT_LONGITUDE_DEG,
};

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum CameraMode {
    /// Natural ground observer planetarium view: Horizon is level and straight
    AltAz,
    /// Traditional astronomy atlas view: Celestial North Pole is up
    Equatorial,
}

#[derive(Clone, Copy, Debug)]
pub struct SkyCamera {
    pub mode: CameraMode,
    pub center_az_deg: f64,
    pub center_alt_deg: f64,
    pub center_ra_deg: f64,
    pub center_dec_deg: f64,
    pub fov_deg: f64,
    pub lat_deg: f64,
    pub lon_deg: f64,
    pub lst_hours: f64,
}

impl Default for SkyCamera {
    fn default() -> Self {
        let lat = DEFAULT_LATITUDE_DEG;
        let lon = DEFAULT_LONGITUDE_DEG;
        let lst = 0.0;
        let az = 180.0; // Facing South
        let alt = 25.0; // Slightly above horizon
        let (ra, dec) = alt_az_to_ra_dec_fast(alt, az, lat, lst);

        Self {
            mode: CameraMode::AltAz,
            center_az_deg: az,
            center_alt_deg: alt,
            center_ra_deg: ra,
            center_dec_deg: dec,
            fov_deg: 55.0,
            lat_deg: lat,
            lon_deg: lon,
            lst_hours: lst,
        }
    }
}

impl SkyCamera {
    #[allow(dead_code)]
    pub fn new(center_ra_deg: f64, center_dec_deg: f64, fov_deg: f64) -> Self {
        let mut cam = Self::default();
        cam.fov_deg = fov_deg.clamp(0.05, 120.0);
        cam.look_at_ra_dec(center_ra_deg, center_dec_deg);
        cam
    }

    /// Updates observer location and local sidereal time
    pub fn update_observer(&mut self, lat_deg: f64, lon_deg: f64, lst_hours: f64) {
        self.lat_deg = lat_deg;
        self.lon_deg = lon_deg;
        self.lst_hours = lst_hours;
        self.sync_secondary_coords();
    }

    /// Syncs secondary coordinate pair depending on current camera mode
    pub fn sync_secondary_coords(&mut self) {
        match self.mode {
            CameraMode::AltAz => {
                let (ra, dec) = alt_az_to_ra_dec_fast(
                    self.center_alt_deg,
                    self.center_az_deg,
                    self.lat_deg,
                    self.lst_hours,
                );
                self.center_ra_deg = ra;
                self.center_dec_deg = dec;
            }
            CameraMode::Equatorial => {
                let (alt, az) = ra_dec_to_alt_az_fast(
                    self.center_ra_deg,
                    self.center_dec_deg,
                    self.lat_deg,
                    self.lst_hours,
                );
                self.center_alt_deg = alt;
                self.center_az_deg = az;
            }
        }
    }

    /// Sets the projection mode (AltAz vs Equatorial)
    pub fn set_mode(&mut self, mode: CameraMode) {
        self.sync_secondary_coords();
        self.mode = mode;
    }

    /// Points camera towards specific Equatorial coordinates (RA, Dec)
    pub fn look_at_ra_dec(&mut self, ra_deg: f64, dec_deg: f64) {
        self.center_ra_deg = ((ra_deg % 360.0) + 360.0) % 360.0;
        self.center_dec_deg = dec_deg.clamp(-89.5, 89.5);
        let (alt, az) = ra_dec_to_alt_az_fast(
            self.center_ra_deg,
            self.center_dec_deg,
            self.lat_deg,
            self.lst_hours,
        );
        self.center_alt_deg = alt;
        self.center_az_deg = az;
    }

    /// Points camera towards specific Horizontal coordinates (Altitude, Azimuth)
    pub fn look_at_alt_az(&mut self, alt_deg: f64, az_deg: f64) {
        self.center_alt_deg = alt_deg.clamp(-89.5, 89.5);
        self.center_az_deg = ((az_deg % 360.0) + 360.0) % 360.0;
        let (ra, dec) = alt_az_to_ra_dec_fast(
            self.center_alt_deg,
            self.center_az_deg,
            self.lat_deg,
            self.lst_hours,
        );
        self.center_ra_deg = ra;
        self.center_dec_deg = dec;
    }

    /// Calculates scale in pixels per radian for a given viewport rect
    pub fn scale_px_per_rad(&self, rect: Rect) -> f64 {
        let min_dim = (rect.width() as f64).min(rect.height() as f64);
        let fov_rad = self.fov_deg.to_radians();
        min_dim / fov_rad
    }

    /// Projects an (RA_deg, Dec_deg) sky coordinate into screen coordinates Pos2.
    /// In AltAz mode, coordinates are dynamically converted to local sky positions,
    /// guaranteeing that the horizon stays level and straight.
    pub fn project(&self, ra_deg: f64, dec_deg: f64, rect: Rect) -> Option<Pos2> {
        match self.mode {
            CameraMode::AltAz => {
                let (alt, az) = ra_dec_to_alt_az_fast(
                    ra_deg,
                    dec_deg,
                    self.lat_deg,
                    self.lst_hours,
                );
                self.project_tangent(
                    self.center_az_deg,
                    self.center_alt_deg,
                    az,
                    alt,
                    false,
                    rect,
                )
            }
            CameraMode::Equatorial => self.project_tangent(
                self.center_ra_deg,
                self.center_dec_deg,
                ra_deg,
                dec_deg,
                true,
                rect,
            ),
        }
    }

    /// Projects a Horizontal (Azimuth, Altitude) sky coordinate into screen Pos2.
    pub fn project_alt_az(&self, az_deg: f64, alt_deg: f64, rect: Rect) -> Option<Pos2> {
        match self.mode {
            CameraMode::AltAz => self.project_tangent(
                self.center_az_deg,
                self.center_alt_deg,
                az_deg,
                alt_deg,
                false,
                rect,
            ),
            CameraMode::Equatorial => {
                let (ra, dec) = alt_az_to_ra_dec_fast(
                    alt_deg,
                    az_deg,
                    self.lat_deg,
                    self.lst_hours,
                );
                self.project_tangent(
                    self.center_ra_deg,
                    self.center_dec_deg,
                    ra,
                    dec,
                    true,
                    rect,
                )
            }
        }
    }

    /// Unprojects screen coordinates Pos2 back to Equatorial coordinates (RA_deg, Dec_deg)
    pub fn unproject(&self, screen_pos: Pos2, rect: Rect) -> (f64, f64) {
        match self.mode {
            CameraMode::AltAz => {
                let (az, alt) = self.unproject_tangent(
                    screen_pos,
                    self.center_az_deg,
                    self.center_alt_deg,
                    false,
                    rect,
                );
                alt_az_to_ra_dec_fast(alt, az, self.lat_deg, self.lst_hours)
            }
            CameraMode::Equatorial => self.unproject_tangent(
                screen_pos,
                self.center_ra_deg,
                self.center_dec_deg,
                true,
                rect,
            ),
        }
    }

    /// Unprojects screen coordinates Pos2 back to Horizontal coordinates (Az_deg, Alt_deg)
    #[allow(dead_code)]
    pub fn unproject_alt_az(&self, screen_pos: Pos2, rect: Rect) -> (f64, f64) {
        match self.mode {
            CameraMode::AltAz => self.unproject_tangent(
                screen_pos,
                self.center_az_deg,
                self.center_alt_deg,
                false,
                rect,
            ),
            CameraMode::Equatorial => {
                let (ra, dec) = self.unproject_tangent(
                    screen_pos,
                    self.center_ra_deg,
                    self.center_dec_deg,
                    true,
                    rect,
                );
                ra_dec_to_alt_az_fast(ra, dec, self.lat_deg, self.lst_hours)
            }
        }
    }

    /// Internal gnomonic / stereographic tangent projection
    fn project_tangent(
        &self,
        c_x_deg: f64,
        c_y_deg: f64,
        p_x_deg: f64,
        p_y_deg: f64,
        invert_x: bool,
        rect: Rect,
    ) -> Option<Pos2> {
        let c_x = c_x_deg.to_radians();
        let c_y = c_y_deg.to_radians();
        let p_x = p_x_deg.to_radians();
        let p_y = p_y_deg.to_radians();
        let d_x = p_x - c_x;

        let cos_c = c_y.sin() * p_y.sin() + c_y.cos() * p_y.cos() * d_x.cos();
        if cos_c <= 0.05 {
            return None; // Point is behind the celestial hemisphere
        }

        let k = 1.0 / cos_c;
        let x_tan = k * p_y.cos() * d_x.sin();
        let y_tan = k * (c_y.cos() * p_y.sin() - c_y.sin() * p_y.cos() * d_x.cos());

        let scale = self.scale_px_per_rad(rect);
        let center = rect.center();

        let sx = if invert_x {
            center.x - (x_tan * scale) as f32
        } else {
            center.x + (x_tan * scale) as f32
        };
        let sy = center.y - (y_tan * scale) as f32;

        Some(Pos2::new(sx, sy))
    }

    /// Internal unproject from screen Pos2 to tangent spherical coordinates
    fn unproject_tangent(
        &self,
        screen_pos: Pos2,
        c_x_deg: f64,
        c_y_deg: f64,
        invert_x: bool,
        rect: Rect,
    ) -> (f64, f64) {
        let center = rect.center();
        let scale = self.scale_px_per_rad(rect);

        let sign = if invert_x { -1.0 } else { 1.0 };
        let x_tan = sign * ((screen_pos.x - center.x) as f64) / scale;
        let y_tan = -((screen_pos.y - center.y) as f64) / scale;

        let rho = (x_tan * x_tan + y_tan * y_tan).sqrt();
        if rho < 1e-7 {
            return (c_x_deg, c_y_deg);
        }

        let c = rho.atan();
        let c_y_rad = c_y_deg.to_radians();
        let c_x_rad = c_x_deg.to_radians();

        let sin_y = c.cos() * c_y_rad.sin() + (y_tan * c.sin() * c_y_rad.cos()) / rho;
        let y_rad = sin_y.clamp(-1.0, 1.0).asin();

        let y_term = x_tan * c.sin();
        let x_term = rho * c_y_rad.cos() * c.cos() - y_tan * c_y_rad.sin() * c.sin();
        let delta_x = y_term.atan2(x_term);

        let mut x_rad = c_x_rad + delta_x;
        while x_rad < 0.0 {
            x_rad += 2.0 * PI;
        }
        while x_rad >= 2.0 * PI {
            x_rad -= 2.0 * PI;
        }

        (x_rad.to_degrees(), y_rad.to_degrees())
    }

    /// Pan the camera by screen drag delta (dx, dy).
    /// In AltAz mode, the horizon is locked horizontal: dragging left/right rotates
    /// Azimuth, while dragging up/down adjusts Altitude.
    pub fn pan(&mut self, dx: f32, dy: f32, rect: Rect) {
        let scale = self.scale_px_per_rad(rect);
        let deg_per_px = (1.0 / scale).to_degrees();

        match self.mode {
            CameraMode::AltAz => {
                let cos_alt = self.center_alt_deg.to_radians().cos().max(0.05);
                self.center_az_deg -= (dx as f64) * deg_per_px / cos_alt;
                self.center_alt_deg += (dy as f64) * deg_per_px;

                self.center_az_deg = ((self.center_az_deg % 360.0) + 360.0) % 360.0;
                self.center_alt_deg = self.center_alt_deg.clamp(-89.5, 89.5);
                self.sync_secondary_coords();
            }
            CameraMode::Equatorial => {
                let cos_dec = self.center_dec_deg.to_radians().cos().max(0.05);
                self.center_ra_deg += (dx as f64) * deg_per_px / cos_dec;
                self.center_dec_deg -= (dy as f64) * deg_per_px;

                self.center_ra_deg = ((self.center_ra_deg % 360.0) + 360.0) % 360.0;
                self.center_dec_deg = self.center_dec_deg.clamp(-89.5, 89.5);
                self.sync_secondary_coords();
            }
        }
    }

    /// Simple centered zoom in/out by factor
    pub fn zoom(&mut self, factor: f32) {
        self.fov_deg = (self.fov_deg * (factor as f64)).clamp(0.05, 120.0);
    }

    /// CAD-style zoom towards a specific screen position (e.g. mouse cursor).
    /// The celestial point directly beneath `cursor_pos` remains precisely anchored
    /// under the mouse cursor as the field of view scales.
    pub fn zoom_towards(&mut self, factor: f32, cursor_pos: Option<Pos2>, rect: Rect) {
        let pivot = match cursor_pos {
            Some(p) if rect.contains(p) => p,
            _ => {
                self.zoom(factor);
                return;
            }
        };

        match self.mode {
            CameraMode::AltAz => {
                let (target_az, target_alt) = self.unproject_tangent(
                    pivot,
                    self.center_az_deg,
                    self.center_alt_deg,
                    false,
                    rect,
                );

                self.fov_deg = (self.fov_deg * (factor as f64)).clamp(0.05, 120.0);

                // Newton iterations to hold cursor position locked to target
                for _ in 0..6 {
                    if let Some(p) = self.project_tangent(
                        self.center_az_deg,
                        self.center_alt_deg,
                        target_az,
                        target_alt,
                        false,
                        rect,
                    ) {
                        let err_x = (p.x - pivot.x) as f64;
                        let err_y = (p.y - pivot.y) as f64;
                        if err_x.abs() < 1e-4 && err_y.abs() < 1e-4 {
                            break;
                        }
                        let scale = self.scale_px_per_rad(rect);
                        let deg_per_px = (1.0 / scale).to_degrees();
                        let cos_alt = self.center_alt_deg.to_radians().cos().max(0.05);

                        self.center_az_deg =
                            ((self.center_az_deg + err_x * deg_per_px / cos_alt) % 360.0 + 360.0) % 360.0;
                        self.center_alt_deg =
                            (self.center_alt_deg - err_y * deg_per_px).clamp(-89.5, 89.5);
                    } else {
                        break;
                    }
                }
                self.sync_secondary_coords();
            }
            CameraMode::Equatorial => {
                let (target_ra, target_dec) = self.unproject_tangent(
                    pivot,
                    self.center_ra_deg,
                    self.center_dec_deg,
                    true,
                    rect,
                );

                self.fov_deg = (self.fov_deg * (factor as f64)).clamp(0.05, 120.0);

                for _ in 0..6 {
                    if let Some(p) = self.project_tangent(
                        self.center_ra_deg,
                        self.center_dec_deg,
                        target_ra,
                        target_dec,
                        true,
                        rect,
                    ) {
                        let err_x = (p.x - pivot.x) as f64;
                        let err_y = (p.y - pivot.y) as f64;
                        if err_x.abs() < 1e-4 && err_y.abs() < 1e-4 {
                            break;
                        }
                        let scale = self.scale_px_per_rad(rect);
                        let deg_per_px = (1.0 / scale).to_degrees();
                        let cos_dec = self.center_dec_deg.to_radians().cos().max(0.05);

                        self.center_ra_deg =
                            ((self.center_ra_deg - err_x * deg_per_px / cos_dec) % 360.0 + 360.0) % 360.0;
                        self.center_dec_deg =
                            (self.center_dec_deg - err_y * deg_per_px).clamp(-89.5, 89.5);
                    } else {
                        break;
                    }
                }
                self.sync_secondary_coords();
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{Pos2, Rect, Vec2};

    #[test]
    fn test_horizon_is_perfectly_level_in_altaz() {
        let cam = SkyCamera {
            mode: CameraMode::AltAz,
            center_az_deg: 180.0,
            center_alt_deg: 20.0,
            fov_deg: 60.0,
            ..Default::default()
        };
        let rect = Rect::from_min_size(Pos2::ZERO, Vec2::new(1280.0, 800.0));

        let mut y_values = Vec::new();
        for az in [150.0, 160.0, 170.0, 180.0, 190.0, 200.0, 210.0] {
            if let Some(pos) = cam.project_alt_az(az, 0.0, rect) {
                y_values.push(pos.y);
            }
        }

        assert_eq!(y_values.len(), 7);
        for &y in &y_values {
            assert!(
                (y - y_values[0]).abs() < 1e-4,
                "Horizon must be perfectly level across all azimuths! y={y}, expected={}",
                y_values[0]
            );
        }
    }

    #[test]
    fn test_cad_zoom_pins_mouse_cursor() {
        let mut cam = SkyCamera {
            mode: CameraMode::AltAz,
            center_az_deg: 180.0,
            center_alt_deg: 25.0,
            fov_deg: 50.0,
            ..Default::default()
        };
        let rect = Rect::from_min_size(Pos2::ZERO, Vec2::new(1280.0, 800.0));
        let mouse_pos = Pos2::new(950.0, 250.0);

        // Point under cursor before zoom
        let (t_az, t_alt) = cam.unproject_alt_az(mouse_pos, rect);

        // Zoom in by factor 0.8
        cam.zoom_towards(0.8, Some(mouse_pos), rect);
        let p_after = cam.project_alt_az(t_az, t_alt, rect).expect("Project failed");
        assert!(
            (p_after.x - mouse_pos.x).abs() < 0.02,
            "CAD zoom X drift too large: {} px",
            p_after.x - mouse_pos.x
        );
        assert!(
            (p_after.y - mouse_pos.y).abs() < 0.02,
            "CAD zoom Y drift too large: {} px",
            p_after.y - mouse_pos.y
        );

        // Zoom out by factor 1.25
        cam.zoom_towards(1.25, Some(mouse_pos), rect);
        let p_out = cam.project_alt_az(t_az, t_alt, rect).expect("Project failed");
        assert!(
            (p_out.x - mouse_pos.x).abs() < 0.02,
            "CAD zoom out X drift too large: {} px",
            p_out.x - mouse_pos.x
        );
        assert!(
            (p_out.y - mouse_pos.y).abs() < 0.02,
            "CAD zoom out Y drift too large: {} px",
            p_out.y - mouse_pos.y
        );
    }
}
