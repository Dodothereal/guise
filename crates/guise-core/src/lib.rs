//! Guise core: profiles, fingerprints, proxies and the per-profile browser supervisor.
//!
//! The manager app and the command line are thin layers over this crate. Nothing here depends on
//! a UI library.

pub mod cdp;
pub mod engine;
pub mod fingerprint;
pub mod geo;
pub mod ipc;
pub mod launch;
pub mod launcher;
pub mod model;
pub mod net;
pub mod paths;
pub mod proxy;
pub mod store;
pub mod supervisor;
pub mod ua;
pub mod util;

pub use model::*;
pub use paths::DataDir;
pub use store::Store;

/// The GitHub repository releases are published to.
pub const REPOSITORY: &str = "Dodothereal/guise";
pub const VERSION: &str = env!("CARGO_PKG_VERSION");
