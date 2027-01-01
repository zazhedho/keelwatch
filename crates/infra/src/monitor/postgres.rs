use async_trait::async_trait;
use domain::monitor::{
    Check, CheckResult, ErrorKind, HISTORY_HOURS, HistoryHour, Incident, Latency, LatencyPoint,
    Monitor, MonitorError, MonitorQuery, MonitorRepository, Outcome, State, Uptime, ValidMonitor,
    ValidMonitorUpdate,
};
use domain::shared::{Page, PageRequest};
use sqlx::{PgConnection, PgPool};
use time::OffsetDateTime;
use uuid::Uuid;

use super::schedule::{CLOCK_MARGIN, MIN_CLAIM_SPACING};

pub struct PgMonitorRepository {
    pool: PgPool,
}

impl PgMonitorRepository {
    pub fn new(pool: PgPool) -> Self {
        Self { pool }
    }

    async fn find_on(
        connection: &mut PgConnection,
        owner: Uuid,
        id: Uuid,
    ) -> Result<(Monitor, Uptime), MonitorError> {
        sqlx::query_as!(
            MonitorRow,
            r#"SELECT monitor.id AS "id?", monitor.machine_id AS "machine_id?",
                      monitor.name AS "name?", monitor.url AS "url?", monitor.expected_status,
                      monitor.paused AS "paused?", monitor.state AS "state?",
                      incident.started_at AS "down_since?",
                      incident.error_kind AS "down_error_kind?",
                      incident.status_code AS "down_status_code?",
                      monitor.last_checked_at, monitor.last_latency_ms,
                      uptime.uptime_24h, uptime.history_down, uptime.history_up, uptime.history_unknown,
                      uptime.uptime_week, uptime.uptime_month,
                      monitor.created_at AS "created_at?", monitor.updated_at AS "updated_at?",
                      now() AS "observed_at!", 1::bigint AS "total!"
               FROM monitors AS monitor
               LEFT JOIN incidents AS incident ON incident.monitor_id = monitor.id AND incident.ended_at IS NULL
               JOIN LATERAL (
                   SELECT
                       (100.0 * count(*) FILTER (
                           WHERE outcome = 'up' AND checked_at >= now() - interval '24 hours'
                       ) / NULLIF(count(*) FILTER (
                           WHERE outcome IN ('up', 'down') AND checked_at >= now() - interval '24 hours'
                        ), 0))::double precision AS uptime_24h,
                       (100.0 * count(*) FILTER (
                           WHERE outcome = 'up' AND checked_at >= now() - interval '7 days'
                       ) / NULLIF(count(*) FILTER (
                           WHERE outcome IN ('up', 'down') AND checked_at >= now() - interval '7 days'
                       ), 0))::double precision AS uptime_week,
                       (100.0 * count(*) FILTER (WHERE outcome = 'up') /
                           NULLIF(count(*) FILTER (WHERE outcome IN ('up', 'down')), 0)
                       )::double precision AS uptime_month,
                       bit_or(hour_bit) FILTER (WHERE outcome = 'down') AS history_down,
                       bit_or(hour_bit) FILTER (WHERE outcome = 'up') AS history_up,
                       bit_or(hour_bit) FILTER (WHERE outcome = 'unknown') AS history_unknown
                   FROM (
                       SELECT checked_at, outcome,
                              CASE WHEN checked_at >= now() - interval '24 hours'
                                   THEN 1 << greatest(0, ceil(date_part('epoch', now() - checked_at) / 3600)::int - 1)
                              END AS hour_bit
                       FROM checks
                       WHERE monitor_id = monitor.id
                         AND checked_at >= now() - interval '30 days'
                         AND checked_at <= now()
                   ) AS recent
               ) AS uptime ON true
               WHERE monitor.owner_id = $1 AND monitor.id = $2"#,
            owner,
            id,
        )
        .fetch_one(&mut *connection)
        .await
        .map_err(monitor_error)?
        .into_parts()
    }
}

struct MonitorRow {
    id: Option<Uuid>,
    machine_id: Option<Uuid>,
    name: Option<String>,
    url: Option<String>,
    expected_status: Option<i16>,
    paused: Option<bool>,
    state: Option<String>,
    down_since: Option<OffsetDateTime>,
    down_error_kind: Option<String>,
    down_status_code: Option<i16>,
    history_down: Option<i32>,
    history_up: Option<i32>,
    history_unknown: Option<i32>,
    total: i64,
    last_checked_at: Option<OffsetDateTime>,
    observed_at: OffsetDateTime,
    last_latency_ms: Option<i32>,
    uptime_24h: Option<f64>,
    uptime_week: Option<f64>,
    uptime_month: Option<f64>,
    created_at: Option<OffsetDateTime>,
    updated_at: Option<OffsetDateTime>,
}

impl MonitorRow {
    fn into_parts(self) -> Result<(Monitor, Uptime), MonitorError> {
        let state = self
            .state
            .as_deref()
            .and_then(State::parse)
            .ok_or_else(invalid_monitor_data)?;
        let expected_status = self
            .expected_status
            .map(u16::try_from)
            .transpose()
            .map_err(|_| invalid_monitor_data())?;
        let history = std::array::from_fn(|index| {
            // PostgreSQL sets bit zero for the newest hour.
            let bit = 1 << (HISTORY_HOURS - 1 - index);
            if self.history_down.unwrap_or_default() & bit != 0 {
                HistoryHour::Down
            } else if self.history_up.unwrap_or_default() & bit != 0 {
                HistoryHour::Up
            } else if self.history_unknown.unwrap_or_default() & bit != 0 {
                HistoryHour::Unknown
            } else {
                HistoryHour::None
            }
        });
        let monitor = Monitor {
            id: self.id.ok_or_else(invalid_monitor_data)?,
            machine_id: self.machine_id.ok_or_else(invalid_monitor_data)?,
            name: self.name.ok_or_else(invalid_monitor_data)?,
            url: self.url.ok_or_else(invalid_monitor_data)?,
            expected_status,
            paused: self.paused.ok_or_else(invalid_monitor_data)?,
            state,
            down_since: self.down_since,
            down_error_kind: self
                .down_error_kind
                .as_deref()
                .map(|kind| parse_error_kind(Some(kind)))
                .transpose()?,
            down_status_code: self
                .down_status_code
                .map(u16::try_from)
                .transpose()
                .map_err(|_| invalid_monitor_data())?,
            history,
            last_checked_at: self.last_checked_at,
            observed_at: self.observed_at,
            last_latency_ms: self.last_latency_ms,
            uptime_24h: self.uptime_24h,
            created_at: self.created_at.ok_or_else(invalid_monitor_data)?,
            updated_at: self.updated_at.ok_or_else(invalid_monitor_data)?,
        };
        Ok((
            monitor,
            Uptime {
                day: self.uptime_24h,
                week: self.uptime_week,
                month: self.uptime_month,
            },
        ))
    }
}

#[async_trait]
impl MonitorRepository for PgMonitorRepository {
    async fn insert(
        &self,
        owner: Uuid,
        id: Uuid,
        monitor: &ValidMonitor,
    ) -> Result<Monitor, MonitorError> {
        let mut transaction = self.pool.begin().await.map_err(monitor_error)?;
        let active_owner = sqlx::query_scalar!(
            "SELECT id FROM users WHERE id = $1 AND deleted_at IS NULL FOR NO KEY UPDATE",
            owner,
        )
        .fetch_optional(&mut *transaction)
        .await
        .map_err(monitor_error)?;
        if active_owner.is_none() {
            return Err(MonitorError::NotFound);
        }
        let machine_exists = sqlx::query_scalar!(
            "SELECT id FROM machines WHERE id = $1 AND owner_id = $2",
            monitor.machine_id(),
            owner,
        )
        .fetch_optional(&mut *transaction)
        .await
        .map_err(monitor_error)?;
        if machine_exists.is_none() {
            return Err(MonitorError::MachineNotFound);
        }
        let count = sqlx::query_scalar!(
            r#"SELECT count(*) AS "count!" FROM monitors WHERE owner_id = $1"#,
            owner,
        )
        .fetch_one(&mut *transaction)
        .await
        .map_err(monitor_error)?;
        if count >= domain::monitor::MAX_MONITORS {
            return Err(MonitorError::LimitReached);
        }
        sqlx::query!(
            "INSERT INTO monitors (id, owner_id, machine_id, name, url, expected_status)
             VALUES ($1, $2, $3, $4, $5, $6)",
            id,
            owner,
            monitor.machine_id(),
            monitor.name(),
            monitor.url(),
            monitor
                .expected_status()
                .map(i16::try_from)
                .transpose()
                .map_err(|_| invalid_monitor_data())?,
        )
        .execute(&mut *transaction)
        .await
        .map_err(monitor_error)?;
        let (created, _) = Self::find_on(&mut transaction, owner, id).await?;
        transaction.commit().await.map_err(monitor_error)?;
        Ok(created)
    }

    async fn find(&self, owner: Uuid, id: Uuid) -> Result<(Monitor, Uptime), MonitorError> {
        let mut connection = self.pool.acquire().await.map_err(monitor_error)?;
        Self::find_on(&mut connection, owner, id).await
    }

    async fn list(&self, owner: Uuid, query: MonitorQuery) -> Result<Page<Monitor>, MonitorError> {
        let machine_id = query.machine_id;
        let state = query.state.map(State::as_str);
        let rows = sqlx::query_as!(
            MonitorRow,
            r#"WITH filtered AS MATERIALIZED (
                   SELECT monitor.*,
                          CASE
                              WHEN monitor.paused THEN 3
                              WHEN monitor.state = 'down' THEN 0
                              WHEN monitor.state = 'pending' THEN 1
                              ELSE 2
                          END AS state_order
                   FROM monitors AS monitor
                   WHERE monitor.owner_id = $1
                     AND ($2::uuid IS NULL OR monitor.machine_id = $2)
                     AND ($3::text IS NULL OR monitor.state = $3)
               ), page AS MATERIALIZED (
                   SELECT * FROM filtered
                   ORDER BY state_order, name, id
                   LIMIT $4 OFFSET $5
               )
               SELECT monitor.id AS "id?", monitor.machine_id AS "machine_id?",
                      monitor.name AS "name?", monitor.url AS "url?", monitor.expected_status,
                      monitor.paused AS "paused?", monitor.state AS "state?",
                      incident.started_at AS "down_since?",
                      incident.error_kind AS "down_error_kind?",
                      incident.status_code AS "down_status_code?",
                      monitor.last_checked_at, monitor.last_latency_ms,
                      uptime.uptime_24h, uptime.history_down, uptime.history_up, uptime.history_unknown,
                      NULL::double precision AS uptime_week,
                      NULL::double precision AS uptime_month,
                      monitor.created_at AS "created_at?", monitor.updated_at AS "updated_at?",
                      now() AS "observed_at!", totals.total AS "total!"
               FROM (SELECT count(*) AS total FROM filtered) AS totals
               LEFT JOIN page AS monitor ON true
               LEFT JOIN incidents AS incident ON incident.monitor_id = monitor.id AND incident.ended_at IS NULL
               JOIN LATERAL (
                   SELECT
                       (100.0 * count(*) FILTER (WHERE outcome = 'up') /
                           NULLIF(count(*) FILTER (WHERE outcome IN ('up', 'down')), 0)
                       )::double precision AS uptime_24h,
                       bit_or(hour_bit) FILTER (WHERE outcome = 'down') AS history_down,
                       bit_or(hour_bit) FILTER (WHERE outcome = 'up') AS history_up,
                       bit_or(hour_bit) FILTER (WHERE outcome = 'unknown') AS history_unknown
                   FROM (
                       SELECT outcome,
                              1 << greatest(0, ceil(date_part('epoch', now() - checked_at) / 3600)::int - 1) AS hour_bit
                       FROM checks
                       WHERE monitor_id = monitor.id
                         AND checked_at >= now() - interval '24 hours'
                         AND checked_at <= now()
                   ) AS recent
               ) AS uptime ON true
               ORDER BY monitor.state_order, monitor.name, monitor.id"#,
            owner,
            machine_id,
            state,
            query.page.limit(),
            query.page.offset(),
        )
        .fetch_all(&self.pool)
        .await
        .map_err(monitor_error)?;
        let total = rows.first().map_or(0, |row| row.total);
        let items = rows
            .into_iter()
            .filter(|row| row.id.is_some())
            .map(|row| row.into_parts().map(|(monitor, _)| monitor))
            .collect::<Result<Vec<_>, _>>()?;
        Ok(Page {
            items,
            total,
            request: query.page,
        })
    }

    async fn update(
        &self,
        owner: Uuid,
        id: Uuid,
        input: &ValidMonitorUpdate,
    ) -> Result<Monitor, MonitorError> {
        let mut transaction = self.pool.begin().await.map_err(monitor_error)?;
        let current = sqlx::query!(
            "SELECT url, expected_status, state FROM monitors
             WHERE owner_id = $1 AND id = $2 FOR UPDATE",
            owner,
            id,
        )
        .fetch_optional(&mut *transaction)
        .await
        .map_err(monitor_error)?
        .ok_or(MonitorError::NotFound)?;
        let expected_status = input
            .expected_status()
            .map(i16::try_from)
            .transpose()
            .map_err(|_| invalid_monitor_data())?;
        let changed = current.url != input.url() || current.expected_status != expected_status;
        if changed {
            sqlx::query!(
                "UPDATE monitors
                 SET name = $3, url = $4, expected_status = $5, revision = revision + 1,
                     state = 'pending', consecutive_failures = 0, first_failure_at = NULL,
                     next_check_at = greatest(statement_timestamp(), CASE
                         WHEN last_claimed_at <= statement_timestamp() + make_interval(secs => $6)
                         THEN last_claimed_at + make_interval(secs => $7)
                     END), updated_at = now()
                 WHERE owner_id = $1 AND id = $2",
                owner,
                id,
                input.name(),
                input.url(),
                expected_status,
                CLOCK_MARGIN,
                MIN_CLAIM_SPACING,
            )
            .execute(&mut *transaction)
            .await
            .map_err(monitor_error)?;
            if current.state == "down" {
                sqlx::query!(
                    "UPDATE incidents SET ended_at = greatest(started_at, now())
                     WHERE monitor_id = $2 AND ended_at IS NULL
                       AND EXISTS (SELECT 1 FROM monitors WHERE id = $2 AND owner_id = $1)",
                    owner,
                    id,
                )
                .execute(&mut *transaction)
                .await
                .map_err(monitor_error)?;
            }
        } else {
            sqlx::query!(
                "UPDATE monitors SET name = $3, updated_at = now()
                 WHERE owner_id = $1 AND id = $2",
                owner,
                id,
                input.name(),
            )
            .execute(&mut *transaction)
            .await
            .map_err(monitor_error)?;
        }
        let (updated, _) = Self::find_on(&mut transaction, owner, id).await?;
        transaction.commit().await.map_err(monitor_error)?;
        Ok(updated)
    }

    async fn delete(&self, owner: Uuid, id: Uuid) -> Result<(), MonitorError> {
        let result = sqlx::query!(
            "DELETE FROM monitors WHERE owner_id = $1 AND id = $2",
            owner,
            id,
        )
        .execute(&self.pool)
        .await
        .map_err(monitor_error)?;
        if result.rows_affected() == 0 {
            return Err(MonitorError::NotFound);
        }
        Ok(())
    }

    async fn pause(&self, owner: Uuid, id: Uuid) -> Result<Monitor, MonitorError> {
        let mut transaction = self.pool.begin().await.map_err(monitor_error)?;
        let current = sqlx::query!(
            "SELECT paused, state FROM monitors WHERE owner_id = $1 AND id = $2 FOR UPDATE",
            owner,
            id,
        )
        .fetch_optional(&mut *transaction)
        .await
        .map_err(monitor_error)?
        .ok_or(MonitorError::NotFound)?;
        if !current.paused {
            sqlx::query!(
                "UPDATE monitors
                 SET paused = true, revision = revision + 1,
                     state = CASE WHEN state = 'down' THEN 'pending' ELSE state END,
                     consecutive_failures = 0, first_failure_at = NULL,
                     updated_at = now()
                 WHERE owner_id = $1 AND id = $2",
                owner,
                id,
            )
            .execute(&mut *transaction)
            .await
            .map_err(monitor_error)?;
            if current.state == "down" {
                sqlx::query!(
                    "UPDATE incidents SET ended_at = greatest(started_at, now())
                     WHERE monitor_id = $2 AND ended_at IS NULL
                       AND EXISTS (SELECT 1 FROM monitors WHERE id = $2 AND owner_id = $1)",
                    owner,
                    id,
                )
                .execute(&mut *transaction)
                .await
                .map_err(monitor_error)?;
            }
        }
        let (paused, _) = Self::find_on(&mut transaction, owner, id).await?;
        transaction.commit().await.map_err(monitor_error)?;
        Ok(paused)
    }

    async fn resume(&self, owner: Uuid, id: Uuid) -> Result<Monitor, MonitorError> {
        let mut transaction = self.pool.begin().await.map_err(monitor_error)?;
        let paused = sqlx::query_scalar!(
            "SELECT paused FROM monitors WHERE owner_id = $1 AND id = $2 FOR UPDATE",
            owner,
            id,
        )
        .fetch_optional(&mut *transaction)
        .await
        .map_err(monitor_error)?
        .ok_or(MonitorError::NotFound)?;
        if paused {
            sqlx::query!(
                "UPDATE monitors
                 SET paused = false, revision = revision + 1,
                     next_check_at = greatest(statement_timestamp(), CASE
                         WHEN last_claimed_at <= statement_timestamp() + make_interval(secs => $3)
                         THEN last_claimed_at + make_interval(secs => $4)
                     END), updated_at = now()
                 WHERE owner_id = $1 AND id = $2",
                owner,
                id,
                CLOCK_MARGIN,
                MIN_CLAIM_SPACING,
            )
            .execute(&mut *transaction)
            .await
            .map_err(monitor_error)?;
        }
        let (resumed, _) = Self::find_on(&mut transaction, owner, id).await?;
        transaction.commit().await.map_err(monitor_error)?;
        Ok(resumed)
    }

    async fn checks(
        &self,
        owner: Uuid,
        id: Uuid,
        page: PageRequest,
    ) -> Result<Page<Check>, MonitorError> {
        self.ensure_owned(owner, id).await?;
        let items = sqlx::query!(
            "SELECT check_row.checked_at, check_row.outcome, check_row.status_code,
                    check_row.latency_ms, check_row.error_kind
             FROM checks AS check_row
             JOIN monitors AS monitor ON monitor.id = check_row.monitor_id
             WHERE monitor.owner_id = $1 AND monitor.id = $2
             ORDER BY check_row.checked_at DESC
             LIMIT $3 OFFSET $4",
            owner,
            id,
            page.limit(),
            page.offset(),
        )
        .fetch_all(&self.pool)
        .await
        .map_err(monitor_error)?
        .into_iter()
        .map(|row| {
            let outcome = match row.outcome.as_str() {
                "up" => Outcome::Up,
                "unknown" => Outcome::Unknown,
                "down" => Outcome::Down(parse_error_kind(row.error_kind.as_deref())?),
                _ => return Err(invalid_monitor_data()),
            };
            Ok(Check {
                checked_at: row.checked_at,
                result: CheckResult {
                    outcome,
                    status_code: row
                        .status_code
                        .map(u16::try_from)
                        .transpose()
                        .map_err(|_| invalid_monitor_data())?,
                    latency_ms: row.latency_ms,
                },
            })
        })
        .collect::<Result<Vec<_>, MonitorError>>()?;
        let total = sqlx::query_scalar!(
            r#"SELECT count(*) AS "count!" FROM checks AS check_row
               JOIN monitors AS monitor ON monitor.id = check_row.monitor_id
               WHERE monitor.owner_id = $1 AND monitor.id = $2"#,
            owner,
            id,
        )
        .fetch_one(&self.pool)
        .await
        .map_err(monitor_error)?;
        Ok(Page {
            items,
            total,
            request: page,
        })
    }

    async fn latency(&self, owner: Uuid, id: Uuid) -> Result<Latency, MonitorError> {
        let rows = sqlx::query!(
            r#"SELECT now() AS "observed_at!", bucket.started_at AS "started_at!",
                      summary.latency_ms AS "latency_ms?", coalesce(summary.down, false) AS "down!"
               FROM monitors AS monitor
               CROSS JOIN generate_series(
                   now() - interval '24 hours', now() - interval '15 minutes', interval '15 minutes'
               ) AS bucket(started_at)
               LEFT JOIN LATERAL (
                   SELECT date_bin(interval '15 minutes',
                                   least(checked_at, now() - interval '1 microsecond'),
                                   now()) AS started_at,
                          round(avg(latency_ms) FILTER (WHERE outcome = 'up'))::integer AS latency_ms,
                          bool_or(outcome = 'down') AS down
                   FROM checks
                   WHERE monitor_id = monitor.id
                     AND checked_at >= now() - interval '24 hours'
                     AND checked_at <= now()
                   GROUP BY 1
               ) AS summary ON summary.started_at = bucket.started_at
               WHERE monitor.owner_id = $1 AND monitor.id = $2
               ORDER BY bucket.started_at"#,
            owner,
            id,
        )
        .fetch_all(&self.pool)
        .await
        .map_err(monitor_error)?;
        let observed_at = rows.first().ok_or(MonitorError::NotFound)?.observed_at;
        let points = rows
            .into_iter()
            .map(|row| LatencyPoint {
                started_at: row.started_at,
                latency_ms: row.latency_ms,
                down: row.down,
            })
            .collect();
        Ok(Latency {
            observed_at,
            points,
        })
    }

    async fn incidents(
        &self,
        owner: Uuid,
        id: Uuid,
        page: PageRequest,
    ) -> Result<Page<Incident>, MonitorError> {
        self.ensure_owned(owner, id).await?;
        let items = sqlx::query!(
            "SELECT incident.id, incident.started_at, incident.ended_at,
                    incident.error_kind, incident.status_code
             FROM incidents AS incident
             JOIN monitors AS monitor ON monitor.id = incident.monitor_id
             WHERE monitor.owner_id = $1 AND monitor.id = $2
             ORDER BY incident.started_at DESC, incident.id DESC
             LIMIT $3 OFFSET $4",
            owner,
            id,
            page.limit(),
            page.offset(),
        )
        .fetch_all(&self.pool)
        .await
        .map_err(monitor_error)?
        .into_iter()
        .map(|row| {
            Ok(Incident {
                id: row.id,
                started_at: row.started_at,
                ended_at: row.ended_at,
                error_kind: parse_error_kind(Some(&row.error_kind))?,
                status_code: row
                    .status_code
                    .map(u16::try_from)
                    .transpose()
                    .map_err(|_| invalid_monitor_data())?,
            })
        })
        .collect::<Result<Vec<_>, MonitorError>>()?;
        let total = sqlx::query_scalar!(
            r#"SELECT count(*) AS "count!" FROM incidents AS incident
               JOIN monitors AS monitor ON monitor.id = incident.monitor_id
               WHERE monitor.owner_id = $1 AND monitor.id = $2"#,
            owner,
            id,
        )
        .fetch_one(&self.pool)
        .await
        .map_err(monitor_error)?;
        Ok(Page {
            items,
            total,
            request: page,
        })
    }
}

impl PgMonitorRepository {
    async fn ensure_owned(&self, owner: Uuid, id: Uuid) -> Result<(), MonitorError> {
        let found = sqlx::query_scalar!(
            "SELECT id FROM monitors WHERE owner_id = $1 AND id = $2",
            owner,
            id,
        )
        .fetch_optional(&self.pool)
        .await
        .map_err(monitor_error)?;
        if found.is_none() {
            return Err(MonitorError::NotFound);
        }
        Ok(())
    }
}

fn parse_error_kind(value: Option<&str>) -> Result<ErrorKind, MonitorError> {
    match value {
        Some("dns") => Ok(ErrorKind::Dns),
        Some("connect") => Ok(ErrorKind::Connect),
        Some("tls") => Ok(ErrorKind::Tls),
        Some("timeout") => Ok(ErrorKind::Timeout),
        Some("status") => Ok(ErrorKind::Status),
        Some("blocked_address") => Ok(ErrorKind::BlockedAddress),
        _ => Err(invalid_monitor_data()),
    }
}

pub(super) fn invalid_monitor_data() -> MonitorError {
    MonitorError::Repository(std::io::Error::other("invalid monitor data").into())
}

fn monitor_error(error: sqlx::Error) -> MonitorError {
    match error {
        sqlx::Error::RowNotFound => MonitorError::NotFound,
        sqlx::Error::Database(database)
            if database.constraint() == Some("monitors_machine_owner_fkey") =>
        {
            MonitorError::MachineNotFound
        }
        _ => MonitorError::Repository(Box::new(error)),
    }
}

#[cfg(test)]
pub(super) mod tests {
    use std::sync::Arc;

    use domain::monitor::{
        ErrorKind, HistoryHour, Incident, MonitorError, MonitorInput, MonitorRepository,
        MonitorUpdateInput, Outcome, State,
    };
    use domain::shared::PageRequest;
    use sqlx::PgPool;
    use time::{Duration, OffsetDateTime};
    use uuid::Uuid;

    use super::PgMonitorRepository;
    use crate::database::migrate_for_test;

    fn valid(
        machine_id: Uuid,
        name: &str,
        url: &str,
        expected_status: Option<u16>,
    ) -> domain::monitor::ValidMonitor {
        MonitorInput {
            machine_id,
            name: name.to_owned(),
            url: url.to_owned(),
            expected_status,
        }
        .validate()
        .unwrap()
    }

    pub(in crate::monitor) fn valid_update(
        name: &str,
        url: &str,
        expected_status: Option<u16>,
    ) -> domain::monitor::ValidMonitorUpdate {
        MonitorUpdateInput {
            name: name.to_owned(),
            url: url.to_owned(),
            expected_status,
        }
        .validate()
        .unwrap()
    }

    pub(in crate::monitor) async fn insert_user(pool: &PgPool) -> Uuid {
        let id = Uuid::now_v7();
        let email = format!("{}@example.test", Uuid::new_v4());
        sqlx::query!(
            "INSERT INTO users (id, name, email, password_hash, role_id)
             VALUES ($1, 'Test User', $2, 'not-used', $3)",
            id,
            email,
            authkit::role::USER,
        )
        .execute(pool)
        .await
        .unwrap();
        id
    }

    pub(in crate::monitor) async fn insert_machine(pool: &PgPool, owner: Uuid) -> Uuid {
        let id = Uuid::now_v7();
        sqlx::query!(
            "INSERT INTO machines (id, owner_id, name, note)
             VALUES ($1, $2, 'machine', '')",
            id,
            owner,
        )
        .execute(pool)
        .await
        .unwrap();
        id
    }

    pub(in crate::monitor) async fn insert_monitor(
        repository: &PgMonitorRepository,
        owner: Uuid,
        machine_id: Uuid,
        name: &str,
        url: &str,
        expected_status: Option<u16>,
    ) -> domain::monitor::Monitor {
        repository
            .insert(
                owner,
                Uuid::now_v7(),
                &valid(machine_id, name, url, expected_status),
            )
            .await
            .unwrap()
    }

    pub(in crate::monitor) fn postgres_timestamp() -> OffsetDateTime {
        let now = OffsetDateTime::now_utc();
        now.replace_nanosecond(now.nanosecond() / 1_000 * 1_000)
            .unwrap()
    }

    async fn set_state(pool: &PgPool, id: Uuid, state: &str, paused: bool) {
        sqlx::query!(
            "UPDATE monitors
             SET state = $2, paused = $3, consecutive_failures = 2,
                 first_failure_at = now() - interval '60 seconds'
             WHERE id = $1",
            id,
            state,
            paused,
        )
        .execute(pool)
        .await
        .unwrap();
    }

    #[sqlx::test(migrations = false)]
    async fn history_uses_hour_boundaries_and_the_open_incident(pool: PgPool) {
        migrate_for_test(&pool).await;
        let owner = insert_user(&pool).await;
        let other = insert_user(&pool).await;
        let machine = insert_machine(&pool, owner).await;
        let repo = PgMonitorRepository::new(pool.clone());
        let monitor = insert_monitor(
            &repo,
            owner,
            machine,
            "monitor",
            "https://example.test/",
            None,
        )
        .await;

        let mut transaction = pool.begin().await.unwrap();
        sqlx::query(
            "INSERT INTO checks (monitor_id, checked_at, outcome)
             SELECT $1, now() + age, outcome FROM (VALUES
                 (interval '-24 hours -1 microsecond', 'down'),
                 (interval '-24 hours', 'unknown'),
                 (interval '-23 hours', 'down'),
                 (interval '-23 hours +1 minute', 'up'),
                 (interval '-23 hours +2 minutes', 'unknown'),
                 (interval '-22 hours', 'unknown'),
                 (interval '-22 hours +1 minute', 'up'),
                 (interval '-90 minutes', 'unknown'),
                 (interval '-30 minutes', 'up'),
                 (interval '0', 'up'),
                 (interval '1 minute', 'down')
             ) AS sample(age, outcome)",
        )
        .bind(monitor.id)
        .execute(&mut *transaction)
        .await
        .unwrap();
        sqlx::query(
            "INSERT INTO incidents (id, monitor_id, started_at, ended_at, error_kind, status_code)
             VALUES ($1, $3, now() - interval '1 day', now() - interval '12 hours', 'connect', NULL),
                    ($2, $3, now() - interval '23 hours', NULL, 'status', 503)",
        )
        .bind(Uuid::new_v4())
        .bind(Uuid::new_v4())
        .bind(monitor.id)
        .execute(&mut *transaction)
        .await
        .unwrap();
        let (detail, _) = PgMonitorRepository::find_on(&mut transaction, owner, monitor.id)
            .await
            .unwrap();
        assert_eq!(
            detail.history[..4],
            [
                HistoryHour::Unknown,
                HistoryHour::Down,
                HistoryHour::Up,
                HistoryHour::None
            ]
        );
        assert_eq!(
            detail.history[22..],
            [HistoryHour::Unknown, HistoryHour::Up]
        );
        assert_eq!(detail.down_error_kind, Some(ErrorKind::Status));
        assert_eq!(detail.down_status_code, Some(503));
        transaction.commit().await.unwrap();

        let mut query = domain::monitor::MonitorQuery {
            page: PageRequest::new(1, 1).unwrap(),
            machine_id: None,
            state: None,
        };
        let list = repo.list(owner, query).await.unwrap();
        assert_eq!(list.items[0].history[22..], detail.history[22..]);
        assert_eq!(list.items[0].down_error_kind, detail.down_error_kind);
        assert_eq!(list.items[0].down_status_code, detail.down_status_code);
        assert!(repo.list(other, query).await.unwrap().items.is_empty());
        assert!(matches!(
            repo.find(other, monitor.id).await,
            Err(MonitorError::NotFound)
        ));

        set_state(&pool, monitor.id, "down", false).await;
        let paused = repo.pause(owner, monitor.id).await.unwrap();
        assert!(paused.paused);
        assert_eq!(paused.history[22..], detail.history[22..]);
        assert_eq!(paused.down_error_kind, None);
        assert_eq!(paused.down_status_code, None);

        query.page = PageRequest::new(2, 1).unwrap();
        let empty_page = repo.list(owner, query).await.unwrap();
        assert!(empty_page.items.is_empty());
        assert_eq!(empty_page.total, 1);
    }

    #[sqlx::test(migrations = false)]
    async fn latency_averages_only_up_checks_and_excludes_future_checks(pool: PgPool) {
        migrate_for_test(&pool).await;
        let owner = insert_user(&pool).await;
        let other = insert_user(&pool).await;
        let machine = insert_machine(&pool, owner).await;
        let repo = PgMonitorRepository::new(pool.clone());
        let monitor = insert_monitor(
            &repo,
            owner,
            machine,
            "monitor",
            "https://example.test/",
            None,
        )
        .await;
        sqlx::query(
            "INSERT INTO checks (monitor_id, checked_at, outcome, latency_ms)
             SELECT $1, now() + age, outcome, latency_ms FROM (VALUES
                 (interval '-25 hours', 'up', 900),
                 (interval '-23 hours -55 minutes', 'up', 42),
                 (interval '-25 minutes', 'down', 999),
                 (interval '-10 minutes', 'up', 123),
                 (interval '-9 minutes', 'up', 124),
                 (interval '-8 minutes', 'unknown', 700),
                 (interval '-7 minutes', 'down', 500),
                 (interval '1 minute', 'up', 800)
             ) AS sample(age, outcome, latency_ms)",
        )
        .bind(monitor.id)
        .execute(&pool)
        .await
        .unwrap();
        let latency = repo.latency(owner, monitor.id).await.unwrap();
        assert_eq!(latency.points.len(), 96);
        assert_eq!(
            latency.points[0].started_at,
            latency.observed_at - Duration::hours(24)
        );
        assert_eq!(latency.points[0].latency_ms, Some(42));
        for (index, point) in latency.points.iter().enumerate().skip(1) {
            let (mean, down) = match index {
                94 => (None, true),
                95 => (Some(124), true),
                _ => (None, false),
            };
            assert_eq!(
                point.started_at,
                latency.observed_at - Duration::minutes((96 - index as i64) * 15)
            );
            assert_eq!(point.latency_ms, mean);
            assert_eq!(point.down, down);
        }
        assert!(matches!(
            repo.latency(other, monitor.id).await,
            Err(MonitorError::NotFound)
        ));
    }

    #[sqlx::test(migrations = false)]
    async fn monitor_insert_and_reads_are_owner_scoped(pool: PgPool) {
        migrate_for_test(&pool).await;
        let owner = insert_user(&pool).await;
        let other = insert_user(&pool).await;
        let machine_id = insert_machine(&pool, owner).await;
        let other_machine_id = insert_machine(&pool, other).await;
        let repository = PgMonitorRepository::new(pool.clone());

        let foreign = repository
            .insert(
                other,
                Uuid::now_v7(),
                &valid(machine_id, "foreign", "https://example.test/", None),
            )
            .await;
        assert!(matches!(foreign, Err(MonitorError::MachineNotFound)));

        let monitor = insert_monitor(
            &repository,
            owner,
            machine_id,
            "owned",
            "https://example.test/",
            None,
        )
        .await;
        insert_monitor(
            &repository,
            other,
            other_machine_id,
            "other owner",
            "https://other.test/",
            None,
        )
        .await;
        let update = valid_update("changed", "https://other.test/", Some(204));
        for result in [
            repository.find(other, monitor.id).await.map(|_| ()),
            repository
                .update(other, monitor.id, &update)
                .await
                .map(|_| ()),
            repository.delete(other, monitor.id).await,
            repository.pause(other, monitor.id).await.map(|_| ()),
            repository.resume(other, monitor.id).await.map(|_| ()),
            repository
                .checks(other, monitor.id, PageRequest::new(1, 20).unwrap())
                .await
                .map(|_| ()),
            repository
                .incidents(other, monitor.id, PageRequest::new(1, 20).unwrap())
                .await
                .map(|_| ()),
        ] {
            assert!(matches!(result, Err(MonitorError::NotFound)));
        }

        let (found, uptime) = repository.find(owner, monitor.id).await.unwrap();
        assert_eq!(found.id, monitor.id);
        assert_eq!(found.machine_id, machine_id);
        assert_eq!(uptime, domain::monitor::Uptime::default());
        let page = repository
            .list(
                owner,
                domain::monitor::MonitorQuery {
                    page: PageRequest::new(1, 20).unwrap(),
                    machine_id: Some(machine_id),
                    state: Some(State::Pending),
                },
            )
            .await
            .unwrap();
        assert_eq!(page.total, 1);
        assert!(page.items.iter().all(|row| row.machine_id == machine_id));
        let other_machine = repository
            .list(
                owner,
                domain::monitor::MonitorQuery {
                    page: PageRequest::new(1, 20).unwrap(),
                    machine_id: Some(other_machine_id),
                    state: None,
                },
            )
            .await
            .unwrap();
        assert_eq!(other_machine.total, 0);
    }

    #[sqlx::test(migrations = false)]
    async fn the_monitor_limit_holds_for_concurrent_inserts(pool: PgPool) {
        migrate_for_test(&pool).await;
        let owner = insert_user(&pool).await;
        let machine_id = insert_machine(&pool, owner).await;
        let repository = Arc::new(PgMonitorRepository::new(pool));
        let input = Arc::new(valid(machine_id, "monitor", "https://example.test/", None));
        for _ in 0..49 {
            repository
                .insert(owner, Uuid::now_v7(), &input)
                .await
                .unwrap();
        }

        let mut tasks = tokio::task::JoinSet::new();
        for _ in 0..5 {
            let repository = Arc::clone(&repository);
            let input = Arc::clone(&input);
            tasks.spawn(async move { repository.insert(owner, Uuid::now_v7(), &input).await });
        }
        let (mut inserted, mut limited) = (0, 0);
        while let Some(result) = tasks.join_next().await {
            match result.unwrap() {
                Ok(_) => inserted += 1,
                Err(MonitorError::LimitReached) => limited += 1,
                Err(error) => panic!("unexpected repository error: {error}"),
            }
        }
        assert_eq!((inserted, limited), (1, 4));
    }

    #[sqlx::test(migrations = false)]
    async fn machine_errors_take_precedence_over_the_monitor_limit(pool: PgPool) {
        migrate_for_test(&pool).await;
        let owner = insert_user(&pool).await;
        let other = insert_user(&pool).await;
        let machine_id = insert_machine(&pool, owner).await;
        let foreign_machine_id = insert_machine(&pool, other).await;
        let repository = PgMonitorRepository::new(pool);
        for index in 0..50 {
            insert_monitor(
                &repository,
                owner,
                machine_id,
                &format!("monitor-{index}"),
                "https://example.test/",
                None,
            )
            .await;
        }

        let foreign = repository
            .insert(
                owner,
                Uuid::now_v7(),
                &valid(
                    foreign_machine_id,
                    "foreign machine",
                    "https://example.test/",
                    None,
                ),
            )
            .await;
        let missing = repository
            .insert(
                owner,
                Uuid::now_v7(),
                &valid(
                    Uuid::now_v7(),
                    "missing machine",
                    "https://example.test/",
                    None,
                ),
            )
            .await;

        assert!(matches!(foreign, Err(MonitorError::MachineNotFound)));
        assert!(matches!(missing, Err(MonitorError::MachineNotFound)));
    }

    #[sqlx::test(migrations = false)]
    async fn name_only_updates_preserve_revision_and_schedule_changes_reset_them(pool: PgPool) {
        migrate_for_test(&pool).await;
        let owner = insert_user(&pool).await;
        let machine_id = insert_machine(&pool, owner).await;
        let repository = PgMonitorRepository::new(pool.clone());
        let monitor = insert_monitor(
            &repository,
            owner,
            machine_id,
            "monitor",
            "https://example.test/",
            None,
        )
        .await;
        set_state(&pool, monitor.id, "down", false).await;
        sqlx::query!(
            "UPDATE monitors SET next_check_at = now() + interval '10 minutes' WHERE id = $1",
            monitor.id,
        )
        .execute(&pool)
        .await
        .unwrap();
        let before = sqlx::query!(
            "SELECT revision, state, consecutive_failures, first_failure_at,
                    next_check_at, updated_at
             FROM monitors WHERE id = $1",
            monitor.id,
        )
        .fetch_one(&pool)
        .await
        .unwrap();

        repository
            .update(
                owner,
                monitor.id,
                &valid_update("renamed", "https://example.test/", None),
            )
            .await
            .unwrap();
        let renamed = sqlx::query!(
            "SELECT revision, state, consecutive_failures, first_failure_at,
                    next_check_at, updated_at
             FROM monitors WHERE id = $1",
            monitor.id,
        )
        .fetch_one(&pool)
        .await
        .unwrap();
        assert_eq!(
            (
                renamed.revision,
                renamed.state,
                renamed.consecutive_failures,
                renamed.first_failure_at,
                renamed.next_check_at,
            ),
            (
                before.revision,
                before.state.clone(),
                before.consecutive_failures,
                before.first_failure_at,
                before.next_check_at,
            )
        );

        repository
            .update(
                owner,
                monitor.id,
                &valid_update("renamed", "https://other.test/", None),
            )
            .await
            .unwrap();
        let changed_url = sqlx::query!(
            "SELECT revision, state, consecutive_failures, first_failure_at, next_check_at
             FROM monitors WHERE id = $1",
            monitor.id,
        )
        .fetch_one(&pool)
        .await
        .unwrap();
        assert_eq!(changed_url.revision, before.revision + 1);
        assert_eq!(changed_url.state, "pending");
        assert_eq!(changed_url.consecutive_failures, 0);
        assert_eq!(changed_url.first_failure_at, None);
        assert!(changed_url.next_check_at <= OffsetDateTime::now_utc());

        repository
            .update(
                owner,
                monitor.id,
                &valid_update("renamed", "https://other.test/", Some(204)),
            )
            .await
            .unwrap();
        let changed_status = sqlx::query!(
            "SELECT revision, state, consecutive_failures, first_failure_at, next_check_at
             FROM monitors WHERE id = $1",
            monitor.id,
        )
        .fetch_one(&pool)
        .await
        .unwrap();
        assert_eq!(changed_status.revision, before.revision + 2);
        assert_eq!(changed_status.state, "pending");
        assert_eq!(changed_status.consecutive_failures, 0);
        assert_eq!(changed_status.first_failure_at, None);
        assert!(changed_status.next_check_at <= OffsetDateTime::now_utc());
    }

    #[sqlx::test(migrations = false)]
    async fn changing_a_down_monitor_closes_incident_without_adding_an_alert(pool: PgPool) {
        migrate_for_test(&pool).await;
        let owner = insert_user(&pool).await;
        let machine_id = insert_machine(&pool, owner).await;
        let repository = PgMonitorRepository::new(pool.clone());
        let monitor = insert_monitor(
            &repository,
            owner,
            machine_id,
            "monitor",
            "https://example.test/",
            None,
        )
        .await;
        set_state(&pool, monitor.id, "down", false).await;
        let incident_id = Uuid::now_v7();
        sqlx::query!(
            "INSERT INTO incidents (id, monitor_id, started_at, error_kind)
             VALUES ($1, $2, now() - interval '2 minutes', 'timeout')",
            incident_id,
            monitor.id,
        )
        .execute(&pool)
        .await
        .unwrap();
        sqlx::query!(
            "INSERT INTO alerts (id, owner_id, incident_id, kind)
             VALUES ($1, $2, $3, 'down')",
            Uuid::now_v7(),
            owner,
            incident_id,
        )
        .execute(&pool)
        .await
        .unwrap();

        repository
            .update(
                owner,
                monitor.id,
                &valid_update("monitor", "https://other.test/", None),
            )
            .await
            .unwrap();
        let incident = sqlx::query!("SELECT ended_at FROM incidents WHERE id = $1", incident_id,)
            .fetch_one(&pool)
            .await
            .unwrap();
        let alerts = sqlx::query!(
            "SELECT kind FROM alerts WHERE incident_id = $1 ORDER BY kind",
            incident_id,
        )
        .fetch_all(&pool)
        .await
        .unwrap();
        assert!(incident.ended_at.is_some());
        assert_eq!(
            alerts
                .iter()
                .map(|row| row.kind.as_str())
                .collect::<Vec<_>>(),
            ["down"]
        );

        let second = insert_monitor(
            &repository,
            owner,
            machine_id,
            "second",
            "https://example.test/",
            None,
        )
        .await;
        set_state(&pool, second.id, "down", false).await;
        let second_incident = Uuid::now_v7();
        sqlx::query!(
            "INSERT INTO incidents (id, monitor_id, started_at, error_kind)
             VALUES ($1, $2, now() - interval '2 minutes', 'connect')",
            second_incident,
            second.id,
        )
        .execute(&pool)
        .await
        .unwrap();
        let alert_id = Uuid::now_v7();
        let created_at = postgres_timestamp() - Duration::seconds(20);
        let next_attempt_at = postgres_timestamp() - Duration::seconds(10);
        sqlx::query!(
            "INSERT INTO alerts (id, owner_id, incident_id, kind, attempts, next_attempt_at, created_at)
             VALUES ($1, $2, $3, 'down', 2, $4, $5)",
            alert_id,
            owner,
            second_incident,
            next_attempt_at,
            created_at,
        )
        .execute(&pool)
        .await
        .unwrap();
        let alert_before = sqlx::query!(
            "SELECT id, kind, attempts, next_attempt_at, created_at, sent_at, failed_at
             FROM alerts WHERE id = $1",
            alert_id,
        )
        .fetch_one(&pool)
        .await
        .unwrap();
        repository.pause(owner, second.id).await.unwrap();
        let paused_incident = sqlx::query!(
            "SELECT ended_at FROM incidents WHERE id = $1",
            second_incident,
        )
        .fetch_one(&pool)
        .await
        .unwrap();
        let paused_alerts = sqlx::query!(
            "SELECT id, kind, attempts, next_attempt_at, created_at, sent_at, failed_at
             FROM alerts WHERE incident_id = $1",
            second_incident,
        )
        .fetch_all(&pool)
        .await
        .unwrap();
        assert!(paused_incident.ended_at.is_some());
        assert_eq!(paused_alerts.len(), 1);
        assert_eq!(
            (
                paused_alerts[0].id,
                paused_alerts[0].kind.as_str(),
                paused_alerts[0].attempts,
                &paused_alerts[0].next_attempt_at,
                &paused_alerts[0].created_at,
                &paused_alerts[0].sent_at,
                &paused_alerts[0].failed_at,
            ),
            (
                alert_before.id,
                alert_before.kind.as_str(),
                alert_before.attempts,
                &alert_before.next_attempt_at,
                &alert_before.created_at,
                &alert_before.sent_at,
                &alert_before.failed_at,
            )
        );
    }

    #[sqlx::test(migrations = false)]
    async fn pausing_an_up_monitor_resets_its_failure_run(pool: PgPool) {
        migrate_for_test(&pool).await;
        let owner = insert_user(&pool).await;
        let machine_id = insert_machine(&pool, owner).await;
        let repository = PgMonitorRepository::new(pool.clone());
        let monitor = insert_monitor(
            &repository,
            owner,
            machine_id,
            "monitor",
            "https://example.test/",
            None,
        )
        .await;
        sqlx::query!(
            "UPDATE monitors SET state = 'up', consecutive_failures = 1,
                    first_failure_at = $2 WHERE id = $1",
            monitor.id,
            postgres_timestamp() - Duration::hours(2),
        )
        .execute(&pool)
        .await
        .unwrap();

        repository.pause(owner, monitor.id).await.unwrap();
        repository.resume(owner, monitor.id).await.unwrap();
        let resumed = sqlx::query!(
            "SELECT state, consecutive_failures, first_failure_at
             FROM monitors WHERE id = $1",
            monitor.id,
        )
        .fetch_one(&pool)
        .await
        .unwrap();
        assert_eq!(resumed.state, "up");
        assert_eq!(resumed.consecutive_failures, 0);
        assert_eq!(resumed.first_failure_at, None);
    }

    #[sqlx::test(migrations = false)]
    async fn pause_and_resume_are_idempotent(pool: PgPool) {
        migrate_for_test(&pool).await;
        let owner = insert_user(&pool).await;
        let machine_id = insert_machine(&pool, owner).await;
        let repository = PgMonitorRepository::new(pool.clone());
        let monitor = insert_monitor(
            &repository,
            owner,
            machine_id,
            "monitor",
            "https://example.test/",
            None,
        )
        .await;

        let initial = sqlx::query!(
            "SELECT revision, paused, next_check_at, updated_at FROM monitors WHERE id = $1",
            monitor.id,
        )
        .fetch_one(&pool)
        .await
        .unwrap();
        repository.resume(owner, monitor.id).await.unwrap();
        let resumed_while_active = sqlx::query!(
            "SELECT revision, paused, next_check_at, updated_at FROM monitors WHERE id = $1",
            monitor.id,
        )
        .fetch_one(&pool)
        .await
        .unwrap();
        assert_eq!(
            (
                resumed_while_active.revision,
                resumed_while_active.paused,
                resumed_while_active.next_check_at,
                resumed_while_active.updated_at,
            ),
            (
                initial.revision,
                initial.paused,
                initial.next_check_at,
                initial.updated_at,
            )
        );
        repository.pause(owner, monitor.id).await.unwrap();
        let paused = sqlx::query!(
            "SELECT revision, paused, next_check_at, updated_at FROM monitors WHERE id = $1",
            monitor.id,
        )
        .fetch_one(&pool)
        .await
        .unwrap();
        assert_eq!(paused.revision, initial.revision + 1);
        assert!(paused.paused);
        repository.pause(owner, monitor.id).await.unwrap();
        let paused_again = sqlx::query!(
            "SELECT revision, paused, next_check_at, updated_at FROM monitors WHERE id = $1",
            monitor.id,
        )
        .fetch_one(&pool)
        .await
        .unwrap();
        assert_eq!(
            (
                paused_again.revision,
                paused_again.paused,
                paused_again.next_check_at,
                paused_again.updated_at,
            ),
            (
                paused.revision,
                paused.paused,
                paused.next_check_at,
                paused.updated_at,
            )
        );
        repository.resume(owner, monitor.id).await.unwrap();
        let resumed = sqlx::query!(
            "SELECT revision, paused, next_check_at FROM monitors WHERE id = $1",
            monitor.id,
        )
        .fetch_one(&pool)
        .await
        .unwrap();
        assert_eq!(resumed.revision, initial.revision + 2);
        assert!(!resumed.paused);
        assert!(resumed.next_check_at <= OffsetDateTime::now_utc());
        repository.resume(owner, monitor.id).await.unwrap();
        let resumed_again = sqlx::query!(
            "SELECT revision, paused, next_check_at FROM monitors WHERE id = $1",
            monitor.id,
        )
        .fetch_one(&pool)
        .await
        .unwrap();
        assert_eq!(
            (
                resumed_again.revision,
                resumed_again.paused,
                resumed_again.next_check_at
            ),
            (resumed.revision, resumed.paused, resumed.next_check_at)
        );
    }

    #[sqlx::test(migrations = false)]
    async fn uptime_uses_only_up_and_down_checks_in_each_window(pool: PgPool) {
        migrate_for_test(&pool).await;
        let owner = insert_user(&pool).await;
        let machine_id = insert_machine(&pool, owner).await;
        let repository = PgMonitorRepository::new(pool.clone());
        let monitor = insert_monitor(
            &repository,
            owner,
            machine_id,
            "monitor",
            "https://example.test/",
            None,
        )
        .await;
        let unknown_only = insert_monitor(
            &repository,
            owner,
            machine_id,
            "unknown",
            "https://unknown.test/",
            None,
        )
        .await;
        let now = postgres_timestamp();
        for (index, outcome) in [
            "up", "up", "up", "down", "unknown", "unknown", "unknown", "unknown", "unknown",
            "unknown",
        ]
        .into_iter()
        .enumerate()
        {
            sqlx::query!(
                "INSERT INTO checks (monitor_id, checked_at, outcome, error_kind)
                 VALUES ($1, $2, $3, $4)",
                monitor.id,
                now - Duration::seconds(index as i64 + 1),
                outcome,
                (outcome == "down").then_some("status"),
            )
            .execute(&pool)
            .await
            .unwrap();
        }
        sqlx::query!(
            "INSERT INTO checks (monitor_id, checked_at, outcome, error_kind)
             VALUES ($1, $2, 'down', 'timeout')",
            monitor.id,
            now - Duration::hours(25),
        )
        .execute(&pool)
        .await
        .unwrap();
        sqlx::query!(
            "INSERT INTO checks (monitor_id, checked_at, outcome)
             VALUES ($1, $2, 'unknown')",
            unknown_only.id,
            now - Duration::minutes(1),
        )
        .execute(&pool)
        .await
        .unwrap();

        let (found, uptime) = repository.find(owner, monitor.id).await.unwrap();
        assert_eq!(found.uptime_24h, Some(75.0));
        assert_eq!(uptime.day, Some(75.0));
        assert_eq!(uptime.week, Some(60.0));
        assert_eq!(uptime.month, Some(60.0));
        let (unknown, unknown_uptime) = repository.find(owner, unknown_only.id).await.unwrap();
        assert_eq!(unknown.uptime_24h, None);
        assert_eq!(unknown_uptime.day, None);
    }

    #[sqlx::test(migrations = false)]
    async fn lists_order_by_state_then_name_and_put_paused_last(pool: PgPool) {
        migrate_for_test(&pool).await;
        let owner = insert_user(&pool).await;
        let machine_id = insert_machine(&pool, owner).await;
        let repository = PgMonitorRepository::new(pool.clone());
        let mut monitors = Vec::new();
        for name in [
            "Z up",
            "A up",
            "P pending",
            "Z down",
            "A down",
            "Z paused",
            "A paused",
        ] {
            monitors.push(
                insert_monitor(
                    &repository,
                    owner,
                    machine_id,
                    name,
                    "https://example.test/",
                    None,
                )
                .await,
            );
        }
        for (monitor, (state, paused)) in monitors.iter().zip([
            ("up", false),
            ("up", false),
            ("pending", false),
            ("down", false),
            ("down", false),
            ("down", true),
            ("up", true),
        ]) {
            set_state(&pool, monitor.id, state, paused).await;
        }

        let page = repository
            .list(
                owner,
                domain::monitor::MonitorQuery {
                    page: PageRequest::new(1, 20).unwrap(),
                    machine_id: None,
                    state: None,
                },
            )
            .await
            .unwrap();
        assert_eq!(
            page.items
                .iter()
                .map(|monitor| monitor.name.as_str())
                .collect::<Vec<_>>(),
            [
                "A down",
                "Z down",
                "P pending",
                "A up",
                "Z up",
                "A paused",
                "Z paused"
            ]
        );
        let only_up = repository
            .list(
                owner,
                domain::monitor::MonitorQuery {
                    page: PageRequest::new(1, 20).unwrap(),
                    machine_id: Some(machine_id),
                    state: Some(State::Up),
                },
            )
            .await
            .unwrap();
        assert_eq!(only_up.total, 3);
    }

    #[sqlx::test(migrations = false)]
    async fn checks_and_incidents_return_the_owners_history(pool: PgPool) {
        migrate_for_test(&pool).await;
        let owner = insert_user(&pool).await;
        let machine_id = insert_machine(&pool, owner).await;
        let repository = PgMonitorRepository::new(pool.clone());
        let monitor = insert_monitor(
            &repository,
            owner,
            machine_id,
            "monitor",
            "https://example.test/",
            None,
        )
        .await;
        let at = postgres_timestamp();
        sqlx::query!(
            "INSERT INTO checks (monitor_id, checked_at, outcome, status_code, latency_ms, error_kind)
             VALUES ($1, $2, 'down', 503, 12, 'status')",
            monitor.id,
            at,
        )
        .execute(&pool)
        .await
        .unwrap();
        let incident_id = Uuid::now_v7();
        sqlx::query!(
            "INSERT INTO incidents (id, monitor_id, started_at, ended_at, error_kind, status_code)
             VALUES ($1, $2, $3, $4, 'timeout', NULL)",
            incident_id,
            monitor.id,
            at,
            at + Duration::minutes(1),
        )
        .execute(&pool)
        .await
        .unwrap();

        let checks = repository
            .checks(owner, monitor.id, PageRequest::new(1, 20).unwrap())
            .await
            .unwrap();
        assert_eq!(checks.total, 1);
        assert_eq!(
            checks.items[0].result.outcome,
            Outcome::Down(ErrorKind::Status)
        );
        assert_eq!(checks.items[0].result.status_code, Some(503));
        assert_eq!(checks.items[0].result.latency_ms, Some(12));
        let incidents = repository
            .incidents(owner, monitor.id, PageRequest::new(1, 20).unwrap())
            .await
            .unwrap();
        assert_eq!(
            incidents.items,
            [Incident {
                id: incident_id,
                started_at: at,
                ended_at: Some(at + Duration::minutes(1)),
                error_kind: ErrorKind::Timeout,
                status_code: None,
            }]
        );
    }

    #[sqlx::test(migrations = false)]
    async fn incidents_with_the_same_start_time_order_by_id_descending(pool: PgPool) {
        migrate_for_test(&pool).await;
        let owner = insert_user(&pool).await;
        let machine_id = insert_machine(&pool, owner).await;
        let repository = PgMonitorRepository::new(pool.clone());
        let monitor = insert_monitor(
            &repository,
            owner,
            machine_id,
            "monitor",
            "https://example.test/",
            None,
        )
        .await;
        let at = postgres_timestamp();
        let lower_id = Uuid::from_u128(1);
        let higher_id = Uuid::from_u128(2);
        for incident_id in [lower_id, higher_id] {
            sqlx::query!(
                "INSERT INTO incidents (id, monitor_id, started_at, ended_at, error_kind)
                 VALUES ($1, $2, $3, $4, 'timeout')",
                incident_id,
                monitor.id,
                at,
                at + Duration::minutes(1),
            )
            .execute(&pool)
            .await
            .unwrap();
        }

        let incidents = repository
            .incidents(owner, monitor.id, PageRequest::new(1, 20).unwrap())
            .await
            .unwrap();
        assert_eq!(
            incidents
                .items
                .iter()
                .map(|incident| incident.id)
                .collect::<Vec<_>>(),
            [higher_id, lower_id]
        );
    }
}
