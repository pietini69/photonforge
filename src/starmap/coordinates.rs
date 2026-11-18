use chrono::{DateTime, Datelike, Timelike, Utc};
use std::f64::consts::PI;

pub const DEFAULT_LATITUDE_DEG: f64 = 60.17; // Helsinki, Finland
pub const DEFAULT_LONGITUDE_DEG: f64 = 24.94;

/// Calculates Julian Date from a UTC DateTime
pub fn julian_date(dt: &DateTime<Utc>) -> f64 {
    let year = dt.year() as f64;
    let month = dt.month() as f64;
    let day = dt.day() as f64;
    let hour = dt.hour() as f64 + dt.minute() as f64 / 60.0 + dt.second() as f64 / 3600.0;

    let (y, m) = if month <= 2.0 {
        (year - 1.0, month + 12.0)
    } else {
        (year, month)
    };

    let a = (y / 100.0).floor();
    let b = 2.0 - a + (a / 4.0).floor();

    (365.25 * (y + 4716.0)).floor() + (30.6001 * (m + 1.0)).floor() + day + b - 1524.5 + (hour / 24.0)
}

/// Calculates Greenwich Mean Sidereal Time (GMST) in hours (0.0 .. 24.0)
pub fn gmst_hours(dt: &DateTime<Utc>) -> f64 {
    let jd = julian_date(dt);
    let d = jd - 2451545.0; // days since J2000.0
    let gmst_deg = 280.46061837 + 360.98564736629 * d;
    let gmst_norm = ((gmst_deg % 360.0) + 360.0) % 360.0;
    gmst_norm / 15.0
}

/// Calculates Local Sidereal Time (LST) in hours (0.0 .. 24.0)
pub fn lst_hours(dt: &DateTime<Utc>, lon_deg: f64) -> f64 {
    let gmst = gmst_hours(dt);
    let lst = gmst + lon_deg / 15.0;
    ((lst % 24.0) + 24.0) % 24.0
}

/// Converts Equatorial coordinates (RA in degrees, Dec in degrees) to Horizontal (Alt, Az in degrees) using precomputed LST
#[inline]
pub fn ra_dec_to_alt_az_fast(
    ra_deg: f64,
    dec_deg: f64,
    lat_deg: f64,
    lst_hours: f64,
) -> (f64, f64) {
    let ra_hours = ra_deg / 15.0;
    let ha_hours = lst_hours - ra_hours;
    let ha_rad = (ha_hours * 15.0).to_radians();

    let dec_rad = dec_deg.to_radians();
    let lat_rad = lat_deg.to_radians();

    let sin_alt = lat_rad.sin() * dec_rad.sin() + lat_rad.cos() * dec_rad.cos() * ha_rad.cos();
    let alt_rad = sin_alt.clamp(-1.0, 1.0).asin();
    let alt_deg = alt_rad.to_degrees();

    let cos_alt = alt_rad.cos().max(1e-6);
    let sin_az = -dec_rad.cos() * ha_rad.sin() / cos_alt;
    let cos_az = (dec_rad.sin() - lat_rad.sin() * sin_alt) / (lat_rad.cos() * cos_alt);

    let mut az_rad = sin_az.atan2(cos_az);
    if az_rad < 0.0 {
        az_rad += 2.0 * PI;
    }
    let az_deg = az_rad.to_degrees();

    (alt_deg, az_deg)
}

/// Converts Horizontal coordinates (Alt in degrees, Az in degrees) to Equatorial (RA, Dec in degrees) using precomputed LST
#[inline]
pub fn alt_az_to_ra_dec_fast(
    alt_deg: f64,
    az_deg: f64,
    lat_deg: f64,
    lst_hours: f64,
) -> (f64, f64) {
    let alt_rad = alt_deg.to_radians();
    let az_rad = az_deg.to_radians();
    let lat_rad = lat_deg.to_radians();

    let sin_dec = lat_rad.sin() * alt_rad.sin() + lat_rad.cos() * alt_rad.cos() * az_rad.cos();
    let dec_rad = sin_dec.clamp(-1.0, 1.0).asin();
    let dec_deg = dec_rad.to_degrees();

    let cos_dec = dec_rad.cos().max(1e-6);
    let sin_ha = -alt_rad.cos() * az_rad.sin() / cos_dec;
    let cos_ha = (alt_rad.sin() - lat_rad.sin() * sin_dec) / (lat_rad.cos() * cos_dec);
    let ha_rad = sin_ha.atan2(cos_ha);
    let ha_hours = ha_rad.to_degrees() / 15.0;

    let ra_hours = ((lst_hours - ha_hours) % 24.0 + 24.0) % 24.0;
    let ra_deg = ra_hours * 15.0;

    (ra_deg, dec_deg)
}

/// Converts Equatorial coordinates (RA in degrees, Dec in degrees) to Horizontal (Alt, Az in degrees)
#[allow(dead_code)]
pub fn ra_dec_deg_to_alt_az(
    ra_deg: f64,
    dec_deg: f64,
    lat_deg: f64,
    lon_deg: f64,
    dt: &DateTime<Utc>,
) -> (f64, f64) {
    let lst = lst_hours(dt, lon_deg);
    ra_dec_to_alt_az_fast(ra_deg, dec_deg, lat_deg, lst)
}

/// Converts Horizontal coordinates (Alt in degrees, Az in degrees) to Equatorial (RA, Dec in degrees)
#[allow(dead_code)]
pub fn alt_az_to_ra_dec_deg(
    alt_deg: f64,
    az_deg: f64,
    lat_deg: f64,
    lon_deg: f64,
    dt: &DateTime<Utc>,
) -> (f64, f64) {
    let lst = lst_hours(dt, lon_deg);
    alt_az_to_ra_dec_fast(alt_deg, az_deg, lat_deg, lst)
}

/// Formats RA (degrees) as HH:MM:SS
pub fn format_ra_deg(ra_deg: f64) -> String {
    let ra_hours = ((ra_deg % 360.0) + 360.0) % 360.0 / 15.0;
    let h = ra_hours.floor() as u32;
    let m = ((ra_hours - h as f64) * 60.0).floor() as u32;
    let s = ((ra_hours - h as f64 - m as f64 / 60.0) * 3600.0).round() as u32;
    format!("{:02}h {:02}m {:02}s", h, m, s)
}

/// Formats Declination degrees as +DD° MM' SS"
pub fn format_dec(dec_deg: f64) -> String {
    let sign = if dec_deg < 0.0 { '-' } else { '+' };
    let abs_dec = dec_deg.abs();
    let d = abs_dec.floor() as u32;
    let m = ((abs_dec - d as f64) * 60.0).floor() as u32;
    let s = ((abs_dec - d as f64 - m as f64 / 60.0) * 3600.0).round() as u32;
    format!("{}{:02}° {:02}' {:02}\"", sign, d, m, s)
}
