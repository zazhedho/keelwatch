use std::sync::Arc;

use authkit::{Kit, signed_in};
use axum::Router;
use domain::machine::MachineService;
use domain::monitor::MonitorService;
use domain::settings::SettingsService;

mod error;
mod extract;
mod health;
mod machine;
mod middleware;
mod monitor;
mod reset_page;
mod response;
mod settings;

#[cfg(test)]
mod testing;

pub use axum::http::HeaderValue;
pub use health::Readiness;
pub use middleware::HttpOptions;

/// One field per module.
pub struct Services {
    pub machine: Arc<MachineService>,
    pub monitor: Arc<MonitorService>,
    pub settings: Arc<SettingsService>,
}

pub fn router(
    services: Services,
    kit: &Kit,
    options: &HttpOptions,
    readiness: Arc<dyn Readiness>,
) -> Router {
    let project_routes = Router::new()
        .nest("/machines", machine::routes(services.machine))
        .nest("/monitors", monitor::routes(services.monitor))
        .nest("/settings", settings::routes(services.settings))
        .route_layer(signed_in());
    let routes = Router::new()
        .nest("/api", kit.routes().merge(project_routes))
        .merge(health::routes(readiness))
        .merge(reset_page::routes());
    middleware::with_middleware(routes, kit.layer(), options)
}
