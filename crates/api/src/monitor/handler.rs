use std::sync::Arc;

use authkit::Scope;
use axum::extract::State;
use axum::http::StatusCode;
use axum::response::Response;
use domain::monitor::MonitorService;
use domain::shared::PageRequest;
use uuid::Uuid;

use super::dto::{
    CheckResponse, CreateRequest, HistoryParams, IncidentResponse, LatencyResponse, ListParams,
    MonitorDetailResponse, MonitorResponse, UpdateRequest,
};
use crate::error::ApiError;
use crate::extract::{Json, Path, Query};
use crate::response::{paginated, success, success_empty};

type Service = State<Arc<MonitorService>>;

pub(super) async fn create(
    State(service): Service,
    scope: Scope,
    Json(request): Json<CreateRequest>,
) -> Result<Response, ApiError> {
    let input = request.try_into().map_err(ApiError::BadRequest)?;
    let monitor = service.create(scope.user_id, input).await?;
    Ok(success(StatusCode::CREATED, MonitorResponse::from(monitor)))
}

pub(super) async fn list(
    State(service): Service,
    scope: Scope,
    Query(params): Query<ListParams>,
) -> Result<Response, ApiError> {
    let query = params.try_into().map_err(ApiError::BadRequest)?;
    let page = service.list(scope.user_id, query).await?;
    Ok(paginated(page, MonitorResponse::from))
}

pub(super) async fn get(
    State(service): Service,
    scope: Scope,
    Path(id): Path<Uuid>,
) -> Result<Response, ApiError> {
    let (monitor, uptime) = service.get(scope.user_id, id).await?;
    Ok(success(
        StatusCode::OK,
        MonitorDetailResponse::new(monitor, uptime),
    ))
}

pub(super) async fn update(
    State(service): Service,
    scope: Scope,
    Path(id): Path<Uuid>,
    Json(request): Json<UpdateRequest>,
) -> Result<Response, ApiError> {
    let input = request.try_into().map_err(ApiError::BadRequest)?;
    let monitor = service.update(scope.user_id, id, input).await?;
    Ok(success(StatusCode::OK, MonitorResponse::from(monitor)))
}

pub(super) async fn delete(
    State(service): Service,
    scope: Scope,
    Path(id): Path<Uuid>,
) -> Result<Response, ApiError> {
    service.delete(scope.user_id, id).await?;
    Ok(success_empty())
}

pub(super) async fn pause(
    State(service): Service,
    scope: Scope,
    Path(id): Path<Uuid>,
) -> Result<Response, ApiError> {
    let monitor = service.pause(scope.user_id, id).await?;
    Ok(success(StatusCode::OK, MonitorResponse::from(monitor)))
}

pub(super) async fn resume(
    State(service): Service,
    scope: Scope,
    Path(id): Path<Uuid>,
) -> Result<Response, ApiError> {
    let monitor = service.resume(scope.user_id, id).await?;
    Ok(success(StatusCode::OK, MonitorResponse::from(monitor)))
}

pub(super) async fn checks(
    State(service): Service,
    scope: Scope,
    Path(id): Path<Uuid>,
    Query(params): Query<HistoryParams>,
) -> Result<Response, ApiError> {
    let page = PageRequest::try_from(params).map_err(ApiError::BadRequest)?;
    let page = service.checks(scope.user_id, id, page).await?;
    Ok(paginated(page, CheckResponse::from))
}

pub(super) async fn latency(
    State(service): Service,
    scope: Scope,
    Path(id): Path<Uuid>,
) -> Result<Response, ApiError> {
    let latency = service.latency(scope.user_id, id).await?;
    Ok(success(StatusCode::OK, LatencyResponse::from(latency)))
}

pub(super) async fn incidents(
    State(service): Service,
    scope: Scope,
    Path(id): Path<Uuid>,
    Query(params): Query<HistoryParams>,
) -> Result<Response, ApiError> {
    let page = PageRequest::try_from(params).map_err(ApiError::BadRequest)?;
    let page = service.incidents(scope.user_id, id, page).await?;
    Ok(paginated(page, IncidentResponse::from))
}
