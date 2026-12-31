use async_trait::async_trait;
use domain::monitor::{Alert, AlertBatch, AlertKind, AlertRepository, ErrorKind, MonitorError};
use sqlx::PgPool;
use uuid::Uuid;

const CLAIM_LOCK: i64 = 0x4b65656c77617463;

pub struct PgAlertRepository {
    pool: PgPool,
}

impl PgAlertRepository {
    pub fn new(pool: PgPool) -> Self {
        Self { pool }
    }
}

#[async_trait]
impl AlertRepository for PgAlertRepository {
    async fn claim(&self) -> Result<Option<AlertBatch>, MonitorError> {
        let mut transaction = self.pool.begin().await.map_err(alert_error)?;
        let locked = sqlx::query_scalar!(
            "SELECT pg_try_advisory_xact_lock($1) AS \"locked!\"",
            CLAIM_LOCK,
        )
        .fetch_one(&mut *transaction)
        .await
        .map_err(alert_error)?;
        if !locked {
            return Ok(None);
        }

        let owner = sqlx::query_scalar!(
            "SELECT alert.owner_id FROM alerts AS alert
             JOIN users AS owner ON owner.id = alert.owner_id
             WHERE owner.deleted_at IS NULL AND alert.sent_at IS NULL AND alert.failed_at IS NULL
               AND alert.next_attempt_at <= now()
             ORDER BY alert.created_at, alert.id LIMIT 1",
        )
        .fetch_optional(&mut *transaction)
        .await
        .map_err(alert_error)?;
        let Some(owner) = owner else {
            transaction.commit().await.map_err(alert_error)?;
            return Ok(None);
        };

        let rows = sqlx::query!(
            "SELECT alert.id, alert.incident_id, alert.kind, machine.name AS machine,
                    monitor.name AS monitor, incident.error_kind, incident.status_code,
                    incident.started_at, incident.ended_at, owner.email
             FROM alerts AS alert
             JOIN users AS owner ON owner.id = alert.owner_id
             JOIN incidents AS incident ON incident.id = alert.incident_id
             JOIN monitors AS monitor ON monitor.id = incident.monitor_id
             JOIN machines AS machine ON machine.id = monitor.machine_id
             WHERE alert.owner_id = $1 AND owner.deleted_at IS NULL
               AND alert.sent_at IS NULL AND alert.failed_at IS NULL
               AND (alert.attempts = 0 OR alert.next_attempt_at <= now())
             ORDER BY alert.created_at, alert.id
             FOR UPDATE OF alert",
            owner,
        )
        .fetch_all(&mut *transaction)
        .await
        .map_err(alert_error)?;
        let Some(first) = rows.first() else {
            transaction.commit().await.map_err(alert_error)?;
            return Ok(None);
        };
        let email = first.email.clone();
        let ids = rows.iter().map(|row| row.id).collect::<Vec<_>>();
        sqlx::query!(
            "UPDATE alerts
             SET attempts = attempts + 1,
                 next_attempt_at = now() + make_interval(
                     mins => least(2 ^ least(attempts + 1, 6), 60)::int
                 )
             WHERE id = ANY($1)",
            &ids[..],
        )
        .execute(&mut *transaction)
        .await
        .map_err(alert_error)?;
        transaction.commit().await.map_err(alert_error)?;

        let alerts = rows
            .into_iter()
            .map(|row| {
                Ok(Alert {
                    id: row.id,
                    incident_id: row.incident_id,
                    kind: parse_alert_kind(&row.kind)?,
                    machine: row.machine,
                    monitor: row.monitor,
                    error: parse_error_kind(&row.error_kind)?,
                    status_code: row
                        .status_code
                        .map(u16::try_from)
                        .transpose()
                        .map_err(|_| invalid_alert_data())?,
                    started_at: row.started_at,
                    ended_at: row.ended_at,
                })
            })
            .collect::<Result<Vec<_>, MonitorError>>()?;
        Ok(Some(AlertBatch { email, alerts }))
    }

    async fn mark_sent(&self, ids: &[Uuid]) -> Result<(), MonitorError> {
        if ids.is_empty() {
            return Ok(());
        }
        sqlx::query!(
            "UPDATE alerts SET sent_at = now()
             WHERE id = ANY($1) AND sent_at IS NULL AND failed_at IS NULL",
            ids,
        )
        .execute(&self.pool)
        .await
        .map_err(alert_error)?;
        Ok(())
    }

    async fn expire(&self) -> Result<u64, MonitorError> {
        let result = sqlx::query!(
            "UPDATE alerts SET failed_at = now()
             WHERE sent_at IS NULL AND failed_at IS NULL
               AND created_at < now() - interval '24 hours'",
        )
        .execute(&self.pool)
        .await
        .map_err(alert_error)?;
        Ok(result.rows_affected())
    }
}

fn parse_alert_kind(value: &str) -> Result<AlertKind, MonitorError> {
    match value {
        "down" => Ok(AlertKind::Down),
        "recovered" => Ok(AlertKind::Recovered),
        _ => Err(invalid_alert_data()),
    }
}

fn parse_error_kind(value: &str) -> Result<ErrorKind, MonitorError> {
    match value {
        "dns" => Ok(ErrorKind::Dns),
        "connect" => Ok(ErrorKind::Connect),
        "tls" => Ok(ErrorKind::Tls),
        "timeout" => Ok(ErrorKind::Timeout),
        "status" => Ok(ErrorKind::Status),
        "blocked_address" => Ok(ErrorKind::BlockedAddress),
        _ => Err(invalid_alert_data()),
    }
}

fn invalid_alert_data() -> MonitorError {
    MonitorError::Repository(std::io::Error::other("invalid alert data").into())
}

fn alert_error(_: sqlx::Error) -> MonitorError {
    MonitorError::Repository(std::io::Error::other("alert queue query failed").into())
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;
    use std::time::Duration as StdDuration;

    use domain::monitor::AlertRepository;
    use sqlx::PgPool;
    use uuid::Uuid;

    use super::PgAlertRepository;
    use crate::database::migrate_for_test;
    use crate::monitor::PgMonitorRepository;
    use crate::monitor::postgres::tests::{insert_machine, insert_monitor, insert_user};

    async fn setup(pool: &PgPool) -> (PgAlertRepository, Uuid, Uuid) {
        migrate_for_test(pool).await;
        let owner = insert_user(pool).await;
        let monitors = PgMonitorRepository::new(pool.clone());
        let machine = insert_machine(pool, owner).await;
        let monitor = insert_monitor(
            &monitors,
            owner,
            machine,
            "monitor",
            "https://example.test/?token=never-in-email",
            None,
        )
        .await;
        (PgAlertRepository::new(pool.clone()), owner, monitor.id)
    }

    async fn insert_alert(
        pool: &PgPool,
        owner: Uuid,
        monitor: Uuid,
        age_seconds: i32,
        retry_seconds: i32,
        attempts: i32,
        kind: &str,
    ) -> Uuid {
        let incident = Uuid::now_v7();
        sqlx::query!(
            "INSERT INTO incidents (id, monitor_id, started_at, ended_at, error_kind)
             VALUES ($1, $2, now() - interval '3 minutes',
                     CASE WHEN $3 = 'recovered' THEN now() ELSE NULL END, 'timeout')",
            incident,
            monitor,
            kind,
        )
        .execute(pool)
        .await
        .unwrap();
        let id = Uuid::now_v7();
        sqlx::query!(
            "INSERT INTO alerts (id, owner_id, incident_id, kind, attempts, created_at, next_attempt_at)
             VALUES ($1, $2, $3, $4, $5,
                     now() - make_interval(secs => $6::double precision),
                     now() + make_interval(secs => $7::double precision))",
            id,
            owner,
            incident,
            kind,
            attempts,
            age_seconds as f64,
            retry_seconds as f64,
        )
        .execute(pool)
        .await
        .unwrap();
        id
    }

    #[sqlx::test(migrations = false)]
    async fn waits_until_the_oldest_alert_is_60_seconds_old(pool: PgPool) {
        let (repository, owner, monitor) = setup(&pool).await;
        insert_alert(&pool, owner, monitor, 30, 30, 0, "down").await;
        assert!(repository.claim().await.unwrap().is_none());
    }

    #[sqlx::test(migrations = false)]
    async fn a_due_alert_claims_all_new_alerts_for_its_owner(pool: PgPool) {
        let (repository, owner, monitor) = setup(&pool).await;
        let old = insert_alert(&pool, owner, monitor, 61, -1, 0, "down").await;
        let new = insert_alert(&pool, owner, monitor, 5, 55, 0, "recovered").await;

        let batch = repository.claim().await.unwrap().unwrap();
        let email = sqlx::query_scalar!("SELECT email FROM users WHERE id = $1", owner)
            .fetch_one(&pool)
            .await
            .unwrap();
        assert!(batch.email == email, "batch owner email mismatch");
        assert_eq!(
            batch
                .alerts
                .iter()
                .map(|alert| alert.id)
                .collect::<Vec<_>>(),
            [old, new]
        );
    }

    #[sqlx::test(migrations = false)]
    async fn retry_waiting_alerts_are_not_claimed_with_new_alerts(pool: PgPool) {
        let (repository, owner, monitor) = setup(&pool).await;
        let retrying = insert_alert(&pool, owner, monitor, 61, -1, 0, "down").await;
        let first = repository.claim().await.unwrap().unwrap();
        assert_eq!(first.alerts[0].id, retrying);

        let new = insert_alert(&pool, owner, monitor, 61, -1, 0, "recovered").await;
        let second = repository.claim().await.unwrap().unwrap();
        assert_eq!(second.alerts.len(), 1);
        assert_eq!(second.alerts[0].id, new);
    }

    #[sqlx::test(migrations = false)]
    async fn retries_wait_two_four_eight_minutes_and_cap_at_sixty(pool: PgPool) {
        let (repository, owner, monitor) = setup(&pool).await;
        let id = insert_alert(&pool, owner, monitor, 61, -1, 0, "down").await;
        let expected = [2, 4, 8, 16, 32, 60, 60];

        for (attempt, minutes) in expected.into_iter().enumerate() {
            let batch = repository.claim().await.unwrap().unwrap();
            assert_eq!(batch.alerts[0].id, id);
            let stored = sqlx::query!(
                "SELECT attempts,
                        round(extract(epoch FROM next_attempt_at - clock_timestamp()) / 60)::int4 AS \"minutes!\"
                 FROM alerts WHERE id = $1",
                id,
            )
            .fetch_one(&pool)
            .await
            .unwrap();
            assert_eq!(stored.attempts, attempt as i32 + 1);
            assert_eq!(stored.minutes, minutes);
            sqlx::query!(
                "UPDATE alerts SET next_attempt_at = now() - interval '1 second' WHERE id = $1",
                id,
            )
            .execute(&pool)
            .await
            .unwrap();
        }
    }

    #[sqlx::test(migrations = false)]
    async fn deleted_owners_are_not_claimed(pool: PgPool) {
        let (repository, owner, monitor) = setup(&pool).await;
        insert_alert(&pool, owner, monitor, 61, -1, 0, "down").await;
        sqlx::query!("UPDATE users SET deleted_at = now() WHERE id = $1", owner)
            .execute(&pool)
            .await
            .unwrap();

        assert!(repository.claim().await.unwrap().is_none());
    }

    #[sqlx::test(migrations = false)]
    async fn expire_fails_old_alerts_even_for_deleted_owners(pool: PgPool) {
        let (repository, owner, monitor) = setup(&pool).await;
        let old = insert_alert(&pool, owner, monitor, 86_401, -1, 2, "down").await;
        let recent = insert_alert(&pool, owner, monitor, 86_399, -1, 2, "recovered").await;
        sqlx::query!("UPDATE users SET deleted_at = now() WHERE id = $1", owner)
            .execute(&pool)
            .await
            .unwrap();

        assert_eq!(repository.expire().await.unwrap(), 1);
        let rows = sqlx::query!("SELECT id, failed_at FROM alerts ORDER BY id")
            .fetch_all(&pool)
            .await
            .unwrap();
        assert_eq!(rows.len(), 2);
        assert!(
            rows.iter()
                .find(|row| row.id == old)
                .unwrap()
                .failed_at
                .is_some()
        );
        assert_eq!(
            rows.iter().find(|row| row.id == recent).unwrap().failed_at,
            None
        );
    }

    #[sqlx::test(migrations = false)]
    async fn mark_sent_removes_alerts_from_the_queue(pool: PgPool) {
        let (repository, owner, monitor) = setup(&pool).await;
        let down = insert_alert(&pool, owner, monitor, 61, -1, 0, "down").await;
        let incident = sqlx::query_scalar!("SELECT incident_id FROM alerts WHERE id = $1", down)
            .fetch_one(&pool)
            .await
            .unwrap();
        sqlx::query!(
            "UPDATE incidents SET ended_at = now() WHERE id = $1",
            incident
        )
        .execute(&pool)
        .await
        .unwrap();
        let recovered = Uuid::now_v7();
        sqlx::query!(
            "INSERT INTO alerts (id, owner_id, incident_id, kind, created_at, next_attempt_at)
             VALUES ($1, $2, $3, 'recovered', now() - interval '61 seconds', now() - interval '1 second')",
            recovered,
            owner,
            incident,
        )
        .execute(&pool)
        .await
        .unwrap();
        let batch = repository.claim().await.unwrap().unwrap();
        assert_eq!(batch.alerts.len(), 2);
        assert_eq!(batch.alerts[0].incident_id, batch.alerts[1].incident_id);
        let ids = batch
            .alerts
            .iter()
            .map(|alert| alert.id)
            .collect::<Vec<_>>();
        assert_eq!(ids, [down, recovered]);
        repository.mark_sent(&ids).await.unwrap();
        assert!(repository.claim().await.unwrap().is_none());
        let sent = sqlx::query_scalar!(
            "SELECT count(*) AS \"count!\" FROM alerts WHERE incident_id = $1 AND sent_at IS NOT NULL",
            incident,
        )
            .fetch_one(&pool)
            .await
            .unwrap();
        assert_eq!(sent, 2);
    }

    #[sqlx::test(migrations = false)]
    async fn concurrent_claimers_cannot_claim_the_same_owner(pool: PgPool) {
        let (repository, owner, monitor) = setup(&pool).await;
        let id = insert_alert(&pool, owner, monitor, 61, -1, 0, "down").await;
        let second_id = insert_alert(&pool, owner, monitor, 61, -1, 0, "recovered").await;
        let mut gate = pool.begin().await.unwrap();
        sqlx::query("LOCK TABLE alerts IN ACCESS EXCLUSIVE MODE")
            .execute(&mut *gate)
            .await
            .unwrap();

        let repository = Arc::new(repository);
        let first_repository = Arc::clone(&repository);
        let first = tokio::spawn(async move { first_repository.claim().await });
        tokio::time::timeout(StdDuration::from_secs(5), async {
            loop {
                let locks = sqlx::query_scalar!(
                    "SELECT count(*) AS \"count!\" FROM pg_locks
                     WHERE locktype = 'advisory' AND granted",
                )
                .fetch_one(&pool)
                .await
                .unwrap();
                if locks > 0 {
                    break;
                }
                tokio::time::sleep(StdDuration::from_millis(10)).await;
            }
        })
        .await
        .unwrap();

        let second = tokio::time::timeout(StdDuration::from_millis(250), repository.claim()).await;
        gate.commit().await.unwrap();
        let first = first.await.unwrap().unwrap().unwrap();
        assert!(
            matches!(second, Ok(Ok(None))),
            "second claim did not skip the locked owner"
        );
        assert_eq!(first.alerts.len(), 2);
        assert_eq!(first.alerts[0].id, id);
        assert_eq!(first.alerts[1].id, second_id);
    }
}
