use std::sync::Arc;
use std::time::Duration;

use async_trait::async_trait;
use authkit::{MailError, Mailer};
use infra::mail::SmtpSender;

pub struct KeelwatchMailer(pub Arc<SmtpSender>);

#[async_trait]
impl Mailer for KeelwatchMailer {
    async fn send_otp(&self, _to: &str, _code: &str, _ttl: Duration) -> Result<(), MailError> {
        Err(MailError::new("OTP registration is disabled"))
    }

    async fn send_password_reset(
        &self,
        to: &str,
        link: &str,
        ttl: Duration,
    ) -> Result<(), MailError> {
        let minutes = (ttl.as_secs() / 60).max(1);
        let text = format!(
            "Atur password akun Keelwatch kamu melalui tautan ini:\n{link}\n\nTautan ini berlaku selama {minutes} menit.\n\nAbaikan email ini jika kamu tidak merasa memintanya.\n"
        );
        self.0
            .send(to, "Atur password akun Keelwatch kamu", text)
            .await
            .map_err(|_| MailError::new("password reset email could not be sent"))
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;
    use std::time::Duration;

    use authkit::Mailer;
    use infra::mail::{SmtpSender, SmtpSettings, SmtpTls};

    use super::KeelwatchMailer;

    #[tokio::test]
    async fn otp_sending_returns_a_fixed_error() {
        let mailer = KeelwatchMailer(Arc::new(
            SmtpSender::new(SmtpSettings {
                host: "127.0.0.1".to_owned(),
                port: 11026,
                username: None,
                password: None,
                from: "Keelwatch <no-reply@example.test>".to_owned(),
                tls: SmtpTls::None,
            })
            .unwrap(),
        ));
        let error = mailer
            .send_otp("person@example.test", "000000", Duration::from_secs(60))
            .await
            .unwrap_err();
        assert_eq!(
            error.to_string(),
            "mail operation failed: OTP registration is disabled"
        );
    }
}
