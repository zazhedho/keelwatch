use async_trait::async_trait;
use time::OffsetDateTime;
use uuid::Uuid;

use crate::shared::{Page, PageRequest};

use super::{
    Check, CheckResult, Incident, Latency, Monitor, MonitorError, MonitorQuery, Uptime,
    ValidMonitor, ValidMonitorUpdate,
};

#[async_trait]
pub trait MonitorRepository: Send + Sync {
    async fn insert(
        &self,
        owner: Uuid,
        id: Uuid,
        monitor: &ValidMonitor,
    ) -> Result<Monitor, MonitorError>;
    async fn find(&self, owner: Uuid, id: Uuid) -> Result<(Monitor, Uptime), MonitorError>;
    async fn list(&self, owner: Uuid, query: MonitorQuery) -> Result<Page<Monitor>, MonitorError>;
    async fn update(
        &self,
        owner: Uuid,
        id: Uuid,
        monitor: &ValidMonitorUpdate,
    ) -> Result<Monitor, MonitorError>;
    async fn delete(&self, owner: Uuid, id: Uuid) -> Result<(), MonitorError>;
    async fn pause(&self, owner: Uuid, id: Uuid) -> Result<Monitor, MonitorError>;
    async fn resume(&self, owner: Uuid, id: Uuid) -> Result<Monitor, MonitorError>;
    async fn checks(
        &self,
        owner: Uuid,
        id: Uuid,
        page: PageRequest,
    ) -> Result<Page<Check>, MonitorError>;
    async fn latency(&self, owner: Uuid, id: Uuid) -> Result<Latency, MonitorError>;
    async fn incidents(
        &self,
        owner: Uuid,
        id: Uuid,
        page: PageRequest,
    ) -> Result<Page<Incident>, MonitorError>;
}

pub struct DueCheck {
    pub monitor_id: Uuid,
    pub revision: i64,
    pub claimed_at: OffsetDateTime,
    pub url: String,
    pub expected_status: Option<u16>,
}

#[async_trait]
pub trait ScheduleRepository: Send + Sync {
    async fn claim(&self, limit: i64) -> Result<Vec<DueCheck>, MonitorError>;

    /// The worker uses the database claim time as `checked_at`.
    /// Returns false for a missing, paused, or revised monitor or a stale or implausibly future result.
    async fn record(
        &self,
        due: &DueCheck,
        checked_at: OffsetDateTime,
        result: &CheckResult,
    ) -> Result<bool, MonitorError>;

    /// Deletes at most `limit` checks older than 30 days and returns how many.
    async fn prune(&self, limit: i64) -> Result<u64, MonitorError>;
}
