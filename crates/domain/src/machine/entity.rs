use time::OffsetDateTime;
use uuid::Uuid;

use crate::shared::FieldError;

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct MonitorCounts {
    pub up: i64,
    pub down: i64,
    pub pending: i64,
    pub paused: i64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Machine {
    pub id: Uuid,
    pub name: String,
    pub note: String,
    pub monitors: MonitorCounts,
    pub created_at: OffsetDateTime,
    pub updated_at: OffsetDateTime,
}

pub struct MachineInput {
    pub name: String,
    pub note: String,
}

pub struct ValidMachine {
    name: String,
    note: String,
}

impl MachineInput {
    pub fn validate(self) -> Result<ValidMachine, Vec<FieldError>> {
        let name = self.name.trim();
        let mut errors = Vec::new();
        if name.is_empty() {
            errors.push(FieldError::required("name"));
        } else if let Some(error) = FieldError::check_text("name", name, 80) {
            errors.push(error);
        }
        if let Some(error) = FieldError::check_text("note", &self.note, 500) {
            errors.push(error);
        }
        if !errors.is_empty() {
            return Err(errors);
        }
        Ok(ValidMachine {
            name: name.to_owned(),
            note: self.note,
        })
    }
}

impl ValidMachine {
    pub fn name(&self) -> &str {
        &self.name
    }

    pub fn note(&self) -> &str {
        &self.note
    }
}
