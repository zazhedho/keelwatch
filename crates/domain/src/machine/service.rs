use std::sync::Arc;

use uuid::Uuid;

use super::{Machine, MachineError, MachineInput, MachineRepository};
use crate::shared::{Page, PageRequest};

pub struct MachineService {
    repository: Arc<dyn MachineRepository>,
}

impl MachineService {
    pub fn new(repository: Arc<dyn MachineRepository>) -> Self {
        Self { repository }
    }

    pub async fn create(&self, owner: Uuid, input: MachineInput) -> Result<Machine, MachineError> {
        let machine = input.validate().map_err(MachineError::Invalid)?;
        self.repository
            .insert(owner, Uuid::now_v7(), &machine)
            .await
    }

    pub async fn get(&self, owner: Uuid, id: Uuid) -> Result<Machine, MachineError> {
        self.repository.find(owner, id).await
    }

    pub async fn list(
        &self,
        owner: Uuid,
        page: PageRequest,
    ) -> Result<Page<Machine>, MachineError> {
        self.repository.list(owner, page).await
    }

    pub async fn update(
        &self,
        owner: Uuid,
        id: Uuid,
        input: MachineInput,
    ) -> Result<Machine, MachineError> {
        let machine = input.validate().map_err(MachineError::Invalid)?;
        self.repository.update(owner, id, &machine).await
    }

    pub async fn delete(&self, owner: Uuid, id: Uuid) -> Result<(), MachineError> {
        self.repository.delete(owner, id).await
    }
}
