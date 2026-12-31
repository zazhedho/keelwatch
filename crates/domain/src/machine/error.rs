use std::error::Error;

use crate::shared::FieldError;

#[derive(Debug, thiserror::Error)]
pub enum MachineError {
    #[error("machine not found")]
    NotFound,
    #[error("machine limit reached")]
    LimitReached,
    #[error("machine input is invalid")]
    Invalid(Vec<FieldError>),
    #[error("machine repository failed")]
    Repository(#[source] Box<dyn Error + Send + Sync>),
}
