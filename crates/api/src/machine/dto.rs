use domain::machine::{Machine, MachineInput};
use domain::shared::{FieldError, PageRequest};
use serde::{Deserialize, Serialize};
use time::OffsetDateTime;
use uuid::Uuid;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct MachineRequest {
    name: Option<String>,
    note: Option<String>,
}

impl TryFrom<MachineRequest> for MachineInput {
    type Error = Vec<FieldError>;

    fn try_from(request: MachineRequest) -> Result<Self, Self::Error> {
        match (request.name, request.note) {
            (Some(name), Some(note)) => Ok(Self { name, note }),
            (name, note) => {
                let missing = [("name", name.is_none()), ("note", note.is_none())];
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
}

impl TryFrom<ListParams> for PageRequest {
    type Error = Vec<FieldError>;

    fn try_from(params: ListParams) -> Result<Self, Self::Error> {
        Self::new(
            params.page.unwrap_or(1),
            params.limit.unwrap_or(PageRequest::DEFAULT_LIMIT),
        )
    }
}

#[derive(Serialize)]
pub(super) struct MonitorCountsResponse {
    up: i64,
    down: i64,
    pending: i64,
    paused: i64,
}

#[derive(Serialize)]
pub(super) struct MachineResponse {
    id: Uuid,
    name: String,
    note: String,
    monitors: MonitorCountsResponse,
    #[serde(with = "time::serde::rfc3339")]
    created_at: OffsetDateTime,
    #[serde(with = "time::serde::rfc3339")]
    updated_at: OffsetDateTime,
}

impl From<Machine> for MachineResponse {
    fn from(machine: Machine) -> Self {
        Self {
            id: machine.id,
            name: machine.name,
            note: machine.note,
            monitors: MonitorCountsResponse {
                up: machine.monitors.up,
                down: machine.monitors.down,
                pending: machine.monitors.pending,
                paused: machine.monitors.paused,
            },
            created_at: machine.created_at,
            updated_at: machine.updated_at,
        }
    }
}
