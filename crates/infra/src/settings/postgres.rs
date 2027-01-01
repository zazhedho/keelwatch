use async_trait::async_trait;
use domain::settings::{SettingsError, SettingsRepository};
use domain::shared::Language;
use sqlx::PgPool;
use uuid::Uuid;

pub struct PgSettingsRepository {
    pool: PgPool,
}

impl PgSettingsRepository {
    pub fn new(pool: PgPool) -> Self {
        Self { pool }
    }

    pub async fn language_for_email(&self, email: &str) -> Result<Option<Language>, SettingsError> {
        sqlx::query_scalar!(
            "SELECT settings.language
             FROM users AS account
             JOIN user_settings AS settings ON settings.user_id = account.id
             WHERE account.email = $1 AND account.deleted_at IS NULL",
            email,
        )
        .fetch_optional(&self.pool)
        .await
        .map_err(settings_error)?
        .as_deref()
        .map(parse_language)
        .transpose()
    }
}

#[async_trait]
impl SettingsRepository for PgSettingsRepository {
    async fn get(&self, user: Uuid) -> Result<Option<Language>, SettingsError> {
        sqlx::query_scalar!(
            "SELECT language FROM user_settings WHERE user_id = $1",
            user
        )
        .fetch_optional(&self.pool)
        .await
        .map_err(settings_error)?
        .as_deref()
        .map(parse_language)
        .transpose()
    }

    async fn set(&self, user: Uuid, language: Language) -> Result<(), SettingsError> {
        sqlx::query!(
            "INSERT INTO user_settings (user_id, language) VALUES ($1, $2)
             ON CONFLICT (user_id) DO UPDATE SET language = EXCLUDED.language, updated_at = now()",
            user,
            language.as_str(),
        )
        .execute(&self.pool)
        .await
        .map_err(settings_error)?;
        Ok(())
    }
}

fn parse_language(value: &str) -> Result<Language, SettingsError> {
    Language::parse(value)
        .ok_or_else(|| SettingsError::Repository("invalid stored language".into()))
}

fn settings_error(error: sqlx::Error) -> SettingsError {
    SettingsError::Repository(Box::new(error))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::database::migrate_for_test;

    #[sqlx::test(migrations = false)]
    async fn stores_language_by_user_and_updates_existing_row(pool: PgPool) {
        migrate_for_test(&pool).await;
        let first = Uuid::new_v4();
        let second = Uuid::new_v4();
        for user in [first, second] {
            let email = format!("{user}@example.test");
            sqlx::query!(
                "INSERT INTO users (id, name, email, password_hash, role_id)
                 VALUES ($1, 'Test User', $2, 'not-used', $3)",
                user,
                email,
                authkit::role::USER,
            )
            .execute(&pool)
            .await
            .unwrap();
        }
        let repo = PgSettingsRepository::new(pool.clone());
        let peer = PgSettingsRepository::new(pool);
        let email = format!("{first}@example.test");
        assert_eq!(repo.language_for_email(&email).await.unwrap(), None);
        assert_eq!(repo.get(first).await.unwrap(), None);
        tokio::try_join!(repo.set(first, Language::Id), peer.set(first, Language::Id)).unwrap();
        assert_eq!(repo.get(first).await.unwrap(), Some(Language::Id));
        assert_eq!(
            peer.language_for_email(&email).await.unwrap(),
            Some(Language::Id)
        );
        assert_eq!(repo.get(second).await.unwrap(), None);
        repo.set(first, Language::En).await.unwrap();
        assert_eq!(repo.get(first).await.unwrap(), Some(Language::En));
    }
}
