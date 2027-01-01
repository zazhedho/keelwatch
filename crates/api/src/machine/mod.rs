use std::sync::Arc;

use axum::Router;
use axum::routing::{delete, get, post, put};
use domain::machine::MachineService;

mod dto;
mod error;
mod handler;

pub(crate) fn routes(service: Arc<MachineService>) -> Router {
    Router::new()
        .route("/", get(handler::list).merge(post(handler::create)))
        .route(
            "/{id}",
            get(handler::get)
                .merge(put(handler::update))
                .merge(delete(handler::delete)),
        )
        .with_state(service)
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use axum::Router;
    use domain::machine::{MachineService, fake::FakeMachineRepository};
    use serde_json::{Value, json};
    use time::OffsetDateTime;
    use time::format_description::well_known::Rfc3339;

    use crate::testing::{Reply, assert_error, get, request, router, send, services};

    const MACHINES: &str = "/api/machines";
    const MISSING: &str = "/api/machines/0b8f6c1e-4f0a-4c63-9d3c-0c5a2f1f7a11";
    const INPUT: &str = r#"{"name":"Machine","note":""}"#;

    fn app_with(repository: FakeMachineRepository) -> Router {
        let mut services = services();
        services.machine = Arc::new(MachineService::new(Arc::new(repository)));
        router(services)
    }

    fn app() -> Router {
        app_with(FakeMachineRepository::new())
    }

    async fn create(app: &Router, name: &str) -> Reply {
        let body = json!({"name": name, "note": ""}).to_string();
        send(app, request("POST", MACHINES, &body)).await
    }

    async fn create_uri(app: &Router, name: &str) -> String {
        let reply = create(app, name).await;
        assert_eq!(reply.status, 201);
        format!("{MACHINES}/{}", reply.body["data"]["id"].as_str().unwrap())
    }

    fn field_codes(body: &Value) -> Vec<(&str, &str)> {
        body["error"]
            .as_array()
            .unwrap()
            .iter()
            .map(|error| {
                (
                    error["field"].as_str().unwrap(),
                    error["code"].as_str().unwrap(),
                )
            })
            .collect()
    }

    #[tokio::test]
    async fn create_returns_the_machine() {
        let reply = send(
            &app(),
            request("POST", MACHINES, r#"{"name":"  Machine  ","note":""}"#),
        )
        .await;
        assert_eq!(reply.status, 201);
        let data = &reply.body["data"];
        assert_eq!(
            (&data["name"], &data["note"]),
            (&json!("Machine"), &json!(""))
        );
        assert_eq!(
            (
                &data["monitors"]["up"],
                &data["monitors"]["down"],
                &data["monitors"]["pending"],
                &data["monitors"]["paused"]
            ),
            (&json!(0), &json!(0), &json!(0), &json!(0))
        );
        for field in ["created_at", "updated_at"] {
            let value = data[field].as_str().unwrap();
            assert!(OffsetDateTime::parse(value, &Rfc3339).is_ok(), "{value}");
        }
        assert_eq!(data.as_object().unwrap().len(), 6);
    }

    #[tokio::test]
    async fn missing_and_null_fields_are_required() {
        let app = app();
        for body in ["{}", r#"{"name":null,"note":null}"#] {
            let reply = send(&app, request("POST", MACHINES, body)).await;
            assert_error(&reply, 400, "Invalid request", "required");
            assert_eq!(
                field_codes(&reply.body),
                [("name", "required"), ("note", "required")]
            );
        }
    }

    #[tokio::test]
    async fn invalid_fields_are_reported() {
        for (body, field, code) in [
            (json!({"name": " ", "note": ""}), "name", "required"),
            (
                json!({"name": "x".repeat(81), "note": ""}),
                "name",
                "too_long",
            ),
            (
                json!({"name": "x\0y", "note": ""}),
                "name",
                "invalid_format",
            ),
            (
                json!({"name": "Machine", "note": "x".repeat(501)}),
                "note",
                "too_long",
            ),
            (
                json!({"name": "Machine", "note": "x\0y"}),
                "note",
                "invalid_format",
            ),
        ] {
            let reply = send(&app(), request("POST", MACHINES, &body.to_string())).await;
            assert_error(&reply, 400, "Invalid request", code);
            assert_eq!(field_codes(&reply.body), [(field, code)]);
        }
    }

    #[tokio::test]
    async fn get_update_and_delete_hide_missing_machines() {
        let app = app();
        for request in [
            get(MISSING),
            request("PUT", MISSING, INPUT),
            request("DELETE", MISSING, ""),
        ] {
            let reply = send(&app, request).await;
            assert_error(&reply, 404, "Resource not found", "not_found");
            assert_eq!(reply.body["error"][0]["message"], "Machine not found");
        }
    }

    #[tokio::test]
    async fn list_is_alphabetical_and_paged() {
        let app = app();
        create(&app, "B").await;
        create(&app, "A").await;
        let reply = send(&app, get("/api/machines?limit=1&page=2")).await;
        assert_eq!(reply.body["total_data"], 2);
        assert_eq!(reply.body["data"][0]["name"], "B");
    }

    #[tokio::test]
    async fn the_machine_limit_is_a_conflict_without_a_field() {
        let app = app();
        for index in 0..20 {
            assert_eq!(create(&app, &format!("Machine {index}")).await.status, 201);
        }
        let reply = create(&app, "Over limit").await;
        assert_eq!(reply.status, 409);
        assert_eq!(reply.body["error"][0]["code"], "limit_reached");
        assert_eq!(
            reply.body["error"][0]["message"],
            "You can have at most 20 servers"
        );
        assert!(reply.body["error"][0].get("field").is_none());
    }

    #[tokio::test]
    async fn repository_failures_are_internal_errors() {
        let app = app_with(FakeMachineRepository::failing());
        let reply = send(&app, get(MACHINES)).await;
        assert_error(&reply, 500, "Something went wrong", "internal_server_error");
        assert!(!reply.body.to_string().contains("fake failure"));
    }

    #[tokio::test]
    async fn update_replaces_machine_fields() {
        let app = app();
        let uri = create_uri(&app, "before").await;
        let reply = send(
            &app,
            request("PUT", &uri, r#"{"name":"after","note":"updated"}"#),
        )
        .await;
        assert_eq!(reply.status, 200);
        assert_eq!(
            (&reply.body["data"]["name"], &reply.body["data"]["note"]),
            (&json!("after"), &json!("updated"))
        );
    }

    #[tokio::test]
    async fn delete_removes_a_machine() {
        let app = app();
        let uri = create_uri(&app, "machine").await;
        assert_eq!(send(&app, request("DELETE", &uri, "")).await.status, 200);
        let reply = send(&app, get(&uri)).await;
        assert_eq!(reply.status, 404);
    }
}
