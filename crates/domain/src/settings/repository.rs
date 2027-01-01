use async_trait::async_trait;
use uuid::Uuid;

use super::SettingsError;
use crate::shared::Language;

#[async_trait]
pub trait SettingsRepository: Send + Sync {
    async fn get(&self, user: Uuid) -> Result<Option<Language>, SettingsError>;

    async fn set(&self, user: Uuid, language: Language) -> Result<(), SettingsError>;
}
