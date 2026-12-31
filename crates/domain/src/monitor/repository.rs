use async_trait::async_trait;
use uuid::Uuid;

use crate::shared::{Page, PageRequest};

use super::{
    Check, Incident, Monitor, MonitorError, MonitorQuery, Uptime, ValidMonitor, ValidMonitorUpdate,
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
    async fn incidents(
        &self,
        owner: Uuid,
        id: Uuid,
        page: PageRequest,
    ) -> Result<Page<Incident>, MonitorError>;
}
