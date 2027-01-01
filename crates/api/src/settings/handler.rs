use std::sync::Arc;

use authkit::Scope;
use axum::extract::State;
use axum::http::StatusCode;
use axum::response::Response;
use domain::settings::SettingsService;

use super::dto::{SettingsRequest, SettingsResponse};
use crate::error::ApiError;
use crate::extract::Json;
use crate::response::success;

type Service = State<Arc<SettingsService>>;

pub(super) async fn get(State(service): Service, scope: Scope) -> Result<Response, ApiError> {
    let language = service.get(scope.user_id).await?.as_str();
    Ok(success(StatusCode::OK, SettingsResponse { language }))
}

pub(super) async fn set(
    State(service): Service,
    scope: Scope,
    Json(request): Json<SettingsRequest>,
) -> Result<Response, ApiError> {
    let language = request
        .try_into()
        .map_err(|error| ApiError::BadRequest(vec![error]))?;
    let language = service.set(scope.user_id, language).await?.as_str();
    Ok(success(StatusCode::OK, SettingsResponse { language }))
}
