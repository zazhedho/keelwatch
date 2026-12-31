mod entity;
mod error;
mod prober;
mod repository;
mod service;

#[cfg(any(test, feature = "testing"))]
pub mod fake;

pub use entity::{
    Check, CheckResult, ErrorKind, Incident, Monitor, MonitorInput, MonitorQuery,
    MonitorUpdateInput, Outcome, State, Uptime, ValidMonitor, ValidMonitorUpdate,
};
pub use error::MonitorError;
pub use prober::{Connectivity, Prober};
pub use repository::MonitorRepository;
pub use service::MonitorService;

pub const MAX_MONITORS: i64 = 50;
