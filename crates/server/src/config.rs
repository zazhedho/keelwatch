use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr};
use std::path::PathBuf;
use std::str::FromStr;
use std::time::Duration;

use api::{HeaderValue, HttpOptions};
use authkit::{Config as AuthConfig, IpNet, Registration};
use axum::http::Uri;
use infra::database::{DatabaseConnection, DatabaseOptions, PgSslMode};
use infra::mail::{SmtpSettings, SmtpTls};
use infra::redis::RedisConnection;
use tracing_subscriber::EnvFilter;
use tracing_subscriber::filter::LevelFilter;

pub(crate) const WEB_ORIGIN_RULE: &str = "must be https://host or http://localhost, without a path";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Environment {
    Development,
    Production,
}

impl FromStr for Environment {
    type Err = ();

    fn from_str(value: &str) -> Result<Self, ()> {
        match value {
            "development" => Ok(Self::Development),
            "production" => Ok(Self::Production),
            _ => Err(()),
        }
    }
}

/// Holds passwords, so it must not implement `Debug`.
pub struct Config {
    pub app_name: String,
    pub environment: Environment,
    pub address: SocketAddr,
    pub log_filter: String,
    pub database: DatabaseOptions,
    pub redis: RedisConnection,
    pub auth: AuthConfig,
    pub web_dir: Option<PathBuf>,
    pub smtp: SmtpSettings,
    pub run_migration: bool,
    pub http: HttpOptions,
    pub check_concurrency: usize,
    pub connectivity_urls: [String; 2],
    pub shutdown_delay: Duration,
    pub shutdown_timeout: Duration,
}

/// Names every variable with a problem and never quotes a value.
#[derive(Debug, thiserror::Error)]
#[error("{}", .0.join("\n"))]
pub struct ConfigError(Vec<String>);

impl Config {
    pub fn from_lookup(lookup: impl Fn(&str) -> Option<String>) -> Result<Self, ConfigError> {
        let mut reader = Reader {
            lookup,
            problems: Vec::new(),
        };
        let config = reader.config();
        if reader.problems.is_empty() {
            Ok(config)
        } else {
            Err(ConfigError(reader.problems))
        }
    }
}

struct Reader<F> {
    lookup: F,
    problems: Vec<String>,
}

impl<F: Fn(&str) -> Option<String>> Reader<F> {
    fn config(&mut self) -> Config {
        let app_name = self.required("APP_NAME", "is required");
        let (auth, smtp) = self.auth(&app_name);
        let redis = self.redis_connection();
        let host = IpAddr::V4(Ipv4Addr::LOCALHOST);
        let host = self.parse("HOST", host, "must be an IP address");
        let shutdown_delay = self.seconds("HTTP_SHUTDOWN_DELAY_SECONDS", 5, 0);
        let shutdown_timeout = self.seconds("HTTP_SHUTDOWN_TIMEOUT_SECONDS", 15, 1);
        if shutdown_delay >= shutdown_timeout {
            self.problem(
                "HTTP_SHUTDOWN_DELAY_SECONDS",
                "must be below HTTP_SHUTDOWN_TIMEOUT_SECONDS",
            );
        }
        Config {
            app_name,
            environment: self.parse(
                "APP_ENV",
                Environment::Development,
                "must be development or production",
            ),
            address: SocketAddr::new(host, self.port("PORT", Some(8090))),
            log_filter: self.log_filter(),
            database: DatabaseOptions {
                connection: self.database_connection(),
                max_connections: self.at_least("DB_MAX_CONNECTIONS", 10, 1),
                acquire_timeout: self.seconds("DB_ACQUIRE_TIMEOUT_SECONDS", 5, 1),
            },
            redis,
            auth,
            web_dir: self.get("WEB_DIR").map(PathBuf::from),
            smtp,
            run_migration: self.parse("RUN_MIGRATION", true, "must be true or false"),
            http: HttpOptions {
                request_timeout: self.seconds("HTTP_REQUEST_TIMEOUT_SECONDS", 30, 1),
                max_body_bytes: self.at_least("HTTP_MAX_BODY_BYTES", 1_048_576, 1),
                cors_allowed_origins: self.cors_origins(),
            },
            check_concurrency: self.at_least("CHECK_CONCURRENCY", 200, 1),
            connectivity_urls: self.connectivity_urls(),
            shutdown_delay,
            shutdown_timeout,
        }
    }

    fn database_connection(&mut self) -> DatabaseConnection {
        const RULE: &str = "is required when DATABASE_URL is empty";
        if let Some(url) = self.get("DATABASE_URL") {
            return DatabaseConnection::Url(url);
        }
        // sqlx reads PGHOSTADDR itself and would connect there instead of to DB_HOST.
        if self.get("PGHOSTADDR").is_some() {
            self.problem("PGHOSTADDR", "must not be set together with DB_HOST");
        }
        let port = match self.get("DB_PORT") {
            Some(_) => self.port("DB_PORT", None),
            None => {
                self.problem("DB_PORT", RULE);
                0
            }
        };
        DatabaseConnection::Parts {
            host: self.required("DB_HOST", RULE),
            port,
            username: self.required("DB_USERNAME", RULE),
            password: (self.lookup)("DB_PASS").unwrap_or_default(),
            name: self.required("DB_NAME", RULE),
            ssl_mode: self.parse(
                "DB_SSLMODE",
                PgSslMode::Disable,
                "must be disable, allow, prefer, require, verify-ca or verify-full",
            ),
        }
    }

    fn redis_connection(&mut self) -> RedisConnection {
        if let Some(url) = self.get("REDIS_URL") {
            return RedisConnection::Url(url);
        }
        let Some(host) = self.get("REDIS_HOST") else {
            self.problem(
                "REDIS_URL and REDIS_HOST",
                "must provide a Redis connection",
            );
            return RedisConnection::Parts {
                host: String::new(),
                port: 6379,
                password: None,
                db: 0,
            };
        };
        RedisConnection::Parts {
            host,
            port: self.port("REDIS_PORT", Some(6379)),
            password: (self.lookup)("REDIS_PASSWORD").filter(|p| !p.is_empty()),
            db: self.at_least("REDIS_DB", 0, 0),
        }
    }

    fn auth(&mut self, app_name: &str) -> (AuthConfig, SmtpSettings) {
        let jwt_secret = (self.lookup)("JWT_SECRET").unwrap_or_default();
        if jwt_secret.chars().count() < 32 {
            self.problem("JWT_SECRET", "must contain at least 32 characters");
        }
        let registration_enabled =
            self.parse("REGISTRATION_ENABLED", false, "must be true or false");
        let register_otp_enabled =
            self.parse("REGISTER_OTP_ENABLED", true, "must be true or false");
        if registration_enabled && register_otp_enabled {
            self.problem(
                "REGISTRATION_ENABLED and REGISTER_OTP_ENABLED",
                "cannot both be true",
            );
        }
        let smtp_host = self.required("SMTP_HOST", "is required");
        let smtp_port = self.port("SMTP_PORT", Some(587));
        let smtp_tls = self.smtp_tls();
        let reset_url = self.required("PASSWORD_RESET_URL", "is required");
        let from = self.required("SMTP_FROM", "is required");
        let (username, password) = self.smtp_credentials();
        if smtp_tls == SmtpTls::None && username.is_some() && !is_loopback(&smtp_host) {
            self.problem(
                "SMTP_HOST, SMTP_TLS and SMTP_USERNAME",
                "require TLS when SMTP credentials use a non-loopback host",
            );
        }
        let smtp = SmtpSettings {
            host: smtp_host,
            port: smtp_port,
            username,
            password,
            from,
            tls: smtp_tls,
        };
        let mut auth = AuthConfig::new(app_name, jwt_secret);
        auth.registration = if !registration_enabled {
            Registration::Closed
        } else if register_otp_enabled {
            Registration::OpenWithOtp
        } else {
            Registration::Open
        };
        auth.password_reset_url = Some(reset_url);
        auth.trusted_proxies = self.trusted_proxies();
        auth.web_origin = (self.lookup)("WEB_ORIGIN").filter(|value| !value.is_empty());
        if auth
            .web_origin
            .as_deref()
            .is_some_and(|origin| !valid_web_origin(origin))
        {
            self.problem("WEB_ORIGIN", WEB_ORIGIN_RULE);
        }
        (auth, smtp)
    }

    fn smtp_tls(&mut self) -> SmtpTls {
        match self.get("SMTP_TLS").as_deref() {
            None | Some("starttls") => SmtpTls::StartTls,
            Some("tls") => SmtpTls::Tls,
            Some("none") => SmtpTls::None,
            Some(_) => {
                self.problem("SMTP_TLS", "must be starttls, tls or none");
                SmtpTls::StartTls
            }
        }
    }

    fn smtp_credentials(&mut self) -> (Option<String>, Option<String>) {
        let username = self.get("SMTP_USERNAME");
        let password = (self.lookup)("SMTP_PASSWORD").filter(|password| !password.is_empty());
        match (username, password) {
            (Some(username), Some(password)) => (Some(username), Some(password)),
            (None, None) => (None, None),
            _ => {
                self.problem("SMTP_USERNAME and SMTP_PASSWORD", "must be set together");
                (None, None)
            }
        }
    }

    fn trusted_proxies(&mut self) -> Vec<IpNet> {
        let list = self.get("TRUSTED_PROXIES").unwrap_or_default();
        let proxies: Option<Vec<_>> = list
            .split(',')
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .map(parse_proxy)
            .collect();
        proxies.unwrap_or_else(|| {
            self.problem(
                "TRUSTED_PROXIES",
                "must be a comma-separated list of IPs or CIDRs",
            );
            Vec::new()
        })
    }

    fn log_filter(&mut self) -> String {
        let filter = self.get("LOG_LEVEL").unwrap_or_else(|| "info".to_owned());
        // EnvFilter takes a mistyped level, or one after a space, for a target name and drops every other log.
        let mistyped =
            |part: &str| !part.contains(['=', '[']) && part.parse::<LevelFilter>().is_err();
        if EnvFilter::try_new(&filter).is_err() || filter.split(',').any(mistyped) {
            let rule =
                "must be off, error, warn, info, debug, trace or a filter such as info,sqlx=warn";
            self.problem("LOG_LEVEL", rule);
        }
        filter
    }

    fn cors_origins(&mut self) -> Vec<HeaderValue> {
        let list = self.get("CORS_ALLOWED_ORIGINS").unwrap_or_default();
        let origins: Option<Vec<_>> = list
            .split(',')
            .map(str::trim)
            .filter(|origin| !origin.is_empty())
            .map(parse_origin)
            .collect();
        origins.unwrap_or_else(|| {
            let rule = "must list origins such as https://app.example.com, without a path";
            self.problem("CORS_ALLOWED_ORIGINS", rule);
            Vec::new()
        })
    }

    fn connectivity_urls(&mut self) -> [String; 2] {
        const DEFAULT: [&str; 2] = [
            "https://www.gstatic.com/generate_204",
            "https://cp.cloudflare.com/generate_204",
        ];
        let Some(value) = (self.lookup)("CONNECTIVITY_URLS") else {
            return DEFAULT.map(str::to_owned);
        };
        let mut values = value.split(',').map(str::trim);
        match (values.next(), values.next(), values.next()) {
            (Some(first), Some(second), None) if !first.is_empty() && !second.is_empty() => {
                [first.to_owned(), second.to_owned()]
            }
            _ => {
                self.problem("CONNECTIVITY_URLS", "must contain exactly two URLs");
                DEFAULT.map(str::to_owned)
            }
        }
    }

    fn get(&self, name: &str) -> Option<String> {
        (self.lookup)(name)
            .map(|value| value.trim().to_owned())
            .filter(|value| !value.is_empty())
    }

    fn problem(&mut self, name: &str, rule: &str) {
        self.problems.push(format!("{name} {rule}"));
    }

    fn required(&mut self, name: &str, rule: &str) -> String {
        self.get(name).unwrap_or_else(|| {
            self.problem(name, rule);
            String::new()
        })
    }

    fn parse<T: FromStr>(&mut self, name: &str, default: T, rule: &str) -> T {
        match self.get(name).map(|value| value.parse()) {
            None => default,
            Some(Ok(value)) => value,
            Some(Err(_)) => {
                self.problem(name, rule);
                default
            }
        }
    }

    fn at_least<T>(&mut self, name: &str, default: T, min: T) -> T
    where
        T: FromStr + PartialOrd + std::fmt::Display,
    {
        let rule = format!("must be a whole number of at least {min}");
        let value = self.parse(name, default, &rule);
        if value < min {
            self.problem(name, &rule);
        }
        value
    }

    fn port(&mut self, name: &str, default: Option<u16>) -> u16 {
        const RULE: &str = "must be a number between 1 and 65535";
        let value = self.parse(name, default.unwrap_or(1), RULE);
        if value == 0 {
            self.problem(name, RULE);
        }
        value
    }

    fn seconds(&mut self, name: &str, default: u64, min: u64) -> Duration {
        Duration::from_secs(self.at_least(name, default, min))
    }
}

fn parse_origin(origin: &str) -> Option<HeaderValue> {
    let host = origin
        .strip_prefix("https://")
        .or_else(|| origin.strip_prefix("http://"))?;
    if host.is_empty() || host.contains(['/', '?', '#', '*']) {
        return None;
    }
    origin.parse().ok()
}

// Authkit checks the origin again at setup. Check the browser form here to report all config problems at once.
fn valid_web_origin(origin: &str) -> bool {
    let Some((scheme, raw_authority)) = origin.split_once("://") else {
        return false;
    };
    let Ok(uri) = origin.parse::<Uri>() else {
        return false;
    };
    let Some(authority) = uri
        .authority()
        .filter(|authority| authority.as_str() == raw_authority)
    else {
        return false;
    };
    let host = authority.host();
    let default_port = match scheme {
        "https" if valid_web_host(host) => 443,
        "http" if host == "localhost" => 80,
        _ => return false,
    };
    if raw_authority == host {
        return true;
    }
    authority.port_u16().is_some_and(|port| {
        port != 0 && port != default_port && raw_authority == format!("{host}:{port}")
    })
}

fn valid_web_host(host: &str) -> bool {
    if let Some(literal) = host
        .strip_prefix('[')
        .and_then(|host| host.strip_suffix(']'))
    {
        return literal.parse::<Ipv6Addr>().is_ok_and(|ip| {
            if ip.to_ipv4_mapped().is_some() {
                let [.., high, low] = ip.segments();
                literal == format!("::ffff:{high:x}:{low:x}")
            } else {
                literal == ip.to_string()
            }
        });
    }
    let domain = host.strip_suffix('.').unwrap_or(host);
    let last_label = domain.rsplit('.').next().unwrap_or_default();
    if last_label.bytes().all(|byte| byte.is_ascii_digit())
        || last_label
            .strip_prefix("0x")
            .is_some_and(|hex| hex.bytes().all(|byte| byte.is_ascii_hexdigit()))
    {
        return host.parse::<Ipv4Addr>().is_ok();
    }
    domain.split('.').all(|label| {
        !label.is_empty()
            && label.bytes().all(|byte| {
                byte.is_ascii_lowercase() || byte.is_ascii_digit() || matches!(byte, b'-' | b'_')
            })
    })
}

fn parse_proxy(value: &str) -> Option<IpNet> {
    if value.contains('/') {
        return value.parse().ok();
    }
    let address = value.parse::<IpAddr>().ok()?;
    let prefix = if address.is_ipv4() { 32 } else { 128 };
    format!("{address}/{prefix}").parse().ok()
}

fn is_loopback(host: &str) -> bool {
    host.eq_ignore_ascii_case("localhost")
        || host
            .parse::<IpAddr>()
            .is_ok_and(|address| address.is_loopback())
}

#[cfg(test)]
mod tests {
    use super::*;

    const URL: (&str, &str) = ("DATABASE_URL", "postgres://localhost/app");
    const PARTS: [(&str, &str); 4] = [
        ("DB_HOST", "db"),
        ("DB_PORT", "5433"),
        ("DB_USERNAME", "user"),
        ("DB_NAME", "app"),
    ];

    fn load(values: &[(&str, &str)]) -> Result<Config, String> {
        let lookup = |name: &str| {
            let found = values.iter().rev().find(|(key, _)| *key == name);
            match (name, found) {
                (_, Some((_, value))) => Some((*value).to_owned()),
                ("APP_NAME", None) => Some("shop".to_owned()),
                ("JWT_SECRET", None) => Some("authkit-test-secret-long-enough-000".to_owned()),
                ("REDIS_URL", None) => Some("redis://cache/0".to_owned()),
                ("SMTP_HOST", None) => Some("localhost".to_owned()),
                ("SMTP_FROM", None) => Some("Authkit <no-reply@example.test>".to_owned()),
                ("PASSWORD_RESET_URL", None) => Some("https://app.example.test/reset".to_owned()),
                _ => None,
            }
        };
        Config::from_lookup(lookup).map_err(|error| error.to_string())
    }

    fn with_url(extra: &[(&str, &str)]) -> Result<Config, String> {
        load(&[&[URL], extra].concat())
    }

    fn with_parts(extra: &[(&str, &str)]) -> Result<Config, String> {
        load(&[&PARTS[..], extra].concat())
    }

    fn problem(result: Result<Config, String>) -> String {
        result.err().expect("the configuration should be rejected")
    }

    #[test]
    fn smtp_is_always_required() {
        let values = [
            ("APP_NAME", "shop"),
            URL,
            ("JWT_SECRET", "authkit-test-secret-long-enough-000"),
            ("REDIS_URL", "redis://cache/0"),
            ("REGISTRATION_ENABLED", "false"),
            ("SMTP_FROM", "Authkit <no-reply@example.test>"),
            ("PASSWORD_RESET_URL", "https://app.example.test/reset"),
        ];
        let result = Config::from_lookup(|name| {
            values
                .iter()
                .rev()
                .find(|(key, _)| *key == name)
                .map(|(_, value)| (*value).to_owned())
        })
        .map_err(|error| error.to_string());
        let problem = problem(result);
        assert!(problem.contains("SMTP_HOST is required"), "{problem}");
    }

    #[test]
    fn registration_is_closed_by_default() {
        assert!(matches!(
            with_url(&[]).unwrap().auth.registration,
            Registration::Closed
        ));
    }

    #[test]
    fn web_origin_is_optional_and_passed_to_authkit() {
        for (value, expected) in [
            ("", None),
            ("https://a.test", Some("https://a.test")),
            ("http://localhost:8090", Some("http://localhost:8090")),
        ] {
            let config = with_url(&[("WEB_ORIGIN", value)]).unwrap();
            assert_eq!(config.auth.web_origin.as_deref(), expected);
        }
    }

    #[test]
    fn web_dir_is_an_optional_path() {
        assert!(with_url(&[("WEB_DIR", "")]).unwrap().web_dir.is_none());
        let config = with_url(&[("WEB_DIR", "./web/dist")]).unwrap();
        assert_eq!(config.web_dir, Some(PathBuf::from("./web/dist")));
    }

    #[test]
    fn invalid_web_origin_is_reported_with_other_problems_without_values() {
        for value in ["http://a.test", "https://a.test/x", "https://A.test"] {
            let problems = problem(with_url(&[("WEB_ORIGIN", value), ("PORT", "invalid")]));
            assert!(
                problems.lines().any(|line| line
                    == "WEB_ORIGIN must be https://host or http://localhost, without a path"),
                "{problems}"
            );
            assert!(problems.contains("PORT"));
            assert!(!problems.contains(value));
        }
    }

    #[test]
    fn defaults() {
        let config = with_url(&[]).unwrap();
        assert_eq!(config.app_name, "shop");
        assert_eq!(config.environment, Environment::Development);
        assert_eq!(config.address.to_string(), "127.0.0.1:8090");
        assert_eq!(config.log_filter, "info");
        assert!(
            matches!(&config.database.connection, DatabaseConnection::Url(url) if url == URL.1)
        );
        assert_eq!(config.database.max_connections, 10);
        assert_eq!(config.database.acquire_timeout, Duration::from_secs(5));
        assert!(matches!(config.redis, RedisConnection::Url(ref url) if url == "redis://cache/0"));
        assert_eq!(config.auth.registration, Registration::Closed);
        assert_eq!(config.smtp.port, 587);
        assert!(matches!(config.smtp.tls, SmtpTls::StartTls));
        assert!(config.run_migration);
        assert_eq!(config.http.request_timeout, Duration::from_secs(30));
        assert_eq!(config.http.max_body_bytes, 1_048_576);
        assert!(config.http.cors_allowed_origins.is_empty());
        assert_eq!(config.shutdown_delay, Duration::from_secs(5));
        assert_eq!(config.shutdown_timeout, Duration::from_secs(15));
        assert_eq!(config.check_concurrency, 200);
        assert_eq!(
            config.connectivity_urls,
            [
                "https://www.gstatic.com/generate_204".to_owned(),
                "https://cp.cloudflare.com/generate_204".to_owned(),
            ]
        );
    }

    #[test]
    fn worker_settings_are_parsed_and_validated() {
        let config = with_url(&[
            ("CHECK_CONCURRENCY", "32"),
            (
                "CONNECTIVITY_URLS",
                "https://first.test/check, https://second.test/check",
            ),
        ])
        .unwrap();
        assert_eq!(config.check_concurrency, 32);
        assert_eq!(
            config.connectivity_urls,
            [
                "https://first.test/check".to_owned(),
                "https://second.test/check".to_owned(),
            ]
        );
        assert!(problem(with_url(&[("CHECK_CONCURRENCY", "0")])).contains("CHECK_CONCURRENCY"));
        for value in ["", "https://only.test", "https://first.test,", "a,b,c"] {
            assert!(
                problem(with_url(&[("CONNECTIVITY_URLS", value)])).contains("CONNECTIVITY_URLS"),
                "{value}"
            );
        }
    }

    #[test]
    fn redis_and_jwt_secret_are_required() {
        let result = with_url(&[("REDIS_URL", ""), ("REDIS_HOST", ""), ("JWT_SECRET", "")]);
        let Some(problem) = result.err() else {
            panic!("missing Redis and JWT configuration should be rejected");
        };
        assert!(problem.contains("REDIS_URL"), "{problem}");
        assert!(problem.contains("REDIS_HOST"), "{problem}");
        assert!(problem.contains("JWT_SECRET"), "{problem}");
    }

    #[test]
    fn smtp_is_required_and_reports_missing_mail_fields() {
        let error = with_url(&[("SMTP_HOST", "")]).err();
        assert!(error.is_some(), "OTP registration without SMTP is invalid");
        let problem = problem(with_url(&[
            ("SMTP_HOST", "mail.example.test"),
            ("SMTP_FROM", ""),
            ("PASSWORD_RESET_URL", ""),
        ]));
        assert!(problem.contains("SMTP_FROM"), "{problem}");
        assert!(problem.contains("PASSWORD_RESET_URL"), "{problem}");
    }

    #[test]
    fn auth_secrets_and_smtp_credentials_are_validated_without_exposing_values() {
        let secret = problem(with_url(&[("JWT_SECRET", "s3cret")]));
        assert!(secret.contains("JWT_SECRET"), "{secret}");
        assert!(!secret.contains("s3cret"));

        let missing_pair = problem(with_url(&[("SMTP_USERNAME", "mailer")]));
        assert!(missing_pair.contains("SMTP_USERNAME"), "{missing_pair}");
        assert!(missing_pair.contains("SMTP_PASSWORD"), "{missing_pair}");

        let remote_without_tls = problem(with_url(&[
            ("SMTP_HOST", "smtp.example.test"),
            ("SMTP_TLS", "none"),
            ("SMTP_USERNAME", "mailer"),
            ("SMTP_PASSWORD", "s3cret"),
        ]));
        assert!(
            remote_without_tls.contains("SMTP_HOST"),
            "{remote_without_tls}"
        );
        assert!(
            remote_without_tls.contains("SMTP_TLS"),
            "{remote_without_tls}"
        );
        assert!(!remote_without_tls.contains("s3cret"));

        let config = with_url(&[
            ("SMTP_TLS", "none"),
            ("SMTP_USERNAME", "mailer"),
            ("SMTP_PASSWORD", "  s3cret!  "),
        ])
        .unwrap();
        assert_eq!(config.smtp.password.as_deref(), Some("  s3cret!  "));

        // authkit counts characters, so 31 of them are too few however many bytes they take.
        let short = problem(with_url(&[("JWT_SECRET", &"é".repeat(31))]));
        assert!(short.contains("JWT_SECRET"), "{short}");

        let secret = format!("  {}  ", "x".repeat(32));
        let config = with_url(&[("JWT_SECRET", &secret)]).unwrap();
        assert_eq!(config.auth.jwt_secret, secret);
    }

    #[test]
    fn empty_smtp_credentials_are_unset_but_username_still_requires_password() {
        let config = with_url(&[("SMTP_USERNAME", ""), ("SMTP_PASSWORD", "")]).unwrap();
        let smtp = config.smtp;
        assert!(smtp.username.is_none());
        assert!(smtp.password.is_none());

        let problem = problem(with_url(&[
            ("SMTP_USERNAME", "mailer"),
            ("SMTP_PASSWORD", ""),
        ]));
        assert!(
            problem.contains("SMTP_USERNAME and SMTP_PASSWORD"),
            "{problem}"
        );
    }

    #[test]
    fn registration_flags_select_the_authkit_mode() {
        let closed = with_url(&[("REGISTRATION_ENABLED", "false")]).unwrap();
        assert_eq!(closed.auth.registration, Registration::Closed);
        let open = with_url(&[
            ("REGISTRATION_ENABLED", "true"),
            ("REGISTER_OTP_ENABLED", "false"),
        ])
        .unwrap();
        assert_eq!(open.auth.registration, Registration::Open);
    }

    #[test]
    fn registration_and_otp_cannot_both_be_enabled() {
        let problem = problem(with_url(&[("REGISTRATION_ENABLED", "true")]));
        assert!(problem.contains("REGISTRATION_ENABLED"), "{problem}");
        assert!(problem.contains("REGISTER_OTP_ENABLED"), "{problem}");
    }

    #[test]
    fn trusted_proxy_ips_default_to_host_prefixes() {
        let config = with_url(&[("TRUSTED_PROXIES", "10.0.0.1,192.168.0.0/24,::1")]).unwrap();
        let proxies: Vec<_> = config
            .auth
            .trusted_proxies
            .iter()
            .map(ToString::to_string)
            .collect();
        assert_eq!(proxies, ["10.0.0.1/32", "192.168.0.0/24", "::1/128"]);
    }

    #[test]
    fn database_parts() {
        let config = with_parts(&[]).unwrap();
        let DatabaseConnection::Parts {
            host,
            port,
            username,
            password,
            name,
            ssl_mode,
        } = config.database.connection
        else {
            panic!("expected parts");
        };
        assert_eq!(
            (&*host, port, &*username, &*name),
            ("db", 5433, "user", "app")
        );
        assert_eq!(password, "");
        assert!(matches!(ssl_mode, PgSslMode::Disable));
    }

    #[test]
    fn a_password_is_kept_as_it_is() {
        let config = with_parts(&[("DB_PASS", r#" p@ss:/ '" "#)]).unwrap();
        let DatabaseConnection::Parts { password, .. } = config.database.connection else {
            panic!("expected parts");
        };
        assert_eq!(password, r#" p@ss:/ '" "#);
    }

    #[test]
    fn a_database_url_turns_the_parts_off() {
        let config = with_url(&[("DB_PORT", "abc"), ("DB_SSLMODE", "bad"), ("DB_HOST", "db")]);
        let connection = config.unwrap().database.connection;
        assert!(matches!(connection, DatabaseConnection::Url(_)));
    }

    #[test]
    fn an_empty_database_url_uses_the_parts() {
        let config = with_parts(&[("DATABASE_URL", " ")]).unwrap();
        let connection = config.database.connection;
        assert!(matches!(connection, DatabaseConnection::Parts { .. }));
    }

    #[test]
    fn every_missing_database_part_is_reported() {
        let problem = problem(load(&[]));
        for (name, _) in PARTS {
            assert!(problem.contains(name), "{problem}");
        }
        assert!(problem.contains("DATABASE_URL"), "{problem}");
    }

    #[test]
    fn pool_settings_apply_with_a_url() {
        let config = with_url(&[("DB_MAX_CONNECTIONS", "3")]).unwrap();
        assert_eq!(config.database.max_connections, 3);
        assert!(problem(with_url(&[("DB_MAX_CONNECTIONS", "0")])).contains("DB_MAX_CONNECTIONS"));
    }

    // sqlx lets PGHOSTADDR win over the host, which would silently ignore DB_HOST.
    #[test]
    fn pghostaddr_conflicts_with_the_parts() {
        let extra = [("PGHOSTADDR", "10.0.0.1")];
        assert!(problem(with_parts(&extra)).contains("PGHOSTADDR"));
        assert!(with_url(&extra).is_ok());
    }

    #[test]
    fn a_redis_url_turns_the_redis_parts_off() {
        let config = with_url(&[("REDIS_URL", "redis://cache"), ("REDIS_PORT", "abc")]).unwrap();
        assert!(matches!(config.redis, RedisConnection::Url(url) if url == "redis://cache"));
    }

    #[test]
    fn a_redis_host_enables_redis() {
        let config = with_url(&[("REDIS_URL", ""), ("REDIS_HOST", "cache")]).unwrap();
        let RedisConnection::Parts {
            host,
            port,
            password,
            db,
        } = config.redis
        else {
            panic!("expected parts");
        };
        assert_eq!((&*host, port, password, db), ("cache", 6379, None, 0));
    }

    #[test]
    fn cors_origins_are_split_and_trimmed() {
        let origins = "https://a.test, http://localhost:3000 ,";
        let config = with_url(&[("CORS_ALLOWED_ORIGINS", origins)]).unwrap();
        assert_eq!(
            config.http.cors_allowed_origins,
            ["https://a.test", "http://localhost:3000"]
        );
    }

    #[test]
    fn log_filters_are_kept_as_they_are() {
        for filter in ["WARN", "off", "info,sqlx=warn", "api[request]=debug,info"] {
            let config = with_url(&[("LOG_LEVEL", filter)]).unwrap();
            assert_eq!(config.log_filter, filter);
        }
    }

    #[test]
    fn the_shutdown_delay_must_be_below_the_timeout() {
        let values = [
            ("HTTP_SHUTDOWN_DELAY_SECONDS", "15"),
            ("HTTP_SHUTDOWN_TIMEOUT_SECONDS", "15"),
        ];
        assert!(problem(with_url(&values)).contains("HTTP_SHUTDOWN_DELAY_SECONDS"));
        assert!(with_url(&[("HTTP_SHUTDOWN_DELAY_SECONDS", "0")]).is_ok());
    }

    #[test]
    fn invalid_values_name_their_variable() {
        for (name, value) in [
            ("APP_NAME", " "),
            ("APP_ENV", "staging"),
            ("HOST", "x"),
            ("PORT", "0"),
            ("PORT", "65536"),
            ("LOG_LEVEL", "a=b=c"),
            ("LOG_LEVEL", "warning"),
            ("LOG_LEVEL", "info,sqlx"),
            ("LOG_LEVEL", "sqlx=warn, info"),
            ("DB_ACQUIRE_TIMEOUT_SECONDS", "0"),
            ("RUN_MIGRATION", "yes"),
            ("HTTP_REQUEST_TIMEOUT_SECONDS", "-1"),
            ("HTTP_MAX_BODY_BYTES", "1MB"),
            ("CORS_ALLOWED_ORIGINS", "*"),
            ("CORS_ALLOWED_ORIGINS", "https://a.test/"),
        ] {
            assert!(
                problem(with_url(&[(name, value)])).contains(name),
                "{name}={value}"
            );
        }
        for (name, value) in [("DB_PORT", "0"), ("DB_SSLMODE", "on")] {
            assert!(
                problem(with_parts(&[(name, value)])).contains(name),
                "{name}={value}"
            );
        }
        for (name, value) in [("REDIS_PORT", "x"), ("REDIS_DB", "-1")] {
            let values = [("REDIS_URL", ""), ("REDIS_HOST", "cache"), (name, value)];
            assert!(problem(with_url(&values)).contains(name), "{name}={value}");
        }
        for (name, value) in [
            ("REGISTRATION_ENABLED", "yes"),
            ("REGISTER_OTP_ENABLED", "yes"),
            ("SMTP_TLS", "ssl"),
            ("SMTP_PORT", "0"),
            ("TRUSTED_PROXIES", "not-an-ip"),
        ] {
            assert!(
                problem(with_url(&[(name, value)])).contains(name),
                "{name}={value}"
            );
        }
    }

    #[test]
    fn all_problems_are_reported_at_once_without_values() {
        let problem = problem(with_parts(&[("DB_PORT", "s3cret"), ("PORT", "s3cret")]));
        assert_eq!(problem.lines().count(), 2, "{problem}");
        assert!(!problem.contains("s3cret"));
    }
}
