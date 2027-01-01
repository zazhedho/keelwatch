use time::{Duration, OffsetDateTime};

use super::{ErrorKind, Outcome, State};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Progress {
    pub state: State,
    pub consecutive_failures: i32,
    pub first_failure_at: Option<OffsetDateTime>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Change {
    None,
    Opened {
        started_at: OffsetDateTime,
        error: ErrorKind,
    },
    Recovered,
}

pub fn advance(
    current: &Progress,
    outcome: Outcome,
    checked_at: OffsetDateTime,
    last_checked_at: Option<OffsetDateTime>,
) -> (Progress, Change) {
    let mut current = *current;
    if current.state != State::Down
        && last_checked_at.is_some_and(|last| {
            let gap = checked_at - last;
            gap.is_negative() || gap > Duration::minutes(5)
        })
    {
        current.consecutive_failures = 0;
        current.first_failure_at = None;
    }
    match outcome {
        Outcome::Unknown => (current, Change::None),
        Outcome::Up => {
            let change = if current.state == State::Down {
                Change::Recovered
            } else {
                Change::None
            };
            (
                Progress {
                    state: State::Up,
                    consecutive_failures: 0,
                    first_failure_at: None,
                },
                change,
            )
        }
        Outcome::Down(error) => {
            let consecutive_failures = current.consecutive_failures.saturating_add(1);
            let started_at = current.first_failure_at.unwrap_or(checked_at);
            let opens = current.state != State::Down && consecutive_failures >= 2;
            let (state, change) = if opens {
                (State::Down, Change::Opened { started_at, error })
            } else {
                (current.state, Change::None)
            };
            (
                Progress {
                    state,
                    consecutive_failures,
                    first_failure_at: Some(started_at),
                },
                change,
            )
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const FIRST: OffsetDateTime = OffsetDateTime::UNIX_EPOCH;
    const FAILURE: Outcome = Outcome::Down(ErrorKind::Timeout);

    fn progress(state: State, consecutive_failures: i32) -> Progress {
        Progress {
            state,
            consecutive_failures,
            first_failure_at: (consecutive_failures > 0).then_some(FIRST),
        }
    }

    #[test]
    fn success_marks_pending_up_and_clears_a_failure() {
        for current in [progress(State::Pending, 0), progress(State::Up, 1)] {
            assert_eq!(
                advance(&current, Outcome::Up, FIRST + Duration::MINUTE, Some(FIRST)),
                (progress(State::Up, 0), Change::None),
            );
        }
    }

    #[test]
    fn first_failure_preserves_state_and_starts_the_streak() {
        for state in [State::Pending, State::Up] {
            assert_eq!(
                advance(&progress(state, 0), FAILURE, FIRST, None),
                (progress(state, 1), Change::None),
            );
        }
    }

    #[test]
    fn second_failure_opens_an_incident_at_the_first_failure() {
        for state in [State::Pending, State::Up] {
            assert_eq!(
                advance(
                    &progress(state, 1),
                    FAILURE,
                    FIRST + Duration::MINUTE,
                    Some(FIRST)
                ),
                (
                    progress(State::Down, 2),
                    Change::Opened {
                        started_at: FIRST,
                        error: ErrorKind::Timeout,
                    },
                ),
            );
        }
    }

    #[test]
    fn continued_failure_only_increments_the_streak() {
        assert_eq!(
            advance(
                &progress(State::Down, 2),
                FAILURE,
                FIRST + Duration::MINUTE,
                Some(FIRST)
            ),
            (progress(State::Down, 3), Change::None),
        );
    }

    #[test]
    fn one_success_recovers_a_down_monitor() {
        assert_eq!(
            advance(
                &progress(State::Down, 3),
                Outcome::Up,
                FIRST + Duration::MINUTE,
                Some(FIRST),
            ),
            (progress(State::Up, 0), Change::Recovered),
        );
    }

    #[test]
    fn unknown_preserves_progress() {
        for current in [
            progress(State::Pending, 0),
            progress(State::Pending, 1),
            progress(State::Up, 1),
            progress(State::Down, 3),
        ] {
            assert_eq!(
                advance(
                    &current,
                    Outcome::Unknown,
                    FIRST + Duration::MINUTE,
                    Some(FIRST)
                ),
                (current, Change::None),
            );
        }
    }
}
