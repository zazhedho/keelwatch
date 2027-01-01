use std::sync::Arc;
use std::time::Duration;

use async_trait::async_trait;
use authkit::{Kit, Scope};
use axum::Router;
use axum::body::{Body, to_bytes};
use axum::http::{HeaderMap, Request, StatusCode};
use domain::machine::{MachineService, fake::FakeMachineRepository};
use domain::monitor::{
    MonitorService,
    fake::{FakeMonitorRepository, FakeProber},
};
use domain::settings::{SettingsService, fake::FakeSettingsRepository};
use serde_json::Value;
use tower::ServiceExt;

use crate::{HttpOptions, Readiness, Services};

pub(crate) struct Reply {
    pub(crate) status: StatusCode,
    pub(crate) headers: HeaderMap,
    pub(crate) body: Value,
    pub(crate) raw_body: String,
}

pub(crate) fn options() -> HttpOptions {
    HttpOptions {
        request_timeout: Duration::from_secs(5),
        max_body_bytes: 1024,
        cors_allowed_origins: Vec::new(),
    }
}

pub(crate) struct Ready;

#[async_trait]
impl Readiness for Ready {
    async fn is_ready(&self) -> bool {
        true
    }

    async fn worker_is_alive(&self) -> bool {
        true
    }
}

/// Every module on an empty fake. A module's tests replace their own field, so they never name another module.
pub(crate) fn services() -> Services {
    Services {
        machine: Arc::new(MachineService::new(Arc::new(FakeMachineRepository::new()))),
        monitor: Arc::new(MonitorService::new(
            Arc::new(FakeMonitorRepository::new()),
            Arc::new(FakeProber),
        )),
        settings: Arc::new(SettingsService::new(Arc::new(
            FakeSettingsRepository::default(),
        ))),
    }
}

pub(crate) fn router(services: Services) -> Router {
    router_as(services, Some(Scope::for_test(&[])))
}

pub(crate) fn router_as(services: Services, scope: Option<Scope>) -> Router {
    let kit = Kit::for_test(scope);
    crate::router(services, &kit, &options(), Arc::new(Ready), None)
}

pub(crate) async fn send(router: &Router, request: Request<Body>) -> Reply {
    let response = router.clone().oneshot(request).await.unwrap();
    let (parts, body) = response.into_parts();
    let bytes = to_bytes(body, usize::MAX).await.unwrap();
    let raw_body = String::from_utf8_lossy(&bytes).into_owned();
    Reply {
        status: parts.status,
        headers: parts.headers,
        body: serde_json::from_str(&raw_body).unwrap_or(Value::Null),
        raw_body,
    }
}

pub(crate) fn get(uri: &str) -> Request<Body> {
    request("GET", uri, "")
}

pub(crate) fn request(method: &str, uri: &str, json: &str) -> Request<Body> {
    Request::builder()
        .method(method)
        .uri(uri)
        .header("content-type", "application/json")
        .body(Body::from(json.to_owned()))
        .unwrap()
}

/// Checks everything that error responses have in common.
pub(crate) fn assert_error(reply: &Reply, status: u16, message: &str, code: &str) {
    assert_eq!(reply.status, status);
    assert_eq!(reply.body["code"], status);
    assert_eq!(reply.body["status"], false);
    assert_eq!(reply.body["message"], message);
    assert_eq!(reply.body["error"][0]["code"], code);
    assert!(reply.body.get("data").is_none());
    let request_id = reply.headers["x-request-id"].to_str().unwrap();
    assert_eq!(reply.body["log_id"], request_id);
}

#[cfg(test)]
mod tests {
    use axum::http::StatusCode;

    use super::{get, router_as, send, services};

    #[tokio::test]
    async fn health_routes_are_public_and_project_routes_require_sign_in() {
        let app = router_as(services(), None);
        assert_eq!(send(&app, get("/healthcheck")).await.status, StatusCode::OK);
        assert_eq!(send(&app, get("/readyz")).await.status, StatusCode::OK);
        assert_eq!(send(&app, get("/workerz")).await.status, StatusCode::OK);
        assert_eq!(
            send(&app, get("/api/machines")).await.status,
            StatusCode::UNAUTHORIZED
        );
    }

    #[tokio::test]
    async fn password_reset_page_assets_are_public_and_protected_from_caching_and_referrers() {
        use super::request;

        const CSP: &str = "default-src 'none'; script-src 'self'; style-src 'self'; connect-src 'self'; base-uri 'none'; form-action 'none'; frame-ancestors 'none'";
        const ENCODED_TOKEN: &str = "privacy-marker%3Cprobe%3E";
        const DECODED_TOKEN: &str = "privacy-marker<probe>";
        let app = router_as(services(), None);
        for (path, content_type) in [
            ("/reset-password", "text/html; charset=utf-8"),
            ("/reset-password/page.css", "text/css; charset=utf-8"),
            ("/reset-password/page.js", "text/javascript; charset=utf-8"),
        ] {
            let request_path = format!("{path}?token={ENCODED_TOKEN}");
            let reply = send(&app, get(&request_path)).await;
            assert_eq!(reply.status, StatusCode::OK);
            assert_eq!(reply.headers["content-type"], content_type);
            assert_eq!(reply.headers["cache-control"], "no-store");
            assert_eq!(reply.headers["referrer-policy"], "no-referrer");
            assert_eq!(reply.headers["x-content-type-options"], "nosniff");
            assert_eq!(reply.headers["content-security-policy"], CSP);
            assert!(!reply.raw_body.contains(ENCODED_TOKEN));
            assert!(!reply.raw_body.contains(DECODED_TOKEN));

            let head = send(&app, request("HEAD", &request_path, "")).await;
            assert_eq!(head.status, StatusCode::OK);
            assert_eq!(head.headers["content-type"], content_type);
            assert_eq!(head.headers["cache-control"], "no-store");
            assert_eq!(head.headers["referrer-policy"], "no-referrer");
            assert_eq!(head.headers["x-content-type-options"], "nosniff");
            assert_eq!(head.headers["content-security-policy"], CSP);

            let api_path = path.split('?').next().unwrap();
            assert_eq!(
                send(&app, get(&format!("/api{api_path}"))).await.status,
                StatusCode::NOT_FOUND
            );
        }
    }

    #[tokio::test]
    async fn reset_page_defaults_to_english_and_offers_indonesian() {
        let app = router_as(services(), None);
        let reply = send(&app, get("/reset-password")).await;
        assert!(reply.raw_body.contains(r#"<html lang="en">"#));
        assert!(
            reply
                .raw_body
                .contains("<title>Reset password — Keelwatch</title>")
        );
        assert!(
            reply
                .raw_body
                .contains(r#"<option lang="en" value="en">English</option>"#)
        );
        assert!(
            reply
                .raw_body
                .contains(r#"<option lang="id" value="id">Indonesia</option>"#)
        );
    }

    #[tokio::test]
    async fn reset_page_scrubs_the_token_before_loading_styles() {
        let app = router_as(services(), None);
        let reply = send(&app, get("/reset-password")).await;
        assert!(
            reply
                .raw_body
                .contains("<script src=\"/reset-password/page.js\"></script>")
        );
        assert!(!reply.raw_body.contains("page.css"));
        assert!(reply.raw_body.contains("id=\"state-message\" class=\"notice\" role=\"status\" aria-live=\"polite\" tabindex=\"-1\""));

        let script = send(&app, get("/reset-password/page.js")).await;
        assert!(
            script
                .raw_body
                .contains("Password saved. You can sign in now.")
        );
        assert!(
            script
                .raw_body
                .contains("Password berhasil disimpan. Silakan masuk.")
        );
        assert!(script.raw_body.contains("href = \"/\""));
        assert!(script.raw_body.contains("textContent = text.signIn"));
        assert!(!script.raw_body.contains("Open the Keelwatch app"));
        assert!(!script.raw_body.contains("Buka aplikasi Keelwatch"));
        let scrub = script.raw_body.find("window.history.replaceState").unwrap();
        let stylesheet = script
            .raw_body
            .find("document.head.append(stylesheet)")
            .unwrap();
        assert!(scrub < stylesheet);
    }
}
