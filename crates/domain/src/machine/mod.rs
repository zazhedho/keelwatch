mod entity;
mod error;
mod repository;
mod service;

#[cfg(any(test, feature = "testing"))]
pub mod fake;

pub use entity::{Machine, MachineInput, MonitorCounts, ValidMachine};
pub use error::MachineError;
pub use repository::MachineRepository;
pub use service::MachineService;

pub const MAX_MACHINES: i64 = 20;
