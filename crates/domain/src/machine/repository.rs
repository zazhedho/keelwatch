use async_trait::async_trait;
use uuid::Uuid;

use super::{Machine, MachineError, ValidMachine};
use crate::shared::{Page, PageRequest};

#[async_trait]
pub trait MachineRepository: Send + Sync {
    async fn insert(
        &self,
        owner: Uuid,
        id: Uuid,
        machine: &ValidMachine,
    ) -> Result<Machine, MachineError>;
    async fn find(&self, owner: Uuid, id: Uuid) -> Result<Machine, MachineError>;
    async fn list(&self, owner: Uuid, page: PageRequest) -> Result<Page<Machine>, MachineError>;
    async fn update(
        &self,
        owner: Uuid,
        id: Uuid,
        machine: &ValidMachine,
    ) -> Result<Machine, MachineError>;
    async fn delete(&self, owner: Uuid, id: Uuid) -> Result<(), MachineError>;
}
