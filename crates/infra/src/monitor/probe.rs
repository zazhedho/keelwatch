use std::error::Error;
use std::net::IpAddr;
use std::sync::Arc;
use std::time::{Duration, Instant};

use async_trait::async_trait;
use domain::monitor::{CheckResult, ErrorKind, Outcome, Prober};
use domain::shared::FieldError;
use url::{Host, Url};

use super::address::{AddressResolver, BlockedAddress, SystemResolver};
use super::is_public;

pub struct HttpProber {
    client: reqwest::Client,
    allow: fn(IpAddr) -> bool,
}

impl HttpProber {
    pub fn new() -> Result<Self, Box<dyn Error + Send + Sync>> {
        Self::with_timeout(Duration::from_secs(10))
    }

    pub(super) fn with_timeout(timeout: Duration) -> Result<Self, Box<dyn Error + Send + Sync>> {
        Self::build(is_public, Arc::new(SystemResolver), timeout)
    }

    fn build(
        allow: fn(IpAddr) -> bool,
        resolver: Arc<dyn reqwest::dns::Resolve>,
        timeout: Duration,
    ) -> Result<Self, Box<dyn Error + Send + Sync>> {
        let client = crate::http::client_builder()?
            .redirect(reqwest::redirect::Policy::none())
            .timeout(timeout)
            .pool_max_idle_per_host(0)
            .user_agent("Keelwatch")
            .dns_resolver(AddressResolver {
                allow,
                inner: resolver,
            })
            .build()?;
        Ok(Self { client, allow })
    }

    #[cfg(test)]
    pub(super) fn with_policy(
        allow: fn(IpAddr) -> bool,
        resolver: impl reqwest::dns::Resolve + 'static,
    ) -> Self {
        Self::build(allow, Arc::new(resolver), Duration::from_millis(200)).unwrap()
    }
}

#[async_trait]
impl Prober for HttpProber {
    fn check_url(&self, url: &str) -> Result<String, FieldError> {
        parse_url(url, self.allow).map(Into::into)
    }

    async fn probe(&self, url: &str, expected_status: Option<u16>) -> CheckResult {
        let failure = |kind| CheckResult {
            outcome: Outcome::Down(kind),
            status_code: None,
            latency_ms: None,
        };
        // Literal hosts bypass reqwest's DNS resolver, so apply the same policy before sending.
        let Ok(url) = parse_url(url, self.allow) else {
            return failure(ErrorKind::BlockedAddress);
        };
        let start = Instant::now();
        match self.client.get(url).send().await {
            Ok(response) => {
                let status = response.status().as_u16();
                let up = expected_status.map_or_else(
                    || (200..400).contains(&status),
                    |expected| status == expected,
                );
                CheckResult {
                    outcome: if up {
                        Outcome::Up
                    } else {
                        Outcome::Down(ErrorKind::Status)
                    },
                    status_code: Some(status),
                    latency_ms: Some(
                        i32::try_from(start.elapsed().as_millis()).unwrap_or(i32::MAX),
                    ),
                }
            }
            Err(error) => failure(error_kind(&error)),
        }
    }
}

fn error_kind(error: &reqwest::Error) -> ErrorKind {
    let mut source = error.source();
    let mut tls = false;
    while let Some(cause) = source {
        if cause.is::<BlockedAddress>() {
            return ErrorKind::BlockedAddress;
        }
        tls |= is_tls(cause);
        source = cause.source();
    }
    if error.is_timeout() {
        ErrorKind::Timeout
    } else if error.is_dns() {
        ErrorKind::Dns
    } else if tls {
        ErrorKind::Tls
    } else {
        ErrorKind::Connect
    }
}

fn is_tls(error: &(dyn Error + 'static)) -> bool {
    error.is::<rustls::Error>()
        || error
            .downcast_ref::<std::io::Error>()
            .and_then(std::io::Error::get_ref)
            .is_some_and(|inner| is_tls(inner))
}

fn parse_url(raw: &str, allow: fn(IpAddr) -> bool) -> Result<Url, FieldError> {
    if raw.trim().is_empty() {
        return Err(FieldError::required("url"));
    }
    if raw.chars().count() > 2048 {
        return Err(FieldError::too_long("url", 2048));
    }
    let invalid = || {
        FieldError::invalid_format(
            "url",
            "must be a public HTTP or HTTPS address without credentials",
        )
    };
    if raw.chars().any(char::is_control) {
        return Err(invalid());
    }
    let mut url = Url::parse(raw).map_err(|_| invalid())?;
    if !matches!(url.scheme(), "http" | "https")
        || !url.username().is_empty()
        || url.password().is_some()
    {
        return Err(invalid());
    }
    match url.host() {
        Some(Host::Ipv4(ip)) if allow(ip.into()) => (),
        Some(Host::Ipv6(ip)) if allow(ip.into()) => (),
        Some(Host::Domain(host)) => {
            let host = host.strip_suffix('.').unwrap_or(host);
            if !host.contains('.') || host.ends_with('.') || host.ends_with(".localhost") {
                return Err(invalid());
            }
        }
        _ => return Err(invalid()),
    }
    url.set_fragment(None);
    if url.as_str().chars().count() > 2048 {
        return Err(FieldError::too_long("url", 2048));
    }
    Ok(url)
}

#[cfg(test)]
mod tests {
    use std::io;
    use std::net::SocketAddr;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::{Arc, Mutex};
    use std::time::Duration;

    use reqwest::dns::{Addrs, Name, Resolve, Resolving};
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpListener;
    use tokio::task::JoinHandle;

    use super::*;

    #[test]
    fn rejects_single_label_dns_names_and_keeps_literal_ips() {
        let prober = HttpProber::new().unwrap();
        for url in ["https://printer/", "http://printer./"] {
            assert_eq!(prober.check_url(url).unwrap_err().code, "invalid_format");
        }
        assert!(prober.check_url("https://service.example./").is_ok());
        assert!(prober.check_url("http://1.1.1.1/").is_ok());
        assert!(prober.check_url("http://[2606:4700::1111]/").is_ok());
    }

    struct Server {
        addr: SocketAddr,
        hits: Arc<AtomicUsize>,
        requests: Arc<Mutex<Vec<String>>>,
        task: JoinHandle<()>,
    }

    impl Drop for Server {
        fn drop(&mut self) {
            self.task.abort();
        }
    }

    async fn serve(response: &str, delay: Duration) -> Server {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let hits = Arc::new(AtomicUsize::new(0));
        let requests = Arc::new(Mutex::new(Vec::new()));
        let count = hits.clone();
        let received = requests.clone();
        let response = response.to_owned();
        let task = tokio::spawn(async move {
            loop {
                let (mut socket, _) = listener.accept().await.unwrap();
                count.fetch_add(1, Ordering::SeqCst);
                let mut bytes = [0; 4096];
                // Keep the socket open: a pooled client would send its next request here.
                while let Ok(read @ 1..) = socket.read(&mut bytes).await {
                    received
                        .lock()
                        .unwrap()
                        .push(String::from_utf8_lossy(&bytes[..read]).into_owned());
                    tokio::time::sleep(delay).await;
                    if socket.write_all(response.as_bytes()).await.is_err() {
                        break;
                    }
                }
            }
        });
        Server {
            addr,
            hits,
            requests,
            task,
        }
    }

    #[derive(Clone, Default)]
    struct Resolver {
        addresses: Vec<SocketAddr>,
        delay: Duration,
        fail: bool,
        calls: Arc<AtomicUsize>,
    }

    impl Resolve for Resolver {
        fn resolve(&self, _name: Name) -> Resolving {
            let this = self.clone();
            Box::pin(async move {
                this.calls.fetch_add(1, Ordering::SeqCst);
                tokio::time::sleep(this.delay).await;
                if this.fail {
                    return Err(io::Error::other("resolution failed").into());
                }
                Ok(Box::new(this.addresses.into_iter()) as Addrs)
            })
        }
    }

    fn local_prober() -> HttpProber {
        HttpProber::with_policy(|ip| ip.is_loopback(), Resolver::default())
    }

    fn assert_down(result: CheckResult, kind: ErrorKind) {
        assert_eq!(result.outcome, Outcome::Down(kind));
        assert_eq!(result.status_code, None);
        assert_eq!(result.latency_ms, None);
    }

    #[test]
    fn rejects_invalid_urls_without_echoing_them() {
        let prober = HttpProber::new().unwrap();
        let long = "a".repeat(2049);
        for (url, code) in [
            ("", "required"),
            ("   ", "required"),
            (long.as_str(), "too_long"),
            ("ftp://a.test", "invalid_format"),
            ("https://user:pw@a.test", "invalid_format"),
            ("https://user@a.test", "invalid_format"),
            ("https://:pw@a.test", "invalid_format"),
            ("bukan url", "invalid_format"),
            ("http://127.0.0.1", "invalid_format"),
            ("http://2130706433", "invalid_format"),
            ("http://0x7f.1", "invalid_format"),
            ("http://[::1]", "invalid_format"),
            ("http://[::ffff:10.0.0.1]", "invalid_format"),
            ("http://localhost", "invalid_format"),
            ("http://a.localhost", "invalid_format"),
            ("http://localhost.", "invalid_format"),
            ("http://A.LOCALHOST.", "invalid_format"),
            ("http://[fe80::1%25eth0]", "invalid_format"),
            ("http://[::ffff:8.8.8.8]", "invalid_format"),
            ("http://[::7f00:1]", "invalid_format"),
            ("http://169.254.169.254", "invalid_format"),
            ("https://a.test/\0secret", "invalid_format"),
        ] {
            let error = prober.check_url(url).unwrap_err();
            assert_eq!((error.field, error.code), ("url", code));
            if !url.trim().is_empty() {
                assert!(!error.message.contains(url));
            }
        }
    }

    #[test]
    fn normalizes_public_urls_and_discards_fragments() {
        let prober = HttpProber::new().unwrap();
        for (input, normalized) in [
            ("https://example.com", "https://example.com/"),
            (
                "http://example.com:8443/x?y=1",
                "http://example.com:8443/x?y=1",
            ),
            (
                "https://EXAMPLE.com/x?token=secret#part",
                "https://example.com/x?token=secret",
            ),
            ("http://8.8.8.8", "http://8.8.8.8/"),
            (
                "http://[2606:4700:4700::1111]",
                "http://[2606:4700:4700::1111]/",
            ),
        ] {
            assert_eq!(prober.check_url(input).unwrap(), normalized);
        }
        let limit = format!("https://example.test/{}", "a".repeat(2027));
        assert_eq!(limit.chars().count(), 2048);
        assert!(prober.check_url(&limit).is_ok());
    }

    #[test]
    fn normalized_urls_stay_within_the_length_limit() {
        let prober = HttpProber::new().unwrap();
        let input = format!("https://example.test/{}", "é".repeat(2027));
        assert_eq!(input.chars().count(), 2048);
        assert!(matches!(
            prober.check_url(&input),
            Err(FieldError {
                field: "url",
                code: "too_long",
                ..
            })
        ));
    }

    #[tokio::test]
    async fn status_expectations_latency_and_user_agent() {
        for (status, expected, outcome) in [
            (200, None, Outcome::Up),
            (399, None, Outcome::Up),
            (404, None, Outcome::Down(ErrorKind::Status)),
            (404, Some(404), Outcome::Up),
            (204, Some(200), Outcome::Down(ErrorKind::Status)),
        ] {
            let server = serve(
                &format!("HTTP/1.1 {status} Test\r\nContent-Length: 999\r\n\r\n"),
                Duration::ZERO,
            )
            .await;
            let result = local_prober()
                .probe(
                    &format!("http://{}/secret?token=secret", server.addr),
                    expected,
                )
                .await;
            assert_eq!(result.outcome, outcome);
            assert_eq!(result.status_code, Some(status));
            assert!(result.latency_ms.is_some_and(|ms| ms >= 0));
            let requests = server.requests.lock().unwrap();
            assert!(
                requests[0]
                    .to_ascii_lowercase()
                    .contains("\r\nuser-agent: keelwatch\r\n")
            );
        }
    }

    #[tokio::test]
    async fn redirects_do_not_contact_the_target() {
        let target = serve("HTTP/1.1 200 OK\r\n\r\n", Duration::ZERO).await;
        let source = serve(
            &format!(
                "HTTP/1.1 302 Found\r\nLocation: http://{}/\r\nContent-Length: 0\r\n\r\n",
                target.addr
            ),
            Duration::ZERO,
        )
        .await;
        let result = local_prober()
            .probe(&format!("http://{}", source.addr), None)
            .await;
        assert_eq!(result.outcome, Outcome::Up);
        assert_eq!(result.status_code, Some(302));
        assert_eq!(target.hits.load(Ordering::SeqCst), 0);
    }

    #[tokio::test]
    async fn timeout_covers_silent_servers_and_dns() {
        let server = serve("", Duration::from_secs(1)).await;
        assert_down(
            local_prober()
                .probe(&format!("http://{}", server.addr), None)
                .await,
            ErrorKind::Timeout,
        );
        let prober = HttpProber::with_policy(
            is_public,
            Resolver {
                delay: Duration::from_secs(1),
                ..Resolver::default()
            },
        );
        assert_down(
            prober.probe("http://monitor.test/", None).await,
            ErrorKind::Timeout,
        );
    }

    #[tokio::test]
    async fn timeout_is_shared_by_dns_and_headers() {
        let server = serve("HTTP/1.1 200 OK\r\n\r\n", Duration::from_millis(150)).await;
        let prober = HttpProber::with_policy(
            |ip| ip.is_loopback(),
            Resolver {
                addresses: vec![server.addr],
                delay: Duration::from_millis(100),
                ..Resolver::default()
            },
        );
        assert_down(
            prober
                .probe(&format!("http://monitor.test:{}", server.addr.port()), None)
                .await,
            ErrorKind::Timeout,
        );
    }

    #[tokio::test]
    async fn classifies_connect_tls_and_dns_failures() {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let closed = listener.local_addr().unwrap();
        drop(listener);
        assert_down(
            local_prober()
                .probe(&format!("http://{closed}"), None)
                .await,
            ErrorKind::Connect,
        );
        let server = serve("HTTP/1.1 200 OK\r\n\r\n", Duration::ZERO).await;
        assert_down(
            local_prober()
                .probe(&format!("https://{}", server.addr), None)
                .await,
            ErrorKind::Tls,
        );
        let prober = HttpProber::with_policy(
            is_public,
            Resolver {
                fail: true,
                ..Resolver::default()
            },
        );
        assert_down(
            prober.probe("http://monitor.test/", None).await,
            ErrorKind::Dns,
        );
    }

    #[tokio::test]
    async fn public_policy_blocks_literal_addresses_without_connecting() {
        let server = serve("HTTP/1.1 200 OK\r\n\r\n", Duration::ZERO).await;
        let prober = HttpProber::new().unwrap();
        for host in [
            "127.0.0.1",
            "2130706433",
            "0x7f.1",
            "[::1]",
            "[::ffff:127.0.0.1]",
            "localhost.",
        ] {
            assert_down(
                prober
                    .probe(&format!("http://{host}:{}", server.addr.port()), None)
                    .await,
                ErrorKind::BlockedAddress,
            );
        }
        assert_eq!(server.hits.load(Ordering::SeqCst), 0);
    }

    #[tokio::test]
    async fn private_dns_and_empty_answers_are_blocked() {
        let server = serve("HTTP/1.1 200 OK\r\n\r\n", Duration::ZERO).await;
        for addresses in [vec![server.addr], Vec::new()] {
            let prober = HttpProber::with_policy(
                is_public,
                Resolver {
                    addresses,
                    ..Resolver::default()
                },
            );
            assert_down(
                prober.probe("http://monitor.test/", None).await,
                ErrorKind::BlockedAddress,
            );
        }
        assert_eq!(server.hits.load(Ordering::SeqCst), 0);
    }

    #[tokio::test]
    async fn mixed_dns_never_falls_back_to_a_blocked_address() {
        let server = serve("HTTP/1.1 200 OK\r\n\r\n", Duration::ZERO).await;
        // Treat IPv6 loopback as public to exercise fallback without external traffic.
        let prober = HttpProber::with_policy(
            |ip| ip == "::1".parse::<IpAddr>().unwrap(),
            Resolver {
                addresses: vec![
                    SocketAddr::new("::1".parse().unwrap(), server.addr.port()),
                    server.addr,
                ],
                ..Resolver::default()
            },
        );
        assert_down(
            prober
                .probe(&format!("http://monitor.test:{}", server.addr.port()), None)
                .await,
            ErrorKind::Connect,
        );
        assert_eq!(server.hits.load(Ordering::SeqCst), 0);
    }

    #[tokio::test]
    async fn every_probe_resolves_again() {
        let server = serve(
            "HTTP/1.1 200 OK\r\nContent-Length: 0\r\n\r\n",
            Duration::ZERO,
        )
        .await;
        let resolver = Resolver {
            addresses: vec![server.addr],
            ..Resolver::default()
        };
        let calls = resolver.calls.clone();
        let prober = HttpProber::with_policy(|ip| ip.is_loopback(), resolver);
        for _ in 0..2 {
            assert_eq!(
                prober
                    .probe(&format!("http://monitor.test:{}", server.addr.port()), None)
                    .await
                    .outcome,
                Outcome::Up
            );
        }
        assert_eq!(calls.load(Ordering::SeqCst), 2);
    }
}
