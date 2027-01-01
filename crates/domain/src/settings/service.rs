use std::sync::Arc;

use uuid::Uuid;

use super::{SettingsError, SettingsRepository};
use crate::shared::Language;

pub struct SettingsService {
    repository: Arc<dyn SettingsRepository>,
}

impl SettingsService {
    pub fn new(repository: Arc<dyn SettingsRepository>) -> Self {
        Self { repository }
    }

    pub async fn get(&self, user: Uuid) -> Result<Language, SettingsError> {
        Ok(self.repository.get(user).await?.unwrap_or_default())
    }

    pub async fn set(&self, user: Uuid, language: Language) -> Result<Language, SettingsError> {
        self.repository.set(user, language).await?;
        Ok(language)
    }
}
