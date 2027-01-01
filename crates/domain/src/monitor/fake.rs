use std::sync::{Mutex, MutexGuard, PoisonError};

use async_trait::async_trait;
use time::{Duration, OffsetDateTime};
use uuid::Uuid;

use crate::shared::{Page, PageRequest};

use super::{
    Check, CheckResult, HISTORY_HOURS, HistoryHour, Incident, LATENCY_POINTS, Latency,
    LatencyPoint, Monitor, MonitorError, MonitorQuery, MonitorRepository, Outcome, Prober, State,
    Uptime, ValidMonitor, ValidMonitorUpdate,
};

pub struct FakeProber;

#[async_trait]
impl Prober for FakeProber {
    fn check_url(&self, url: &str) -> Result<String, crate::shared::FieldError> {
        if url.starts_with("http://") || url.starts_with("https://") {
            Ok(url.to_owned())
        } else {
            Err(crate::shared::FieldError::invalid_format(
                "url",
                "must be an HTTP or HTTPS address",
            ))
        }
    }

    async fn probe(&self, _url: &str, expected_status: Option<u16>) -> CheckResult {
        CheckResult {
            outcome: Outcome::Up,
            status_code: Some(expected_status.unwrap_or(200)),
            latency_ms: Some(0),
        }
    }
}

type MonitorRecords = Vec<(Uuid, Monitor, Uptime)>;

#[derive(Default)]
pub struct FakeMonitorRepository {
    monitors: Mutex<MonitorRecords>,
    failing: bool,
}

impl FakeMonitorRepository {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn failing() -> Self {
        Self {
            failing: true,
            ..Self::default()
        }
    }

    fn monitors(&self) -> Result<MutexGuard<'_, MonitorRecords>, MonitorError> {
        if self.failing {
            return Err(MonitorError::Repository("fake failure".into()));
        }
        Ok(self.monitors.lock().unwrap_or_else(PoisonError::into_inner))
    }
}

#[async_trait]
impl MonitorRepository for FakeMonitorRepository {
    async fn insert(
        &self,
        owner: Uuid,
        id: Uuid,
        monitor: &ValidMonitor,
    ) -> Result<Monitor, MonitorError> {
        let mut monitors = self.monitors()?;
        if monitors
            .iter()
            .filter(|(stored_owner, _, _)| *stored_owner == owner)
            .count()
            >= super::MAX_MONITORS as usize
        {
            return Err(MonitorError::LimitReached);
        }
        let now = OffsetDateTime::now_utc();
        let stored = Monitor {
            id,
            machine_id: monitor.machine_id(),
            name: monitor.name().to_owned(),
            url: monitor.url().to_owned(),
            expected_status: monitor.expected_status(),
            paused: false,
            state: State::Pending,
            down_since: None,
            down_error_kind: None,
            down_status_code: None,
            history: [HistoryHour::None; HISTORY_HOURS],
            last_checked_at: None,
            observed_at: now,
            last_latency_ms: None,
            uptime_24h: None,
            created_at: now,
            updated_at: now,
        };
        monitors.push((owner, stored.clone(), Uptime::default()));
        Ok(stored)
    }

    async fn find(&self, owner: Uuid, id: Uuid) -> Result<(Monitor, Uptime), MonitorError> {
        self.monitors()?
            .iter()
            .find(|(stored_owner, monitor, _)| *stored_owner == owner && monitor.id == id)
            .map(|(_, monitor, uptime)| (monitor.clone(), uptime.clone()))
            .ok_or(MonitorError::NotFound)
    }

    async fn list(&self, owner: Uuid, query: MonitorQuery) -> Result<Page<Monitor>, MonitorError> {
        let mut found: Vec<_> = self
            .monitors()?
            .iter()
            .filter(|(stored_owner, monitor, _)| {
                *stored_owner == owner
                    && query.machine_id.is_none_or(|id| monitor.machine_id == id)
                    && query.state.is_none_or(|state| monitor.state == state)
            })
            .map(|(_, monitor, _)| monitor.clone())
            .collect();
        found.sort_by(|a, b| {
            let rank = |monitor: &Monitor| match (monitor.paused, monitor.state) {
                (true, _) => 3,
                (false, State::Down) => 0,
                (false, State::Pending) => 1,
                (false, State::Up) => 2,
            };
            rank(a)
                .cmp(&rank(b))
                .then(a.name.cmp(&b.name))
                .then(a.id.cmp(&b.id))
        });
        let total = i64::try_from(found.len()).unwrap_or(i64::MAX);
        let skip = usize::try_from(query.page.offset()).unwrap_or(usize::MAX);
        let take = usize::try_from(query.page.limit()).unwrap_or(usize::MAX);
        Ok(Page {
            items: found.into_iter().skip(skip).take(take).collect(),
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
        let mut monitors = self.monitors()?;
        let (_, monitor, _) = monitors
            .iter_mut()
            .find(|(stored_owner, monitor, _)| *stored_owner == owner && monitor.id == id)
            .ok_or(MonitorError::NotFound)?;
        let changed =
            monitor.url != input.url() || monitor.expected_status != input.expected_status();
        monitor.name = input.name().to_owned();
        monitor.url = input.url().to_owned();
        monitor.expected_status = input.expected_status();
        if changed && monitor.state == State::Down {
            monitor.state = State::Pending;
            monitor.down_since = None;
        }
        monitor.updated_at = OffsetDateTime::now_utc();
        Ok(monitor.clone())
    }

    async fn delete(&self, owner: Uuid, id: Uuid) -> Result<(), MonitorError> {
        let mut monitors = self.monitors()?;
        let index = monitors
            .iter()
            .position(|(stored_owner, monitor, _)| *stored_owner == owner && monitor.id == id)
            .ok_or(MonitorError::NotFound)?;
        monitors.remove(index);
        Ok(())
    }

    async fn pause(&self, owner: Uuid, id: Uuid) -> Result<Monitor, MonitorError> {
        let mut monitors = self.monitors()?;
        let (_, monitor, _) = monitors
            .iter_mut()
            .find(|(stored_owner, monitor, _)| *stored_owner == owner && monitor.id == id)
            .ok_or(MonitorError::NotFound)?;
        if !monitor.paused {
            monitor.paused = true;
            if monitor.state == State::Down {
                monitor.state = State::Pending;
                monitor.down_since = None;
            }
            monitor.updated_at = OffsetDateTime::now_utc();
        }
        Ok(monitor.clone())
    }

    async fn resume(&self, owner: Uuid, id: Uuid) -> Result<Monitor, MonitorError> {
        let mut monitors = self.monitors()?;
        let (_, monitor, _) = monitors
            .iter_mut()
            .find(|(stored_owner, monitor, _)| *stored_owner == owner && monitor.id == id)
            .ok_or(MonitorError::NotFound)?;
        if monitor.paused {
            monitor.paused = false;
            monitor.updated_at = OffsetDateTime::now_utc();
        }
        Ok(monitor.clone())
    }

    async fn checks(
        &self,
        owner: Uuid,
        id: Uuid,
        page: PageRequest,
    ) -> Result<Page<Check>, MonitorError> {
        self.find(owner, id).await?;
        Ok(Page {
            items: Vec::new(),
            total: 0,
            request: page,
        })
    }

    async fn latency(&self, owner: Uuid, id: Uuid) -> Result<Latency, MonitorError> {
        self.find(owner, id).await?;
        let observed_at = OffsetDateTime::now_utc();
        let points = (1..=LATENCY_POINTS)
            .rev()
            .map(|bucket| LatencyPoint {
                started_at: observed_at - Duration::minutes(15 * bucket as i64),
                latency_ms: None,
                down: false,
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
        self.find(owner, id).await?;
        Ok(Page {
            items: Vec::new(),
            total: 0,
            request: page,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn fake_repository_keeps_monitors_scoped_to_the_owner() {
        let repository = FakeMonitorRepository::new();
        let valid = super::super::MonitorInput {
            machine_id: Uuid::nil(),
            name: "monitor".to_owned(),
            url: "https://example.test/".to_owned(),
            expected_status: None,
        }
        .validate()
        .unwrap();
        let owner = Uuid::now_v7();
        let other = Uuid::now_v7();
        let monitor = repository
            .insert(owner, Uuid::now_v7(), &valid)
            .await
            .unwrap();

        assert!(matches!(
            repository.find(other, monitor.id).await,
            Err(MonitorError::NotFound)
        ));
        let page = repository
            .list(
                owner,
                MonitorQuery {
                    page: PageRequest::new(1, 20).unwrap(),
                    machine_id: None,
                    state: None,
                },
            )
            .await
            .unwrap();
        assert_eq!(page.total, 1);
    }
}
