pub mod catalog;
pub mod client;
pub mod coordinates;
pub mod discovery;
pub mod downloader;
pub mod mosaic;
pub mod seestar;
pub mod sequencer;

#[allow(unused_imports)]
pub use catalog::{load_sky_catalog, DsoType, SkyObject};
#[allow(unused_imports)]
pub use client::{TelescopeClient, TelescopeTelemetry};
#[allow(unused_imports)]
pub use coordinates::{
    alt_az_to_canvas_normalized, format_dec, format_ra, night_altitude_profile, ra_dec_to_alt_az,
    DEFAULT_LATITUDE_DEG, DEFAULT_LONGITUDE_DEG,
};
#[allow(unused_imports)]
pub use discovery::{discover_telescope, TelescopeConfig};
#[allow(unused_imports)]
pub use downloader::{LiveIngestConfig, LiveIngestManager, LiveIngestStatus};
#[allow(unused_imports)]
pub use mosaic::{
    MosaicGridConfig, MosaicPanel, MosaicPlan, MosaicScopeModel, TelescopeModel, TelescopeProtocol,
};
#[allow(unused_imports)]
pub use seestar::{DitherConfig, FilterChoice, SeestarClient as AlpacaSeestarClient, SeestarState, SeestarTelemetry};
#[allow(unused_imports)]
pub use sequencer::{FrameType, JobStatus, NightSequencer, SequenceTarget, SequencerState};
