use std::{net::IpAddr, time::Duration};

use lettre::{
    AsyncSmtpTransport, AsyncTransport, Tokio1Executor,
    message::{Mailbox, Message, SinglePart},
    transport::smtp::{Error as SmtpError, PoolConfig, authentication::Credentials},
};
use uuid::Uuid;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum SmtpTls {
    StartTls,
    Tls,
    None,
}

pub struct SmtpSettings {
    pub host: String,
    pub port: u16,
    pub username: Option<String>,
    pub password: Option<String>,
    pub from: String,
    pub tls: SmtpTls,
}

pub struct SmtpSender {
    transport: AsyncSmtpTransport<Tokio1Executor>,
    from: Mailbox,
    send_timeout: Duration,
}

#[derive(Debug, thiserror::Error)]
pub enum MailSetupError {
    #[error("SMTP configuration is invalid")]
    InvalidConfiguration,
    #[error("SMTP credentials require TLS")]
    CredentialsRequireTls,
}

#[derive(Debug, thiserror::Error)]
pub enum MailSendError {
    #[error("recipient address is invalid")]
    InvalidRecipient,
    #[error("mail subject is invalid")]
    InvalidSubject,
    #[error("mail message could not be built")]
    MessageBuild,
    #[error("SMTP request timed out")]
    Timeout,
    #[error("SMTP TLS failed")]
    Tls,
    #[error("SMTP authentication failed")]
    Authentication,
    #[error("SMTP rejected the message")]
    Rejected,
    #[error("SMTP connection failed")]
    Connection,
}

impl SmtpSender {
    pub fn new(settings: SmtpSettings) -> Result<Self, MailSetupError> {
        Self::new_with_timeout(settings, Duration::from_secs(30))
    }

    fn new_with_timeout(
        settings: SmtpSettings,
        send_timeout: Duration,
    ) -> Result<Self, MailSetupError> {
        let SmtpSettings {
            host,
            port,
            username,
            password,
            from,
            tls,
        } = settings;
        let from = from
            .parse::<Mailbox>()
            .map_err(|_| MailSetupError::InvalidConfiguration)?;
        if host.trim().is_empty() || port == 0 {
            return Err(MailSetupError::InvalidConfiguration);
        }
        if matches!(tls, SmtpTls::None) && !is_loopback(&host) {
            tracing::warn!("SMTP is configured without TLS");
        }
        let credentials = match (username, password) {
            (Some(username), Some(password)) => {
                if matches!(tls, SmtpTls::None) && !is_loopback(&host) {
                    return Err(MailSetupError::CredentialsRequireTls);
                }
                Some(Credentials::new(username, password))
            }
            (None, None) => None,
            _ => return Err(MailSetupError::InvalidConfiguration),
        };
        let builder = match tls {
            SmtpTls::StartTls => AsyncSmtpTransport::<Tokio1Executor>::starttls_relay(&host),
            SmtpTls::Tls => AsyncSmtpTransport::<Tokio1Executor>::relay(&host),
            SmtpTls::None => Ok(AsyncSmtpTransport::<Tokio1Executor>::builder_dangerous(
                host,
            )),
        }
        .map_err(|_| MailSetupError::InvalidConfiguration)?
        .port(port)
        .timeout(Some(Duration::from_secs(10)));
        let builder = match credentials {
            Some(credentials) => builder.credentials(credentials),
            None => builder,
        };
        let builder = builder
            // Canceled exchanges may be recycled as healthy, so keep no idle connections.
            .pool_config(PoolConfig::new().max_size(0));
        Ok(Self {
            transport: builder.build(),
            from,
            send_timeout,
        })
    }

    pub async fn send(&self, to: &str, subject: &str, text: String) -> Result<(), MailSendError> {
        if subject.chars().any(char::is_control) {
            return Err(MailSendError::InvalidSubject);
        }
        let to = to
            .parse::<Mailbox>()
            .map_err(|_| MailSendError::InvalidRecipient)?;
        let message = Message::builder()
            .message_id(Some(format!("<{}@keelwatch.invalid>", Uuid::new_v4())))
            .from(self.from.clone())
            .to(to)
            .subject(subject)
            .singlepart(SinglePart::plain(text))
            .map_err(|_| MailSendError::MessageBuild)?;
        tokio::time::timeout(self.send_timeout, self.transport.send(message))
            .await
            .map_err(|_| MailSendError::Timeout)?
            .map_err(smtp_error)?;
        Ok(())
    }
}

fn is_loopback(host: &str) -> bool {
    host.eq_ignore_ascii_case("localhost")
        || host
            .parse::<IpAddr>()
            .is_ok_and(|address| address.is_loopback())
}

fn smtp_error(error: SmtpError) -> MailSendError {
    let status = error.status().map(u16::from);
    if error.is_timeout() {
        MailSendError::Timeout
    } else if error.is_tls() {
        MailSendError::Tls
    } else if matches!(status, Some(454 | 530 | 534 | 535 | 538)) {
        MailSendError::Authentication
    } else if status != Some(421) && (error.is_transient() || error.is_permanent()) {
        MailSendError::Rejected
    } else {
        MailSendError::Connection
    }
}

#[cfg(test)]
mod tests {
    use std::{
        io::{self, BufRead, BufReader, Read, Write},
        net::{SocketAddr, TcpListener},
        thread,
        time::Duration,
    };

    use super::{SmtpSender, SmtpSettings, SmtpTls};

    fn settings(host: String, port: u16, tls: SmtpTls) -> SmtpSettings {
        SmtpSettings {
            host,
            port,
            username: None,
            password: None,
            from: "Keelwatch <no-reply@example.test>".to_owned(),
            tls,
        }
    }

    fn server(
        starttls: bool,
        reject_recipient: bool,
    ) -> io::Result<(SocketAddr, thread::JoinHandle<io::Result<String>>)> {
        let listener = TcpListener::bind("127.0.0.1:0")?;
        let address = listener.local_addr()?;
        let handle = thread::spawn(move || {
            let (mut stream, _) = listener.accept()?;
            stream.set_read_timeout(Some(Duration::from_secs(2)))?;
            stream.write_all(b"220 local test server\r\n")?;
            let mut reader = BufReader::new(stream.try_clone()?);
            let mut transcript = String::new();
            let mut in_data = false;

            loop {
                let mut line = String::new();
                if reader.read_line(&mut line)? == 0 {
                    break;
                }
                transcript.push_str(&line);
                if in_data {
                    if line == ".\r\n" {
                        stream.write_all(b"250 queued\r\n")?;
                        break;
                    }
                    continue;
                }
                if line.starts_with("EHLO ") {
                    let response = if starttls {
                        b"250-local test\r\n250 STARTTLS\r\n".as_slice()
                    } else {
                        b"250 local test\r\n".as_slice()
                    };
                    stream.write_all(response)?;
                } else if line.starts_with("MAIL FROM:") {
                    stream.write_all(b"250 accepted\r\n")?;
                } else if line.starts_with("RCPT TO:") {
                    if reject_recipient {
                        stream.write_all(b"550 rejected-secret-answer\r\n")?;
                        break;
                    }
                    stream.write_all(b"250 accepted\r\n")?;
                } else if line == "DATA\r\n" {
                    stream.write_all(b"354 send message\r\n")?;
                    in_data = true;
                } else if line == "STARTTLS\r\n" {
                    stream.write_all(b"454 TLS unavailable\r\n")?;
                    break;
                } else if line == "QUIT\r\n" {
                    stream.write_all(b"221 bye\r\n")?;
                    break;
                } else {
                    stream.write_all(b"500 unexpected command\r\n")?;
                    break;
                }
            }
            Ok(transcript)
        });
        Ok((address, handle))
    }

    fn connection_timeout_server() -> io::Result<(SocketAddr, thread::JoinHandle<io::Result<bool>>)>
    {
        let listener = TcpListener::bind("127.0.0.1:0")?;
        let address = listener.local_addr()?;
        let handle = thread::spawn(move || {
            let (mut stream, _) = listener.accept()?;
            stream.set_read_timeout(Some(Duration::from_secs(2)))?;
            stream.write_all(b"220 local test server\r\n")?;
            let mut reader = BufReader::new(stream.try_clone()?);
            let mut line = String::new();
            reader.read_line(&mut line)?;
            stream.write_all(b"250 local test\r\n")?;
            line.clear();
            reader.read_line(&mut line)?;
            line.clear();
            reader.read_line(&mut line)?;
            if line != "QUIT\r\n" {
                return Ok(false);
            }
            stream.write_all(b"221 bye\r\n")?;
            loop {
                line.clear();
                if reader.read_line(&mut line)? == 0 {
                    break;
                }
            }

            let (mut second, _) = listener.accept()?;
            let mut byte = [0; 1];
            let _ = second.read(&mut byte)?;
            Ok(true)
        });
        Ok((address, handle))
    }

    fn transcript(handle: thread::JoinHandle<io::Result<String>>) -> io::Result<String> {
        match handle.join() {
            Ok(result) => result,
            Err(_) => Err(io::Error::other("SMTP test server panicked")),
        }
    }

    #[tokio::test]
    async fn sends_plain_text_to_a_local_smtp_server() -> Result<(), Box<dyn std::error::Error>> {
        let (address, server) = server(false, false)?;
        let sender = SmtpSender::new(settings(
            address.ip().to_string(),
            address.port(),
            SmtpTls::None,
        ))?;
        sender
            .send(
                "person@example.test",
                "Test subject",
                "Halo, Zaïra — pulih!".to_owned(),
            )
            .await?;
        let message = transcript(server)?;

        assert!(message.contains("Test subject"));
        assert!(message.contains("Content-Type: text/plain; charset=utf-8"));
        assert!(message.contains("Za=C3=AFra"));
        assert!(message.contains("=E2=80=94"));
        Ok(())
    }

    #[tokio::test]
    async fn a_timed_out_smtp_exchange_uses_a_new_connection_next_time()
    -> Result<(), Box<dyn std::error::Error>> {
        let (address, server) = connection_timeout_server()?;
        let sender = SmtpSender::new_with_timeout(
            settings(address.ip().to_string(), address.port(), SmtpTls::None),
            Duration::from_millis(100),
        )?;
        let first = sender
            .send("person@example.test", "First", "body".to_owned())
            .await;
        tokio::time::sleep(Duration::from_millis(50)).await;
        let second = sender
            .send("person@example.test", "Second", "body".to_owned())
            .await;
        let second_connection = match server.join() {
            Ok(result) => result?,
            Err(_) => return Err(io::Error::other("SMTP test server panicked").into()),
        };

        assert!(matches!(first, Err(super::MailSendError::Timeout)));
        assert!(matches!(second, Err(super::MailSendError::Timeout)));
        assert!(
            second_connection,
            "the next send reused an interrupted connection"
        );
        Ok(())
    }

    #[tokio::test]
    async fn starttls_failure_does_not_send_credentials_or_message_data()
    -> Result<(), Box<dyn std::error::Error>> {
        let (address, server) = server(false, false)?;
        let mut settings = settings(address.ip().to_string(), address.port(), SmtpTls::StartTls);
        settings.username = Some("smtp-user-secret".to_owned());
        settings.password = Some("smtp-password-secret".to_owned());
        let sender = SmtpSender::new(settings)?;
        let error = match sender
            .send(
                "recipient-secret@example.test",
                "Subject secret",
                "Body secret".to_owned(),
            )
            .await
        {
            Ok(()) => return Err(io::Error::other("missing STARTTLS was accepted").into()),
            Err(error) => error,
        };
        let transcript = transcript(server)?;

        for secret in [
            "smtp-user-secret",
            "smtp-password-secret",
            "recipient-secret@example.test",
            "Body secret",
            "454 TLS unavailable",
        ] {
            assert!(!transcript.contains(secret));
            assert!(!format!("{error:?}").contains(secret));
            assert!(!error.to_string().contains(secret));
        }
        Ok(())
    }

    #[tokio::test]
    async fn smtp_service_unavailable_counts_as_a_connection_failure() -> io::Result<()> {
        let listener = TcpListener::bind("127.0.0.1:0")?;
        let address = listener.local_addr()?;
        let handle = thread::spawn(move || {
            let (mut stream, _) = listener.accept()?;
            stream.write_all(b"421 service unavailable\r\n")
        });
        let sender = SmtpSender::new(settings(
            address.ip().to_string(),
            address.port(),
            SmtpTls::None,
        ))
        .unwrap();
        let result = sender
            .send("person@example.test", "subject", "body".to_owned())
            .await;
        handle.join().unwrap()?;
        assert!(
            matches!(result, Err(super::MailSendError::Connection)),
            "{result:?}"
        );
        Ok(())
    }

    #[tokio::test]
    async fn smtp_rejection_does_not_expose_the_recipient_or_server_answer()
    -> Result<(), Box<dyn std::error::Error>> {
        let (address, server) = server(false, true)?;
        let sender = SmtpSender::new(settings(
            address.ip().to_string(),
            address.port(),
            SmtpTls::None,
        ))?;
        let error = match sender
            .send(
                "recipient-secret@example.test",
                "Subject",
                "Body secret".to_owned(),
            )
            .await
        {
            Ok(()) => return Err(io::Error::other("SMTP rejection was accepted").into()),
            Err(error) => error,
        };
        let _ = transcript(server)?;
        for secret in [
            "recipient-secret@example.test",
            "Body secret",
            "rejected-secret-answer",
        ] {
            assert!(!format!("{error:?}").contains(secret));
            assert!(!error.to_string().contains(secret));
        }
        Ok(())
    }

    #[test]
    fn smtp_settings_reject_invalid_addresses_and_unpaired_credentials() {
        let mut invalid_from = settings("localhost".to_owned(), 25, SmtpTls::None);
        invalid_from.from = "bad-from-secret".to_owned();
        let error = SmtpSender::new(invalid_from).err().unwrap();
        assert!(!format!("{error:?}").contains("bad-from-secret"));
        assert!(!error.to_string().contains("bad-from-secret"));

        let mut unpaired = settings("localhost".to_owned(), 25, SmtpTls::None);
        unpaired.username = Some("username-secret".to_owned());
        let error = SmtpSender::new(unpaired).err().unwrap();
        assert!(!format!("{error:?}").contains("username-secret"));
        assert!(!error.to_string().contains("username-secret"));
    }

    #[test]
    fn credentials_require_tls_on_non_loopback_hosts() {
        let mut settings = settings("smtp.example.test".to_owned(), 25, SmtpTls::None);
        settings.username = Some("username-secret".to_owned());
        settings.password = Some("password-secret".to_owned());
        let error = SmtpSender::new(settings).err().unwrap();
        assert!(!format!("{error:?}").contains("password-secret"));
        assert!(!error.to_string().contains("password-secret"));
    }

    #[tokio::test]
    async fn loopback_hosts_allow_credentials_without_tls() {
        let mut settings = settings("127.0.0.1".to_owned(), 25, SmtpTls::None);
        settings.username = Some("username-secret".to_owned());
        settings.password = Some("password-secret".to_owned());
        assert!(SmtpSender::new(settings).is_ok());
    }
}
