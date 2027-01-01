use time::OffsetDateTime;
use uuid::Uuid;

use crate::shared::{FieldError, PageRequest};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ErrorKind {
    Dns,
    Connect,
    Tls,
    Timeout,
    Status,
    BlockedAddress,
}

impl ErrorKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Dns => "dns",
            Self::Connect => "connect",
            Self::Tls => "tls",
            Self::Timeout => "timeout",
            Self::Status => "status",
            Self::BlockedAddress => "blocked_address",
        }
    }

    pub fn is_network(self) -> bool {
        matches!(self, Self::Dns | Self::Connect | Self::Tls | Self::Timeout)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Outcome {
    Up,
    Down(ErrorKind),
    Unknown,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CheckResult {
    pub outcome: Outcome,
    pub status_code: Option<u16>,
    pub latency_ms: Option<i32>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum State {
    Pending,
    Up,
    Down,
}

impl State {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Pending => "pending",
            Self::Up => "up",
            Self::Down => "down",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "pending" => Some(Self::Pending),
            "up" => Some(Self::Up),
            "down" => Some(Self::Down),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HistoryHour {
    Down,
    Up,
    Unknown,
    None,
}

impl HistoryHour {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Down => "down",
            Self::Up => "up",
            Self::Unknown => "unknown",
            Self::None => "none",
        }
    }
}

pub const HISTORY_HOURS: usize = 24;
pub const LATENCY_POINTS: usize = 96;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Latency {
    pub observed_at: OffsetDateTime,
    pub points: Vec<LatencyPoint>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LatencyPoint {
    pub started_at: OffsetDateTime,
    pub latency_ms: Option<i32>,
    pub down: bool,
}

#[derive(Clone, PartialEq)]
pub struct Monitor {
    pub id: Uuid,
    pub machine_id: Uuid,
    pub name: String,
    pub url: String,
    pub expected_status: Option<u16>,
    pub paused: bool,
    pub state: State,
    pub down_since: Option<OffsetDateTime>,
    pub down_error_kind: Option<ErrorKind>,
    pub down_status_code: Option<u16>,
    pub history: [HistoryHour; HISTORY_HOURS],
    pub last_checked_at: Option<OffsetDateTime>,
    pub observed_at: OffsetDateTime,
    pub last_latency_ms: Option<i32>,
    pub uptime_24h: Option<f64>,
    pub created_at: OffsetDateTime,
    pub updated_at: OffsetDateTime,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct Uptime {
    pub day: Option<f64>,
    pub week: Option<f64>,
    pub month: Option<f64>,
}

#[derive(Clone, Copy)]
pub struct MonitorQuery {
    pub page: PageRequest,
    pub machine_id: Option<Uuid>,
    pub state: Option<State>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Check {
    pub checked_at: OffsetDateTime,
    pub result: CheckResult,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Incident {
    pub id: Uuid,
    pub started_at: OffsetDateTime,
    pub ended_at: Option<OffsetDateTime>,
    pub error_kind: ErrorKind,
    pub status_code: Option<u16>,
}

pub struct MonitorInput {
    pub machine_id: Uuid,
    pub name: String,
    pub url: String,
    pub expected_status: Option<u16>,
}

pub struct ValidMonitor {
    machine_id: Uuid,
    name: String,
    url: String,
    expected_status: Option<u16>,
}

impl MonitorInput {
    pub fn validate(self) -> Result<ValidMonitor, Vec<FieldError>> {
        let name = self.name.trim();
        let errors = field_errors(name, self.expected_status);
        if !errors.is_empty() {
            return Err(errors);
        }
        Ok(ValidMonitor {
            machine_id: self.machine_id,
            name: name.to_owned(),
            url: self.url,
            expected_status: self.expected_status,
        })
    }
}

impl ValidMonitor {
    pub fn machine_id(&self) -> Uuid {
        self.machine_id
    }

    pub fn name(&self) -> &str {
        &self.name
    }

    pub fn url(&self) -> &str {
        &self.url
    }

    pub fn expected_status(&self) -> Option<u16> {
        self.expected_status
    }

    pub(super) fn set_url(&mut self, url: String) {
        self.url = url;
    }
}

pub struct MonitorUpdateInput {
    pub name: String,
    pub url: String,
    pub expected_status: Option<u16>,
}

pub struct ValidMonitorUpdate {
    name: String,
    url: String,
    expected_status: Option<u16>,
}

impl MonitorUpdateInput {
    pub fn validate(self) -> Result<ValidMonitorUpdate, Vec<FieldError>> {
        let name = self.name.trim();
        let errors = field_errors(name, self.expected_status);
        if !errors.is_empty() {
            return Err(errors);
        }
        Ok(ValidMonitorUpdate {
            name: name.to_owned(),
            url: self.url,
            expected_status: self.expected_status,
        })
    }
}

impl ValidMonitorUpdate {
    pub fn name(&self) -> &str {
        &self.name
    }

    pub fn url(&self) -> &str {
        &self.url
    }

    pub fn expected_status(&self) -> Option<u16> {
        self.expected_status
    }

    pub(super) fn set_url(&mut self, url: String) {
        self.url = url;
    }
}

fn field_errors(name: &str, expected_status: Option<u16>) -> Vec<FieldError> {
    let mut errors = Vec::new();
    if name.is_empty() {
        errors.push(FieldError::required("name"));
    } else if let Some(error) = FieldError::check_text("name", name, 80) {
        errors.push(error);
    }
    if expected_status.is_some_and(|status| !(100..=599).contains(&status)) {
        errors.push(FieldError::out_of_range(
            "expected_status",
            "must be between 100 and 599",
        ));
    }
    errors
}

#[cfg(test)]
mod tests {
    use super::*;
    use uuid::Uuid;

    fn input(name: &str, expected_status: Option<u16>) -> MonitorInput {
        MonitorInput {
            machine_id: Uuid::nil(),
            name: name.to_owned(),
            url: "https://example.test/".to_owned(),
            expected_status,
        }
    }

    #[test]
    fn error_codes_and_network_failures_are_stable() {
        for (kind, code, network) in [
            (ErrorKind::Dns, "dns", true),
            (ErrorKind::Connect, "connect", true),
            (ErrorKind::Tls, "tls", true),
            (ErrorKind::Timeout, "timeout", true),
            (ErrorKind::Status, "status", false),
            (ErrorKind::BlockedAddress, "blocked_address", false),
        ] {
            assert_eq!(kind.as_str(), code);
            assert_eq!(kind.is_network(), network);
        }
    }

    #[test]
    fn validates_monitor_name_and_expected_status() {
        let valid = input("  monitor  ", Some(200)).validate().unwrap();
        assert_eq!(valid.name(), "monitor");
        for (input, expected) in [
            (input(" ", None), vec![("name", "required")]),
            (input(&"a".repeat(81), None), vec![("name", "too_long")]),
            (input("a\0b", None), vec![("name", "invalid_format")]),
            (
                input("monitor", Some(99)),
                vec![("expected_status", "out_of_range")],
            ),
            (
                input("monitor", Some(600)),
                vec![("expected_status", "out_of_range")],
            ),
            (input("monitor", Some(100)), Vec::new()),
            (input("monitor", Some(599)), Vec::new()),
        ] {
            let actual = input
                .validate()
                .map(|_| Vec::new())
                .unwrap_or_else(|errors| {
                    errors
                        .iter()
                        .map(|error| (error.field, error.code))
                        .collect()
                });
            assert_eq!(actual, expected);
        }
    }
}
