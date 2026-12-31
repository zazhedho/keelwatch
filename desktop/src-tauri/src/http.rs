use std::fmt;
use std::time::Duration;

use percent_encoding::percent_decode_str;
use reqwest::{Client as HttpClient, Method, StatusCode};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use url::Url;

const RESPONSE_LIMIT: usize = 2 * 1024 * 1024;

#[derive(Deserialize, PartialEq, Serialize)]
pub(crate) struct ApiFieldError {
    pub(crate) field: Option<String>,
    pub(crate) code: String,
    pub(crate) message: String,
}

#[derive(PartialEq, Serialize)]
#[serde(tag = "kind")]
pub(crate) enum AppError {
    Offline,
    SignedOut,
    Api {
        status: u16,
        errors: Vec<ApiFieldError>,
    },
    Internal,
}

impl fmt::Debug for AppError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Offline => formatter.write_str("Offline"),
            Self::SignedOut => formatter.write_str("SignedOut"),
            Self::Api { status, .. } => formatter
                .debug_struct("Api")
                .field("status", status)
                .finish(),
            Self::Internal => formatter.write_str("Internal"),
        }
    }
}

impl AppError {
    pub(crate) fn unauthorized(&self) -> bool {
        matches!(self, Self::Api { status: 401, .. })
    }
}

#[derive(Deserialize)]
struct ErrorEnvelope {
    code: u16,
    status: bool,
    #[serde(default, rename = "error")]
    errors: Vec<ApiFieldError>,
}

pub(crate) struct Http {
    client: HttpClient,
    base: Url,
}

impl Http {
    pub(crate) fn new(base: Url) -> Result<Self, AppError> {
        let builder = HttpClient::builder()
            .connect_timeout(Duration::from_secs(10))
            .timeout(Duration::from_secs(30))
            .redirect(reqwest::redirect::Policy::none())
            .retry(reqwest::retry::never());
        #[cfg(test)]
        let builder = builder.no_proxy();
        let client = builder.build().map_err(|_| AppError::Internal)?;
        Ok(Self { client, base })
    }

    pub(crate) fn endpoint(&self, path: &str) -> Result<Url, AppError> {
        self.base.join(path).map_err(|_| AppError::Internal)
    }

    pub(crate) fn api_endpoint(&self, method: &Method, path: &str) -> Result<Url, AppError> {
        let raw = path.split_once('?').map_or(path, |(raw, _)| raw);
        if !matches!(
            *method,
            Method::GET | Method::POST | Method::PUT | Method::DELETE
        ) || !raw.starts_with("/api/")
            || path.contains(['#', '\\'])
            || path.chars().any(|c| c.is_control() || c.is_whitespace())
        {
            return Err(AppError::Internal);
        }
        let decoded = percent_decode_str(raw)
            .decode_utf8()
            .map_err(|_| AppError::Internal)?;
        if decoded.contains("//")
            || decoded.matches('/').count() != raw.matches('/').count()
            || decoded.contains(['%', '\\', '?', '#', ';'])
            || decoded.chars().any(|c| c.is_control() || c.is_whitespace())
            || decoded.split('/').any(|part| matches!(part, "." | ".."))
        {
            return Err(AppError::Internal);
        }
        let lower = decoded.to_ascii_lowercase();
        if let Some(auth) = lower.strip_prefix("/api/auth/")
            && matches!(
                auth.split('/').next(),
                Some("login" | "refresh" | "logout" | "password" | "register")
            )
        {
            return Err(AppError::Internal);
        }
        let url = self.endpoint(path)?;
        if !url.path().starts_with("/api/") || self.base.origin() != url.origin() {
            return Err(AppError::Internal);
        }
        Ok(url)
    }

    pub(crate) async fn send<T: Serialize + Sync>(
        &self,
        method: Method,
        url: Url,
        access: Option<&str>,
        body: Option<&T>,
        secrets: &[&str],
    ) -> Result<Value, AppError> {
        let mut request = self.client.request(method, url);
        if let Some(access) = access {
            request = request.bearer_auth(access);
        }
        if let Some(body) = body {
            request = request.json(body);
        }
        let mut response = request.send().await.map_err(|error| {
            if error.is_builder() {
                AppError::Internal
            } else {
                AppError::Offline
            }
        })?;
        let status = response.status();
        if status == StatusCode::SERVICE_UNAVAILABLE {
            return Err(AppError::Offline);
        }
        if response
            .content_length()
            .is_some_and(|length| length > RESPONSE_LIMIT as u64)
        {
            return Err(limit_error(status));
        }
        let mut bytes = Vec::new();
        while let Some(chunk) = response.chunk().await.map_err(|_| AppError::Offline)? {
            if chunk.len() > RESPONSE_LIMIT - bytes.len() {
                return Err(limit_error(status));
            }
            bytes.extend_from_slice(&chunk);
        }
        if status.is_success() {
            return serde_json::from_slice(&bytes).map_err(|_| AppError::Internal);
        }
        let mut envelope: ErrorEnvelope =
            serde_json::from_slice(&bytes).map_err(|_| AppError::Offline)?;
        if envelope.status || envelope.code != status.as_u16() {
            return Err(AppError::Offline);
        }
        for error in &mut envelope.errors {
            let sensitive = |value: &str| {
                value.contains('@')
                    || value.contains("://")
                    || access
                        .into_iter()
                        .chain(secrets.iter().copied())
                        .any(|secret| {
                            value == secret || (secret.len() >= 8 && value.contains(secret))
                        })
            };
            if error.field.as_deref().is_some_and(sensitive) {
                error.field = None;
            }
            if sensitive(&error.code) {
                error.code = "api_error".to_owned();
            }
            if sensitive(&error.message) {
                error.message = "Permintaan gagal.".to_owned();
            }
        }
        Err(AppError::Api {
            status: status.as_u16(),
            errors: envelope.errors,
        })
    }
}

fn limit_error(status: StatusCode) -> AppError {
    if status.is_success() {
        AppError::Internal
    } else {
        AppError::Offline
    }
}
