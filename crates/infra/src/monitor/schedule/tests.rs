use std::collections::HashSet;
use std::time::Duration as StdDuration;

use domain::monitor::{ErrorKind, MonitorRepository, Outcome, State};
use sqlx::postgres::PgPoolOptions;
use time::Duration;

use super::*;
use crate::database::migrate_for_test;
use crate::monitor::PgMonitorRepository;
use crate::monitor::postgres::tests::{
    insert_machine, insert_monitor, insert_user, postgres_timestamp, valid_update,
};

const URL: &str = "https://example.test/?key=fixture";
const FAILURE: CheckResult = CheckResult {
    outcome: Outcome::Down(ErrorKind::Status),
    status_code: Some(503),
    latency_ms: Some(20),
};

async fn setup(pool: &PgPool) -> (PgScheduleRepository, PgMonitorRepository, Uuid, Uuid) {
    migrate_for_test(pool).await;
    let owner = insert_user(pool).await;
    let monitors = PgMonitorRepository::new(pool.clone());
    let machine = insert_machine(pool, owner).await;
    let id = insert_monitor(&monitors, owner, machine, "monitor", URL, Some(204))
        .await
        .id;
    (PgScheduleRepository::new(pool.clone()), monitors, owner, id)
}

async fn claim_one(schedule: &PgScheduleRepository) -> DueCheck {
    let mut claimed = schedule.claim(1).await.unwrap();
    assert_eq!(claimed.len(), 1);
    claimed.pop().unwrap()
}

async fn counts(pool: &PgPool) -> (i64, i64, i64) {
    let row = sqlx::query!(
        r#"SELECT (SELECT count(*) FROM checks) AS "checks!",
                   (SELECT count(*) FROM incidents) AS "incidents!",
                   (SELECT count(*) FROM alerts) AS "alerts!""#,
    )
    .fetch_one(pool)
    .await
    .unwrap();
    (row.checks, row.incidents, row.alerts)
}

#[sqlx::test(migrations = false)]
async fn two_claimers_never_share_a_monitor(pool: PgPool) {
    migrate_for_test(&pool).await;
    let monitors = PgMonitorRepository::new(pool.clone());
    let mut expected = HashSet::new();
    for _ in 0..2 {
        let owner = insert_user(&pool).await;
        let machine = insert_machine(&pool, owner).await;
        for _ in 0..50 {
            expected.insert(
                insert_monitor(&monitors, owner, machine, "monitor", URL, None)
                    .await
                    .id,
            );
        }
    }

    let options = pool.connect_options();
    let (first, second) = tokio::try_join!(
        PgPoolOptions::new()
            .max_connections(1)
            .connect_with((*options).clone()),
        PgPoolOptions::new()
            .max_connections(1)
            .connect_with((*options).clone()),
    )
    .unwrap();
    let first = PgScheduleRepository::new(first);
    let second = PgScheduleRepository::new(second);
    let mut gate = pool.begin().await.unwrap();
    sqlx::query("LOCK TABLE monitors IN SHARE MODE")
        .execute(&mut *gate)
        .await
        .unwrap();
    // Release the table lock after both backends have issued their updates.
    let release = async {
        tokio::time::timeout(StdDuration::from_secs(5), async {
            loop {
                let waiters = sqlx::query_scalar!(
                    r#"SELECT count(*) AS "count!" FROM pg_locks
                       WHERE relation = 'monitors'::regclass
                         AND database = (SELECT oid FROM pg_database WHERE datname = current_database())
                         AND mode = 'RowExclusiveLock' AND NOT granted"#,
                )
                .fetch_one(&mut *gate)
                .await
                .unwrap();
                if waiters == 2 {
                    break;
                }
                tokio::time::sleep(StdDuration::from_millis(10)).await;
            }
        })
        .await
        .unwrap();
        gate.commit().await.unwrap();
    };
    let (first, second, ()) = tokio::join!(first.claim(100), second.claim(100), release);
    let first = first.unwrap();
    let second = second.unwrap();
    assert_eq!(first.len() + second.len(), 100);
    let actual = first
        .into_iter()
        .chain(second)
        .map(|due| due.monitor_id)
        .collect::<HashSet<_>>();
    assert_eq!(actual, expected);
}

#[sqlx::test(migrations = false)]
async fn a_claimed_monitor_is_due_again_in_a_minute(pool: PgPool) {
    let (schedule, _, _, id) = setup(&pool).await;
    let before = database_now(&pool).await;
    let due = claim_one(&schedule).await;
    let after = database_now(&pool).await;
    assert_eq!(due.monitor_id, id);
    assert_eq!(due.revision, 0);
    assert!(due.url == URL);
    assert_eq!(due.expected_status, Some(204));
    let next = sqlx::query_scalar!("SELECT next_check_at FROM monitors WHERE id = $1", id)
        .fetch_one(&pool)
        .await
        .unwrap();
    assert!((before + Duration::MINUTE..=after + Duration::MINUTE).contains(&next));
    assert!(schedule.claim(1).await.unwrap().is_empty());

    make_due_again(&pool, id).await;
    assert_eq!(claim_one(&schedule).await.monitor_id, id);
}

async fn make_due_again(pool: &PgPool, id: Uuid) {
    sqlx::query!(
        "UPDATE monitors SET next_check_at = next_check_at - interval '60 seconds' WHERE id = $1",
        id
    )
    .execute(pool)
    .await
    .unwrap();
}

async fn database_now(pool: &PgPool) -> OffsetDateTime {
    sqlx::query_scalar!(r#"SELECT clock_timestamp() AS "now!""#)
        .fetch_one(pool)
        .await
        .unwrap()
}

#[sqlx::test(migrations = false)]
async fn claim_errors_omit_the_monitor_url(pool: PgPool) {
    let (schedule, _, _, _) = setup(&pool).await;
    sqlx::query(
        "ALTER TABLE monitors ADD CONSTRAINT reject_monitor_update CHECK (false) NOT VALID",
    )
    .execute(&pool)
    .await
    .unwrap();

    let error = schedule.claim(1).await.err().unwrap();
    assert!(!format!("{error:?}").contains(URL));
}

#[sqlx::test(migrations = false)]
async fn an_overdue_monitor_is_claimed_once(pool: PgPool) {
    let (schedule, _, _, id) = setup(&pool).await;
    sqlx::query!(
        "UPDATE monitors SET next_check_at = now() - interval '3 hours' WHERE id = $1",
        id
    )
    .execute(&pool)
    .await
    .unwrap();

    assert_eq!(claim_one(&schedule).await.monitor_id, id);
    assert!(schedule.claim(1).await.unwrap().is_empty());
}

#[sqlx::test(migrations = false)]
async fn claim_skips_a_locked_earliest_monitor(pool: PgPool) {
    let (schedule, monitors, owner, earliest) = setup(&pool).await;
    let machine = insert_machine(&pool, owner).await;
    let mut expected = HashSet::new();
    for _ in 0..2 {
        expected.insert(
            insert_monitor(&monitors, owner, machine, "monitor", URL, None)
                .await
                .id,
        );
    }
    sqlx::query!(
        "UPDATE monitors SET next_check_at = now() - interval '3 hours' WHERE id = $1",
        earliest,
    )
    .execute(&pool)
    .await
    .unwrap();

    let mut lock = pool.begin().await.unwrap();
    sqlx::query!("SELECT id FROM monitors WHERE id = $1 FOR UPDATE", earliest)
        .fetch_one(&mut *lock)
        .await
        .unwrap();
    let claimed = tokio::time::timeout(StdDuration::from_secs(5), schedule.claim(2))
        .await
        .expect("claim waited for the locked monitor")
        .unwrap();
    assert_eq!(claimed.len(), 2);
    let actual = claimed
        .into_iter()
        .map(|due| due.monitor_id)
        .collect::<HashSet<_>>();
    assert_eq!(actual, expected);
    lock.rollback().await.unwrap();
    assert_eq!(claim_one(&schedule).await.monitor_id, earliest);
}

#[sqlx::test(migrations = false)]
async fn paused_monitors_and_deleted_owners_are_not_claimed(pool: PgPool) {
    let (schedule, monitors, owner, paused) = setup(&pool).await;
    monitors.pause(owner, paused).await.unwrap();

    let deleted = insert_user(&pool).await;
    let machine = insert_machine(&pool, deleted).await;
    insert_monitor(&monitors, deleted, machine, "deleted owner", URL, None).await;
    sqlx::query!("UPDATE users SET deleted_at = now() WHERE id = $1", deleted)
        .execute(&pool)
        .await
        .unwrap();

    assert!(schedule.claim(100).await.unwrap().is_empty());
}

async fn age_claim(pool: &PgPool, id: Uuid) {
    sqlx::query("UPDATE monitors SET last_claimed_at = now() - interval '2 hours' WHERE id = $1")
        .bind(id)
        .execute(pool)
        .await
        .unwrap();
}

#[sqlx::test(migrations = false)]
async fn stale_results_are_dropped(pool: PgPool) {
    let (schedule, monitors, owner, first_id) = setup(&pool).await;
    let machine = insert_machine(&pool, owner).await;
    let changed_url = ("https://changed.test/", Some(204));
    let changed_status = (URL, Some(200));

    let first = claim_one(&schedule).await;
    age_claim(&pool, first_id).await;
    monitors
        .update(
            owner,
            first_id,
            &valid_update("monitor", changed_url.0, changed_url.1),
        )
        .await
        .unwrap();
    let after_url_change = claim_one(&schedule).await;
    age_claim(&pool, first_id).await;
    monitors
        .update(
            owner,
            first_id,
            &valid_update("monitor", changed_status.0, changed_status.1),
        )
        .await
        .unwrap();
    let before_pause = claim_one(&schedule).await;
    monitors.pause(owner, first_id).await.unwrap();
    assert!(
        !schedule
            .record(&before_pause, postgres_timestamp(), &FAILURE)
            .await
            .unwrap()
    );
    age_claim(&pool, first_id).await;
    monitors.resume(owner, first_id).await.unwrap();
    assert_eq!(claim_one(&schedule).await.monitor_id, first_id);

    let deleted = insert_monitor(&monitors, owner, machine, "deleted", URL, None).await;
    let before_delete = claim_one(&schedule).await;
    assert_eq!(before_delete.monitor_id, deleted.id);
    monitors.delete(owner, deleted.id).await.unwrap();

    for due in [first, after_url_change, before_pause, before_delete] {
        assert!(
            !schedule
                .record(&due, postgres_timestamp(), &FAILURE)
                .await
                .unwrap()
        );
    }
    assert_eq!(counts(&pool).await, (0, 0, 0));
}

#[sqlx::test(migrations = false)]
async fn results_older_than_the_last_check_are_dropped(pool: PgPool) {
    let (schedule, monitors, owner, id) = setup(&pool).await;
    let older = claim_one(&schedule).await;
    make_due_again(&pool, id).await;
    let newer = claim_one(&schedule).await;
    assert_eq!(
        (older.monitor_id, older.revision),
        (newer.monitor_id, newer.revision)
    );

    let first = postgres_timestamp() - Duration::minutes(2);
    let second = first + Duration::MINUTE;
    let success = CheckResult {
        outcome: Outcome::Up,
        status_code: Some(204),
        latency_ms: Some(4),
    };
    assert!(schedule.record(&newer, second, &success).await.unwrap());
    assert!(
        !schedule.record(&older, first, &FAILURE).await.unwrap(),
        "older result was accepted"
    );

    let (monitor, _) = monitors.find(owner, id).await.unwrap();
    assert_eq!(monitor.state, State::Up);
    assert_eq!(monitor.last_checked_at, Some(second));
    assert_eq!(monitor.last_latency_ms, success.latency_ms);
    let progress = sqlx::query!(
        "SELECT consecutive_failures, first_failure_at FROM monitors WHERE id = $1",
        id,
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(progress.consecutive_failures, 0);
    assert_eq!(progress.first_failure_at, None);
    assert_eq!(counts(&pool).await, (1, 0, 0));

    make_due_again(&pool, id).await;
    let later = claim_one(&schedule).await;
    assert!(
        schedule
            .record(&later, second + Duration::MINUTE, &FAILURE)
            .await
            .unwrap()
    );
    assert_eq!(monitors.find(owner, id).await.unwrap().0.state, State::Up);
    assert_eq!(counts(&pool).await, (2, 0, 0));
}

#[sqlx::test(migrations = false)]
async fn results_at_the_last_check_time_are_dropped(pool: PgPool) {
    let (schedule, _, _, _) = setup(&pool).await;
    let due = claim_one(&schedule).await;
    let checked_at = postgres_timestamp();
    assert!(schedule.record(&due, checked_at, &FAILURE).await.unwrap());

    for duplicate in [checked_at, checked_at + Duration::NANOSECOND] {
        let result = schedule.record(&due, duplicate, &FAILURE).await;
        assert!(
            matches!(result, Ok(false)),
            "expected a dropped result, got {result:?}"
        );
    }
    assert_eq!(counts(&pool).await, (1, 0, 0));
}

#[sqlx::test(migrations = false)]
async fn second_failure_opens_an_incident_and_success_recovers_it(pool: PgPool) {
    let (schedule, monitors, owner, id) = setup(&pool).await;
    let due = claim_one(&schedule).await;
    let next = sqlx::query_scalar!("SELECT next_check_at FROM monitors WHERE id = $1", id)
        .fetch_one(&pool)
        .await
        .unwrap();
    let first = postgres_timestamp() - Duration::minutes(3);
    assert!(schedule.record(&due, first, &FAILURE).await.unwrap());
    assert_eq!(
        monitors.find(owner, id).await.unwrap().0.state,
        State::Pending
    );

    let second = first + Duration::MINUTE;
    assert!(schedule.record(&due, second, &FAILURE).await.unwrap());
    let (down, _) = monitors.find(owner, id).await.unwrap();
    assert_eq!(down.state, State::Down);
    assert_eq!(down.down_since, Some(first));
    assert_eq!(down.last_checked_at, Some(second));
    assert_eq!(down.last_latency_ms, FAILURE.latency_ms);
    assert_eq!(counts(&pool).await, (2, 1, 1));

    assert!(
        schedule
            .record(&due, second + Duration::SECOND, &FAILURE)
            .await
            .unwrap()
    );
    let recovery = first + Duration::minutes(2);
    let success = CheckResult {
        outcome: Outcome::Up,
        status_code: Some(204),
        latency_ms: Some(4),
    };
    assert!(schedule.record(&due, recovery, &success).await.unwrap());
    let (up, _) = monitors.find(owner, id).await.unwrap();
    assert_eq!(up.state, State::Up);
    assert_eq!(up.down_since, None);
    assert_eq!(up.last_checked_at, Some(recovery));
    assert_eq!(up.last_latency_ms, success.latency_ms);
    assert_eq!(counts(&pool).await, (4, 1, 2));

    let incident = sqlx::query!(
        "SELECT id, started_at, ended_at, error_kind, status_code FROM incidents WHERE monitor_id = $1",
        id,
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(incident.started_at, first);
    assert_eq!(incident.ended_at, Some(recovery));
    assert_eq!(incident.error_kind, "status");
    assert_eq!(incident.status_code, Some(503));
    let alerts = sqlx::query!(
        "SELECT owner_id, kind, created_at, next_attempt_at FROM alerts WHERE incident_id = $1 ORDER BY kind",
        incident.id,
    )
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(
        alerts
            .iter()
            .map(|row| row.kind.as_str())
            .collect::<Vec<_>>(),
        ["down", "recovered"]
    );
    for row in alerts {
        assert_eq!(row.owner_id, owner);
        assert_eq!(row.next_attempt_at - row.created_at, Duration::MINUTE);
    }
    assert_eq!(
        sqlx::query_scalar!("SELECT next_check_at FROM monitors WHERE id = $1", id)
            .fetch_one(&pool)
            .await
            .unwrap(),
        next,
    );
}

#[sqlx::test(migrations = false)]
async fn unknown_is_recorded_without_changing_progress(pool: PgPool) {
    let (schedule, monitors, owner, id) = setup(&pool).await;
    let due = claim_one(&schedule).await;
    let first = postgres_timestamp() - Duration::minutes(2);
    assert!(schedule.record(&due, first, &FAILURE).await.unwrap());

    let checked_at = first + Duration::MINUTE;
    let unknown = CheckResult {
        outcome: Outcome::Unknown,
        status_code: None,
        latency_ms: Some(10),
    };
    assert!(schedule.record(&due, checked_at, &unknown).await.unwrap());
    let row = sqlx::query!(
        "SELECT outcome, status_code, latency_ms, error_kind FROM checks WHERE monitor_id = $1 AND checked_at = $2",
        id,
        checked_at,
    )
    .fetch_optional(&pool)
    .await
    .unwrap();
    assert!(row.is_some(), "unknown check was not stored");
    let row = row.unwrap();
    assert_eq!(row.outcome, "unknown");
    assert_eq!(row.status_code, None);
    assert_eq!(row.latency_ms, unknown.latency_ms);
    assert_eq!(row.error_kind, None);
    let (monitor, _) = monitors.find(owner, id).await.unwrap();
    assert_eq!(monitor.state, State::Pending);
    assert_eq!(monitor.last_checked_at, Some(checked_at));
    assert_eq!(monitor.last_latency_ms, unknown.latency_ms);
    let progress = sqlx::query!(
        "SELECT consecutive_failures, first_failure_at FROM monitors WHERE id = $1",
        id,
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(progress.consecutive_failures, 1);
    assert_eq!(progress.first_failure_at, Some(first));

    assert!(
        schedule
            .record(&due, checked_at + Duration::SECOND, &FAILURE)
            .await
            .unwrap()
    );
    assert_eq!(
        monitors.find(owner, id).await.unwrap().0.down_since,
        Some(first)
    );
}

#[sqlx::test(migrations = false)]
async fn alert_insert_failure_rolls_back_check_and_state(pool: PgPool) {
    let (schedule, monitors, owner, id) = setup(&pool).await;
    let due = claim_one(&schedule).await;
    let first = postgres_timestamp() - Duration::minutes(2);
    assert!(schedule.record(&due, first, &FAILURE).await.unwrap());
    sqlx::query("ALTER TABLE alerts ADD CONSTRAINT reject_down_alert CHECK (kind <> 'down')")
        .execute(&pool)
        .await
        .unwrap();

    let second = first + Duration::MINUTE;
    assert!(matches!(
        schedule.record(&due, second, &FAILURE).await,
        Err(MonitorError::Repository(_)),
    ));
    assert_eq!(counts(&pool).await, (1, 0, 0));
    let (monitor, _) = monitors.find(owner, id).await.unwrap();
    assert_eq!(monitor.state, State::Pending);
    assert_eq!(monitor.last_checked_at, Some(first));
    let progress = sqlx::query!(
        "SELECT consecutive_failures, first_failure_at FROM monitors WHERE id = $1",
        id,
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(progress.consecutive_failures, 1);
    assert_eq!(progress.first_failure_at, Some(first));

    sqlx::query("ALTER TABLE alerts DROP CONSTRAINT reject_down_alert")
        .execute(&pool)
        .await
        .unwrap();
    assert!(schedule.record(&due, second, &FAILURE).await.unwrap());
    assert_eq!(counts(&pool).await, (2, 1, 1));
}

#[sqlx::test(migrations = false)]
async fn prune_deletes_old_checks_in_bounded_batches(pool: PgPool) {
    let (schedule, _, _, id) = setup(&pool).await;
    let now = postgres_timestamp();
    let recent = now - Duration::days(29);
    for checked_at in [now - Duration::days(32), now - Duration::days(31), recent] {
        sqlx::query!(
            "INSERT INTO checks (monitor_id, checked_at, outcome) VALUES ($1, $2, 'unknown')",
            id,
            checked_at,
        )
        .execute(&pool)
        .await
        .unwrap();
    }

    assert_eq!(schedule.prune(0).await.unwrap(), 0);
    assert_eq!(schedule.prune(1).await.unwrap(), 1);
    assert_eq!(counts(&pool).await, (2, 0, 0));
    assert_eq!(schedule.prune(100).await.unwrap(), 1);
    let remaining = sqlx::query_scalar!("SELECT checked_at FROM checks ORDER BY checked_at")
        .fetch_all(&pool)
        .await
        .unwrap();
    assert_eq!(remaining, [recent]);
}

#[sqlx::test(migrations = false)]
async fn reclaims_future_schedule_once_and_accepts_a_result_after_clock_rollback(pool: PgPool) {
    let (schedule, monitors, owner, id) = setup(&pool).await;
    let old = claim_one(&schedule).await;
    sqlx::query(
        "UPDATE monitors SET next_check_at = now() + interval '3 hours',
                 last_checked_at = now() + interval '2 hours' WHERE id = $1",
    )
    .bind(id)
    .execute(&pool)
    .await
    .unwrap();

    let other = PgScheduleRepository::new(pool.clone());
    let (first, second) = tokio::try_join!(schedule.claim(1), other.claim(1)).unwrap();
    let mut claims: Vec<_> = first.into_iter().chain(second).collect();
    assert_eq!(
        claims.len(),
        1,
        "the future schedule must be claimed exactly once"
    );
    let at = postgres_timestamp();
    let due = claims.pop().unwrap();
    assert!(!other.record(&old, at, &FAILURE).await.unwrap());
    assert!(
        !other
            .record(&due, at + Duration::hours(2), &FAILURE)
            .await
            .unwrap()
    );
    assert!(schedule.record(&due, at, &FAILURE).await.unwrap());
    assert!(
        !other
            .record(&due, at - Duration::SECOND, &FAILURE)
            .await
            .unwrap()
    );
    assert_eq!(
        monitors.find(owner, id).await.unwrap().0.last_checked_at,
        Some(at)
    );
}

#[sqlx::test(migrations = false)]
async fn repeated_edits_and_resumes_preserve_the_ten_second_claim_floor(pool: PgPool) {
    let (schedule, monitors, owner, id) = setup(&pool).await;
    claim_one(&schedule).await;
    for host in ["other.test", "third.test"] {
        monitors
            .update(
                owner,
                id,
                &valid_update("monitor", &format!("https://{host}/"), None),
            )
            .await
            .unwrap();
        monitors.pause(owner, id).await.unwrap();
        monitors.resume(owner, id).await.unwrap();
    }
    let other = PgScheduleRepository::new(pool.clone());
    assert!(
        other.claim(1).await.unwrap().is_empty(),
        "an edit made a just-claimed monitor due"
    );

    monitors.pause(owner, id).await.unwrap();
    age_claim(&pool, id).await;
    monitors.resume(owner, id).await.unwrap();
    assert_eq!(claim_one(&other).await.monitor_id, id);

    sqlx::query(
        "UPDATE monitors SET last_claimed_at = now() + interval '2 hours',
                                        next_check_at = now() + interval '2 hours' WHERE id = $1",
    )
    .bind(id)
    .execute(&pool)
    .await
    .unwrap();
    monitors
        .update(
            owner,
            id,
            &valid_update("monitor", "https://corrected.test/", None),
        )
        .await
        .unwrap();
    let is_due: bool =
        sqlx::query_scalar("SELECT next_check_at <= now() FROM monitors WHERE id = $1")
            .bind(id)
            .fetch_one(&pool)
            .await
            .unwrap();
    assert!(is_due, "edit retained a future schedule");
    assert_eq!(claim_one(&other).await.monitor_id, id);
}

#[sqlx::test(migrations = false)]
async fn a_check_gap_starts_a_new_failure_streak(pool: PgPool) {
    let (schedule, monitors, owner, id) = setup(&pool).await;
    let due = claim_one(&schedule).await;
    let at = postgres_timestamp();
    assert!(
        schedule
            .record(&due, at - Duration::hours(3), &FAILURE)
            .await
            .unwrap()
    );
    assert!(schedule.record(&due, at, &FAILURE).await.unwrap());
    assert_eq!(
        monitors.find(owner, id).await.unwrap().0.state,
        State::Pending
    );
    assert_eq!(counts(&pool).await, (2, 0, 0));
}
