use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant as ProbeInstant};

use domain::monitor::{
    AlertRepository, CheckResult, Connectivity, Outcome, Prober, ScheduleRepository,
};
use infra::mail::{MailSendError, SmtpSender};
use tokio::sync::watch;
use tokio::task::{Id, JoinError, JoinSet};
use tokio::time::Instant;

pub struct WorkerParts {
    pub schedule: Arc<dyn ScheduleRepository>,
    pub alerts: Arc<dyn AlertRepository>,
    pub prober: Arc<dyn Prober>,
    pub connectivity: Arc<dyn Connectivity>,
    pub mail: Arc<SmtpSender>,
    pub concurrency: usize,
}

const MAIL_FAILURE_LIMIT: Duration = Duration::from_secs(15 * 60);

#[derive(Clone, Default)]
pub struct Heartbeat(Arc<Mutex<WorkerHealth>>);

#[derive(Default)]
struct WorkerHealth {
    last_claim: Option<Instant>,
    mail_failure_since: Option<Instant>,
    mail_unhealthy: bool,
}

impl WorkerHealth {
    fn refresh_mail_status(&mut self) {
        let unhealthy = self
            .mail_failure_since
            .is_some_and(|since| since.elapsed() >= MAIL_FAILURE_LIMIT);
        if unhealthy && !self.mail_unhealthy {
            tracing::warn!("alert email delivery unhealthy");
        } else if !unhealthy && self.mail_unhealthy {
            tracing::info!("alert email delivery healthy");
        }
        self.mail_unhealthy = unhealthy;
    }
}

impl Heartbeat {
    pub fn beat(&self) {
        if let Ok(mut health) = self.0.lock() {
            health.last_claim = Some(Instant::now());
        }
    }

    pub fn is_recent(&self) -> bool {
        self.0.lock().is_ok_and(|health| {
            !health.mail_unhealthy
                && health
                    .last_claim
                    .is_some_and(|checked_at| checked_at.elapsed() < Duration::from_secs(180))
        })
    }

    fn watch_mail(&self) -> bool {
        self.0
            .lock()
            .is_ok_and(|health| health.mail_failure_since.is_some())
    }

    fn mail_result(&self, result: &Result<(), MailSendError>) {
        if let Ok(mut health) = self.0.lock() {
            match result {
                Ok(()) | Err(MailSendError::Rejected) => health.mail_failure_since = None,
                Err(
                    MailSendError::Connection
                    | MailSendError::Tls
                    | MailSendError::Authentication
                    | MailSendError::Timeout,
                ) => {
                    health.mail_failure_since.get_or_insert_with(Instant::now);
                }
                Err(_) => {}
            }
            health.refresh_mail_status();
        }
    }

    fn mail_queue(&self, empty: bool) {
        if let Ok(mut health) = self.0.lock() {
            if empty {
                health.mail_failure_since = None;
            }
            health.refresh_mail_status();
        }
    }
}

struct ConnectivityWatch {
    source: Arc<dyn Connectivity>,
    offline: tokio::sync::Mutex<bool>,
}

impl ConnectivityWatch {
    fn new(source: Arc<dyn Connectivity>) -> Self {
        Self {
            source,
            offline: tokio::sync::Mutex::new(false),
        }
    }

    async fn observe(&self, probe_started: Option<ProbeInstant>) -> bool {
        let mut offline = self.offline.lock().await;
        if probe_started.is_none() && !*offline {
            return true;
        }
        let online = self
            .source
            .is_online(probe_started.unwrap_or_else(ProbeInstant::now))
            .await;
        if !online && !*offline {
            tracing::warn!("monitor connectivity lost; network failures count as unknown");
        } else if online && *offline {
            tracing::info!("monitor connectivity restored");
        }
        *offline = !online;
        online
    }
}

async fn connectivity_loop(connectivity: Arc<ConnectivityWatch>, mut stop: watch::Receiver<bool>) {
    let mut ticker = tokio::time::interval(Duration::from_secs(10));
    ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
    loop {
        tokio::select! {
            _ = wait_for_stop(&mut stop) => return,
            _ = async {
                ticker.tick().await;
                connectivity.observe(None).await;
            } => {}
        }
    }
}

pub async fn run(parts: WorkerParts, heartbeat: Heartbeat, stop: watch::Receiver<bool>) {
    let mut loops = JoinSet::new();
    let connectivity = Arc::new(ConnectivityWatch::new(parts.connectivity));
    loops.spawn(connectivity_loop(connectivity.clone(), stop.clone()));
    loops.spawn(check_loop(
        parts.schedule.clone(),
        parts.prober,
        connectivity,
        parts.concurrency,
        heartbeat.clone(),
        stop.clone(),
    ));
    loops.spawn(mail_loop(parts.alerts, parts.mail, heartbeat, stop.clone()));
    loops.spawn(prune_loop(parts.schedule, stop.clone()));
    while let Some(result) = loops.join_next().await {
        if !*stop.borrow() {
            match result {
                Ok(()) => tracing::error!(
                    reason = "worker_loop_stopped",
                    "background worker loop stopped unexpectedly"
                ),
                Err(_) => tracing::error!(
                    reason = "worker_loop_panicked",
                    "background worker loop failed"
                ),
            }
            return;
        }
    }
}

async fn check_loop(
    schedule: Arc<dyn ScheduleRepository>,
    prober: Arc<dyn Prober>,
    connectivity: Arc<ConnectivityWatch>,
    concurrency: usize,
    heartbeat: Heartbeat,
    mut stop: watch::Receiver<bool>,
) {
    let mut checks = JoinSet::<()>::new();
    let mut monitor_ids = HashMap::<Id, String>::new();
    let mut ticker = tokio::time::interval(Duration::from_secs(1));
    ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
    ticker.tick().await;

    loop {
        while let Some(result) = checks.try_join_next_with_id() {
            log_check_result(result, &mut monitor_ids);
        }
        if *stop.borrow() {
            break;
        }
        let free = concurrency.saturating_sub(checks.len());
        if free > 0 {
            match schedule
                .claim(i64::try_from(free).unwrap_or(i64::MAX))
                .await
            {
                Ok(due) => {
                    heartbeat.beat();
                    for due in due.into_iter().take(free) {
                        let monitor_id = due.monitor_id.to_string();
                        let schedule = schedule.clone();
                        let prober = prober.clone();
                        let connectivity = connectivity.clone();
                        let task = checks.spawn(check_one(schedule, prober, connectivity, due));
                        monitor_ids.insert(task.id(), monitor_id);
                    }
                }
                Err(_) => {
                    tracing::error!(reason = "claim_failed", "monitor check claim failed");
                }
            }
        }
        tokio::select! {
            _ = ticker.tick() => {}
            Some(result) = checks.join_next_with_id(), if !checks.is_empty() => log_check_result(result, &mut monitor_ids),
            _ = wait_for_stop(&mut stop) => break,
        }
    }

    while let Some(result) = checks.join_next_with_id().await {
        log_check_result(result, &mut monitor_ids);
    }
}

async fn check_one(
    schedule: Arc<dyn ScheduleRepository>,
    prober: Arc<dyn Prober>,
    connectivity: Arc<ConnectivityWatch>,
    due: domain::monitor::DueCheck,
) {
    let probe_started = ProbeInstant::now();
    let mut result = prober.probe(&due.url, due.expected_status).await;
    if matches!(result.outcome, Outcome::Down(error) if error.is_network())
        && !connectivity.observe(Some(probe_started)).await
    {
        result = CheckResult {
            outcome: Outcome::Unknown,
            status_code: None,
            latency_ms: None,
        };
    }
    match schedule.record(&due, due.claimed_at, &result).await {
        Ok(true) => {}
        Ok(false) => tracing::warn!(monitor_id = %due.monitor_id, "monitor check result refused"),
        Err(_) => {
            tracing::error!(monitor_id = %due.monitor_id, reason = "record_failed", "monitor check record failed")
        }
    }
}

fn log_check_result(result: Result<(Id, ()), JoinError>, monitor_ids: &mut HashMap<Id, String>) {
    match result {
        Ok((id, ())) => {
            monitor_ids.remove(&id);
        }
        Err(error) => {
            if let Some(monitor_id) = monitor_ids.remove(&error.id()) {
                tracing::error!(monitor_id = %monitor_id, reason = "check_panicked", "monitor check failed");
            } else {
                tracing::error!(reason = "check_task_panicked", "monitor check task failed");
            }
        }
    }
}

async fn mail_loop(
    alerts: Arc<dyn AlertRepository>,
    mail: Arc<SmtpSender>,
    heartbeat: Heartbeat,
    mut stop: watch::Receiver<bool>,
) {
    let mut ticker = tokio::time::interval(Duration::from_secs(5));
    ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
    ticker.tick().await;
    loop {
        if *stop.borrow() {
            return;
        }
        loop {
            if *stop.borrow() {
                return;
            }
            match alerts.expire().await {
                Ok(count) if count != 0 => {
                    tracing::info!(expired = count, "old alerts expired");
                }
                Ok(_) => {}
                Err(_) => {
                    tracing::error!(reason = "expire_failed", "alert expiration failed");
                }
            }
            if *stop.borrow() {
                return;
            }
            let batch = match alerts.claim().await {
                Ok(Some(batch)) => batch,
                Ok(None) => {
                    if heartbeat.watch_mail() {
                        match alerts.has_waiting().await {
                            Ok(waiting) => heartbeat.mail_queue(!waiting),
                            Err(_) => {
                                heartbeat.mail_queue(false);
                                tracing::error!(
                                    reason = "alert_waiting_failed",
                                    "alert queue status failed"
                                );
                            }
                        }
                    }
                    break;
                }
                Err(_) => {
                    tracing::error!(reason = "alert_claim_failed", "alert claim failed");
                    break;
                }
            };
            let ids = batch
                .alerts
                .iter()
                .map(|alert| alert.id)
                .collect::<Vec<_>>();
            let (subject, body) = crate::alerts::alert_email(batch.language, &batch.alerts);
            let result = mail.send(&batch.email, &subject, body).await;
            heartbeat.mail_result(&result);
            if result.is_err() {
                tracing::error!(alert_ids = ?ids, reason = "send_failed", "alert email failed");
                if *stop.borrow() {
                    return;
                }
                continue;
            }
            if alerts.mark_sent(&ids).await.is_err() {
                tracing::error!(alert_ids = ?ids, reason = "mark_sent_failed", "alert email status failed");
            }
            if *stop.borrow() {
                return;
            }
        }
        tokio::select! {
            _ = ticker.tick() => {}
            _ = wait_for_stop(&mut stop) => return,
        }
    }
}

async fn prune_loop(schedule: Arc<dyn ScheduleRepository>, mut stop: watch::Receiver<bool>) {
    let mut ticker = tokio::time::interval(Duration::from_secs(60 * 60));
    ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
    ticker.tick().await;
    loop {
        if *stop.borrow() {
            return;
        }
        loop {
            let pruned = schedule.prune(10_000).await;
            match pruned {
                Ok(10_000) if !*stop.borrow() => continue,
                Ok(_) => break,
                Err(_) => {
                    tracing::error!(reason = "prune_failed", "check pruning failed");
                    break;
                }
            }
        }
        tokio::select! {
            _ = ticker.tick() => {}
            _ = wait_for_stop(&mut stop) => return,
        }
    }
}

async fn wait_for_stop(stop: &mut watch::Receiver<bool>) {
    if *stop.borrow() {
        return;
    }
    loop {
        if stop.changed().await.is_err() || *stop.borrow() {
            return;
        }
    }
}

#[cfg(test)]
mod tests {
    use std::collections::VecDeque;
    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
    use std::sync::{Arc, Mutex};
    use std::time::Duration;

    use async_trait::async_trait;
    use domain::monitor::{
        Alert, AlertBatch, AlertKind, AlertRepository, CheckResult, Connectivity, DueCheck,
        ErrorKind, MonitorError, Outcome, Prober, ScheduleRepository,
    };
    use domain::shared::FieldError;
    use infra::mail::{SmtpSender, SmtpSettings, SmtpTls};
    use time::OffsetDateTime;
    use tokio::net::TcpListener;
    use tokio::sync::{Notify, watch};
    use tokio::task::JoinHandle;
    use uuid::Uuid;

    use super::{Heartbeat, WorkerParts, run};

    struct FakeSchedule {
        due: Mutex<VecDeque<DueCheck>>,
        fail_claims: AtomicUsize,
        claims: AtomicUsize,
        records: Mutex<Vec<(Uuid, OffsetDateTime, CheckResult)>>,
        prune_results: Mutex<VecDeque<u64>>,
        prune_limits: Mutex<Vec<i64>>,
    }

    impl FakeSchedule {
        fn due(count: usize) -> Arc<Self> {
            Arc::new(Self {
                due: Mutex::new((0..count).map(due).collect()),
                fail_claims: AtomicUsize::new(0),
                claims: AtomicUsize::new(0),
                records: Mutex::new(Vec::new()),
                prune_results: Mutex::new(VecDeque::from([0])),
                prune_limits: Mutex::new(Vec::new()),
            })
        }

        fn failing_claims(count: usize) -> Arc<Self> {
            let schedule = Self::due(0);
            schedule.fail_claims.store(count, Ordering::SeqCst);
            schedule
        }

        fn prune_results(results: &[u64]) -> Arc<Self> {
            let schedule = Self::due(0);
            *schedule.prune_results.lock().unwrap() = results.iter().copied().collect();
            schedule
        }

        fn add_due(&self, monitor: DueCheck) {
            self.due.lock().unwrap().push_back(monitor);
        }
    }

    #[async_trait]
    impl ScheduleRepository for FakeSchedule {
        async fn claim(&self, limit: i64) -> Result<Vec<DueCheck>, MonitorError> {
            self.claims.fetch_add(1, Ordering::SeqCst);
            if self
                .fail_claims
                .try_update(Ordering::SeqCst, Ordering::SeqCst, |count| {
                    count.checked_sub(1)
                })
                .is_ok()
            {
                return Err(repository_error());
            }
            let mut due = self.due.lock().unwrap();
            Ok((0..usize::try_from(limit).unwrap_or_default())
                .filter_map(|_| due.pop_front())
                .collect())
        }

        async fn record(
            &self,
            due: &DueCheck,
            checked_at: OffsetDateTime,
            result: &CheckResult,
        ) -> Result<bool, MonitorError> {
            self.records
                .lock()
                .unwrap()
                .push((due.monitor_id, checked_at, *result));
            Ok(true)
        }

        async fn prune(&self, limit: i64) -> Result<u64, MonitorError> {
            self.prune_limits.lock().unwrap().push(limit);
            Ok(self.prune_results.lock().unwrap().pop_front().unwrap_or(0))
        }
    }

    struct FakeAlerts {
        batches: Mutex<VecDeque<Option<AlertBatch>>>,
        claims: AtomicUsize,
        expires: AtomicUsize,
        claims_after_expire: Mutex<Vec<usize>>,
        marked: Mutex<Vec<Vec<Uuid>>>,
        panic_claim: AtomicBool,
        waiting: AtomicBool,
    }

    impl FakeAlerts {
        fn empty() -> Arc<Self> {
            Arc::new(Self {
                batches: Mutex::new(VecDeque::new()),
                claims: AtomicUsize::new(0),
                expires: AtomicUsize::new(0),
                claims_after_expire: Mutex::new(Vec::new()),
                marked: Mutex::new(Vec::new()),
                panic_claim: AtomicBool::new(false),
                waiting: AtomicBool::new(false),
            })
        }

        fn panicking() -> Arc<Self> {
            let alerts = Self::empty();
            alerts.panic_claim.store(true, Ordering::SeqCst);
            alerts
        }

        fn one_batch(batch: AlertBatch) -> Arc<Self> {
            Self::batches(vec![batch])
        }

        fn batches(batches: Vec<AlertBatch>) -> Arc<Self> {
            let alerts = Self::empty();
            *alerts.batches.lock().unwrap() = batches.into_iter().map(Some).collect();
            alerts
        }
    }

    #[async_trait]
    impl AlertRepository for FakeAlerts {
        async fn claim(&self) -> Result<Option<AlertBatch>, MonitorError> {
            self.claims.fetch_add(1, Ordering::SeqCst);
            self.claims_after_expire
                .lock()
                .unwrap()
                .push(self.expires.load(Ordering::SeqCst));
            if self.panic_claim.load(Ordering::SeqCst) {
                panic!("test alert claim panic");
            }
            Ok(self.batches.lock().unwrap().pop_front().flatten())
        }

        async fn has_waiting(&self) -> Result<bool, MonitorError> {
            Ok(self.waiting.load(Ordering::SeqCst))
        }

        async fn mark_sent(&self, ids: &[Uuid]) -> Result<(), MonitorError> {
            self.marked.lock().unwrap().push(ids.to_vec());
            Ok(())
        }

        async fn expire(&self) -> Result<u64, MonitorError> {
            self.expires.fetch_add(1, Ordering::SeqCst);
            Ok(0)
        }
    }

    struct FakeProber {
        result: CheckResult,
        delay: Duration,
        calls: AtomicUsize,
        active: AtomicUsize,
        peak: AtomicUsize,
        panic_first: AtomicBool,
        gate: Option<Arc<Notify>>,
    }

    impl FakeProber {
        fn new(result: CheckResult, delay: Duration) -> Arc<Self> {
            Arc::new(Self {
                result,
                delay,
                calls: AtomicUsize::new(0),
                active: AtomicUsize::new(0),
                peak: AtomicUsize::new(0),
                panic_first: AtomicBool::new(false),
                gate: None,
            })
        }

        fn gated(result: CheckResult, gate: Arc<Notify>) -> Arc<Self> {
            Arc::new(Self {
                result,
                delay: Duration::ZERO,
                calls: AtomicUsize::new(0),
                active: AtomicUsize::new(0),
                peak: AtomicUsize::new(0),
                panic_first: AtomicBool::new(false),
                gate: Some(gate),
            })
        }

        fn panic_first(result: CheckResult) -> Arc<Self> {
            let prober = Self::new(result, Duration::ZERO);
            prober.panic_first.store(true, Ordering::SeqCst);
            prober
        }
    }

    struct Active<'a>(&'a AtomicUsize);

    impl Drop for Active<'_> {
        fn drop(&mut self) {
            self.0.fetch_sub(1, Ordering::SeqCst);
        }
    }

    #[async_trait]
    impl Prober for FakeProber {
        fn check_url(&self, url: &str) -> Result<String, FieldError> {
            Ok(url.to_owned())
        }

        async fn probe(&self, _url: &str, _expected_status: Option<u16>) -> CheckResult {
            self.calls.fetch_add(1, Ordering::SeqCst);
            let active = self.active.fetch_add(1, Ordering::SeqCst) + 1;
            self.peak.fetch_max(active, Ordering::SeqCst);
            let _active = Active(&self.active);
            if self.panic_first.swap(false, Ordering::SeqCst) {
                panic!("check panic for test");
            }
            if let Some(gate) = &self.gate {
                gate.notified().await;
            }
            tokio::time::sleep(self.delay).await;
            self.result
        }
    }

    struct FakeConnectivity {
        online: AtomicBool,
        calls: AtomicUsize,
    }

    impl FakeConnectivity {
        fn new(online: bool) -> Arc<Self> {
            Arc::new(Self {
                online: AtomicBool::new(online),
                calls: AtomicUsize::new(0),
            })
        }
    }

    #[async_trait]
    impl Connectivity for FakeConnectivity {
        async fn is_online(&self, _probe_started: std::time::Instant) -> bool {
            self.calls.fetch_add(1, Ordering::SeqCst);
            self.online.load(Ordering::SeqCst)
        }
    }

    fn due(index: usize) -> DueCheck {
        DueCheck {
            monitor_id: Uuid::from_u128(index as u128 + 1),
            revision: 0,
            claimed_at: OffsetDateTime::UNIX_EPOCH,
            url: format!("https://monitor-{index}.example.test/private-token"),
            expected_status: None,
        }
    }

    fn mail(port: u16) -> Arc<SmtpSender> {
        Arc::new(
            SmtpSender::new(SmtpSettings {
                host: "127.0.0.1".to_owned(),
                port,
                username: None,
                password: None,
                from: "Keelwatch <no-reply@example.test>".to_owned(),
                tls: SmtpTls::None,
            })
            .unwrap(),
        )
    }

    fn parts(
        schedule: Arc<dyn ScheduleRepository>,
        alerts: Arc<FakeAlerts>,
        prober: Arc<FakeProber>,
        connectivity: Arc<FakeConnectivity>,
        mail: Arc<SmtpSender>,
        concurrency: usize,
    ) -> WorkerParts {
        WorkerParts {
            schedule,
            alerts,
            prober,
            connectivity,
            mail,
            concurrency,
        }
    }

    fn start(parts: WorkerParts) -> (JoinHandle<()>, watch::Sender<bool>, Heartbeat) {
        let (stop, receiver) = watch::channel(false);
        let heartbeat = Heartbeat::default();
        let task = tokio::spawn(run(parts, heartbeat.clone(), receiver));
        (task, stop, heartbeat)
    }

    fn result(outcome: Outcome) -> CheckResult {
        CheckResult {
            outcome,
            status_code: None,
            latency_ms: None,
        }
    }

    fn repository_error() -> MonitorError {
        MonitorError::Repository(std::io::Error::other("test error").into())
    }

    async fn until(mut condition: impl FnMut() -> bool) {
        for _ in 0..10_000 {
            if condition() {
                return;
            }
            tokio::task::yield_now().await;
        }
        panic!("condition did not become true");
    }

    #[sqlx::test(migrations = false)]
    async fn real_worker_records_offline_then_online_and_drops_a_deleted_monitor(
        pool: sqlx::PgPool,
    ) {
        use infra::monitor::PgScheduleRepository;
        use tracing::instrument::WithSubscriber;

        authkit::migrate(&pool).await.unwrap();
        infra::database::migrate(&pool).await.unwrap();
        let (owner, machine, monitor) = (Uuid::now_v7(), Uuid::now_v7(), Uuid::now_v7());
        sqlx::query(
            "INSERT INTO users (id, name, email, password_hash, role_id)
                     VALUES ($1, 'User', 'worker@example.test', 'unused', $2)",
        )
        .bind(owner)
        .bind(authkit::role::USER)
        .execute(&pool)
        .await
        .unwrap();
        sqlx::query("INSERT INTO machines (id, owner_id, name, note) VALUES ($1, $2, 'Test', '')")
            .bind(machine)
            .bind(owner)
            .execute(&pool)
            .await
            .unwrap();
        sqlx::query(
            "INSERT INTO monitors (id, owner_id, machine_id, name, url)
                     VALUES ($1, $2, $3, 'Monitor', 'https://example.test/private-token')",
        )
        .bind(monitor)
        .bind(owner)
        .bind(machine)
        .execute(&pool)
        .await
        .unwrap();

        let schedule = Arc::new(PgScheduleRepository::new(pool.clone()));
        let prober = FakeProber::new(result(Outcome::Down(ErrorKind::Connect)), Duration::ZERO);
        let connectivity = FakeConnectivity::new(false);
        let watch = Arc::new(super::ConnectivityWatch::new(connectivity.clone()));
        let logs = crate::test_logs::Capture::default();
        async {
            for expected in ["unknown", "unknown", "down"] {
                connectivity
                    .online
                    .store(expected == "down", Ordering::SeqCst);
                sqlx::query("UPDATE monitors SET next_check_at = now() WHERE id = $1")
                    .bind(monitor)
                    .execute(&pool)
                    .await
                    .unwrap();
                let due = schedule.claim(1).await.unwrap().pop().unwrap();
                super::check_one(schedule.clone(), prober.clone(), watch.clone(), due).await;
                let (outcome, checked_at, claimed_at): (String, OffsetDateTime, OffsetDateTime) =
                    sqlx::query_as(
                        "SELECT checks.outcome, checks.checked_at, monitors.last_claimed_at
                         FROM checks JOIN monitors ON monitors.id = checks.monitor_id
                         WHERE monitor_id = $1 ORDER BY checked_at DESC LIMIT 1",
                    )
                    .bind(monitor)
                    .fetch_one(&pool)
                    .await
                    .unwrap();
                assert_eq!(
                    checked_at, claimed_at,
                    "use the database clock for the check"
                );
                assert_eq!(outcome, expected);
            }

            sqlx::query("UPDATE monitors SET next_check_at = now() WHERE id = $1")
                .bind(monitor)
                .execute(&pool)
                .await
                .unwrap();
            let due = schedule.claim(1).await.unwrap().pop().unwrap();
            let gate = Arc::new(Notify::new());
            let prober = FakeProber::gated(result(Outcome::Up), gate.clone());
            let delete = async {
                until(|| prober.active.load(Ordering::SeqCst) == 1).await;
                sqlx::query("DELETE FROM monitors WHERE id = $1")
                    .bind(monitor)
                    .execute(&pool)
                    .await
                    .unwrap();
                gate.notify_one();
            };
            tokio::join!(
                super::check_one(schedule.clone(), prober.clone(), watch.clone(), due),
                delete
            );
        }
        .with_subscriber(logs.subscriber())
        .await;
        let count: i64 = sqlx::query_scalar("SELECT count(*) FROM checks WHERE monitor_id = $1")
            .bind(monitor)
            .fetch_one(&pool)
            .await
            .unwrap();
        assert_eq!(count, 0);
        let events = logs.text();
        assert_eq!(events.matches("monitor connectivity lost").count(), 1);
        assert_eq!(events.matches("monitor connectivity restored").count(), 1);
        assert_eq!(events.matches("monitor check result refused").count(), 1);
        assert!(!events.contains("private-token"));
    }

    #[tokio::test(start_paused = true)]
    async fn no_more_checks_than_the_limit() {
        let schedule = FakeSchedule::due(500);
        let alerts = FakeAlerts::empty();
        let prober = FakeProber::new(result(Outcome::Up), Duration::from_secs(1));
        let connectivity = FakeConnectivity::new(true);
        let (task, stop, _) = start(parts(
            schedule.clone(),
            alerts,
            prober.clone(),
            connectivity,
            mail(1),
            20,
        ));
        tokio::task::yield_now().await;
        for _ in 0..100 {
            tokio::time::advance(Duration::from_secs(1)).await;
            for _ in 0..20 {
                tokio::task::yield_now().await;
            }
            if schedule.records.lock().unwrap().len() == 500 {
                break;
            }
        }
        stop.send(true).unwrap();
        task.await.unwrap();

        assert_eq!(prober.peak.load(Ordering::SeqCst), 20);
        assert_eq!(schedule.records.lock().unwrap().len(), 500);
    }

    #[tokio::test(start_paused = true)]
    async fn an_offline_worker_marks_nothing_down() {
        let schedule = FakeSchedule::due(1);
        let connectivity = FakeConnectivity::new(false);
        let (task, stop, _) = start(parts(
            schedule.clone(),
            FakeAlerts::empty(),
            FakeProber::new(result(Outcome::Down(ErrorKind::Connect)), Duration::ZERO),
            connectivity.clone(),
            mail(1),
            1,
        ));
        until(|| !schedule.records.lock().unwrap().is_empty()).await;
        stop.send(true).unwrap();
        task.await.unwrap();

        let (_, _, stored) = schedule.records.lock().unwrap()[0];
        assert_eq!(stored, result(Outcome::Unknown));
        assert_eq!(connectivity.calls.load(Ordering::SeqCst), 1);
    }

    #[tokio::test(start_paused = true)]
    async fn status_and_blocked_address_do_not_check_connectivity() {
        for kind in [ErrorKind::Status, ErrorKind::BlockedAddress] {
            let schedule = FakeSchedule::due(1);
            let connectivity = FakeConnectivity::new(false);
            let (task, stop, _) = start(parts(
                schedule.clone(),
                FakeAlerts::empty(),
                FakeProber::new(result(Outcome::Down(kind)), Duration::ZERO),
                connectivity.clone(),
                mail(1),
                1,
            ));
            until(|| !schedule.records.lock().unwrap().is_empty()).await;
            stop.send(true).unwrap();
            task.await.unwrap();
            assert_eq!(connectivity.calls.load(Ordering::SeqCst), 0);
            assert_eq!(
                schedule.records.lock().unwrap()[0].2,
                result(Outcome::Down(kind))
            );
        }
    }

    #[tokio::test(start_paused = true)]
    async fn a_panicking_probe_does_not_stop_the_loop() {
        let schedule = FakeSchedule::due(2);
        let prober = FakeProber::panic_first(result(Outcome::Up));
        let (task, stop, _) = start(parts(
            schedule.clone(),
            FakeAlerts::empty(),
            prober.clone(),
            FakeConnectivity::new(true),
            mail(1),
            1,
        ));
        until(|| !schedule.records.lock().unwrap().is_empty()).await;
        stop.send(true).unwrap();
        task.await.unwrap();

        assert_eq!(prober.calls.load(Ordering::SeqCst), 2);
        assert_eq!(schedule.records.lock().unwrap().len(), 1);
    }

    #[tokio::test(start_paused = true)]
    async fn failed_claim_does_not_beat_and_a_later_claim_does() {
        let schedule = FakeSchedule::failing_claims(1);
        let (task, stop, heartbeat) = start(parts(
            schedule.clone(),
            FakeAlerts::empty(),
            FakeProber::new(result(Outcome::Up), Duration::ZERO),
            FakeConnectivity::new(true),
            mail(1),
            1,
        ));
        until(|| schedule.claims.load(Ordering::SeqCst) == 1).await;
        assert!(!heartbeat.is_recent());
        tokio::time::advance(Duration::from_secs(1)).await;
        until(|| schedule.claims.load(Ordering::SeqCst) == 2).await;
        assert!(heartbeat.is_recent());
        stop.send(true).unwrap();
        task.await.unwrap();
    }

    #[tokio::test(start_paused = true)]
    async fn a_panicking_alert_claim_stops_the_worker() {
        let (mut task, stop, _) = start(parts(
            FakeSchedule::due(0),
            FakeAlerts::panicking(),
            FakeProber::new(result(Outcome::Up), Duration::ZERO),
            FakeConnectivity::new(true),
            mail(1),
            1,
        ));
        let finished = tokio::time::timeout(Duration::from_millis(10), &mut task).await;
        if finished.is_err() {
            stop.send(true).unwrap();
            task.await.unwrap();
        }
        assert!(finished.is_ok(), "worker stayed up after alert claim panic");
    }

    #[tokio::test(start_paused = true)]
    async fn heartbeat_expires_after_three_minutes() {
        let heartbeat = Heartbeat::default();
        assert!(!heartbeat.is_recent());
        heartbeat.beat();
        assert!(heartbeat.is_recent());
        tokio::time::advance(Duration::from_secs(180)).await;
        assert!(!heartbeat.is_recent());
    }

    #[tokio::test(start_paused = true)]
    async fn stop_waits_for_running_checks_and_claims_no_more() {
        let schedule = FakeSchedule::due(1);
        let gate = Arc::new(Notify::new());
        let prober = FakeProber::gated(result(Outcome::Up), gate.clone());
        let (task, stop, _) = start(parts(
            schedule.clone(),
            FakeAlerts::empty(),
            prober.clone(),
            FakeConnectivity::new(true),
            mail(1),
            1,
        ));
        until(|| prober.calls.load(Ordering::SeqCst) == 1).await;
        stop.send(true).unwrap();
        tokio::task::yield_now().await;
        assert!(!task.is_finished());
        gate.notify_one();
        task.await.unwrap();

        assert_eq!(schedule.claims.load(Ordering::SeqCst), 1);
        assert_eq!(schedule.records.lock().unwrap().len(), 1);
    }

    struct PendingSchedule {
        started: Notify,
        release: Notify,
        records: AtomicUsize,
    }

    #[async_trait]
    impl ScheduleRepository for PendingSchedule {
        async fn claim(&self, _limit: i64) -> Result<Vec<DueCheck>, MonitorError> {
            self.started.notify_one();
            self.release.notified().await;
            Ok(vec![due(10), due(11)])
        }

        async fn record(
            &self,
            _due: &DueCheck,
            _checked_at: OffsetDateTime,
            _result: &CheckResult,
        ) -> Result<bool, MonitorError> {
            self.records.fetch_add(1, Ordering::SeqCst);
            Ok(true)
        }

        async fn prune(&self, _limit: i64) -> Result<u64, MonitorError> {
            Ok(0)
        }
    }

    #[tokio::test(start_paused = true)]
    async fn a_claim_finishing_after_stop_records_every_returned_row() {
        let schedule = Arc::new(PendingSchedule {
            started: Notify::new(),
            release: Notify::new(),
            records: AtomicUsize::new(0),
        });
        let (task, stop, _) = start(parts(
            schedule.clone(),
            FakeAlerts::empty(),
            FakeProber::new(result(Outcome::Up), Duration::ZERO),
            FakeConnectivity::new(true),
            mail(1),
            2,
        ));
        schedule.started.notified().await;
        stop.send(true).unwrap();
        schedule.release.notify_one();
        task.await.unwrap();
        assert_eq!(schedule.records.load(Ordering::SeqCst), 2);
    }

    #[tokio::test]
    async fn stuck_mail_does_not_block_checks() {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let accepted = Arc::new(Notify::new());
        let release = Arc::new(Notify::new());
        let server_accepted = accepted.clone();
        let server_release = release.clone();
        let server = tokio::spawn(async move {
            let (socket, _) = listener.accept().await.unwrap();
            server_accepted.notify_one();
            server_release.notified().await;
            drop(socket);
        });
        let alert = Alert {
            id: Uuid::from_u128(10),
            incident_id: Uuid::from_u128(11),
            kind: AlertKind::Down,
            machine: "machine".to_owned(),
            monitor: "monitor".to_owned(),
            error: ErrorKind::Connect,
            status_code: None,
            started_at: OffsetDateTime::UNIX_EPOCH,
            ended_at: None,
        };
        let alerts = FakeAlerts::one_batch(AlertBatch {
            language: domain::shared::Language::En,
            email: "person@example.test".to_owned(),
            alerts: vec![alert],
        });
        let schedule = FakeSchedule::due(0);
        let (task, stop, _) = start(parts(
            schedule.clone(),
            alerts.clone(),
            FakeProber::new(result(Outcome::Up), Duration::ZERO),
            FakeConnectivity::new(true),
            mail(address.port()),
            1,
        ));
        accepted.notified().await;
        schedule.add_due(due(12));
        tokio::time::sleep(Duration::from_secs(1)).await;
        until(|| !schedule.records.lock().unwrap().is_empty()).await;
        assert_eq!(alerts.claims.load(Ordering::SeqCst), 1);

        stop.send(true).unwrap();
        tokio::task::yield_now().await;
        assert!(!task.is_finished());
        release.notify_one();
        task.await.unwrap();
        server.await.unwrap();
    }

    #[tokio::test(start_paused = true)]
    async fn smtp_success_clears_health_failure_and_recipient_rejection_cannot_start_one() {
        use infra::mail::MailSendError;
        use tracing::instrument::WithSubscriber;

        let heartbeat = Heartbeat::default();
        let logs = crate::test_logs::Capture::default();
        async {
            heartbeat.mail_result(&Err(MailSendError::Rejected));
            tokio::time::advance(super::MAIL_FAILURE_LIMIT).await;
            heartbeat.mail_queue(false);
            heartbeat.beat();
            assert!(heartbeat.is_recent());

            heartbeat.mail_result(&Err(MailSendError::Authentication));
            tokio::time::advance(super::MAIL_FAILURE_LIMIT).await;
            heartbeat.mail_queue(false);
            heartbeat.mail_result(&Err(MailSendError::Timeout));
            heartbeat.beat();
            assert!(!heartbeat.is_recent());
            heartbeat.mail_result(&Ok(()));
            assert!(heartbeat.is_recent());
            heartbeat.mail_result(&Ok(()));

            heartbeat.mail_result(&Err(MailSendError::Timeout));
            heartbeat.mail_result(&Err(MailSendError::Rejected));
            tokio::time::advance(super::MAIL_FAILURE_LIMIT).await;
            heartbeat.mail_queue(false);
            heartbeat.beat();
            assert!(heartbeat.is_recent(), "a rejection proves SMTP works");
        }
        .with_subscriber(logs.subscriber())
        .await;
        let events = logs.text();
        assert_eq!(events.matches("alert email delivery unhealthy").count(), 1);
        assert_eq!(events.matches("alert email delivery healthy").count(), 1);
    }

    #[tokio::test(start_paused = true)]
    async fn sustained_transport_failure_marks_worker_unhealthy_until_queue_empties() {
        let alerts = FakeAlerts::one_batch(AlertBatch {
            language: domain::shared::Language::En,
            email: "first@example.test".to_owned(),
            alerts: vec![test_alert(19)],
        });
        alerts.waiting.store(true, Ordering::SeqCst);
        let schedule = FakeSchedule::due(0);
        let (task, stop, heartbeat) = start(parts(
            schedule.clone(),
            alerts.clone(),
            FakeProber::new(result(Outcome::Up), Duration::ZERO),
            FakeConnectivity::new(true),
            mail(1),
            1,
        ));
        until(|| alerts.claims.load(Ordering::SeqCst) >= 2).await;
        assert!(heartbeat.is_recent());
        tokio::time::sleep(Duration::from_secs(15 * 60 + 5)).await;
        let claims = schedule.claims.load(Ordering::SeqCst);
        until(|| schedule.claims.load(Ordering::SeqCst) > claims).await;
        assert!(
            !heartbeat.is_recent(),
            "SMTP has failed for over 15 minutes"
        );
        alerts.waiting.store(false, Ordering::SeqCst);
        tokio::time::sleep(Duration::from_secs(6)).await;
        until(|| heartbeat.is_recent()).await;
        stop.send(true).unwrap();
        task.await.unwrap();
    }

    #[tokio::test(start_paused = true)]
    async fn failed_mail_continues_to_the_next_owner() {
        let make_batch = |id, email: &str| AlertBatch {
            language: domain::shared::Language::En,
            email: email.to_owned(),
            alerts: vec![Alert {
                id: Uuid::from_u128(id),
                incident_id: Uuid::from_u128(id + 1),
                kind: AlertKind::Down,
                machine: "machine".to_owned(),
                monitor: "monitor".to_owned(),
                error: ErrorKind::Connect,
                status_code: None,
                started_at: OffsetDateTime::UNIX_EPOCH,
                ended_at: None,
            }],
        };
        let alerts = FakeAlerts::batches(vec![
            make_batch(20, "first@example.test"),
            make_batch(30, "second@example.test"),
        ]);
        let (task, stop, _) = start(parts(
            FakeSchedule::due(0),
            alerts.clone(),
            FakeProber::new(result(Outcome::Up), Duration::ZERO),
            FakeConnectivity::new(true),
            mail(1),
            1,
        ));
        until(|| alerts.claims.load(Ordering::SeqCst) == 3).await;
        stop.send(true).unwrap();
        task.await.unwrap();

        assert!(alerts.marked.lock().unwrap().is_empty());
    }

    #[tokio::test(start_paused = true)]
    async fn expiration_runs_before_each_alert_claim() {
        let alerts = FakeAlerts::batches(vec![
            AlertBatch {
                language: domain::shared::Language::En,
                email: "first@example.test".to_owned(),
                alerts: vec![test_alert(40)],
            },
            AlertBatch {
                language: domain::shared::Language::En,
                email: "second@example.test".to_owned(),
                alerts: vec![test_alert(50)],
            },
        ]);
        let (task, stop, _) = start(parts(
            FakeSchedule::due(0),
            alerts.clone(),
            FakeProber::new(result(Outcome::Up), Duration::ZERO),
            FakeConnectivity::new(true),
            mail(1),
            1,
        ));
        until(|| alerts.claims.load(Ordering::SeqCst) == 3).await;
        stop.send(true).unwrap();
        task.await.unwrap();
        assert_eq!(*alerts.claims_after_expire.lock().unwrap(), [1, 2, 3]);
    }

    fn test_alert(id: u128) -> Alert {
        Alert {
            id: Uuid::from_u128(id),
            incident_id: Uuid::from_u128(id + 1),
            kind: AlertKind::Down,
            machine: "machine".to_owned(),
            monitor: "monitor".to_owned(),
            error: ErrorKind::Connect,
            status_code: None,
            started_at: OffsetDateTime::UNIX_EPOCH,
            ended_at: None,
        }
    }

    #[tokio::test(start_paused = true)]
    async fn pruning_uses_ten_thousand_row_batches() {
        let schedule = FakeSchedule::prune_results(&[10_000, 10_000, 400]);
        let (task, stop, _) = start(parts(
            schedule.clone(),
            FakeAlerts::empty(),
            FakeProber::new(result(Outcome::Up), Duration::ZERO),
            FakeConnectivity::new(true),
            mail(1),
            1,
        ));
        until(|| schedule.prune_limits.lock().unwrap().len() == 3).await;
        stop.send(true).unwrap();
        task.await.unwrap();
        assert_eq!(*schedule.prune_limits.lock().unwrap(), [10_000; 3]);
    }
}
