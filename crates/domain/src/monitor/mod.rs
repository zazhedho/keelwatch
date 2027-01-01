mod alert;
mod entity;
mod error;
mod prober;
mod repository;
mod service;
mod state;

#[cfg(any(test, feature = "testing"))]
pub mod fake;

pub use alert::{Alert, AlertBatch, AlertKind, AlertRepository};
pub use entity::{
    Check, CheckResult, ErrorKind, HISTORY_HOURS, HistoryHour, Incident, LATENCY_POINTS, Latency,
    LatencyPoint, Monitor, MonitorInput, MonitorQuery, MonitorUpdateInput, Outcome, State, Uptime,
    ValidMonitor, ValidMonitorUpdate,
};
pub use error::MonitorError;
pub use prober::{Connectivity, Prober};
pub use repository::{DueCheck, MonitorRepository, ScheduleRepository};
pub use service::MonitorService;
pub use state::{Change, Progress, advance};

pub const MAX_MONITORS: i64 = 50;
