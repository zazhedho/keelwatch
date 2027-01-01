use std::{future::Future, sync::Arc, time::Duration};

use reqwest::Method;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use tokio::sync::Mutex;
use url::Url;

use crate::{
    http::{ApiFieldError, AppError, Http},
    password,
    vault::{Vault, VaultError},
};

const LOGIN: &str = "/api/auth/login";
const REFRESH: &str = "/api/auth/refresh";
const LOGOUT: &str = "/api/auth/logout";
const PASSWORD_CHANGE: &str = "/api/auth/password";
const FORGOT: &str = "/api/auth/password/forgot";
const USER_ROLE: &str = "00000000-0000-0000-0000-000000000003";

#[derive(Debug, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum SessionState {
    SignedIn,
    SignedOut,
}

#[derive(Deserialize)]
struct TokenReply {
    data: Tokens,
}

#[derive(Deserialize)]
struct Tokens {
    access_token: String,
    refresh_token: String,
}

#[derive(Default)]
struct Session {
    generation: u64,
    signed_out: bool,
    access: Option<Arc<str>>,
    pending_refresh: Option<String>,
}

#[derive(Clone)]
struct Authorization {
    generation: u64,
    access: Arc<str>,
}

impl Session {
    fn authorization(&self) -> Result<Authorization, AppError> {
        if self.signed_out {
            return Err(AppError::SignedOut);
        }
        Ok(Authorization {
            generation: self.generation,
            access: self.access.clone().ok_or(AppError::Internal)?,
        })
    }
}

#[derive(Serialize)]
struct Login<'a> {
    email: &'a str,
    password: &'a str,
}

#[derive(Serialize)]
struct PasswordChange<'a> {
    current_password: &'a str,
    new_password: &'a str,
}

#[derive(Serialize)]
struct Refresh<'a> {
    refresh_token: &'a str,
}

#[derive(Serialize)]
struct Forgot<'a> {
    email: &'a str,
}

#[derive(Serialize)]
struct NewUser<'a> {
    name: &'a str,
    email: &'a str,
    password: &'a str,
    role_id: &'static str,
}

#[derive(Clone)]
pub(crate) struct Client(Arc<Inner>);

struct Inner {
    http: Http,
    session: Mutex<Session>,
    vault: Arc<dyn Vault>,
}

impl Client {
    pub(crate) fn new(base: Url, vault: Arc<dyn Vault>) -> Result<Self, AppError> {
        Ok(Self(Arc::new(Inner {
            http: Http::new(base)?,
            session: Mutex::default(),
            vault,
        })))
    }

    pub(crate) async fn session_state(&self) -> Result<SessionState, AppError> {
        match self.0.authorization().await {
            Ok(_) | Err(AppError::Offline) => Ok(SessionState::SignedIn),
            Err(AppError::SignedOut) => Ok(SessionState::SignedOut),
            Err(error) => Err(error),
        }
    }

    pub(crate) async fn login(&self, email: String, password: String) -> Result<(), AppError> {
        let inner = self.0.clone();
        detached(async move {
            let mut session = inner.session.lock().await;
            let body = Login {
                email: &email,
                password: &password,
            };
            let value = inner
                .http
                .send(
                    Method::POST,
                    inner.http.endpoint(LOGIN)?,
                    None,
                    Some(&body),
                    &[&password],
                )
                .await?;
            let tokens = decode_tokens(value)?;
            inner.save_refresh(tokens.refresh_token).await?;
            *session = Session {
                generation: session.generation.wrapping_add(1),
                access: Some(tokens.access_token.into()),
                ..Session::default()
            };
            Ok(())
        })
        .await
    }

    pub(crate) async fn logout(&self) -> Result<(), AppError> {
        let inner = self.0.clone();
        detached(async move {
            let (access, refresh, cleared) = {
                let mut session = inner.session.lock().await;
                let access = session.access.take();
                let refresh = match session.pending_refresh.take() {
                    None if !session.signed_out => {
                        inner.vault(|vault| vault.load()).await.unwrap_or_default()
                    }
                    pending => pending,
                };
                let cleared = inner.clear(&mut session).await;
                (access, refresh, cleared)
            };
            let _ = tokio::time::timeout(
                Duration::from_secs(5),
                inner.revoke(access.as_deref(), refresh.as_deref()),
            )
            .await;
            cleared
        })
        .await
    }

    pub(crate) async fn change_password(
        &self,
        current_password: String,
        new_password: String,
    ) -> Result<(), AppError> {
        let inner = self.0.clone();
        detached(async move {
            let mut session = inner.session.lock().await;
            let auth = inner.ensure_access(&mut session).await?;
            let body = PasswordChange {
                current_password: &current_password,
                new_password: &new_password,
            };
            let send = |Authorization { access, .. }: Authorization| {
                let inner = &inner;
                let body = &body;
                let secrets = [body.current_password, body.new_password];
                async move {
                    inner
                        .http
                        .send(
                            Method::PUT,
                            inner.http.endpoint(PASSWORD_CHANGE)?,
                            Some(&access),
                            Some(body),
                            &secrets,
                        )
                        .await
                }
            };
            let mut result = send(auth).await;
            if result.as_ref().is_err_and(|error| error.unauthorized()) {
                inner.rotate(&mut session).await?;
                result = send(session.authorization()?).await;
            }
            inner.install(&mut session, decode_tokens(result?)?).await
        })
        .await
    }

    pub(crate) async fn forgot_password(&self, email: String) -> Result<(), AppError> {
        let body = Forgot { email: &email };
        self.0
            .http
            .send(
                Method::POST,
                self.0.http.endpoint(FORGOT)?,
                None,
                Some(&body),
                &[],
            )
            .await?;
        Ok(())
    }

    pub(crate) async fn invite_user(&self, name: String, email: String) -> Result<(), AppError> {
        let url = self.0.http.endpoint("/api/users")?;
        for attempt in 0..=5 {
            let password = password::generate(&name, &email)?;
            let body = NewUser {
                name: &name,
                email: &email,
                password: &password,
                role_id: USER_ROLE,
            };
            match self
                .0
                .authenticated(Method::POST, url.clone(), Some(&body), &[&password])
                .await
            {
                Ok(_) => break,
                Err(AppError::Api { errors, .. })
                    if attempt < 5 && errors.iter().any(|error| error.code == "weak_password") => {}
                Err(error) => return Err(error),
            }
        }
        self.forgot_password(email)
            .await
            .map_err(|_| AppError::Api {
                status: 502,
                errors: vec![ApiFieldError {
                    field: None,
                    code: "invite_mail_failed".to_owned(),
                    message: "Akun sudah dibuat. Permintaan email undangan gagal.".to_owned(),
                }],
            })
    }

    pub(crate) async fn api_request(
        &self,
        method: Method,
        path: String,
        body: Option<Value>,
    ) -> Result<Value, AppError> {
        let url = self.0.http.api_endpoint(&method, &path)?;
        let value = self
            .0
            .authenticated(method, url, body.as_ref(), &[])
            .await?;
        if contains_credentials(&value) {
            return Err(AppError::Internal);
        }
        Ok(value)
    }
}

impl Inner {
    async fn vault<T: Send + 'static>(
        &self,
        operation: impl FnOnce(&dyn Vault) -> Result<T, VaultError> + Send + 'static,
    ) -> Result<T, AppError> {
        let vault = self.vault.clone();
        tokio::task::spawn_blocking(move || operation(vault.as_ref()))
            .await
            .map_err(|_| AppError::Internal)?
            .map_err(|_| AppError::Internal)
    }

    async fn install(&self, session: &mut Session, tokens: Tokens) -> Result<(), AppError> {
        let saved = self.save_refresh(tokens.refresh_token.clone()).await;
        session.signed_out = false;
        session.access = Some(tokens.access_token.into());
        session.pending_refresh = if saved.is_err() {
            Some(tokens.refresh_token)
        } else {
            None
        };
        saved
    }

    async fn save_refresh(&self, refresh: String) -> Result<(), AppError> {
        self.vault(move |vault| vault.save(&refresh)).await
    }

    async fn clear(&self, session: &mut Session) -> Result<(), AppError> {
        *session = Session {
            generation: session.generation.wrapping_add(1),
            signed_out: true,
            ..Session::default()
        };
        self.vault(|vault| vault.clear()).await
    }

    async fn revoke(&self, access: Option<&str>, refresh: Option<&str>) -> Result<(), AppError> {
        let url = self.http.endpoint(LOGOUT)?;
        if let Some(access) = access {
            let result = self
                .http
                .send(Method::POST, url.clone(), Some(access), None::<&()>, &[])
                .await;
            if !result.as_ref().is_err_and(|error| error.unauthorized()) {
                return result.map(|_| ());
            }
        }
        if let Some(refresh) = refresh {
            let tokens = self.exchange_refresh(refresh).await?;
            self.http
                .send(
                    Method::POST,
                    url,
                    Some(&tokens.access_token),
                    None::<&()>,
                    &[],
                )
                .await?;
        }
        Ok(())
    }

    async fn ensure_access(&self, session: &mut Session) -> Result<Authorization, AppError> {
        if session.access.is_none() {
            self.rotate(session).await?;
        }
        session.authorization()
    }

    async fn rotate(&self, session: &mut Session) -> Result<(), AppError> {
        if session.signed_out {
            return Err(AppError::SignedOut);
        }
        let stored;
        let refresh = if let Some(token) = &session.pending_refresh {
            token
        } else {
            stored = self.vault(|vault| vault.load()).await?;
            let Some(token) = &stored else {
                session.signed_out = true;
                session.access = None;
                return Err(AppError::SignedOut);
            };
            token
        };
        let result = self.exchange_refresh(refresh).await;
        if result.as_ref().is_err_and(|error| error.unauthorized()) {
            self.clear(session).await?;
            return Err(AppError::SignedOut);
        }
        self.install(session, result?).await
    }

    async fn exchange_refresh(&self, refresh: &str) -> Result<Tokens, AppError> {
        let body = Refresh {
            refresh_token: refresh,
        };
        let value = self
            .http
            .send(
                Method::POST,
                self.http.endpoint(REFRESH)?,
                None,
                Some(&body),
                &[refresh],
            )
            .await?;
        decode_tokens(value)
    }

    async fn authorization(self: &Arc<Self>) -> Result<Authorization, AppError> {
        let session = self.session.lock().await;
        if session.access.is_some() || session.signed_out {
            return session.authorization();
        }
        let generation = session.generation;
        drop(session);
        self.refresh(generation, None).await
    }

    async fn refresh(
        self: &Arc<Self>,
        generation: u64,
        failed: Option<Arc<str>>,
    ) -> Result<Authorization, AppError> {
        let inner = self.clone();
        detached(async move {
            let mut session = inner.session.lock().await;
            if session.generation != generation || session.signed_out {
                return Err(AppError::SignedOut);
            }
            if let Some(current) = &session.access
                && failed.as_ref().is_none_or(|old| !Arc::ptr_eq(old, current))
            {
                if failed.is_some() && session.pending_refresh.is_some() {
                    return Err(AppError::Internal);
                }
                return session.authorization();
            }
            inner.rotate(&mut session).await?;
            session.authorization()
        })
        .await
    }

    async fn authenticated<T: Serialize + Sync>(
        self: &Arc<Self>,
        method: Method,
        url: Url,
        body: Option<&T>,
        secrets: &[&str],
    ) -> Result<Value, AppError> {
        let auth = self.authorization().await?;
        let generation = auth.generation;
        let result = self
            .http
            .send(
                method.clone(),
                url.clone(),
                Some(&auth.access),
                body,
                secrets,
            )
            .await;
        self.check_generation(generation).await?;
        if !result.as_ref().is_err_and(|error| error.unauthorized()) {
            return result;
        }
        let auth = self.refresh(generation, Some(auth.access)).await?;
        self.check_generation(generation).await?;
        let result = self
            .http
            .send(method, url, Some(&auth.access), body, secrets)
            .await;
        self.check_generation(generation).await?;
        result
    }

    async fn check_generation(&self, generation: u64) -> Result<(), AppError> {
        if self.session.lock().await.generation != generation {
            return Err(AppError::SignedOut);
        }
        Ok(())
    }
}

fn decode_tokens(value: Value) -> Result<Tokens, AppError> {
    let reply: TokenReply = serde_json::from_value(value).map_err(|_| AppError::Internal)?;
    if reply.data.access_token.is_empty() || reply.data.refresh_token.is_empty() {
        return Err(AppError::Internal);
    }
    Ok(reply.data)
}

fn contains_credentials(value: &Value) -> bool {
    match value {
        Value::Object(fields) => fields.iter().any(|(key, value)| {
            matches!(
                key.as_str(),
                "access_token" | "refresh_token" | "password" | "current_password" | "new_password"
            ) || contains_credentials(value)
        }),
        Value::Array(items) => items.iter().any(contains_credentials),
        _ => false,
    }
}

async fn detached<T: Send + 'static>(
    task: impl Future<Output = Result<T, AppError>> + Send + 'static,
) -> Result<T, AppError> {
    // Cancellation must not drop a rotation after the server may have invalidated the old token.
    tokio::spawn(task).await.map_err(|_| AppError::Internal)?
}
