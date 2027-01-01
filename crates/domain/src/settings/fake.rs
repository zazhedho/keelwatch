use std::collections::HashMap;
use std::sync::{Mutex, PoisonError};

use async_trait::async_trait;
use uuid::Uuid;

use super::{SettingsError, SettingsRepository};
use crate::shared::Language;

#[derive(Default)]
pub struct FakeSettingsRepository {
    languages: Mutex<HashMap<Uuid, Language>>,
}

#[async_trait]
impl SettingsRepository for FakeSettingsRepository {
    async fn get(&self, user: Uuid) -> Result<Option<Language>, SettingsError> {
        let languages = self
            .languages
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        Ok(languages.get(&user).copied())
    }

    async fn set(&self, user: Uuid, language: Language) -> Result<(), SettingsError> {
        let mut languages = self
            .languages
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        languages.insert(user, language);
        Ok(())
    }
}
