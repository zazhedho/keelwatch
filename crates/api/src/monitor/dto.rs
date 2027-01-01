use domain::monitor::{
    Check, HISTORY_HOURS, Incident, Latency, LatencyPoint, Monitor, MonitorInput, MonitorQuery,
    MonitorUpdateInput, Outcome, State, Uptime,
};
use domain::shared::{FieldError, PageRequest};
use serde::{Deserialize, Serialize};
use time::OffsetDateTime;
use uuid::Uuid;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct CreateRequest {
    machine_id: Option<Uuid>,
    name: Option<String>,
    url: Option<String>,
    expected_status: Option<u16>,
}

impl TryFrom<CreateRequest> for MonitorInput {
    type Error = Vec<FieldError>;

    fn try_from(request: CreateRequest) -> Result<Self, Self::Error> {
        match (request.machine_id, request.name, request.url) {
            (Some(machine_id), Some(name), Some(url)) => Ok(Self {
                machine_id,
                name,
                url,
                expected_status: request.expected_status,
            }),
            (machine_id, name, url) => {
                let missing = [
                    ("machine_id", machine_id.is_none()),
                    ("name", name.is_none()),
                    ("url", url.is_none()),
                ];
                Err(missing
                    .into_iter()
                    .filter(|(_, missing)| *missing)
                    .map(|(field, _)| FieldError::required(field))
                    .collect())
            }
        }
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct UpdateRequest {
    name: Option<String>,
    url: Option<String>,
    expected_status: Option<u16>,
}

impl TryFrom<UpdateRequest> for MonitorUpdateInput {
    type Error = Vec<FieldError>;

    fn try_from(request: UpdateRequest) -> Result<Self, Self::Error> {
        match (request.name, request.url) {
            (Some(name), Some(url)) => Ok(Self {
                name,
                url,
                expected_status: request.expected_status,
            }),
            (name, url) => {
                let missing = [("name", name.is_none()), ("url", url.is_none())];
                Err(missing
                    .into_iter()
                    .filter(|(_, missing)| *missing)
                    .map(|(field, _)| FieldError::required(field))
                    .collect())
            }
        }
    }
}

#[derive(Deserialize)]
pub(super) struct ListParams {
    page: Option<i64>,
    limit: Option<i64>,
    machine_id: Option<Uuid>,
    state: Option<String>,
}

impl TryFrom<ListParams> for MonitorQuery {
    type Error = Vec<FieldError>;

    fn try_from(params: ListParams) -> Result<Self, Self::Error> {
        let state = params.state.as_deref().map_or(Ok(None), |state| {
            State::parse(state)
                .map(Some)
                .ok_or_else(|| FieldError::invalid_format("state", "must be pending, up, or down"))
        });
        let page = PageRequest::new(
            params.page.unwrap_or(1),
            params.limit.unwrap_or(PageRequest::DEFAULT_LIMIT),
        );
        let machine_id = params.machine_id;
        match (page, state) {
            (Ok(page), Ok(state)) => Ok(Self {
                page,
                machine_id,
                state,
            }),
            (Err(mut errors), Err(state_error)) => {
                errors.push(state_error);
                Err(errors)
            }
            (Err(errors), Ok(_)) => Err(errors),
            (Ok(_), Err(error)) => Err(vec![error]),
        }
    }
}

#[derive(Deserialize)]
pub(super) struct HistoryParams {
    page: Option<i64>,
    limit: Option<i64>,
}

impl TryFrom<HistoryParams> for PageRequest {
    type Error = Vec<FieldError>;

    fn try_from(params: HistoryParams) -> Result<Self, Self::Error> {
        Self::new(
            params.page.unwrap_or(1),
            params.limit.unwrap_or(PageRequest::DEFAULT_LIMIT),
        )
    }
}

#[derive(Serialize)]
pub(super) struct MonitorResponse {
    id: Uuid,
    machine_id: Uuid,
    name: String,
    url: String,
    expected_status: Option<u16>,
    paused: bool,
    state: &'static str,
    #[serde(with = "time::serde::rfc3339::option")]
    down_since: Option<OffsetDateTime>,
    down_error_kind: Option<&'static str>,
    down_status_code: Option<u16>,
    history: [&'static str; HISTORY_HOURS],
    #[serde(with = "time::serde::rfc3339::option")]
    last_checked_at: Option<OffsetDateTime>,
    #[serde(with = "time::serde::rfc3339")]
    observed_at: OffsetDateTime,
    last_latency_ms: Option<i32>,
    uptime_24h: Option<f64>,
    #[serde(with = "time::serde::rfc3339")]
    created_at: OffsetDateTime,
    #[serde(with = "time::serde::rfc3339")]
    updated_at: OffsetDateTime,
}

impl From<Monitor> for MonitorResponse {
    fn from(monitor: Monitor) -> Self {
        Self {
            id: monitor.id,
            machine_id: monitor.machine_id,
            name: monitor.name,
            url: monitor.url,
            expected_status: monitor.expected_status,
            paused: monitor.paused,
            state: monitor.state.as_str(),
            down_since: monitor.down_since,
            down_error_kind: monitor
                .down_error_kind
                .map(domain::monitor::ErrorKind::as_str),
            down_status_code: monitor.down_status_code,
            history: monitor.history.map(domain::monitor::HistoryHour::as_str),
            last_checked_at: monitor.last_checked_at,
            observed_at: monitor.observed_at,
            last_latency_ms: monitor.last_latency_ms,
            uptime_24h: monitor.uptime_24h,
            created_at: monitor.created_at,
            updated_at: monitor.updated_at,
        }
    }
}

#[derive(Serialize)]
pub(super) struct UptimeResponse {
    day: Option<f64>,
    week: Option<f64>,
    month: Option<f64>,
}

impl From<Uptime> for UptimeResponse {
    fn from(uptime: Uptime) -> Self {
        Self {
            day: uptime.day,
            week: uptime.week,
            month: uptime.month,
        }
    }
}

#[derive(Serialize)]
pub(super) struct MonitorDetailResponse {
    #[serde(flatten)]
    monitor: MonitorResponse,
    uptime: UptimeResponse,
}

impl MonitorDetailResponse {
    pub fn new(monitor: Monitor, uptime: Uptime) -> Self {
        Self {
            monitor: monitor.into(),
            uptime: uptime.into(),
        }
    }
}

#[derive(Serialize)]
pub(super) struct LatencyResponse {
    #[serde(with = "time::serde::rfc3339")]
    observed_at: OffsetDateTime,
    points: Vec<LatencyPointResponse>,
}

impl From<Latency> for LatencyResponse {
    fn from(latency: Latency) -> Self {
        Self {
            observed_at: latency.observed_at,
            points: latency
                .points
                .into_iter()
                .map(LatencyPointResponse::from)
                .collect(),
        }
    }
}

#[derive(Serialize)]
struct LatencyPointResponse {
    #[serde(with = "time::serde::rfc3339")]
    started_at: OffsetDateTime,
    latency_ms: Option<i32>,
    down: bool,
}

impl From<LatencyPoint> for LatencyPointResponse {
    fn from(point: LatencyPoint) -> Self {
        Self {
            started_at: point.started_at,
            latency_ms: point.latency_ms,
            down: point.down,
        }
    }
}

#[derive(Serialize)]
pub(super) struct CheckResponse {
    #[serde(with = "time::serde::rfc3339")]
    checked_at: OffsetDateTime,
    outcome: &'static str,
    status_code: Option<u16>,
    latency_ms: Option<i32>,
    error_kind: Option<&'static str>,
}

impl From<Check> for CheckResponse {
    fn from(check: Check) -> Self {
        let (outcome, error_kind) = match check.result.outcome {
            Outcome::Up => ("up", None),
            Outcome::Down(kind) => ("down", Some(kind.as_str())),
            Outcome::Unknown => ("unknown", None),
        };
        Self {
            checked_at: check.checked_at,
            outcome,
            status_code: check.result.status_code,
            latency_ms: check.result.latency_ms,
            error_kind,
        }
    }
}

#[derive(Serialize)]
pub(super) struct IncidentResponse {
    id: Uuid,
    #[serde(with = "time::serde::rfc3339")]
    started_at: OffsetDateTime,
    #[serde(with = "time::serde::rfc3339::option")]
    ended_at: Option<OffsetDateTime>,
    error_kind: &'static str,
    status_code: Option<u16>,
}

impl From<Incident> for IncidentResponse {
    fn from(incident: Incident) -> Self {
        Self {
            id: incident.id,
            started_at: incident.started_at,
            ended_at: incident.ended_at,
            error_kind: incident.error_kind.as_str(),
            status_code: incident.status_code,
        }
    }
}
