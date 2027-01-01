use std::error::Error;
use std::time::{Duration, Instant};

use async_trait::async_trait;
use domain::monitor::{Connectivity, Prober};
use tokio::sync::Mutex;

use super::HttpProber;

pub struct HttpConnectivity {
    prober: HttpProber,
    urls: [String; 2],
    cached: Mutex<Option<(Instant, bool)>>,
}

impl HttpConnectivity {
    pub fn new(urls: [String; 2]) -> Result<Self, Box<dyn Error + Send + Sync>> {
        let prober = HttpProber::with_timeout(Duration::from_secs(5))?;
        let normalize = |url: &str| {
            prober.check_url(url).map_err(|_| {
                std::io::Error::new(
                    std::io::ErrorKind::InvalidInput,
                    "connectivity address must be a public HTTP or HTTPS URL without credentials",
                )
            })
        };
        let [first, second] = urls;
        let urls = [normalize(&first)?, normalize(&second)?];
        Ok(Self {
            prober,
            urls,
            cached: Mutex::new(None),
        })
    }
}

#[async_trait]
impl Connectivity for HttpConnectivity {
    async fn is_online(&self, probe_started: Instant) -> bool {
        let mut cached = self.cached.lock().await;
        if let Some((checked_at, online)) = *cached
            && checked_at.elapsed() < Duration::from_secs(10)
            && (!online || checked_at > probe_started)
        {
            return online;
        }
        let probe = |index: usize| async move {
            self.prober
                .probe(&self.urls[index], None)
                .await
                .status_code
                .map(|_| Instant::now())
        };
        let (first, second) = tokio::join!(probe(0), probe(1));
        let positive = first.max(second);
        let online = positive.is_some();
        *cached = Some((positive.unwrap_or_else(Instant::now), online));
        online
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};

    use reqwest::dns::{Name, Resolve, Resolving};
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpListener;
    use tokio::task::JoinHandle;

    use super::*;

    struct Server {
        url: String,
        hits: Arc<AtomicUsize>,
        task: JoinHandle<()>,
    }

    impl Drop for Server {
        fn drop(&mut self) {
            self.task.abort();
        }
    }

    async fn server(response: &'static str) -> Server {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        let hits = Arc::new(AtomicUsize::new(0));
        let count = hits.clone();
        let task = tokio::spawn(async move {
            loop {
                let (mut socket, _) = listener.accept().await.unwrap();
                count.fetch_add(1, Ordering::SeqCst);
                let mut bytes = [0; 4096];
                let _ = socket.read(&mut bytes).await;
                let _ = socket.write_all(response.as_bytes()).await;
            }
        });
        Server { url, hits, task }
    }

    struct UnusedResolver;

    impl Resolve for UnusedResolver {
        fn resolve(&self, _name: Name) -> Resolving {
            Box::pin(async {
                Err(std::io::Error::other("DNS must not run for IP literals").into())
            })
        }
    }

    fn connectivity(urls: [String; 2]) -> HttpConnectivity {
        HttpConnectivity {
            prober: HttpProber::with_policy(|ip| ip.is_loopback(), UnusedResolver),
            urls,
            cached: Mutex::new(None),
        }
    }

    #[tokio::test]
    async fn any_http_status_from_either_address_means_online() {
        let good = server("HTTP/1.1 503 Unavailable\r\nContent-Length: 0\r\n\r\n").await;
        let bad = server("invalid HTTP\r\n\r\n").await;
        for urls in [
            [good.url.clone(), bad.url.clone()],
            [bad.url.clone(), good.url.clone()],
        ] {
            assert!(connectivity(urls).is_online(Instant::now()).await);
        }
    }

    #[tokio::test]
    async fn concurrent_calls_share_a_cached_result_for_ten_seconds() {
        let first = server("HTTP/1.1 404 Missing\r\nContent-Length: 0\r\n\r\n").await;
        let second = server("HTTP/1.1 200 OK\r\nContent-Length: 0\r\n\r\n").await;
        let check = Arc::new(connectivity([first.url.clone(), second.url.clone()]));
        let started = Instant::now() - Duration::from_secs(11);
        let mut tasks = Vec::new();
        for _ in 0..50 {
            let check = check.clone();
            tasks.push(tokio::spawn(async move { check.is_online(started).await }));
        }
        for task in tasks {
            assert!(task.await.unwrap());
        }
        assert_eq!(first.hits.load(Ordering::SeqCst), 1);
        assert_eq!(second.hits.load(Ordering::SeqCst), 1);
        {
            let mut cached = check.cached.lock().await;
            cached.as_mut().unwrap().0 = Instant::now() - Duration::from_secs(9);
        }
        assert!(check.is_online(started).await);
        assert_eq!(first.hits.load(Ordering::SeqCst), 1);
        {
            let mut cached = check.cached.lock().await;
            cached.as_mut().unwrap().0 = Instant::now() - Duration::from_secs(10);
        }
        assert!(check.is_online(started).await);
        assert_eq!(first.hits.load(Ordering::SeqCst), 2);
        assert_eq!(second.hits.load(Ordering::SeqCst), 2);
    }

    #[tokio::test]
    async fn a_positive_measurement_must_follow_the_failing_probe_start() {
        let first = server("HTTP/1.1 200 OK\r\nContent-Length: 0\r\n\r\n").await;
        let second = server("HTTP/1.1 200 OK\r\nContent-Length: 0\r\n\r\n").await;
        let check = connectivity([first.url.clone(), second.url.clone()]);
        assert!(check.is_online(Instant::now()).await);
        let failing_probe_started = Instant::now();
        let (left, right) = tokio::join!(
            check.is_online(failing_probe_started),
            check.is_online(failing_probe_started)
        );
        assert!(left && right);
        assert_eq!(first.hits.load(Ordering::SeqCst), 2);
        assert_eq!(second.hits.load(Ordering::SeqCst), 2);
    }

    #[tokio::test]
    async fn failures_are_also_cached() {
        let first = server("invalid HTTP\r\n\r\n").await;
        let second = server("invalid HTTP\r\n\r\n").await;
        let check = connectivity([first.url.clone(), second.url.clone()]);
        assert!(!check.is_online(Instant::now()).await);
        assert!(!check.is_online(Instant::now()).await);
        assert_eq!(first.hits.load(Ordering::SeqCst), 1);
        assert_eq!(second.hits.load(Ordering::SeqCst), 1);
    }

    #[test]
    fn constructor_rejects_invalid_or_private_urls_without_exposing_them() {
        for invalid in [
            "http://127.0.0.1/secret",
            "https://user:secret@monitor.test",
            "ftp://monitor.test",
        ] {
            let error =
                HttpConnectivity::new([invalid.to_owned(), "https://example.test".to_owned()])
                    .err()
                    .unwrap();
            assert!(!error.to_string().contains(invalid));
        }
        assert!(
            HttpConnectivity::new([
                "https://first.test".to_owned(),
                "https://second.test".to_owned()
            ])
            .is_ok()
        );
    }
}
