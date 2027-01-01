use domain::settings::SettingsError;

use crate::error::ApiError;

impl From<SettingsError> for ApiError {
    fn from(error: SettingsError) -> Self {
        Self::Internal(Box::new(error))
    }
}
