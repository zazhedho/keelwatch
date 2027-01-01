use async_trait::async_trait;
use domain::monitor::{
    Change, CheckResult, DueCheck, MonitorError, Outcome, Progress, ScheduleRepository, State,
    advance,
};
use sqlx::PgPool;
use time::OffsetDateTime;
use uuid::Uuid;

use super::postgres::invalid_monitor_data;

pub(super) const CHECK_INTERVAL: f64 = 60.0;
pub(super) const CLOCK_MARGIN: f64 = 5.0;
pub(super) const MIN_CLAIM_SPACING: f64 = 10.0;

pub struct PgScheduleRepository {
    pool: PgPool,
}

impl PgScheduleRepository {
    pub fn new(pool: PgPool) -> Self {
        Self { pool }
    }
}

#[async_trait]
impl ScheduleRepository for PgScheduleRepository {
    async fn claim(&self, limit: i64) -> Result<Vec<DueCheck>, MonitorError> {
        sqlx::query!(
            "WITH due AS MATERIALIZED (
                 SELECT monitors.id FROM monitors
                 JOIN users ON users.id = monitors.owner_id
                 WHERE monitors.next_check_at <= now() AND NOT monitors.paused
                   AND users.deleted_at IS NULL
                 ORDER BY monitors.next_check_at
                 LIMIT $1 FOR UPDATE OF monitors SKIP LOCKED
             ), ahead AS (
                 SELECT monitors.id FROM monitors
                 JOIN users ON users.id = monitors.owner_id
                 WHERE monitors.next_check_at > now() + make_interval(secs => $3)
                   AND NOT monitors.paused AND users.deleted_at IS NULL
                 ORDER BY monitors.next_check_at
                 LIMIT ($1 - (SELECT count(*) FROM due)) FOR UPDATE OF monitors SKIP LOCKED
             ), claimed AS MATERIALIZED (
                 SELECT id, clock_timestamp() AS claimed_at
                 FROM (SELECT id FROM due UNION ALL SELECT id FROM ahead) AS locked
             )
             UPDATE monitors SET next_check_at = claimed.claimed_at + make_interval(secs => $2),
                 last_claimed_at = claimed.claimed_at,
                 revision = revision + (next_check_at > claimed.claimed_at + make_interval(secs => $3))::int
             FROM claimed
             WHERE monitors.id = claimed.id
               AND (next_check_at <= claimed.claimed_at
                    OR next_check_at > claimed.claimed_at + make_interval(secs => $3))
             RETURNING monitors.id, revision, url, expected_status, last_claimed_at AS \"claimed_at!\"",
            limit,
            CHECK_INTERVAL,
            CHECK_INTERVAL + CLOCK_MARGIN,
        )
        .fetch_all(&self.pool)
        .await
        .map_err(schedule_error)?
        .into_iter()
        .map(|row| {
            Ok(DueCheck {
                monitor_id: row.id,
                revision: row.revision,
                claimed_at: row.claimed_at,
                url: row.url,
                expected_status: row
                    .expected_status
                    .map(u16::try_from)
                    .transpose()
                    .map_err(|_| invalid_monitor_data())?,
            })
        })
        .collect()
    }

    async fn record(
        &self,
        due: &DueCheck,
        checked_at: OffsetDateTime,
        result: &CheckResult,
    ) -> Result<bool, MonitorError> {
        let mut transaction = self.pool.begin().await.map_err(schedule_error)?;
        let current = sqlx::query!(
            "SELECT owner_id, state, consecutive_failures, first_failure_at, last_checked_at
             FROM monitors
             WHERE id = $1 AND revision = $2 AND NOT paused
               AND $3 <= now() + interval '1 minute'
               AND (last_checked_at IS NULL OR last_checked_at < $3
                    OR last_checked_at > now() + interval '1 minute')
             FOR UPDATE",
            due.monitor_id,
            due.revision,
            checked_at,
        )
        .fetch_optional(&mut *transaction)
        .await
        .map_err(schedule_error)?;
        let Some(current) = current else {
            return Ok(false);
        };
        let (progress, change) = advance(
            &Progress {
                state: State::parse(&current.state).ok_or_else(invalid_monitor_data)?,
                consecutive_failures: current.consecutive_failures,
                first_failure_at: current.first_failure_at,
            },
            result.outcome,
            checked_at,
            current.last_checked_at,
        );
        let (outcome, error_kind) = match result.outcome {
            Outcome::Up => ("up", None),
            Outcome::Down(error) => ("down", Some(error.as_str())),
            Outcome::Unknown => ("unknown", None),
        };
        let status_code = result
            .status_code
            .map(i16::try_from)
            .transpose()
            .map_err(|_| invalid_monitor_data())?;

        sqlx::query!(
            "INSERT INTO checks (monitor_id, checked_at, outcome, status_code, latency_ms, error_kind)
             VALUES ($1, $2, $3, $4, $5, $6)",
            due.monitor_id,
            checked_at,
            outcome,
            status_code,
            result.latency_ms,
            error_kind,
        )
        .execute(&mut *transaction)
        .await
        .map_err(schedule_error)?;
        sqlx::query!(
            "UPDATE monitors SET state = $2, consecutive_failures = $3, first_failure_at = $4,
                     last_checked_at = $5, last_latency_ms = $6
             WHERE id = $1",
            due.monitor_id,
            progress.state.as_str(),
            progress.consecutive_failures,
            progress.first_failure_at,
            checked_at,
            result.latency_ms,
        )
        .execute(&mut *transaction)
        .await
        .map_err(schedule_error)?;

        let alert = match change {
            Change::None => None,
            Change::Opened { started_at, error } => {
                let id = sqlx::query_scalar!(
                    "INSERT INTO incidents (id, monitor_id, started_at, error_kind, status_code)
                     VALUES ($1, $2, $3, $4, $5) RETURNING id",
                    Uuid::now_v7(),
                    due.monitor_id,
                    started_at,
                    error.as_str(),
                    status_code,
                )
                .fetch_one(&mut *transaction)
                .await
                .map_err(schedule_error)?;
                Some((id, "down"))
            }
            Change::Recovered => {
                let id = sqlx::query_scalar!(
                    "UPDATE incidents SET ended_at = greatest(started_at, $2)
                     WHERE monitor_id = $1 AND ended_at IS NULL RETURNING id",
                    due.monitor_id,
                    checked_at,
                )
                .fetch_one(&mut *transaction)
                .await
                .map_err(schedule_error)?;
                Some((id, "recovered"))
            }
        };
        if let Some((incident_id, kind)) = alert {
            sqlx::query!(
                "INSERT INTO alerts (id, owner_id, incident_id, kind) VALUES ($1, $2, $3, $4)",
                Uuid::now_v7(),
                current.owner_id,
                incident_id,
                kind,
            )
            .execute(&mut *transaction)
            .await
            .map_err(schedule_error)?;
        }
        transaction.commit().await.map_err(schedule_error)?;
        Ok(true)
    }

    async fn prune(&self, limit: i64) -> Result<u64, MonitorError> {
        let deleted = sqlx::query!(
            "DELETE FROM checks WHERE (monitor_id, checked_at) IN (
                 SELECT monitor_id, checked_at FROM checks
                 WHERE checked_at < now() - interval '30 days'
                 ORDER BY checked_at LIMIT $1 FOR UPDATE SKIP LOCKED
             )",
            limit,
        )
        .execute(&self.pool)
        .await
        .map_err(schedule_error)?;
        Ok(deleted.rows_affected())
    }
}

fn schedule_error(error: sqlx::Error) -> MonitorError {
    // PostgreSQL error details can include the monitor row and its URL.
    let message = match error.as_database_error().and_then(|error| error.code()) {
        Some(code) => format!("monitor scheduling query failed (SQLSTATE {code})"),
        None => "monitor scheduling query failed".to_owned(),
    };
    MonitorError::Repository(std::io::Error::other(message).into())
}

#[cfg(test)]
mod tests;
