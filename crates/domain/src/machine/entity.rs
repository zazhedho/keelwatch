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

#[cfg(test)]
mod tests {
    use super::*;

    fn input(name: &str, note: &str) -> MachineInput {
        MachineInput {
            name: name.to_owned(),
            note: note.to_owned(),
        }
    }

    fn error_codes(input: MachineInput) -> Vec<(&'static str, &'static str)> {
        match input.validate() {
            Err(errors) => errors
                .iter()
                .map(|error| (error.field, error.code))
                .collect(),
            Ok(_) => panic!("input should fail validation"),
        }
    }

    #[test]
    fn validates_machine_name_and_note() {
        for (input, expected) in [
            (input("", ""), vec![("name", "required")]),
            (input(&"a".repeat(81), ""), vec![("name", "too_long")]),
            (input("a\0b", ""), vec![("name", "invalid_format")]),
            (
                input("Machine", &"a".repeat(501)),
                vec![("note", "too_long")],
            ),
            (input("Machine", "a\0b"), vec![("note", "invalid_format")]),
        ] {
            assert_eq!(error_codes(input), expected);
        }
    }

    #[test]
    fn reports_every_invalid_field() {
        assert_eq!(
            error_codes(input(&"a".repeat(81), "a\0b")),
            [("name", "too_long"), ("note", "invalid_format")]
        );
    }

    #[test]
    fn trims_name_and_counts_characters() {
        let valid = input(&format!("  {}  ", "é".repeat(80)), "")
            .validate()
            .expect("80 characters should be valid");
        assert_eq!(valid.name(), "é".repeat(80));
        assert_eq!(valid.note(), "");
    }
}
