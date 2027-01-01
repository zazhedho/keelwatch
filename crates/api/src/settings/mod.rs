use std::sync::Arc;

use axum::{Router, routing::get};
use domain::settings::SettingsService;

mod dto;
mod error;
mod handler;

pub(crate) fn routes(service: Arc<SettingsService>) -> Router {
    Router::new()
        .route("/", get(handler::get).put(handler::set))
        .with_state(service)
}

#[cfg(test)]
mod tests {
    use axum::http::StatusCode;

    use crate::testing::{assert_error, get, request, router, router_as, send, services};

    #[tokio::test]
    async fn language_settings_default_to_english_and_belong_to_the_caller() {
        use authkit::Scope;
        use serde_json::json;

        let services = services();
        let first_scope = Scope::for_test(&[]);
        let mut second_scope = Scope::for_test(&[]);
        second_scope.user_id = uuid::Uuid::new_v4();
        let second_services = crate::Services {
            machine: services.machine.clone(),
            monitor: services.monitor.clone(),
            settings: services.settings.clone(),
        };
        let first = router_as(services, Some(first_scope));
        let second = router_as(second_services, Some(second_scope));
        let path = "/api/settings";

        let default = send(&first, get(path)).await;
        assert_eq!(default.status, StatusCode::OK);
        assert_eq!(default.body["data"], json!({"language": "en"}));

        let update = send(&first, request("PUT", path, r#"{"language":"id"}"#)).await;
        assert_eq!(update.status, StatusCode::OK);
        assert_eq!(update.body["data"], json!({"language": "id"}));
        assert_eq!(
            send(&first, get(path)).await.body["data"],
            update.body["data"]
        );
        assert_eq!(
            send(&second, get(path)).await.body["data"],
            default.body["data"]
        );
    }

    #[tokio::test]
    async fn both_methods_require_sign_in() {
        let app = router_as(services(), None);
        let path = "/api/settings";
        for request in [get(path), request("PUT", path, r#"{"language":"id"}"#)] {
            assert_eq!(send(&app, request).await.status, StatusCode::UNAUTHORIZED);
        }
    }

    #[tokio::test]
    async fn language_must_be_present_and_exact() {
        let app = router(services());
        for (body, code) in [
            ("{}", "required"),
            (r#"{"language":"fr"}"#, "invalid_format"),
            (r#"{"language":"ID"}"#, "invalid_format"),
            (r#"{"language":" id "}"#, "invalid_format"),
            (r#"{"language":null}"#, "invalid_format"),
            (r#"{"language":1}"#, "invalid_format"),
            (r#"{"language":[]}"#, "invalid_format"),
        ] {
            let reply = send(&app, request("PUT", "/api/settings", body)).await;
            assert_error(&reply, 400, "Invalid request", code);
            assert_eq!(reply.body["error"][0]["field"], "language");
        }
    }
}
