use domain::machine::MachineError;

use crate::error::ApiError;
use crate::response::ErrorDetail;

impl From<MachineError> for ApiError {
    fn from(error: MachineError) -> Self {
        match error {
            MachineError::NotFound => Self::NotFound("Machine not found"),
            MachineError::LimitReached => Self::Conflict(ErrorDetail {
                field: None,
                code: "limit_reached",
                message: "You can have at most 20 servers".to_owned(),
            }),
            MachineError::Invalid(errors) => Self::BadRequest(errors),
            MachineError::Repository(source) => Self::Internal(source),
        }
    }
}
