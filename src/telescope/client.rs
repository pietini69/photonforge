use std::sync::Arc;
pub use crate::telescope::mosaic::TelescopeModel;
#[allow(unused_imports)]
pub use crate::telescope::seestar::{DitherConfig, FilterChoice, SeestarClient, SeestarState, SeestarTelemetry};

pub type TelescopeTelemetry = SeestarTelemetry;

pub struct TelescopeClient {
    pub inner: Arc<SeestarClient>,
}

impl Default for TelescopeClient {
    fn default() -> Self {
        Self::new()
    }
}

impl TelescopeClient {
    pub fn new() -> Self {
        Self {
            inner: Arc::new(SeestarClient::new()),
        }
    }

    pub fn get_telemetry(&self) -> SeestarTelemetry {
        self.inner.get_telemetry()
    }

    pub fn connect(&self, ip: &str) {
        self.inner.connect(ip);
    }

    pub fn disconnect(&self) {
        self.inner.disconnect();
    }

    pub fn set_simulation(&self, sim: bool) {
        self.inner.set_simulation(sim);
    }

    pub fn set_model(&self, model: TelescopeModel) {
        self.inner.set_model(model);
    }

    pub fn slew_to(&self, ra_deg: f64, dec_deg: f64) {
        let ra_hours = ((ra_deg % 360.0) + 360.0) % 360.0 / 15.0;
        self.inner.goto_target("Target", ra_hours, dec_deg);
    }

    pub fn park(&self) {
        self.inner.park();
    }

    pub fn unpark(&self) {
        self.inner.unpark();
    }

    pub fn set_filter(&self, filter: FilterChoice) {
        self.inner.set_filter_choice(filter);
    }

    pub fn auto_focus(&self) {
        self.inner.auto_focus();
    }

    pub fn set_exposure(&self, secs: u32) {
        self.inner.set_exposure_time(secs);
    }

    pub fn start_stacking(&self) {
        self.inner.start_stacking();
    }

    pub fn stop_stacking(&self) {
        self.inner.stop_stacking();
    }

    /// Moves an axis at the specified rate in deg/sec.
    /// axis: 0 = RA / Azimuth, 1 = Dec / Altitude
    pub fn jog(&self, axis: u8, rate: f64) {
        let telem = self.get_telemetry();
        if telem.connected && !telem.is_simulation {
            let ip = telem.ip_address.clone();
            let port = telem.port;
            std::thread::spawn(move || {
                let url = format!("http://{}:{}/alpaca/v1/telescope/0/moveaxis", ip, port);
                let _ = ureq::put(&url)
                    .send_form(&[
                        ("Axis", &axis.to_string()),
                        ("Rate", &rate.to_string()),
                        ("ClientID", "1"),
                        ("ClientTransactionID", "1"),
                    ]);
            });
        }
    }

    /// Aborts any slew or manual motion
    pub fn stop_motion(&self) {
        self.jog(0, 0.0);
        self.jog(1, 0.0);
        let telem = self.get_telemetry();
        if telem.connected && !telem.is_simulation {
            let ip = telem.ip_address.clone();
            let port = telem.port;
            std::thread::spawn(move || {
                let url = format!("http://{}:{}/alpaca/v1/telescope/0/abortslew", ip, port);
                let _ = ureq::put(&url)
                    .send_form(&[
                        ("ClientID", "1"),
                        ("ClientTransactionID", "1"),
                    ]);
            });
        }
    }
}
