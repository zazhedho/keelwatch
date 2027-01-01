use std::sync::{Mutex, MutexGuard, PoisonError};

use async_trait::async_trait;
use time::OffsetDateTime;
use uuid::Uuid;

use super::{Machine, MachineError, MachineRepository, MonitorCounts, ValidMachine};
use crate::shared::{Page, PageRequest};

#[derive(Default)]
pub struct FakeMachineRepository {
    machines: Mutex<Vec<(Uuid, Machine)>>,
    failing: bool,
}

impl FakeMachineRepository {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn failing() -> Self {
        Self {
            failing: true,
            ..Self::default()
        }
    }

    fn machines(&self) -> Result<MutexGuard<'_, Vec<(Uuid, Machine)>>, MachineError> {
        if self.failing {
            return Err(MachineError::Repository("fake failure".into()));
        }
        Ok(self.machines.lock().unwrap_or_else(PoisonError::into_inner))
    }
}

#[async_trait]
impl MachineRepository for FakeMachineRepository {
    async fn insert(
        &self,
        owner: Uuid,
        id: Uuid,
        machine: &ValidMachine,
    ) -> Result<Machine, MachineError> {
        let mut machines = self.machines()?;
        if machines
            .iter()
            .filter(|(stored_owner, _)| *stored_owner == owner)
            .count()
            >= super::MAX_MACHINES as usize
        {
            return Err(MachineError::LimitReached);
        }
        let now = OffsetDateTime::now_utc();
        let stored = Machine {
            id,
            name: machine.name().to_owned(),
            note: machine.note().to_owned(),
            monitors: MonitorCounts::default(),
            created_at: now,
            updated_at: now,
        };
        machines.push((owner, stored.clone()));
        Ok(stored)
    }

    async fn find(&self, owner: Uuid, id: Uuid) -> Result<Machine, MachineError> {
        self.machines()?
            .iter()
            .find(|(stored_owner, machine)| *stored_owner == owner && machine.id == id)
            .map(|(_, machine)| machine.clone())
            .ok_or(MachineError::NotFound)
    }

    async fn list(&self, owner: Uuid, page: PageRequest) -> Result<Page<Machine>, MachineError> {
        let mut found: Vec<_> = self
            .machines()?
            .iter()
            .filter(|(stored_owner, _)| *stored_owner == owner)
            .map(|(_, machine)| machine.clone())
            .collect();
        found.sort_by(|a, b| a.name.cmp(&b.name).then(a.id.cmp(&b.id)));
        let total = i64::try_from(found.len()).unwrap_or(i64::MAX);
        let skip = usize::try_from(page.offset()).unwrap_or(usize::MAX);
        let take = usize::try_from(page.limit()).unwrap_or(usize::MAX);
        Ok(Page {
            items: found.into_iter().skip(skip).take(take).collect(),
            total,
            request: page,
        })
    }

    async fn update(
        &self,
        owner: Uuid,
        id: Uuid,
        machine: &ValidMachine,
    ) -> Result<Machine, MachineError> {
        let mut machines = self.machines()?;
        let Some((_, stored)) = machines
            .iter_mut()
            .find(|(stored_owner, stored)| *stored_owner == owner && stored.id == id)
        else {
            return Err(MachineError::NotFound);
        };
        stored.name = machine.name().to_owned();
        stored.note = machine.note().to_owned();
        stored.updated_at = OffsetDateTime::now_utc();
        Ok(stored.clone())
    }

    async fn delete(&self, owner: Uuid, id: Uuid) -> Result<(), MachineError> {
        let mut machines = self.machines()?;
        let index = machines
            .iter()
            .position(|(stored_owner, machine)| *stored_owner == owner && machine.id == id)
            .ok_or(MachineError::NotFound)?;
        machines.remove(index);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::shared::PageRequest;

    fn valid(name: &str) -> ValidMachine {
        super::super::MachineInput {
            name: name.to_owned(),
            note: String::new(),
        }
        .validate()
        .unwrap()
    }

    #[tokio::test]
    async fn fake_repository_keeps_machines_scoped_to_the_owner() {
        let repository = FakeMachineRepository::new();
        let owner = Uuid::now_v7();
        let other = Uuid::now_v7();
        let machine = repository
            .insert(owner, Uuid::now_v7(), &valid("owned"))
            .await
            .unwrap();
        repository
            .insert(other, Uuid::now_v7(), &valid("other"))
            .await
            .unwrap();

        assert!(matches!(
            repository.find(other, machine.id).await,
            Err(MachineError::NotFound)
        ));
        assert_eq!(
            repository
                .list(owner, PageRequest::new(1, 20).unwrap())
                .await
                .unwrap()
                .total,
            1
        );
    }

    #[tokio::test]
    async fn machine_limit_is_per_owner() {
        let repository = FakeMachineRepository::new();
        let owner = Uuid::now_v7();
        for _ in 0..super::super::MAX_MACHINES {
            repository
                .insert(owner, Uuid::now_v7(), &valid("machine"))
                .await
                .unwrap();
        }
        assert!(matches!(
            repository
                .insert(owner, Uuid::now_v7(), &valid("over limit"))
                .await,
            Err(MachineError::LimitReached)
        ));
        assert!(
            repository
                .insert(Uuid::now_v7(), Uuid::now_v7(), &valid("other"))
                .await
                .is_ok()
        );
    }
}
