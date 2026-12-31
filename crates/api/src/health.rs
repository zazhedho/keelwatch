use std::sync::Arc;

use async_trait::async_trait;
use axum::extract::State;
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use axum::{Json, Router};
use serde::Serialize;

pub(crate) const HEALTHCHECK: &str = "/healthcheck";
pub(crate) const READYZ: &str = "/readyz";
pub(crate) const WORKERZ: &str = "/workerz";

#[async_trait]
pub trait Readiness: Send + Sync {
    async fn is_ready(&self) -> bool;
    async fn worker_is_alive(&self) -> bool;
}

#[derive(Serialize)]
struct Health {
    message: &'static str,
}

#[derive(Serialize)]
struct Ready {
    status: &'static str,
}

pub(crate) fn routes(readiness: Arc<dyn Readiness>) -> Router {
    Router::new()
        .route(HEALTHCHECK, get(healthcheck))
        .route(READYZ, get(readyz))
        .route(WORKERZ, get(workerz))
        .with_state(readiness)
}

async fn healthcheck() -> Json<Health> {
    Json(Health { message: "OK!!" })
}

async fn readyz(State(readiness): State<Arc<dyn Readiness>>) -> Response {
    status_response(readiness.is_ready().await)
}

async fn workerz(State(readiness): State<Arc<dyn Readiness>>) -> Response {
    status_response(readiness.worker_is_alive().await)
}

fn status_response(available: bool) -> Response {
    let (code, status) = if available {
        (StatusCode::OK, "ok")
    } else {
        (StatusCode::SERVICE_UNAVAILABLE, "unavailable")
    };
    (code, Json(Ready { status })).into_response()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{get, send};
    use serde_json::json;

    struct Fixed(bool);

    #[async_trait]
    impl Readiness for Fixed {
        async fn is_ready(&self) -> bool {
            self.0
        }

        async fn worker_is_alive(&self) -> bool {
            self.0
        }
    }

    #[tokio::test]
    async fn healthcheck_does_not_ask_for_readiness() {
        let reply = send(&routes(Arc::new(Fixed(false))), get("/healthcheck")).await;
        assert_eq!(
            (reply.status.as_u16(), reply.body),
            (200, json!({"message": "OK!!"}))
        );
    }

    #[tokio::test]
    async fn readyz_follows_readiness() {
        let ready = send(&routes(Arc::new(Fixed(true))), get("/readyz")).await;
        assert_eq!(
            (ready.status.as_u16(), ready.body),
            (200, json!({"status": "ok"}))
        );
        let not_ready = send(&routes(Arc::new(Fixed(false))), get("/readyz")).await;
        assert_eq!(
            (not_ready.status.as_u16(), not_ready.body),
            (503, json!({"status": "unavailable"}))
        );
    }

    #[tokio::test]
    async fn workerz_follows_worker_liveness() {
        let alive = send(&routes(Arc::new(Fixed(true))), get("/workerz")).await;
        assert_eq!(
            (alive.status.as_u16(), alive.body),
            (200, json!({"status": "ok"}))
        );
        let down = send(&routes(Arc::new(Fixed(false))), get("/workerz")).await;
        assert_eq!(
            (down.status.as_u16(), down.body),
            (503, json!({"status": "unavailable"}))
        );
    }
}
