use std::sync::Arc;

use uuid::Uuid;

use crate::shared::{FieldError, Page, PageRequest};

use super::{
    Check, Incident, Latency, Monitor, MonitorError, MonitorInput, MonitorQuery, MonitorRepository,
    MonitorUpdateInput, Prober, Uptime, ValidMonitor, ValidMonitorUpdate,
};

pub struct MonitorService {
    repository: Arc<dyn MonitorRepository>,
    prober: Arc<dyn Prober>,
}

impl MonitorService {
    pub fn new(repository: Arc<dyn MonitorRepository>, prober: Arc<dyn Prober>) -> Self {
        Self { repository, prober }
    }

    pub async fn create(&self, owner: Uuid, input: MonitorInput) -> Result<Monitor, MonitorError> {
        let url = self.prober.check_url(&input.url);
        let input = with_checked_url(input.validate(), url, ValidMonitor::set_url)?;
        self.repository.insert(owner, Uuid::now_v7(), &input).await
    }

    pub async fn get(&self, owner: Uuid, id: Uuid) -> Result<(Monitor, Uptime), MonitorError> {
        self.repository.find(owner, id).await
    }

    pub async fn list(
        &self,
        owner: Uuid,
        query: MonitorQuery,
    ) -> Result<Page<Monitor>, MonitorError> {
        self.repository.list(owner, query).await
    }

    pub async fn update(
        &self,
        owner: Uuid,
        id: Uuid,
        input: MonitorUpdateInput,
    ) -> Result<Monitor, MonitorError> {
        let url = self.prober.check_url(&input.url);
        let input = with_checked_url(input.validate(), url, ValidMonitorUpdate::set_url)?;
        self.repository.update(owner, id, &input).await
    }

    pub async fn delete(&self, owner: Uuid, id: Uuid) -> Result<(), MonitorError> {
        self.repository.delete(owner, id).await
    }

    pub async fn pause(&self, owner: Uuid, id: Uuid) -> Result<Monitor, MonitorError> {
        self.repository.pause(owner, id).await
    }

    pub async fn resume(&self, owner: Uuid, id: Uuid) -> Result<Monitor, MonitorError> {
        self.repository.resume(owner, id).await
    }

    pub async fn checks(
        &self,
        owner: Uuid,
        id: Uuid,
        page: PageRequest,
    ) -> Result<Page<Check>, MonitorError> {
        self.repository.checks(owner, id, page).await
    }

    pub async fn latency(&self, owner: Uuid, id: Uuid) -> Result<Latency, MonitorError> {
        self.repository.latency(owner, id).await
    }

    pub async fn incidents(
        &self,
        owner: Uuid,
        id: Uuid,
        page: PageRequest,
    ) -> Result<Page<Incident>, MonitorError> {
        self.repository.incidents(owner, id, page).await
    }
}

fn with_checked_url<T>(
    input: Result<T, Vec<FieldError>>,
    url: Result<String, FieldError>,
    set_url: impl FnOnce(&mut T, String),
) -> Result<T, MonitorError> {
    let mut input = match input {
        Ok(input) => input,
        Err(mut errors) => {
            if let Err(error) = url {
                errors.push(error);
            }
            return Err(MonitorError::Invalid(errors));
        }
    };
    match url {
        Ok(url) => {
            set_url(&mut input, url);
            Ok(input)
        }
        Err(error) => Err(MonitorError::Invalid(vec![error])),
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use async_trait::async_trait;
    use uuid::Uuid;

    use super::*;
    use crate::monitor::{CheckResult, ErrorKind, Outcome};

    struct RejectingProber;

    #[async_trait]
    impl Prober for RejectingProber {
        fn check_url(&self, _url: &str) -> Result<String, FieldError> {
            Err(FieldError::invalid_format(
                "url",
                "must be a public HTTP or HTTPS address",
            ))
        }

        async fn probe(&self, _url: &str, _expected_status: Option<u16>) -> CheckResult {
            CheckResult {
                outcome: Outcome::Down(ErrorKind::Connect),
                status_code: None,
                latency_ms: None,
            }
        }
    }

    struct NormalizingProber;

    #[async_trait]
    impl Prober for NormalizingProber {
        fn check_url(&self, _url: &str) -> Result<String, FieldError> {
            Ok("https://normalized.test/".to_owned())
        }

        async fn probe(&self, _url: &str, _expected_status: Option<u16>) -> CheckResult {
            CheckResult {
                outcome: Outcome::Up,
                status_code: Some(200),
                latency_ms: Some(1),
            }
        }
    }

    struct UnusedRepository;

    #[async_trait]
    impl MonitorRepository for UnusedRepository {
        async fn insert(
            &self,
            _owner: Uuid,
            _id: Uuid,
            _monitor: &ValidMonitor,
        ) -> Result<Monitor, MonitorError> {
            unreachable!()
        }

        async fn find(&self, _owner: Uuid, _id: Uuid) -> Result<(Monitor, Uptime), MonitorError> {
            unreachable!()
        }

        async fn list(
            &self,
            _owner: Uuid,
            _query: MonitorQuery,
        ) -> Result<Page<Monitor>, MonitorError> {
            unreachable!()
        }

        async fn update(
            &self,
            _owner: Uuid,
            _id: Uuid,
            _monitor: &ValidMonitorUpdate,
        ) -> Result<Monitor, MonitorError> {
            unreachable!()
        }

        async fn delete(&self, _owner: Uuid, _id: Uuid) -> Result<(), MonitorError> {
            unreachable!()
        }

        async fn pause(&self, _owner: Uuid, _id: Uuid) -> Result<Monitor, MonitorError> {
            unreachable!()
        }

        async fn resume(&self, _owner: Uuid, _id: Uuid) -> Result<Monitor, MonitorError> {
            unreachable!()
        }

        async fn checks(
            &self,
            _owner: Uuid,
            _id: Uuid,
            _page: PageRequest,
        ) -> Result<Page<Check>, MonitorError> {
            unreachable!()
        }

        async fn latency(&self, _owner: Uuid, _id: Uuid) -> Result<Latency, MonitorError> {
            unreachable!()
        }

        async fn incidents(
            &self,
            _owner: Uuid,
            _id: Uuid,
            _page: PageRequest,
        ) -> Result<Page<Incident>, MonitorError> {
            unreachable!()
        }
    }

    #[tokio::test]
    async fn prober_error_is_returned_with_other_field_errors() {
        let service = MonitorService::new(Arc::new(UnusedRepository), Arc::new(RejectingProber));
        let error = service
            .create(
                Uuid::nil(),
                MonitorInput {
                    machine_id: Uuid::nil(),
                    name: " ".to_owned(),
                    url: "not a url".to_owned(),
                    expected_status: Some(99),
                },
            )
            .await;
        let Err(error) = error else {
            panic!("expected input errors");
        };
        let MonitorError::Invalid(errors) = error else {
            panic!("expected input errors");
        };
        assert_eq!(
            errors
                .iter()
                .map(|error| (error.field, error.code))
                .collect::<Vec<_>>(),
            [
                ("name", "required"),
                ("expected_status", "out_of_range"),
                ("url", "invalid_format"),
            ]
        );
    }

    #[tokio::test]
    async fn create_stores_the_probers_normalized_url() {
        let repository = Arc::new(crate::monitor::fake::FakeMonitorRepository::new());
        let service = MonitorService::new(repository, Arc::new(NormalizingProber));
        let monitor = service
            .create(
                Uuid::nil(),
                MonitorInput {
                    machine_id: Uuid::now_v7(),
                    name: "monitor".to_owned(),
                    url: "https://EXAMPLE.test".to_owned(),
                    expected_status: None,
                },
            )
            .await
            .unwrap();
        assert_eq!(monitor.url, "https://normalized.test/");
    }
}
