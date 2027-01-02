use std::net::SocketAddr;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use anyhow::Context;
use api::{HttpOptions, Readiness, Services, WebFiles};
use async_trait::async_trait;
use authkit::{Config as AuthConfig, Kit, Mailer, SetupError};
use domain::machine::MachineService;
use domain::monitor::MonitorService;
use domain::settings::SettingsService;
use infra::database::{self, PgPool};
use infra::machine::PgMachineRepository;
use infra::mail::SmtpSender;
use infra::monitor::{
    HttpConnectivity, HttpProber, PgAlertRepository, PgMonitorRepository, PgScheduleRepository,
};
use infra::redis::{self, ConnectionManager};
use infra::settings::PgSettingsRepository;
use tokio::net::TcpListener;
use tokio::sync::{oneshot, watch};
use tokio::time::Instant;

use crate::config::{Config, WEB_ORIGIN_RULE};
use crate::mail::KeelwatchMailer;
use crate::worker::{Heartbeat, WorkerParts};

const READY_TIMEOUT: Duration = Duration::from_secs(2);

pub struct App {
    pool: PgPool,
    kit: Kit,
    services: Services,
    worker: WorkerParts,
    http: HttpOptions,
    web: Option<WebFiles>,
    shutdown_delay: Duration,
    shutdown_timeout: Duration,
}

struct ServerReadiness {
    pool: PgPool,
    kit: Kit,
    draining: Arc<AtomicBool>,
    heartbeat: Heartbeat,
}

#[async_trait]
impl Readiness for ServerReadiness {
    async fn is_ready(&self) -> bool {
        if self.draining.load(Ordering::Relaxed) {
            return false;
        }
        tokio::time::timeout(READY_TIMEOUT, async {
            let (database, redis) = tokio::join!(database::ping(&self.pool), self.kit.ping());
            database && redis.is_ok()
        })
        .await
        .unwrap_or(false)
    }

    async fn worker_is_alive(&self) -> bool {
        self.heartbeat.is_recent()
    }
}

impl App {
    pub async fn build(config: Config) -> anyhow::Result<Self> {
        let web = config
            .web_dir
            .as_deref()
            .map(WebFiles::load)
            .transpose()
            .context("cannot load index.html from WEB_DIR")?;
        if web.is_some() && config.auth.web_origin.is_none() {
            tracing::warn!("WEB_ORIGIN is empty; browser sign-in is off");
        }
        if config.environment == crate::config::Environment::Production
            && config.auth.trusted_proxies.is_empty()
        {
            tracing::warn!("TRUSTED_PROXIES is empty; clients behind a proxy share one rate limit");
        }
        let pool = database::connect(&config.database).await?;
        let redis = redis::connect(&config.redis).await?;
        if config.run_migration {
            authkit::migrate(&pool).await?;
            database::migrate(&pool).await?;
        }
        let prober = Arc::new(
            HttpProber::new()
                .map_err(|_| anyhow::anyhow!("cannot configure monitor HTTP prober"))?,
        );
        let connectivity = Arc::new(
            HttpConnectivity::new(config.connectivity_urls)
                .map_err(|_| anyhow::anyhow!("CONNECTIVITY_URLS is invalid"))?,
        );
        let services = Services {
            machine: machine_service(&pool),
            monitor: monitor_service(&pool, prober.clone()),
            settings: settings_service(&pool),
        };
        let mail = Arc::new(SmtpSender::new(config.smtp).context("cannot configure SMTP")?);
        let kit = make_kit(config.auth, mail.clone(), &pool, redis)?;
        let worker = WorkerParts {
            schedule: Arc::new(PgScheduleRepository::new(pool.clone())),
            alerts: Arc::new(PgAlertRepository::new(pool.clone())),
            prober,
            connectivity,
            mail,
            concurrency: config.check_concurrency,
        };
        Ok(Self {
            pool,
            kit,
            services,
            worker,
            http: config.http,
            web,
            shutdown_delay: config.shutdown_delay,
            shutdown_timeout: config.shutdown_timeout,
        })
    }

    /// Serves until `shutdown` resolves, then drains within one deadline.
    pub async fn serve(
        self,
        listener: TcpListener,
        shutdown: impl Future<Output = ()> + Send + 'static,
    ) -> anyhow::Result<()> {
        let draining = Arc::new(AtomicBool::new(false));
        let readiness = ServerReadiness {
            pool: self.pool.clone(),
            kit: self.kit.clone(),
            draining: draining.clone(),
            heartbeat: Heartbeat::default(),
        };
        let heartbeat = readiness.heartbeat.clone();
        let router = api::router(
            self.services,
            &self.kit,
            &self.http,
            Arc::new(readiness),
            self.web,
        );
        let (worker_stop, worker_receiver) = watch::channel(false);
        let mut worker = tokio::spawn(crate::worker::run(self.worker, heartbeat, worker_receiver));
        let (stop, stopped) = oneshot::channel::<()>();
        let server = axum::serve(
            listener,
            router.into_make_service_with_connect_info::<SocketAddr>(),
        )
        .with_graceful_shutdown(async {
            let _ = stopped.await;
        });
        let mut server = tokio::spawn(server.into_future());
        let worker_failed = tokio::select! {
            biased;
            _ = &mut worker => true,
            _ = shutdown => false,
        };
        let mut worker_finished = worker_failed;
        let mut server_finished = false;
        let deadline = Instant::now() + self.shutdown_timeout;
        tracing::info!("shutting down");
        draining.store(true, Ordering::Relaxed);
        let _ = worker_stop.send(true);

        match tokio::time::timeout_at(deadline, async {
            tokio::time::sleep(self.shutdown_delay).await;
            drop(stop);
            let result = (&mut server).await;
            server_finished = true;
            result??;
            if !worker_finished {
                let result = (&mut worker).await;
                worker_finished = true;
                result.map_err(|_| anyhow::anyhow!("background worker failed"))?;
            }
            self.kit.close().await;
            self.pool.close().await;
            anyhow::Ok(())
        })
        .await
        {
            Ok(Ok(())) if worker_failed => Err(anyhow::anyhow!("background worker stopped")),
            Ok(result) => result,
            Err(_) => {
                if !server_finished {
                    server.abort();
                    let _ = server.await;
                }
                if !worker_finished {
                    worker.abort();
                    let _ = worker.await;
                }
                Err(anyhow::anyhow!("shutdown timed out"))
            }
        }
    }
}

fn machine_service(pool: &PgPool) -> Arc<MachineService> {
    Arc::new(MachineService::new(Arc::new(PgMachineRepository::new(
        pool.clone(),
    ))))
}

fn monitor_service(pool: &PgPool, prober: Arc<HttpProber>) -> Arc<MonitorService> {
    Arc::new(MonitorService::new(
        Arc::new(PgMonitorRepository::new(pool.clone())),
        prober,
    ))
}

fn settings_service(pool: &PgPool) -> Arc<SettingsService> {
    Arc::new(SettingsService::new(Arc::new(PgSettingsRepository::new(
        pool.clone(),
    ))))
}

pub async fn account_kit(config: Config) -> anyhow::Result<(PgPool, Kit)> {
    let pool = database::connect(&config.database).await?;
    let redis = redis::connect(&config.redis).await?;
    let mail = Arc::new(SmtpSender::new(config.smtp).context("cannot configure SMTP")?);
    let kit = make_kit(config.auth, mail, &pool, redis)?;
    Ok((pool, kit))
}

fn make_kit(
    auth: AuthConfig,
    mail: Arc<SmtpSender>,
    pool: &PgPool,
    redis: ConnectionManager,
) -> anyhow::Result<Kit> {
    let mailer: Arc<dyn Mailer> = Arc::new(KeelwatchMailer {
        sender: mail,
        settings: PgSettingsRepository::new(pool.clone()),
    });
    Kit::new(auth, pool.clone(), redis, Some(mailer)).map_err(|error| match error {
        SetupError::InvalidWebOrigin => anyhow::anyhow!("WEB_ORIGIN {WEB_ORIGIN_RULE}"),
        error => anyhow::Error::new(error).context("cannot initialize authkit"),
    })
}

pub async fn migrate_only(config: &Config) -> anyhow::Result<()> {
    let pool = database::connect(&config.database).await?;
    authkit::migrate(&pool).await?;
    database::migrate(&pool).await?;
    pool.close().await;
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::net::SocketAddr;
    use std::path::PathBuf;
    use std::sync::Mutex;

    use api::HttpOptions;
    use async_trait::async_trait;
    use domain::monitor::{
        AlertBatch, AlertRepository, CheckResult, Connectivity, DueCheck, ErrorKind, MonitorError,
        Outcome, Prober, ScheduleRepository,
    };
    use domain::shared::FieldError;
    use infra::database::{DatabaseConnection, DatabaseOptions};
    use infra::mail::{SmtpSettings, SmtpTls};
    use infra::monitor::{PgAlertRepository, PgScheduleRepository};
    use infra::redis::RedisConnection;
    use serde_json::Value;
    use time::OffsetDateTime;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpStream;
    use tokio::sync::{Notify, oneshot};
    use tokio::task::JoinHandle;

    use super::*;
    use crate::config::Environment;

    const MACHINE: &str = r#"{"name":"Machine","note":""}"#;

    struct CapacityProber;

    #[async_trait]
    impl Prober for CapacityProber {
        fn check_url(&self, url: &str) -> Result<String, FieldError> {
            Ok(url.to_owned())
        }

        async fn probe(&self, _url: &str, _expected_status: Option<u16>) -> CheckResult {
            tokio::time::sleep(Duration::from_secs(10)).await;
            CheckResult {
                outcome: Outcome::Down(ErrorKind::Timeout),
                status_code: None,
                latency_ms: None,
            }
        }
    }

    struct Online;

    #[async_trait]
    impl Connectivity for Online {
        async fn is_online(&self, _probe_started: std::time::Instant) -> bool {
            true
        }
    }

    struct TestProber;

    #[async_trait]
    impl Prober for TestProber {
        fn check_url(&self, url: &str) -> Result<String, FieldError> {
            Ok(url.to_owned())
        }

        async fn probe(&self, _url: &str, _expected_status: Option<u16>) -> CheckResult {
            CheckResult {
                outcome: Outcome::Up,
                status_code: Some(200),
                latency_ms: Some(1),
            }
        }
    }

    struct EmptyAlerts;

    #[async_trait]
    impl AlertRepository for EmptyAlerts {
        async fn claim(&self) -> Result<Option<AlertBatch>, MonitorError> {
            Ok(None)
        }

        async fn has_waiting(&self) -> Result<bool, MonitorError> {
            Ok(false)
        }

        async fn mark_sent(&self, _ids: &[uuid::Uuid]) -> Result<(), MonitorError> {
            Ok(())
        }

        async fn expire(&self) -> Result<u64, MonitorError> {
            Ok(0)
        }
    }

    struct PanickingAlerts;

    #[async_trait]
    impl AlertRepository for PanickingAlerts {
        async fn claim(&self) -> Result<Option<AlertBatch>, MonitorError> {
            panic!("test alert claim panic");
        }

        async fn has_waiting(&self) -> Result<bool, MonitorError> {
            Ok(false)
        }

        async fn mark_sent(&self, _ids: &[uuid::Uuid]) -> Result<(), MonitorError> {
            Ok(())
        }

        async fn expire(&self) -> Result<u64, MonitorError> {
            Ok(0)
        }
    }

    struct TestSchedule {
        due: Mutex<Vec<DueCheck>>,
    }

    impl TestSchedule {
        fn one_due() -> Self {
            Self {
                due: Mutex::new(vec![DueCheck {
                    monitor_id: uuid::Uuid::now_v7(),
                    revision: 0,
                    claimed_at: OffsetDateTime::UNIX_EPOCH,
                    url: "https://monitor.example.test/secret".to_owned(),
                    expected_status: None,
                }]),
            }
        }

        fn empty() -> Self {
            Self {
                due: Mutex::new(Vec::new()),
            }
        }
    }

    #[async_trait]
    impl ScheduleRepository for TestSchedule {
        async fn claim(&self, limit: i64) -> Result<Vec<DueCheck>, MonitorError> {
            let mut due = self.due.lock().unwrap();
            let count = usize::try_from(limit).unwrap_or(0).min(due.len());
            Ok(due.drain(..count).collect())
        }

        async fn record(
            &self,
            _due: &DueCheck,
            _checked_at: OffsetDateTime,
            _result: &CheckResult,
        ) -> Result<bool, MonitorError> {
            Ok(true)
        }

        async fn prune(&self, _limit: i64) -> Result<u64, MonitorError> {
            Ok(0)
        }
    }

    struct ProbeDrop(Arc<Notify>);

    impl Drop for ProbeDrop {
        fn drop(&mut self) {
            self.0.notify_one();
        }
    }

    struct StuckProber {
        started: Arc<Notify>,
        dropped: Arc<Notify>,
    }

    #[async_trait]
    impl Prober for StuckProber {
        fn check_url(&self, url: &str) -> Result<String, FieldError> {
            Ok(url.to_owned())
        }

        async fn probe(&self, _url: &str, _expected_status: Option<u16>) -> CheckResult {
            let _drop = ProbeDrop(self.dropped.clone());
            self.started.notify_one();
            std::future::pending::<CheckResult>().await
        }
    }

    fn test_url(name: &str) -> String {
        std::env::var(name).unwrap_or_else(|_| panic!("{name} is set by `make test`"))
    }

    /// Points at the throwaway database that `#[sqlx::test]` created.
    fn config(pool: &PgPool) -> Config {
        let url = test_url("DATABASE_URL");
        let (server, _) = url.rsplit_once('/').unwrap();
        let options = pool.connect_options();
        let name = options.get_database().unwrap();
        let app_name = format!("test-{}", uuid::Uuid::new_v4());
        let mut auth =
            authkit::Config::new(app_name.clone(), "authkit-test-secret-long-enough-000");
        auth.registration = authkit::Registration::Closed;
        auth.password_reset_url = Some("http://localhost:8090/reset-password".to_owned());
        Config {
            app_name: app_name.clone(),
            environment: Environment::Development,
            address: "127.0.0.1:0".parse().unwrap(),
            log_filter: "info".into(),
            database: DatabaseOptions {
                connection: DatabaseConnection::Url(format!("{server}/{name}")),
                max_connections: 2,
                acquire_timeout: Duration::from_secs(5),
            },
            redis: RedisConnection::Url(test_url("TEST_REDIS_URL")),
            auth,
            web_dir: None,
            smtp: SmtpSettings {
                host: "127.0.0.1".to_owned(),
                port: 11026,
                username: None,
                password: None,
                from: "Keelwatch <no-reply@example.test>".to_owned(),
                tls: infra::mail::SmtpTls::None,
            },
            run_migration: true,
            http: HttpOptions {
                request_timeout: Duration::from_secs(30),
                max_body_bytes: 1024,
                cors_allowed_origins: Vec::new(),
            },
            check_concurrency: 200,
            connectivity_urls: [
                "https://www.gstatic.com/generate_204".to_owned(),
                "https://cp.cloudflare.com/generate_204".to_owned(),
            ],
            shutdown_delay: Duration::from_millis(300),
            shutdown_timeout: Duration::from_secs(5),
        }
    }

    struct Running {
        address: SocketAddr,
        kit: Kit,
        stop: oneshot::Sender<()>,
        server: JoinHandle<anyhow::Result<()>>,
    }

    async fn start(config: Config) -> Running {
        let mut app = App::build(config).await.unwrap();
        app.worker.prober = Arc::new(TestProber);
        start_app(app).await
    }

    async fn start_real(config: Config) -> Running {
        start_app(App::build(config).await.unwrap()).await
    }

    async fn start_app(app: App) -> Running {
        let kit = app.kit.clone();
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let (stop, stopped) = oneshot::channel();
        let shutdown = async {
            let _ = stopped.await;
        };
        let server = tokio::spawn(app.serve(listener, shutdown));
        Running {
            address,
            kit,
            stop,
            server,
        }
    }

    struct WebDirectory(PathBuf);

    impl WebDirectory {
        fn new() -> Self {
            let dir =
                Self(std::env::temp_dir().join(format!("keelwatch-web-{}", uuid::Uuid::new_v4())));
            std::fs::create_dir(&dir.0).unwrap();
            dir
        }
    }

    impl Drop for WebDirectory {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    #[sqlx::test(migrations = false)]
    async fn web_dir_without_an_index_stops_startup(pool: PgPool) {
        let dir = WebDirectory::new();
        let config = Config {
            web_dir: Some(dir.0.clone()),
            ..config(&pool)
        };
        let error = App::build(config).await.err().expect("startup should fail");
        assert!(error.to_string().contains("WEB_DIR"));
    }

    #[sqlx::test(migrations = false)]
    async fn invalid_web_origin_from_authkit_stops_startup_without_quoting_it(pool: PgPool) {
        const ORIGIN: &str = "https://A.test";
        let mut config = config(&pool);
        config.auth.web_origin = Some(ORIGIN.to_owned());
        let error = App::build(config).await.err().expect("startup should fail");
        let error = format!("{error:#}");
        assert_eq!(
            error,
            "WEB_ORIGIN must be https://host or http://localhost, without a path"
        );
        assert!(!error.contains(ORIGIN));
    }

    #[sqlx::test(migrations = false)]
    async fn web_files_can_start_without_browser_sign_in(pool: PgPool) {
        use tracing::instrument::WithSubscriber;

        let dir = WebDirectory::new();
        std::fs::write(dir.0.join("index.html"), "<!doctype html>").unwrap();
        let logs = crate::test_logs::Capture::default();
        let config = Config {
            web_dir: Some(dir.0.clone()),
            ..config(&pool)
        };
        let app = App::build(config)
            .with_subscriber(logs.subscriber())
            .await
            .unwrap();
        assert_eq!(logs.text().matches("browser sign-in is off").count(), 1);
        let running = start_app(app).await;
        assert_eq!(status(running.address, "GET", "/", "").await, 200);
        assert_eq!(
            status(running.address, "POST", "/api/auth/web/login", "{}").await,
            404
        );
        running.stop.send(()).unwrap();
        running.server.await.unwrap().unwrap();
    }

    #[sqlx::test(migrations = false)]
    async fn browser_cookie_signs_in_and_origin_is_required_for_writes(pool: PgPool) {
        const ORIGIN: &str = "http://localhost:8090";
        const REQUEST_ID: &str = "0944a93b-b75c-4ac2-9a55-66bb4fb3939e";
        let dir = WebDirectory::new();
        std::fs::write(dir.0.join("index.html"), "<!doctype html>").unwrap();
        let mut config = Config {
            web_dir: Some(dir.0.clone()),
            ..config(&pool)
        };
        config.auth.web_origin = Some(ORIGIN.to_owned());
        let logs = crate::test_logs::Capture::default();
        tracing::subscriber::set_global_default(logs.subscriber()).unwrap();
        let running = start(config).await;
        let (email, password) = create_admin(&running).await;
        let client = infra::http::client_builder()
            .unwrap()
            .no_proxy()
            .build()
            .unwrap();
        let url = |path: &str| format!("http://{}{path}", running.address);
        let page = client.get(url("/")).send().await.unwrap();
        assert_eq!(page.status(), 200);
        let login = client
            .post(url("/api/auth/web/login"))
            .header("origin", ORIGIN)
            .header("content-type", "application/json")
            .header("x-request-id", REQUEST_ID)
            .body(serde_json::json!({"email": email, "password": password}).to_string())
            .send()
            .await
            .unwrap();
        assert_eq!(login.status(), 200);
        assert_eq!(login.headers()["cache-control"], "no-store");
        let cookie = login.headers()["set-cookie"].to_str().unwrap();
        assert!(cookie.contains("; HttpOnly"));
        assert!(cookie.contains("; SameSite=Strict"));
        let cookie = cookie.split(';').next().unwrap().to_owned();
        let token = cookie.strip_prefix("authkit=").unwrap();
        let body = login.text().await.unwrap();
        assert!(!body.contains(token));
        let body: Value = serde_json::from_str(&body).unwrap();
        assert!(body.get("data").is_none_or(Value::is_null));

        let me = client
            .get(url("/api/auth/me"))
            .header("cookie", &cookie)
            .send()
            .await
            .unwrap();
        assert_eq!(me.status(), 200);
        assert_eq!(me.headers()["cache-control"], "no-store");

        let create = |path: &str, body: String| {
            client
                .post(url(path))
                .header("origin", ORIGIN)
                .header("cookie", &cookie)
                .header("content-type", "application/json")
                .body(body)
        };
        let machine = create("/api/machines", MACHINE.to_owned())
            .send()
            .await
            .unwrap();
        assert_eq!(machine.status(), 201);
        let machine: Value = serde_json::from_str(&machine.text().await.unwrap()).unwrap();
        let monitor = create("/api/monitors", serde_json::json!({
            "machine_id": machine["data"]["id"], "name": "Monitor", "url": "https://example.test/"
        }).to_string()).send().await.unwrap();
        assert_eq!(monitor.status(), 201);

        let denied = client
            .put(url("/api/settings"))
            .header("cookie", &cookie)
            .header("content-type", "application/json")
            .header("x-request-id", REQUEST_ID)
            .body(r#"{"language":"id"}"#)
            .send()
            .await
            .unwrap();
        assert_eq!(denied.status(), 403);
        assert_eq!(denied.headers()["cache-control"], "no-store");
        assert!(!denied.text().await.unwrap().contains(token));
        running.stop.send(()).unwrap();
        running.server.await.unwrap().unwrap();
        let logs = logs.text();
        assert!(
            logs.lines()
                .any(|line| line.contains(REQUEST_ID) && line.contains("/api/auth/web/login"))
        );
        assert!(
            logs.lines()
                .any(|line| line.contains(REQUEST_ID) && line.contains("/api/settings"))
        );
        assert!(!logs.contains(token));
    }

    async fn send(address: SocketAddr, method: &str, path: &str, body: &str) -> String {
        send_with_token(address, method, path, body, None).await
    }

    async fn send_with_token(
        address: SocketAddr,
        method: &str,
        path: &str,
        body: &str,
        token: Option<&str>,
    ) -> String {
        let mut stream = TcpStream::connect(address).await.unwrap();
        let length = body.len();
        let authorization = token
            .map(|token| format!("authorization: Bearer {token}\r\n"))
            .unwrap_or_default();
        let request = format!(
            "{method} {path} HTTP/1.1\r\nhost: test\r\nconnection: close\r\n\
             {authorization}content-type: application/json\r\ncontent-length: {length}\r\n\r\n{body}"
        );
        stream.write_all(request.as_bytes()).await.unwrap();
        let mut response = String::new();
        stream.read_to_string(&mut response).await.unwrap();
        response
    }

    /// Every second letter only, so a random password never breaks the rule against sequences.
    fn random_password() -> String {
        let letters = uuid::Uuid::new_v4()
            .into_bytes()
            .map(|byte| char::from(b'a' + byte % 13 * 2));
        format!("T7!{}", String::from_iter(letters))
    }

    async fn create_admin(running: &Running) -> (String, String) {
        let email = format!("admin-{}@example.test", uuid::Uuid::new_v4());
        let password = random_password();
        running
            .kit
            .create_superadmin("Test Admin", &email, &password)
            .await
            .unwrap();
        (email, password)
    }

    async fn login(address: SocketAddr, email: &str, password: &str) -> String {
        let body = format!(r#"{{"email":"{email}","password":"{password}"}}"#);
        let response = send(address, "POST", "/api/auth/login", &body).await;
        assert_eq!(response.split(' ').nth(1), Some("200"), "{response}");
        let body: serde_json::Value =
            serde_json::from_str(response.split_once("\r\n\r\n").unwrap().1).unwrap();
        body["data"]["access_token"].as_str().unwrap().to_owned()
    }

    async fn create_machine(address: SocketAddr, token: &str, name: &str) -> String {
        let body = format!(r#"{{"name":"{name}","note":""}}"#);
        let response = send_with_token(address, "POST", "/api/machines", &body, Some(token)).await;
        assert_eq!(response.split(' ').nth(1), Some("201"), "{response}");
        let body: Value = serde_json::from_str(response.split_once("\r\n\r\n").unwrap().1).unwrap();
        format!("/api/machines/{}", body["data"]["id"].as_str().unwrap())
    }

    async fn create_monitor(address: SocketAddr, token: &str, machine: &str, name: &str) -> String {
        let machine_id = machine.rsplit('/').next().unwrap();
        let body = format!(
            r#"{{"machine_id":"{machine_id}","name":"{name}","url":"https://example.test/","expected_status":null}}"#
        );
        let response = send_with_token(address, "POST", "/api/monitors", &body, Some(token)).await;
        assert_eq!(response.split(' ').nth(1), Some("201"));
        let body: Value = serde_json::from_str(response.split_once("\r\n\r\n").unwrap().1).unwrap();
        format!("/api/monitors/{}", body["data"]["id"].as_str().unwrap())
    }

    async fn status(address: SocketAddr, method: &str, path: &str, body: &str) -> u16 {
        let response = send(address, method, path, body).await;
        response.split(' ').nth(1).unwrap().parse().unwrap()
    }

    async fn mailpit_message(base_url: &str, email: &str) -> (String, String) {
        let client = infra::http::client_builder().unwrap().build().unwrap();
        let mut message_id = None;
        let mut subject = String::new();
        for _ in 0..100 {
            let response = client
                .get(format!("{}/api/v1/search", base_url.trim_end_matches('/')))
                .query(&[("query", format!("to:{email}"))])
                .send()
                .await;
            let Ok(response) = response else {
                tokio::time::sleep(Duration::from_millis(200)).await;
                continue;
            };
            let Ok(response) = response.error_for_status() else {
                tokio::time::sleep(Duration::from_millis(200)).await;
                continue;
            };
            let Ok(summary) = response.json::<Value>().await else {
                tokio::time::sleep(Duration::from_millis(200)).await;
                continue;
            };
            let found = summary["messages"].as_array().and_then(|messages| {
                messages.iter().find(|message| {
                    message["To"].as_array().is_some_and(|recipients| {
                        recipients
                            .iter()
                            .any(|recipient| recipient["Address"].as_str() == Some(email))
                    })
                })
            });
            if let Some(message) = found {
                message_id = message["ID"].as_str().map(str::to_owned);
                subject = message["Subject"].as_str().unwrap_or_default().to_owned();
            }
            if message_id.is_some() {
                break;
            }
            tokio::time::sleep(Duration::from_millis(200)).await;
        }
        let Some(message_id) = message_id else {
            return (subject, String::new());
        };
        let response = client
            .get(format!(
                "{}/view/{message_id}.txt",
                base_url.trim_end_matches('/')
            ))
            .send()
            .await;
        let Ok(response) = response else {
            return (subject, String::new());
        };
        let Ok(response) = response.error_for_status() else {
            return (subject, String::new());
        };
        (subject, response.text().await.unwrap_or_default())
    }

    #[sqlx::test(migrations = false)]
    async fn serves_drains_and_stops(pool: PgPool) {
        let running = start(config(&pool)).await;
        let address = running.address;
        let (email, password) = create_admin(&running).await;
        let token = login(address, &email, &password).await;
        let created =
            send_with_token(address, "POST", "/api/machines", MACHINE, Some(&token)).await;
        assert_eq!(created.split(' ').nth(1), Some("201"), "{created}");
        let listed = send_with_token(address, "GET", "/api/machines", "", Some(&token)).await;
        assert_eq!(listed.split(' ').nth(1), Some("200"), "{listed}");
        assert_eq!(status(address, "GET", "/readyz", "").await, 200);

        running.stop.send(()).unwrap();
        tokio::time::sleep(Duration::from_millis(50)).await;
        assert_eq!(status(address, "GET", "/readyz", "").await, 503);
        assert_eq!(status(address, "GET", "/healthcheck", "").await, 200);

        running.server.await.unwrap().unwrap();
        assert!(TcpStream::connect(address).await.is_err());
    }

    #[sqlx::test(migrations = false)]
    async fn set_password_ends_the_old_http_session(pool: PgPool) {
        let running = start(config(&pool)).await;
        let (email, password) = create_admin(&running).await;
        let token = login(running.address, &email, &password).await;
        running
            .kit
            .set_password(&email, "Newer-Password!42")
            .await
            .unwrap();
        let response =
            send_with_token(running.address, "GET", "/api/machines", "", Some(&token)).await;
        assert_eq!(response.split(' ').nth(1), Some("401"), "{response}");
        running.stop.send(()).unwrap();
        running.server.await.unwrap().unwrap();
    }

    #[sqlx::test(migrations = false)]
    async fn an_idle_connection_does_not_hold_up_shutdown(pool: PgPool) {
        let running = start(config(&pool)).await;
        let mut idle = TcpStream::connect(running.address).await.unwrap();
        idle.write_all(b"GET /healthcheck HTTP/1.1\r\nhost: test\r\n\r\n")
            .await
            .unwrap();
        assert!(idle.read(&mut [0; 1024]).await.unwrap() > 0);

        let started = Instant::now();
        running.stop.send(()).unwrap();
        running.server.await.unwrap().unwrap();
        assert!(started.elapsed() < Duration::from_secs(2));
    }

    #[sqlx::test(migrations = false)]
    async fn a_stuck_request_ends_at_the_deadline(pool: PgPool) {
        let running = start(Config {
            shutdown_timeout: Duration::from_secs(1),
            ..config(&pool)
        })
        .await;
        let (email, password) = create_admin(&running).await;
        let token = login(running.address, &email, &password).await;
        let mut stuck = TcpStream::connect(running.address).await.unwrap();
        let authorization = format!("authorization: Bearer {token}\r\n");
        let request = format!(
            "POST /api/machines HTTP/1.1\r\nhost: test\r\n{authorization}\
             content-type: application/json\r\ncontent-length: 10\r\n\r\n"
        );
        stuck.write_all(request.as_bytes()).await.unwrap();
        tokio::time::sleep(Duration::from_millis(50)).await;

        let started = Instant::now();
        running.stop.send(()).unwrap();
        let error = running.server.await.unwrap().unwrap_err();
        assert_eq!(error.to_string(), "shutdown timed out");
        let elapsed = started.elapsed();
        assert!(elapsed >= Duration::from_millis(900) && elapsed < Duration::from_secs(2));
    }

    #[sqlx::test(migrations = false)]
    async fn a_panicking_worker_loop_stops_the_server_without_a_shutdown_signal(pool: PgPool) {
        let mut config = config(&pool);
        config.shutdown_delay = Duration::ZERO;
        let mut app = App::build(config).await.unwrap();
        app.worker.alerts = Arc::new(PanickingAlerts);
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let result = tokio::time::timeout(
            Duration::from_secs(2),
            app.serve(listener, std::future::pending()),
        )
        .await
        .expect("server did not stop after a worker loop failed");
        assert_eq!(result.unwrap_err().to_string(), "background worker stopped");
    }

    #[sqlx::test(migrations = false)]
    async fn shutdown_timeout_drops_a_check_that_never_finishes(pool: PgPool) {
        let mut config = config(&pool);
        config.shutdown_delay = Duration::ZERO;
        config.shutdown_timeout = Duration::from_millis(100);
        let mut app = App::build(config).await.unwrap();
        let started = Arc::new(Notify::new());
        let dropped = Arc::new(Notify::new());
        app.worker.schedule = Arc::new(TestSchedule::one_due());
        app.worker.alerts = Arc::new(EmptyAlerts);
        app.worker.prober = Arc::new(StuckProber {
            started: started.clone(),
            dropped: dropped.clone(),
        });
        app.worker.connectivity = Arc::new(Online);
        let running = start_app(app).await;
        tokio::time::timeout(Duration::from_secs(2), started.notified())
            .await
            .unwrap();
        running.stop.send(()).unwrap();
        assert_eq!(
            running.server.await.unwrap().unwrap_err().to_string(),
            "shutdown timed out"
        );
        tokio::time::timeout(Duration::from_secs(1), dropped.notified())
            .await
            .expect("probe task survived the shutdown timeout");
    }

    #[sqlx::test(migrations = false)]
    async fn shutdown_deadline_after_worker_exit_does_not_poll_worker_twice(pool: PgPool) {
        let mut config = config(&pool);
        config.shutdown_delay = Duration::ZERO;
        config.shutdown_timeout = Duration::from_millis(100);
        let mut app = App::build(config).await.unwrap();
        app.worker.schedule = Arc::new(TestSchedule::empty());
        app.worker.alerts = Arc::new(EmptyAlerts);
        let held = app.pool.acquire().await.unwrap();
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let (stop, stopped) = oneshot::channel();
        let server = tokio::spawn(app.serve(listener, async {
            let _ = stopped.await;
        }));
        tokio::time::timeout(Duration::from_secs(2), async {
            loop {
                if status(address, "GET", "/workerz", "").await == 200 {
                    break;
                }
                tokio::task::yield_now().await;
            }
        })
        .await
        .expect("worker never beat its heartbeat");
        stop.send(()).unwrap();
        let result = tokio::time::timeout(Duration::from_secs(2), server)
            .await
            .expect("shutdown did not finish")
            .unwrap();
        assert_eq!(result.unwrap_err().to_string(), "shutdown timed out");
        drop(held);
    }

    async fn has_machines_table(pool: &PgPool) -> bool {
        sqlx::query("SELECT id FROM machines")
            .execute(pool)
            .await
            .is_ok()
    }

    #[sqlx::test(migrations = false)]
    async fn production_startup_warns_once_about_missing_trusted_proxies(pool: PgPool) {
        use tracing::instrument::WithSubscriber;

        let cases = [
            (Environment::Production, false, 1),
            (Environment::Production, true, 0),
            (Environment::Development, false, 0),
        ];
        for (environment, configured, count) in cases {
            let logs = crate::test_logs::Capture::default();
            let mut config = Config {
                environment,
                run_migration: false,
                ..config(&pool)
            };
            if configured {
                config
                    .auth
                    .trusted_proxies
                    .push("127.0.0.1/32".parse().unwrap());
            }
            App::build(config)
                .with_subscriber(logs.subscriber())
                .await
                .unwrap();
            assert_eq!(
                logs.text()
                    .matches("clients behind a proxy share one rate limit")
                    .count(),
                count
            );
        }
    }

    #[sqlx::test(migrations = false)]
    async fn startup_migration_can_be_turned_off(pool: PgPool) {
        let disabled = Config {
            run_migration: false,
            ..config(&pool)
        };
        App::build(disabled).await.unwrap();
        assert!(!has_machines_table(&pool).await);
    }

    #[sqlx::test(migrations = false)]
    async fn readyz_reports_a_redis_failure(pool: PgPool) {
        let config = config(&pool);
        let redis = ::redis::Client::open("redis://127.0.0.1:1/0")
            .unwrap()
            .get_connection_manager_lazy(::redis::aio::ConnectionManagerConfig::new())
            .unwrap();
        let kit = Kit::new(config.auth.clone(), pool.clone(), redis.clone(), None).unwrap();
        let heartbeat = Heartbeat::default();
        heartbeat.beat();
        let readiness = ServerReadiness {
            pool: pool.clone(),
            kit: kit.clone(),
            draining: Arc::new(AtomicBool::new(false)),
            heartbeat,
        };
        let services = Services {
            machine: machine_service(&pool),
            monitor: monitor_service(&pool, Arc::new(HttpProber::new().unwrap())),
            settings: settings_service(&pool),
        };
        let router = api::router(services, &kit, &config.http, Arc::new(readiness), None);
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let server = tokio::spawn(axum::serve(listener, router).into_future());

        assert_eq!(status(address, "GET", "/readyz", "").await, 503);
        assert_eq!(status(address, "GET", "/workerz", "").await, 200);
        server.abort();
        let _ = server.await;
        kit.close().await;
        pool.close().await;
    }

    fn unreachable_redis() -> RedisConnection {
        RedisConnection::Url("redis://127.0.0.1:1".into())
    }

    #[sqlx::test(migrations = false)]
    async fn migrate_only_needs_no_redis(pool: PgPool) {
        let config = Config {
            redis: unreachable_redis(),
            ..config(&pool)
        };
        migrate_only(&config).await.unwrap();
        assert!(has_machines_table(&pool).await);
    }

    #[sqlx::test(migrations = false)]
    async fn account_setup_does_not_run_migrations(pool: PgPool) {
        let (account_pool, kit) = account_kit(config(&pool)).await.unwrap();
        assert!(!has_machines_table(&account_pool).await);
        kit.close().await;
        account_pool.close().await;
    }

    #[sqlx::test(migrations = false)]
    async fn an_unreachable_redis_stops_startup(pool: PgPool) {
        let config = Config {
            redis: unreachable_redis(),
            ..config(&pool)
        };
        let error = App::build(config).await.err().unwrap();
        assert_eq!(error.to_string(), "cannot connect to Redis");
        assert!(!has_machines_table(&pool).await);
    }

    #[sqlx::test(migrations = false)]
    async fn users_cannot_reach_each_others_machines(pool: PgPool) {
        let mut config = config(&pool);
        config.auth.registration = authkit::Registration::Open;
        let running = start(config).await;
        let (admin_email, admin_password) = create_admin(&running).await;
        let admin_token = login(running.address, &admin_email, &admin_password).await;

        let email = format!("user-{}@example.test", uuid::Uuid::new_v4());
        let password = random_password();
        let registration =
            format!(r#"{{"name":"Test User","email":"{email}","password":"{password}"}}"#);
        let registered = send(running.address, "POST", "/api/auth/register", &registration).await;
        assert_eq!(registered.split(' ').nth(1), Some("201"), "{registered}");
        let user_token = login(running.address, &email, &password).await;

        let admin_machine = create_machine(running.address, &admin_token, "Admin machine").await;
        let user_machine = create_machine(running.address, &user_token, "User machine").await;
        let update = r#"{"name":"Changed machine","note":""}"#;
        for (token, path) in [(&admin_token, &user_machine), (&user_token, &admin_machine)] {
            for (method, body) in [("GET", ""), ("PUT", update), ("DELETE", "")] {
                let response =
                    send_with_token(running.address, method, path, body, Some(token)).await;
                assert_eq!(response.split(' ').nth(1), Some("404"), "{method} {path}");
            }
        }
        assert_eq!(
            send_with_token(
                running.address,
                "GET",
                &admin_machine,
                "",
                Some(&admin_token)
            )
            .await
            .split(' ')
            .nth(1),
            Some("200")
        );
        assert_eq!(
            send_with_token(running.address, "GET", &user_machine, "", Some(&user_token))
                .await
                .split(' ')
                .nth(1),
            Some("200")
        );
        running.stop.send(()).unwrap();
        running.server.await.unwrap().unwrap();
    }

    #[sqlx::test(migrations = false)]
    async fn users_cannot_reach_each_others_monitors(pool: PgPool) {
        let mut config = config(&pool);
        config.auth.registration = authkit::Registration::Open;
        let running = start(config).await;
        let (admin_email, admin_password) = create_admin(&running).await;
        let admin_token = login(running.address, &admin_email, &admin_password).await;

        let email = format!("user-{}@example.test", uuid::Uuid::new_v4());
        let password = random_password();
        let registration =
            format!(r#"{{"name":"Test User","email":"{email}","password":"{password}"}}"#);
        let registered = send(running.address, "POST", "/api/auth/register", &registration).await;
        assert_eq!(registered.split(' ').nth(1), Some("201"));
        let user_token = login(running.address, &email, &password).await;

        let admin_machine = create_machine(running.address, &admin_token, "Admin machine").await;
        let user_machine = create_machine(running.address, &user_token, "User machine").await;
        let admin_monitor = create_monitor(
            running.address,
            &admin_token,
            &admin_machine,
            "Admin monitor",
        )
        .await;
        let user_monitor =
            create_monitor(running.address, &user_token, &user_machine, "User monitor").await;
        let update =
            r#"{"name":"Changed monitor","url":"https://example.test/","expected_status":null}"#;

        for (token, path) in [(&admin_token, &user_monitor), (&user_token, &admin_monitor)] {
            let id = path.rsplit('/').next().unwrap();
            let routes = [
                ("GET", path.as_str(), ""),
                ("PUT", path.as_str(), update),
                ("DELETE", path.as_str(), ""),
                ("POST", &format!("{path}/pause"), ""),
                ("POST", &format!("{path}/resume"), ""),
                ("GET", &format!("{path}/checks"), ""),
                ("GET", &format!("{path}/incidents"), ""),
                ("GET", &format!("{path}/latency"), ""),
            ];
            for (method, route, body) in routes {
                let response =
                    send_with_token(running.address, method, route, body, Some(token)).await;
                assert_eq!(
                    response.split(' ').nth(1),
                    Some("404"),
                    "{method} monitor {id}"
                );
            }
        }

        let admin_machine_id = admin_machine.rsplit('/').next().unwrap();
        let user_machine_id = user_machine.rsplit('/').next().unwrap();
        for (token, foreign_machine_id) in [
            (&admin_token, user_machine_id),
            (&user_token, admin_machine_id),
        ] {
            let body = format!(
                r#"{{"machine_id":"{foreign_machine_id}","name":"Foreign monitor","url":"https://example.test/"}}"#
            );
            let response =
                send_with_token(running.address, "POST", "/api/monitors", &body, Some(token)).await;
            assert_eq!(response.split(' ').nth(1), Some("404"));
            let response_body: Value =
                serde_json::from_str(response.split_once("\r\n\r\n").unwrap().1).unwrap();
            assert_eq!(response_body["error"][0]["message"], "Server not found");
        }

        running.stop.send(()).unwrap();
        running.server.await.unwrap().unwrap();
    }

    #[sqlx::test(migrations = false)]
    async fn password_reset_flow_uses_mailpit_and_consumes_the_token(pool: PgPool) {
        let running = start(config(&pool)).await;
        let (email, _) = create_admin(&running).await;
        let request = format!(r#"{{"email":"{email}"}}"#);
        assert_eq!(
            status(
                running.address,
                "POST",
                "/api/auth/password/forgot",
                &request
            )
            .await,
            200
        );
        let (subject, message) = mailpit_message(&test_url("TEST_MAILPIT_URL"), &email).await;
        assert_eq!(subject, "Set your Keelwatch account password");
        let token = message
            .lines()
            .find_map(|line| line.strip_prefix("http://localhost:8090/reset-password?token="))
            .map(str::to_owned);
        assert!(
            token.as_ref().is_some_and(|token| !token.is_empty()),
            "password reset link token is missing"
        );
        assert!(message.contains("This link expires in 15 minutes."));
        assert!(message.contains("Ignore this email if you did not request it."));
        let token = token.unwrap();
        let password = random_password();
        let request = format!(r#"{{"token":"{token}","password":"{password}"}}"#);
        assert_eq!(
            status(
                running.address,
                "POST",
                "/api/auth/password/reset",
                &request
            )
            .await,
            200
        );
        let _ = login(running.address, &email, &password).await;

        let second_request = format!(
            r#"{{"token":"{token}","password":"{}"}}"#,
            random_password()
        );
        let rejected = send(
            running.address,
            "POST",
            "/api/auth/password/reset",
            &second_request,
        )
        .await;
        assert_eq!(rejected.split(' ').nth(1), Some("400"));
        let body: Value = serde_json::from_str(rejected.split_once("\r\n\r\n").unwrap().1).unwrap();
        assert_eq!(body["error"][0]["code"], "invalid_token");
        running.stop.send(()).unwrap();
        running.server.await.unwrap().unwrap();
    }

    #[sqlx::test(migrations = false)]
    async fn password_reset_mail_uses_the_accounts_saved_language(pool: PgPool) {
        let running = start(config(&pool)).await;
        let (email, password) = create_admin(&running).await;
        let token = login(running.address, &email, &password).await;
        let settings = send_with_token(
            running.address,
            "PUT",
            "/api/settings",
            r#"{"language":"id"}"#,
            Some(&token),
        )
        .await;
        assert_eq!(settings.split(' ').nth(1), Some("200"));

        let request = format!(r#"{{"email":"{email}"}}"#);
        assert_eq!(
            status(
                running.address,
                "POST",
                "/api/auth/password/forgot",
                &request
            )
            .await,
            200
        );
        let (subject, body) = mailpit_message(&test_url("TEST_MAILPIT_URL"), &email).await;
        assert_eq!(subject, "Atur password akun Keelwatch kamu");
        assert!(body.contains("Tautan ini berlaku selama 15 menit."));
        running.stop.send(()).unwrap();
        running.server.await.unwrap().unwrap();
    }

    #[sqlx::test(migrations = false)]
    async fn password_reset_mail_uses_english_if_language_lookup_fails(pool: PgPool) {
        let running = start(config(&pool)).await;
        let (email, _) = create_admin(&running).await;
        sqlx::query("ALTER TABLE user_settings RENAME TO user_settings_unavailable")
            .execute(&pool)
            .await
            .unwrap();

        let request = format!(r#"{{"email":"{email}"}}"#);
        assert_eq!(
            status(
                running.address,
                "POST",
                "/api/auth/password/forgot",
                &request
            )
            .await,
            200
        );
        let (subject, body) = mailpit_message(&test_url("TEST_MAILPIT_URL"), &email).await;
        assert_eq!(subject, "Set your Keelwatch account password");
        assert!(body.contains("This link expires in 15 minutes."));
        running.stop.send(()).unwrap();
        running.server.await.unwrap().unwrap();
    }

    #[sqlx::test(migrations = false)]
    async fn forgot_password_replies_the_same_for_active_deleted_and_unknown_accounts(
        pool: PgPool,
    ) {
        let mut config = config(&pool);
        config.auth.registration = authkit::Registration::Open;
        let running = start(config).await;
        let (deleted, _) = create_admin(&running).await;
        let active = format!("active-{}@example.test", uuid::Uuid::new_v4());
        let unknown = format!("unknown-{}@example.test", uuid::Uuid::new_v4());
        let registration = format!(
            r#"{{"name":"Test User","email":"{active}","password":"{}"}}"#,
            random_password()
        );
        assert_eq!(
            status(running.address, "POST", "/api/auth/register", &registration).await,
            201
        );
        sqlx::query("UPDATE users SET deleted_at = now() WHERE email = $1")
            .bind(&deleted)
            .execute(&pool)
            .await
            .unwrap();

        let mut replies = Vec::new();
        for email in [&active, &deleted, &unknown] {
            let request = format!(r#"{{"email":"{email}"}}"#);
            let reply = send(
                running.address,
                "POST",
                "/api/auth/password/forgot",
                &request,
            )
            .await;
            assert_eq!(reply.split(' ').nth(1), Some("200"));
            let mut body: Value =
                serde_json::from_str(reply.split_once("\r\n\r\n").unwrap().1).unwrap();
            body.as_object_mut().unwrap().remove("log_id");
            replies.push(body);
        }
        assert_eq!(replies[0], replies[1]);
        assert_eq!(replies[0], replies[2]);

        let base = test_url("TEST_MAILPIT_URL");
        let _ = mailpit_message(&base, &active).await;
        running.stop.send(()).unwrap();
        running.server.await.unwrap().unwrap();

        let client = infra::http::client_builder().unwrap().build().unwrap();
        for email in [deleted, unknown] {
            let body: Value = client
                .get(format!("{base}/api/v1/search"))
                .query(&[("query", format!("to:{email}"))])
                .send()
                .await
                .unwrap()
                .error_for_status()
                .unwrap()
                .json()
                .await
                .unwrap();
            assert!(body["messages"].as_array().unwrap().is_empty());
        }
    }

    #[sqlx::test(migrations = false)]
    async fn a_dead_service_sends_one_email(pool: PgPool) {
        let running = start_real(config(&pool)).await;
        let (email, password) = create_admin(&running).await;
        let token = login(running.address, &email, &password).await;
        let settings = send_with_token(
            running.address,
            "PUT",
            "/api/settings",
            r#"{"language":"id"}"#,
            Some(&token),
        )
        .await;
        assert_eq!(settings.split(' ').nth(1), Some("200"));
        let machine = create_machine(running.address, &token, "Test machine").await;
        let machine_id = machine.rsplit('/').next().unwrap();
        let owner_id: uuid::Uuid = sqlx::query_scalar("SELECT id FROM users WHERE email = $1")
            .bind(&email)
            .fetch_one(&pool)
            .await
            .unwrap();
        let rejected = send_with_token(
            running.address,
            "POST",
            "/api/monitors",
            &format!(
                r#"{{"machine_id":"{machine_id}","name":"Loopback","url":"http://127.0.0.1:1/"}}"#
            ),
            Some(&token),
        )
        .await;
        assert_eq!(rejected.split(' ').nth(1), Some("400"));

        let monitor_id = uuid::Uuid::now_v7();
        sqlx::query(
            "INSERT INTO monitors (id, owner_id, machine_id, name, url, next_check_at)
             VALUES ($1, $2, $3, 'Loopback', 'http://127.0.0.1:1/', now() - interval '1 second')",
        )
        .bind(monitor_id)
        .bind(owner_id)
        .bind(machine_id.parse::<uuid::Uuid>().unwrap())
        .execute(&pool)
        .await
        .unwrap();

        tokio::time::timeout(Duration::from_secs(10), async {
            loop {
                let failures: i32 =
                    sqlx::query_scalar("SELECT consecutive_failures FROM monitors WHERE id = $1")
                        .bind(monitor_id)
                        .fetch_one(&pool)
                        .await
                        .unwrap();
                if failures == 1 {
                    break;
                }
                tokio::time::sleep(Duration::from_millis(20)).await;
            }
        })
        .await
        .unwrap();
        sqlx::query("UPDATE monitors SET next_check_at = now() WHERE id = $1")
            .bind(monitor_id)
            .execute(&pool)
            .await
            .unwrap();
        tokio::time::timeout(Duration::from_secs(10), async {
            loop {
                let state: String = sqlx::query_scalar("SELECT state FROM monitors WHERE id = $1")
                    .bind(monitor_id)
                    .fetch_one(&pool)
                    .await
                    .unwrap();
                if state == "down" {
                    break;
                }
                tokio::time::sleep(Duration::from_millis(20)).await;
            }
        })
        .await
        .unwrap();
        sqlx::query(
            "UPDATE alerts SET created_at = now() - interval '61 seconds', next_attempt_at = now()
             WHERE owner_id = $1 AND sent_at IS NULL AND failed_at IS NULL",
        )
        .bind(owner_id)
        .execute(&pool)
        .await
        .unwrap();

        let response = send_with_token(
            running.address,
            "GET",
            &format!("/api/monitors/{monitor_id}"),
            "",
            Some(&token),
        )
        .await;
        assert_eq!(response.split(' ').nth(1), Some("200"), "{response}");
        let response: Value =
            serde_json::from_str(response.split_once("\r\n\r\n").unwrap().1).unwrap();
        assert_eq!(response["data"]["state"], "down");

        let (subject, message) = mailpit_message(&test_url("TEST_MAILPIT_URL"), &email).await;
        assert!(subject.starts_with("Mati: Loopback di Test machine"));
        assert!(!message.contains("127.0.0.1:1"));
        let client = infra::http::client_builder().unwrap().build().unwrap();
        let summary: Value = client
            .get(format!("{}/api/v1/search", test_url("TEST_MAILPIT_URL")))
            .query(&[("query", format!("to:{email}"))])
            .send()
            .await
            .unwrap()
            .json()
            .await
            .unwrap();
        assert_eq!(summary["messages"].as_array().unwrap().len(), 1);
        let sent: bool = sqlx::query_scalar(
            "SELECT EXISTS (SELECT 1 FROM alerts WHERE owner_id = $1 AND sent_at IS NOT NULL)",
        )
        .bind(owner_id)
        .fetch_one(&pool)
        .await
        .unwrap();
        assert!(sent);

        running.stop.send(()).unwrap();
        running.server.await.unwrap().unwrap();
    }

    #[sqlx::test(migrations = false)]
    #[ignore]
    async fn a_thousand_timeouts_fit_in_a_minute(pool: PgPool) {
        authkit::migrate(&pool).await.unwrap();
        database::migrate(&pool).await.unwrap();
        let (account_pool, kit) = account_kit(config(&pool)).await.unwrap();
        let email = format!("capacity-{}@example.test", uuid::Uuid::new_v4());
        let password = random_password();
        kit.create_superadmin("Capacity test", &email, &password)
            .await
            .unwrap();
        let owner_id: uuid::Uuid = sqlx::query_scalar("SELECT id FROM users WHERE email = $1")
            .bind(&email)
            .fetch_one(&pool)
            .await
            .unwrap();
        kit.close().await;
        account_pool.close().await;

        let machine_id = uuid::Uuid::now_v7();
        sqlx::query("INSERT INTO machines (id, owner_id, name) VALUES ($1, $2, 'Capacity test')")
            .bind(machine_id)
            .bind(owner_id)
            .execute(&pool)
            .await
            .unwrap();
        let monitor_ids = (0..1_000).map(|_| uuid::Uuid::now_v7()).collect::<Vec<_>>();
        sqlx::query(
            "INSERT INTO monitors (id, owner_id, machine_id, name, url)
             SELECT id, $2, $3, id::text, 'https://capacity.example.test/'
             FROM unnest($1::uuid[]) AS ids(id)",
        )
        .bind(&monitor_ids)
        .bind(owner_id)
        .bind(machine_id)
        .execute(&pool)
        .await
        .unwrap();

        let database_url = test_url("DATABASE_URL");
        let (server, _) = database_url.rsplit_once('/').unwrap();
        let database_name = pool.connect_options().get_database().unwrap().to_owned();
        let worker_pool = database::connect(&DatabaseOptions {
            connection: DatabaseConnection::Url(format!("{server}/{database_name}")),
            max_connections: 10,
            acquire_timeout: Duration::from_secs(5),
        })
        .await
        .unwrap();
        let mail = Arc::new(
            SmtpSender::new(SmtpSettings {
                host: "127.0.0.1".to_owned(),
                port: 11026,
                username: None,
                password: None,
                from: "Keelwatch <no-reply@example.test>".to_owned(),
                tls: SmtpTls::None,
            })
            .unwrap(),
        );
        let parts = WorkerParts {
            schedule: Arc::new(PgScheduleRepository::new(worker_pool.clone())),
            alerts: Arc::new(PgAlertRepository::new(worker_pool.clone())),
            prober: Arc::new(CapacityProber),
            connectivity: Arc::new(Online),
            mail,
            concurrency: 200,
        };
        let (stop, receiver) = tokio::sync::watch::channel(false);
        let task = tokio::spawn(crate::worker::run(parts, Heartbeat::default(), receiver));
        let started = std::time::Instant::now();
        loop {
            let checked: i64 = sqlx::query_scalar(
                "SELECT count(DISTINCT monitor_id) FROM checks WHERE monitor_id = ANY($1)",
            )
            .bind(&monitor_ids)
            .fetch_one(&worker_pool)
            .await
            .unwrap();
            if checked == 1_000 {
                break;
            }
            assert!(
                started.elapsed() < Duration::from_secs(60),
                "only {checked} checks completed"
            );
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
        let elapsed = started.elapsed();
        assert!(elapsed < Duration::from_secs(60));
        stop.send(true).unwrap();
        task.await.unwrap();
        worker_pool.close().await;
        eprintln!("a_thousand_timeouts_fit_in_a_minute: {elapsed:?}");
    }
}
