use async_trait::async_trait;
use domain::machine::{Machine, MachineError, MachineRepository, MonitorCounts, ValidMachine};
use domain::shared::{Page, PageRequest};
use sqlx::{PgConnection, PgPool};
use time::OffsetDateTime;
use uuid::Uuid;

pub struct PgMachineRepository {
    pool: PgPool,
}

impl PgMachineRepository {
    pub fn new(pool: PgPool) -> Self {
        Self { pool }
    }

    async fn find_on(
        connection: &mut PgConnection,
        owner: Uuid,
        id: Uuid,
    ) -> Result<Machine, MachineError> {
        sqlx::query_as!(
            MachineRow,
            "SELECT machine.id, machine.name, machine.note,
                    count(monitor.id) FILTER (
                        WHERE NOT monitor.paused AND monitor.state = 'up'
                    ) AS \"up!\",
                    count(monitor.id) FILTER (
                        WHERE NOT monitor.paused AND monitor.state = 'down'
                    ) AS \"down!\",
                    count(monitor.id) FILTER (
                        WHERE NOT monitor.paused AND monitor.state = 'pending'
                    ) AS \"pending!\",
                    count(monitor.id) FILTER (WHERE monitor.paused) AS \"paused!\",
                    machine.created_at, machine.updated_at
             FROM machines AS machine
             LEFT JOIN monitors AS monitor
               ON monitor.machine_id = machine.id AND monitor.owner_id = machine.owner_id
             WHERE machine.owner_id = $1 AND machine.id = $2
             GROUP BY machine.id",
            owner,
            id,
        )
        .fetch_one(&mut *connection)
        .await
        .map(Into::into)
        .map_err(machine_error)
    }
}

struct MachineRow {
    id: Uuid,
    name: String,
    note: String,
    up: i64,
    down: i64,
    pending: i64,
    paused: i64,
    created_at: OffsetDateTime,
    updated_at: OffsetDateTime,
}

impl From<MachineRow> for Machine {
    fn from(row: MachineRow) -> Self {
        Self {
            id: row.id,
            name: row.name,
            note: row.note,
            monitors: MonitorCounts {
                up: row.up,
                down: row.down,
                pending: row.pending,
                paused: row.paused,
            },
            created_at: row.created_at,
            updated_at: row.updated_at,
        }
    }
}

#[async_trait]
impl MachineRepository for PgMachineRepository {
    async fn insert(
        &self,
        owner: Uuid,
        id: Uuid,
        machine: &ValidMachine,
    ) -> Result<Machine, MachineError> {
        let mut transaction = self.pool.begin().await.map_err(machine_error)?;
        let active_owner = sqlx::query_scalar!(
            "SELECT id FROM users WHERE id = $1 AND deleted_at IS NULL FOR NO KEY UPDATE",
            owner,
        )
        .fetch_optional(&mut *transaction)
        .await
        .map_err(machine_error)?;
        if active_owner.is_none() {
            return Err(MachineError::NotFound);
        }
        let count = sqlx::query_scalar!(
            r#"SELECT count(*) AS "count!" FROM machines WHERE owner_id = $1"#,
            owner,
        )
        .fetch_one(&mut *transaction)
        .await
        .map_err(machine_error)?;
        if count >= domain::machine::MAX_MACHINES {
            return Err(MachineError::LimitReached);
        }
        let row = sqlx::query_as!(
            MachineRow,
            "INSERT INTO machines (id, owner_id, name, note)
             VALUES ($1, $2, $3, $4)
             RETURNING id, name, note,
                       0::bigint AS \"up!\", 0::bigint AS \"down!\",
                       0::bigint AS \"pending!\", 0::bigint AS \"paused!\",
                       created_at, updated_at",
            id,
            owner,
            machine.name(),
            machine.note(),
        )
        .fetch_one(&mut *transaction)
        .await
        .map_err(machine_error)?;
        transaction.commit().await.map_err(machine_error)?;
        Ok(row.into())
    }

    async fn find(&self, owner: Uuid, id: Uuid) -> Result<Machine, MachineError> {
        let mut connection = self.pool.acquire().await.map_err(machine_error)?;
        Self::find_on(&mut connection, owner, id).await
    }

    async fn list(&self, owner: Uuid, page: PageRequest) -> Result<Page<Machine>, MachineError> {
        let items = sqlx::query_as!(
            MachineRow,
            "SELECT machine.id, machine.name, machine.note,
                    count(monitor.id) FILTER (
                        WHERE NOT monitor.paused AND monitor.state = 'up'
                    ) AS \"up!\",
                    count(monitor.id) FILTER (
                        WHERE NOT monitor.paused AND monitor.state = 'down'
                    ) AS \"down!\",
                    count(monitor.id) FILTER (
                        WHERE NOT monitor.paused AND monitor.state = 'pending'
                    ) AS \"pending!\",
                    count(monitor.id) FILTER (WHERE monitor.paused) AS \"paused!\",
                    machine.created_at, machine.updated_at
             FROM machines AS machine
             LEFT JOIN monitors AS monitor
               ON monitor.machine_id = machine.id AND monitor.owner_id = machine.owner_id
             WHERE machine.owner_id = $1
             GROUP BY machine.id
             ORDER BY machine.name, machine.id
             LIMIT $2 OFFSET $3",
            owner,
            page.limit(),
            page.offset(),
        )
        .fetch_all(&self.pool)
        .await
        .map_err(machine_error)?;
        let total = sqlx::query_scalar!(
            r#"SELECT count(*) AS "count!" FROM machines WHERE owner_id = $1"#,
            owner,
        )
        .fetch_one(&self.pool)
        .await
        .map_err(machine_error)?;
        Ok(Page {
            items: items.into_iter().map(Into::into).collect(),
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
        let mut transaction = self.pool.begin().await.map_err(machine_error)?;
        let result = sqlx::query!(
            "UPDATE machines
             SET name = $3, note = $4, updated_at = now()
             WHERE owner_id = $1 AND id = $2",
            owner,
            id,
            machine.name(),
            machine.note(),
        )
        .execute(&mut *transaction)
        .await
        .map_err(machine_error)?;
        if result.rows_affected() == 0 {
            return Err(MachineError::NotFound);
        }
        let updated = Self::find_on(&mut transaction, owner, id).await?;
        transaction.commit().await.map_err(machine_error)?;
        Ok(updated)
    }

    async fn delete(&self, owner: Uuid, id: Uuid) -> Result<(), MachineError> {
        let result = sqlx::query!(
            "DELETE FROM machines WHERE owner_id = $1 AND id = $2",
            owner,
            id,
        )
        .execute(&self.pool)
        .await
        .map_err(machine_error)?;
        if result.rows_affected() == 0 {
            return Err(MachineError::NotFound);
        }
        Ok(())
    }
}

fn machine_error(error: sqlx::Error) -> MachineError {
    match error {
        sqlx::Error::RowNotFound => MachineError::NotFound,
        _ => MachineError::Repository(Box::new(error)),
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use domain::machine::{MachineError, MachineInput, MachineRepository};
    use domain::shared::PageRequest;
    use sqlx::PgPool;
    use uuid::Uuid;

    use super::PgMachineRepository;
    use crate::database::migrate_for_test;

    fn valid(name: &str) -> domain::machine::ValidMachine {
        MachineInput {
            name: name.to_owned(),
            note: String::new(),
        }
        .validate()
        .unwrap()
    }

    async fn insert_user(pool: &PgPool) -> Uuid {
        let id = Uuid::now_v7();
        let email = format!("{}@example.test", Uuid::new_v4());
        sqlx::query(
            "INSERT INTO users (id, name, email, password_hash, role_id)
             VALUES ($1, 'Test User', $2, 'not-used', $3)",
        )
        .bind(id)
        .bind(email)
        .bind(authkit::role::USER)
        .execute(pool)
        .await
        .unwrap();
        id
    }

    #[sqlx::test(migrations = false)]
    async fn other_owners_cannot_see_change_or_delete_a_machine(pool: PgPool) {
        migrate_for_test(&pool).await;
        let owner = insert_user(&pool).await;
        let other = insert_user(&pool).await;
        let repository = PgMachineRepository::new(pool);
        let machine = repository
            .insert(owner, Uuid::now_v7(), &valid("owned"))
            .await
            .unwrap();

        assert!(matches!(
            repository.find(other, machine.id).await,
            Err(MachineError::NotFound)
        ));
        assert!(matches!(
            repository
                .update(other, machine.id, &valid("changed"))
                .await,
            Err(MachineError::NotFound)
        ));
        assert!(matches!(
            repository.delete(other, machine.id).await,
            Err(MachineError::NotFound)
        ));
        assert_eq!(repository.find(owner, machine.id).await.unwrap(), machine);
    }

    #[sqlx::test(migrations = false)]
    async fn owner_can_update_and_delete_a_machine(pool: PgPool) {
        migrate_for_test(&pool).await;
        let owner = insert_user(&pool).await;
        let repository = PgMachineRepository::new(pool);
        let created = repository
            .insert(
                owner,
                Uuid::now_v7(),
                &MachineInput {
                    name: "before".to_owned(),
                    note: "old note".to_owned(),
                }
                .validate()
                .unwrap(),
            )
            .await
            .unwrap();

        repository
            .update(
                owner,
                created.id,
                &MachineInput {
                    name: "after".to_owned(),
                    note: "new note".to_owned(),
                }
                .validate()
                .unwrap(),
            )
            .await
            .unwrap();
        let updated = repository.find(owner, created.id).await.unwrap();
        assert_eq!(updated.name, "after");
        assert_eq!(updated.note, "new note");
        assert_eq!(updated.created_at, created.created_at);
        assert!(updated.updated_at > created.updated_at);

        repository.delete(owner, created.id).await.unwrap();
        assert!(matches!(
            repository.find(owner, created.id).await,
            Err(MachineError::NotFound)
        ));
    }

    #[sqlx::test(migrations = false)]
    async fn list_contains_only_own_machines(pool: PgPool) {
        migrate_for_test(&pool).await;
        let owner = insert_user(&pool).await;
        let other = insert_user(&pool).await;
        let repository = PgMachineRepository::new(pool);
        repository
            .insert(owner, Uuid::now_v7(), &valid("owned"))
            .await
            .unwrap();
        repository
            .insert(other, Uuid::now_v7(), &valid("other"))
            .await
            .unwrap();

        let page = repository
            .list(owner, PageRequest::new(1, 20).unwrap())
            .await
            .unwrap();
        assert_eq!(page.total, 1);
        assert_eq!(page.items[0].name, "owned");
    }

    #[sqlx::test(migrations = false)]
    async fn monitor_counts_include_real_states_and_count_paused_only_as_paused(pool: PgPool) {
        migrate_for_test(&pool).await;
        let owner = insert_user(&pool).await;
        let repository = PgMachineRepository::new(pool.clone());
        let machine = repository
            .insert(owner, Uuid::now_v7(), &valid("machine"))
            .await
            .unwrap();

        for (state, paused) in [
            ("up", false),
            ("down", false),
            ("pending", false),
            ("down", true),
        ] {
            sqlx::query!(
                "INSERT INTO monitors (id, owner_id, machine_id, name, url, state, paused)
                 VALUES ($1, $2, $3, 'monitor', 'https://example.test/', $4, $5)",
                Uuid::now_v7(),
                owner,
                machine.id,
                state,
                paused,
            )
            .execute(&pool)
            .await
            .unwrap();
        }

        for found in [
            repository.find(owner, machine.id).await.unwrap(),
            repository
                .list(owner, PageRequest::new(1, 20).unwrap())
                .await
                .unwrap()
                .items[0]
                .clone(),
            repository
                .update(owner, machine.id, &valid("renamed"))
                .await
                .unwrap(),
        ] {
            assert_eq!(
                (
                    found.monitors.up,
                    found.monitors.down,
                    found.monitors.pending,
                    found.monitors.paused
                ),
                (1, 1, 1, 1)
            );
        }
    }

    #[sqlx::test(migrations = false)]
    async fn the_limit_holds_for_concurrent_inserts(pool: PgPool) {
        migrate_for_test(&pool).await;
        let owner = insert_user(&pool).await;
        let repository = Arc::new(PgMachineRepository::new(pool));
        let machine = Arc::new(valid("machine"));
        for _ in 0..19 {
            repository
                .insert(owner, Uuid::now_v7(), &machine)
                .await
                .unwrap();
        }

        let mut tasks = tokio::task::JoinSet::new();
        for _ in 0..5 {
            let repository = Arc::clone(&repository);
            let machine = Arc::clone(&machine);
            tasks.spawn(async move { repository.insert(owner, Uuid::now_v7(), &machine).await });
        }
        let (mut inserted, mut limited) = (0, 0);
        while let Some(result) = tasks.join_next().await {
            match result.unwrap() {
                Ok(_) => inserted += 1,
                Err(MachineError::LimitReached) => limited += 1,
                Err(error) => panic!("unexpected repository error: {error}"),
            }
        }
        assert_eq!((inserted, limited), (1, 4));
    }
}
