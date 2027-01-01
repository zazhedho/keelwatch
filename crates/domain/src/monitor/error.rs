use std::error::Error;

use crate::shared::FieldError;

#[derive(Debug, thiserror::Error)]
pub enum MonitorError {
    #[error("monitor not found")]
    NotFound,
    #[error("server not found")]
    MachineNotFound,
    #[error("monitor limit reached")]
    LimitReached,
    #[error("monitor input is invalid")]
    Invalid(Vec<FieldError>),
    #[error("monitor repository failed")]
    Repository(#[source] Box<dyn Error + Send + Sync>),
}
