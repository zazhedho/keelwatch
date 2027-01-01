use std::sync::Arc;

use authkit::Scope;
use axum::extract::State;
use axum::http::StatusCode;
use axum::response::Response;
use domain::machine::MachineService;
use domain::shared::PageRequest;
use uuid::Uuid;

use super::dto::{ListParams, MachineRequest, MachineResponse};
use crate::error::ApiError;
use crate::extract::{Json, Path, Query};
use crate::response::{paginated, success, success_empty};

type Service = State<Arc<MachineService>>;

pub(super) async fn create(
    State(service): Service,
    scope: Scope,
    Json(request): Json<MachineRequest>,
) -> Result<Response, ApiError> {
    let input = request.try_into().map_err(ApiError::BadRequest)?;
    let machine = service.create(scope.user_id, input).await?;
    Ok(success(StatusCode::CREATED, MachineResponse::from(machine)))
}

pub(super) async fn list(
    State(service): Service,
    scope: Scope,
    Query(params): Query<ListParams>,
) -> Result<Response, ApiError> {
    let page = PageRequest::try_from(params).map_err(ApiError::BadRequest)?;
    let page = service.list(scope.user_id, page).await?;
    Ok(paginated(page, MachineResponse::from))
}

pub(super) async fn get(
    State(service): Service,
    scope: Scope,
    Path(id): Path<Uuid>,
) -> Result<Response, ApiError> {
    let machine = service.get(scope.user_id, id).await?;
    Ok(success(StatusCode::OK, MachineResponse::from(machine)))
}

pub(super) async fn update(
    State(service): Service,
    scope: Scope,
    Path(id): Path<Uuid>,
    Json(request): Json<MachineRequest>,
) -> Result<Response, ApiError> {
    let input = request.try_into().map_err(ApiError::BadRequest)?;
    let machine = service.update(scope.user_id, id, input).await?;
    Ok(success(StatusCode::OK, MachineResponse::from(machine)))
}

pub(super) async fn delete(
    State(service): Service,
    scope: Scope,
    Path(id): Path<Uuid>,
) -> Result<Response, ApiError> {
    service.delete(scope.user_id, id).await?;
    Ok(success_empty())
}
