#[derive(Debug, thiserror::Error)]
pub enum SettingsError {
    #[error("settings repository failed")]
    Repository(#[source] Box<dyn std::error::Error + Send + Sync>),
}
