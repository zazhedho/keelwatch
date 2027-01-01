use std::time::Instant;

use async_trait::async_trait;

use crate::shared::FieldError;

use super::CheckResult;

#[async_trait]
pub trait Prober: Send + Sync {
    /// Returns the normalized URL.
    fn check_url(&self, url: &str) -> Result<String, FieldError>;
    async fn probe(&self, url: &str, expected_status: Option<u16>) -> CheckResult;
}

#[async_trait]
pub trait Connectivity: Send + Sync {
    async fn is_online(&self, probe_started: Instant) -> bool;
}
