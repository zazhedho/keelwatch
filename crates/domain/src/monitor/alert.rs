use async_trait::async_trait;
use time::OffsetDateTime;
use uuid::Uuid;

use super::{ErrorKind, MonitorError};
use crate::shared::Language;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum AlertKind {
    Down,
    Recovered,
}

#[derive(Clone, PartialEq, Eq)]
pub struct Alert {
    pub id: Uuid,
    pub incident_id: Uuid,
    pub kind: AlertKind,
    pub machine: String,
    pub monitor: String,
    pub error: ErrorKind,
    pub status_code: Option<u16>,
    pub started_at: OffsetDateTime,
    pub ended_at: Option<OffsetDateTime>,
}

pub struct AlertBatch {
    pub email: String,
    pub language: Language,
    pub alerts: Vec<Alert>,
}

#[async_trait]
pub trait AlertRepository: Send + Sync {
    async fn claim(&self) -> Result<Option<AlertBatch>, MonitorError>;
    async fn has_waiting(&self) -> Result<bool, MonitorError>;
    async fn mark_sent(&self, ids: &[Uuid]) -> Result<(), MonitorError>;
    /// Marks alerts older than 24 hours as failed and returns how many.
    async fn expire(&self) -> Result<u64, MonitorError>;
}
