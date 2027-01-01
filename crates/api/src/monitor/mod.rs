use std::sync::Arc;

use axum::Router;
use axum::routing::{delete, get, post, put};
use domain::monitor::MonitorService;

mod dto;
mod error;
mod handler;

pub(crate) fn routes(service: Arc<MonitorService>) -> Router {
    Router::new()
        .route("/", get(handler::list).merge(post(handler::create)))
        .route(
            "/{id}",
            get(handler::get)
                .merge(put(handler::update))
                .merge(delete(handler::delete)),
        )
        .route("/{id}/pause", post(handler::pause))
        .route("/{id}/resume", post(handler::resume))
        .route("/{id}/checks", get(handler::checks))
        .route("/{id}/latency", get(handler::latency))
        .route("/{id}/incidents", get(handler::incidents))
        .with_state(service)
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use axum::Router;
    use domain::monitor::{
        MonitorService,
        fake::{FakeMonitorRepository, FakeProber},
    };
    use serde_json::{Value, json};

    use crate::testing::{Reply, assert_error, get, request, router, send, services};

    const MONITORS: &str = "/api/monitors";
    const MISSING: &str = "/api/monitors/0b8f6c1e-4f0a-4c63-9d3c-0c5a2f1f7a11";

    fn app_with(repository: FakeMonitorRepository) -> Router {
        let mut services = services();
        services.monitor = Arc::new(MonitorService::new(
            Arc::new(repository),
            Arc::new(FakeProber),
        ));
        router(services)
    }

    fn app() -> Router {
        app_with(FakeMonitorRepository::new())
    }

    async fn create(app: &Router, machine_id: &str, name: &str, url: &str) -> Reply {
        let body = json!({
            "machine_id": machine_id,
            "name": name,
            "url": url,
            "expected_status": null
        })
        .to_string();
        send(app, request("POST", MONITORS, &body)).await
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
    async fn monitor_history_is_present_in_list_and_detail_before_first_check() {
        let app = app();
        let machine = "0b8f6c1e-4f0a-4c63-9d3c-0c5a2f1f7a11";
        let created = create(&app, machine, "API", "https://example.test/").await;
        let id = created.body["data"]["id"].as_str().unwrap();
        let detail = send(&app, get(&format!("{MONITORS}/{id}"))).await;
        let list = send(&app, get(MONITORS)).await;
        for monitor in [
            &created.body["data"],
            &detail.body["data"],
            &list.body["data"][0],
        ] {
            assert_eq!(monitor["history"], json!(vec!["none"; 24]));
            assert_eq!(monitor.get("down_error_kind"), Some(&Value::Null));
            assert_eq!(monitor.get("down_status_code"), Some(&Value::Null));
        }
    }

    #[tokio::test]
    async fn latency_returns_96_ordered_points_for_the_owner() {
        let app = app();
        let machine = "0b8f6c1e-4f0a-4c63-9d3c-0c5a2f1f7a11";
        let created = create(&app, machine, "API", "https://example.test/").await;
        let id = created.body["data"]["id"].as_str().unwrap();
        let latency = send(&app, get(&format!("{MONITORS}/{id}/latency"))).await;
        assert_eq!(latency.status, 200);
        let data = &latency.body["data"];
        let points = data["points"].as_array().unwrap();
        assert_eq!(points.len(), 96);
        let parse = |value: &Value| {
            time::OffsetDateTime::parse(
                value.as_str().unwrap(),
                &time::format_description::well_known::Rfc3339,
            )
            .unwrap()
        };
        let observed_at = parse(&data["observed_at"]);
        for (point, minutes_before) in points.iter().zip((1..=96).rev().map(|bin| bin * 15)) {
            assert_eq!(
                parse(&point["started_at"]),
                observed_at - time::Duration::minutes(minutes_before)
            );
            assert_eq!(point.get("latency_ms"), Some(&Value::Null));
            assert_eq!(point["down"], false);
        }
        let missing = send(&app, get(&format!("{MISSING}/latency"))).await;
        assert_error(&missing, 404, "Resource not found", "not_found");
    }

    #[tokio::test]
    async fn create_returns_monitor_data() {
        let machine_id = "0b8f6c1e-4f0a-4c63-9d3c-0c5a2f1f7a11";
        let reply = create(&app(), machine_id, "  API  ", "https://example.test/").await;
        assert_eq!(reply.status, 201);
        let data = &reply.body["data"];
        assert_eq!(data["machine_id"], machine_id);
        assert_eq!(data["name"], "API");
        assert_eq!(data["url"], "https://example.test/");
        assert_eq!(data["state"], "pending");
        assert_eq!(data["paused"], false);
        assert_eq!(data["uptime_24h"], Value::Null);
    }

    #[tokio::test]
    async fn validation_reports_prober_and_field_errors_together() {
        let reply = send(
            &app(),
            request(
                "POST",
                MONITORS,
                r#"{"machine_id":"0b8f6c1e-4f0a-4c63-9d3c-0c5a2f1f7a11","name":" ","url":"not a url","expected_status":99}"#,
            ),
        )
        .await;
        assert_error(&reply, 400, "Invalid request", "required");
        assert_eq!(
            field_codes(&reply.body),
            [
                ("name", "required"),
                ("expected_status", "out_of_range"),
                ("url", "invalid_format"),
            ]
        );
        assert!(!reply.body.to_string().contains("not a url"));
    }

    #[tokio::test]
    async fn missing_create_fields_are_all_reported() {
        let reply = send(&app(), request("POST", MONITORS, "{}")).await;
        assert_error(&reply, 400, "Invalid request", "required");
        assert_eq!(
            field_codes(&reply.body),
            [
                ("machine_id", "required"),
                ("name", "required"),
                ("url", "required"),
            ]
        );
    }

    #[tokio::test]
    async fn list_filters_by_machine_and_rejects_unknown_state() {
        let app = app();
        let first = "0b8f6c1e-4f0a-4c63-9d3c-0c5a2f1f7a11";
        let second = "0b8f6c1e-4f0a-4c63-9d3c-0c5a2f1f7a12";
        assert_eq!(
            create(&app, first, "First", "https://first.test/")
                .await
                .status,
            201
        );
        assert_eq!(
            create(&app, second, "Second", "https://second.test/")
                .await
                .status,
            201
        );
        let filtered = send(
            &app,
            get(&format!("{MONITORS}?machine_id={first}&state=pending")),
        )
        .await;
        assert_eq!(filtered.status, 200);
        assert_eq!(filtered.body["total_data"], 1);
        assert_eq!(filtered.body["data"][0]["machine_id"], first);
        let unknown = send(&app, get(&format!("{MONITORS}?state=waiting"))).await;
        assert_error(&unknown, 400, "Invalid request", "invalid_format");
        assert_eq!(field_codes(&unknown.body), [("state", "invalid_format")]);
    }

    #[tokio::test]
    async fn detail_update_pause_resume_and_history_routes_work() {
        let app = app();
        let machine_id = "0b8f6c1e-4f0a-4c63-9d3c-0c5a2f1f7a11";
        let created = create(&app, machine_id, "Monitor", "https://example.test/").await;
        let id = created.body["data"]["id"].as_str().unwrap();
        let uri = format!("{MONITORS}/{id}");

        let detail = send(&app, get(&uri)).await;
        assert_eq!(detail.status, 200);
        let observed_at = detail.body["data"]["observed_at"]
            .as_str()
            .expect("a detail response must include the server observation time");
        assert!(
            time::OffsetDateTime::parse(
                observed_at,
                &time::format_description::well_known::Rfc3339
            )
            .is_ok()
        );
        assert_eq!(
            detail.body["data"]["uptime"],
            json!({"day": null, "week": null, "month": null})
        );

        let updated = send(
            &app,
            request(
                "PUT",
                &uri,
                r#"{"name":"Changed","url":"https://changed.test/","expected_status":204}"#,
            ),
        )
        .await;
        assert_eq!(updated.status, 200);
        assert_eq!(updated.body["data"]["machine_id"], machine_id);
        assert_eq!(updated.body["data"]["name"], "Changed");
        assert_eq!(updated.body["data"]["expected_status"], 204);

        let paused = send(&app, request("POST", &format!("{uri}/pause"), "")).await;
        assert_eq!(paused.status, 200);
        assert_eq!(paused.body["data"]["paused"], true);
        let resumed = send(&app, request("POST", &format!("{uri}/resume"), "")).await;
        assert_eq!(resumed.status, 200);
        assert_eq!(resumed.body["data"]["paused"], false);

        for path in [format!("{uri}/checks"), format!("{uri}/incidents")] {
            let reply = send(&app, get(&path)).await;
            assert_eq!(reply.status, 200);
            assert_eq!(reply.body["total_data"], 0);
            assert_eq!(reply.body["data"], json!([]));
        }

        assert_eq!(send(&app, request("DELETE", &uri, "")).await.status, 200);
        let missing = send(&app, get(&uri)).await;
        assert_error(&missing, 404, "Resource not found", "not_found");
    }

    #[tokio::test]
    async fn missing_monitor_is_hidden_and_limit_is_a_conflict() {
        let app = app();
        for request in [
            get(MISSING),
            request(
                "PUT",
                MISSING,
                r#"{"name":"Monitor","url":"https://example.test/"}"#,
            ),
            request("DELETE", MISSING, ""),
            request("POST", &format!("{MISSING}/pause"), ""),
            request("POST", &format!("{MISSING}/resume"), ""),
            get(&format!("{MISSING}/checks")),
            get(&format!("{MISSING}/incidents")),
        ] {
            let reply = send(&app, request).await;
            assert_error(&reply, 404, "Resource not found", "not_found");
            assert_eq!(reply.body["error"][0]["message"], "Monitor not found");
        }

        for index in 0..50 {
            assert_eq!(
                create(
                    &app,
                    "0b8f6c1e-4f0a-4c63-9d3c-0c5a2f1f7a11",
                    &format!("Monitor {index}"),
                    "https://example.test/",
                )
                .await
                .status,
                201
            );
        }
        let limited = create(
            &app,
            "0b8f6c1e-4f0a-4c63-9d3c-0c5a2f1f7a11",
            "Over limit",
            "https://example.test/",
        )
        .await;
        assert_eq!(limited.status, 409);
        assert_eq!(limited.body["error"][0]["code"], "limit_reached");
        assert_eq!(
            limited.body["error"][0]["message"],
            "You can have at most 50 monitors"
        );
    }

    #[tokio::test]
    async fn repository_errors_are_internal() {
        let app = app_with(FakeMonitorRepository::failing());
        let reply = send(&app, get(MONITORS)).await;
        assert_error(&reply, 500, "Something went wrong", "internal_server_error");
        assert!(!reply.body.to_string().contains("fake failure"));
    }
}
