use serde::{Deserialize, Serialize};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum SeestarState {
    Disconnected,
    Connecting,
    Idle,
    Slewing,
    Tracking,
    Stacking,
    Parked,
}

impl SeestarState {
    pub fn name_fi(&self) -> &'static str {
        match self {
            SeestarState::Disconnected => "Ei yhteyttä",
            SeestarState::Connecting => "Yhdistetään...",
            SeestarState::Idle => "Valmiustila",
            SeestarState::Slewing => "Kääntyy kohteeseen (Slew)",
            SeestarState::Tracking => "Seuraa kohdetta (Track)",
            SeestarState::Stacking => "Valottaa & pinoaa",
            SeestarState::Parked => "Lepoasennossa (Park)",
        }
    }

    pub fn color_rgb(&self) -> (u8, u8, u8) {
        match self {
            SeestarState::Disconnected => (150, 150, 160),
            SeestarState::Connecting => (255, 200, 60),
            SeestarState::Idle => (120, 220, 150),
            SeestarState::Slewing => (80, 200, 255),
            SeestarState::Tracking => (0, 255, 170),
            SeestarState::Stacking => (255, 90, 130),
            SeestarState::Parked => (160, 160, 180),
        }
    }
}

#[derive(Clone, Debug)]
pub struct TelescopeTelemetry {
    pub connected: bool,
    pub is_simulation: bool,
    pub ip: String,
    pub state: SeestarState,
    pub ra_deg: f64,
    pub dec_deg: f64,
    pub target_ra_deg: f64,
    pub target_dec_deg: f64,
    pub battery_pct: u8,
    pub wifi_dbm: i32,
    pub temp_c: f32,
}

impl Default for TelescopeTelemetry {
    fn default() -> Self {
        Self {
            connected: false,
            is_simulation: true,
            ip: "192.168.110.1".to_string(),
            state: SeestarState::Tracking,
            ra_deg: 83.82,  // Orion M42
            dec_deg: -5.39,
            target_ra_deg: 83.82,
            target_dec_deg: -5.39,
            battery_pct: 92,
            wifi_dbm: -58,
            temp_c: 12.5,
        }
    }
}

pub struct TelescopeClient {
    pub telemetry: Arc<Mutex<TelescopeTelemetry>>,
}

impl TelescopeClient {
    pub fn new() -> Self {
        let telem = Arc::new(Mutex::new(TelescopeTelemetry::default()));
        let telem_clone = telem.clone();

        // Background simulation thread to animate smooth slewing and tracking
        thread::spawn(move || loop {
            thread::sleep(Duration::from_millis(100));
            let mut guard = telem_clone.lock().unwrap();
            if guard.is_simulation {
                match guard.state {
                    SeestarState::Slewing => {
                        let dra = guard.target_ra_deg - guard.ra_deg;
                        let ddec = guard.target_dec_deg - guard.dec_deg;
                        let dist = (dra * dra + ddec * ddec).sqrt();

                        if dist < 0.05 {
                            guard.ra_deg = guard.target_ra_deg;
                            guard.dec_deg = guard.target_dec_deg;
                            guard.state = SeestarState::Tracking;
                        } else {
                            // Slew speed ~3 deg/sec (0.3 deg per 100ms)
                            let step = 0.35_f64.min(dist);
                            guard.ra_deg += (dra / dist) * step;
                            guard.dec_deg += (ddec / dist) * step;
                        }
                    }
                    SeestarState::Tracking => {
                        // Sidereal drift tracking
                        guard.ra_deg = ((guard.ra_deg + 0.0004) % 360.0 + 360.0) % 360.0;
                    }
                    _ => {}
                }
            }
        });

        Self { telemetry: telem }
    }

    pub fn get_telemetry(&self) -> TelescopeTelemetry {
        self.telemetry.lock().unwrap().clone()
    }

    /// Commands telescope to slew to target (GoTo)
    pub fn slew_to(&self, ra_deg: f64, dec_deg: f64) {
        let mut guard = self.telemetry.lock().unwrap();
        guard.target_ra_deg = ra_deg;
        guard.target_dec_deg = dec_deg;
        guard.state = SeestarState::Slewing;

        // If connected to real Alpaca endpoint, trigger REST call
        if guard.connected && !guard.is_simulation {
            let ip = guard.ip.clone();
            thread::spawn(move || {
                let url = format!("http://{}:11111/alpaca/v1/telescope/0/slewtocoordinatesasync", ip);
                let _ = ureq::put(&url)
                    .send_form(&[
                        ("RightAscension", &(ra_deg / 15.0).to_string()),
                        ("Declination", &dec_deg.to_string()),
                        ("ClientID", "1"),
                        ("ClientTransactionID", "1"),
                    ]);
            });
        }
    }

    /// Stops / Parks the telescope
    pub fn park(&self) {
        let mut guard = self.telemetry.lock().unwrap();
        guard.state = SeestarState::Parked;
    }
}
