use domain::monitor::MonitorError;

use crate::error::ApiError;
use crate::response::ErrorDetail;

impl From<MonitorError> for ApiError {
    fn from(error: MonitorError) -> Self {
        match error {
            MonitorError::NotFound => Self::NotFound("Monitor not found"),
            MonitorError::MachineNotFound => Self::NotFound("Server not found"),
            MonitorError::LimitReached => Self::Conflict(ErrorDetail {
                field: None,
                code: "limit_reached",
                message: "You can have at most 50 monitors".to_owned(),
            }),
            MonitorError::Invalid(errors) => Self::BadRequest(errors),
            MonitorError::Repository(source) => Self::Internal(source),
        }
    }
}
