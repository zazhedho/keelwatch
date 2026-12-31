use std::sync::{
    Arc, Mutex,
    atomic::{AtomicBool, AtomicUsize, Ordering::SeqCst},
};
use std::time::Duration;

use axum::{
    Json, Router,
    extract::Request,
    http::{HeaderMap, StatusCode, header},
    response::IntoResponse,
    routing::{get, post, put},
};
use reqwest::Method;
use serde_json::{Value, json};
use tokio::{
    net::TcpListener,
    sync::{Barrier, Notify},
    task::JoinHandle,
    time::timeout,
};
use url::Url;

use crate::{
    client::{Client, SessionState},
    http::{ApiFieldError, AppError},
    vault::{Vault, VaultError},
};

const OLD_ACCESS: &str = "test-old-access";
const OLD_REFRESH: &str = "test-old-refresh";
const ACCESS: &str = "test-new-access";
const REFRESH: &str = "test-new-refresh";
const EMAIL: &str = "tester@example.test";
const PASSWORD: &str = "Fake!Pass7";
const MONITORS: &str = "/api/monitors";
const LOGIN: &str = "/api/auth/login";
const ROTATE: &str = "/api/auth/refresh";
const LOGOUT: &str = "/api/auth/logout";
const PASSWORD_CHANGE: &str = "/api/auth/password";
const FORGOT: &str = "/api/auth/password/forgot";

#[derive(Default)]
struct MemoryVault {
    token: Mutex<Option<String>>,
    read_denied: AtomicBool,
    write_denied: AtomicBool,
    clear_denied: AtomicBool,
    writes: AtomicUsize,
}

#[test]
fn app_errors_and_session_states_serialize_for_tauri() {
    assert_eq!(
        serde_json::to_value(AppError::Offline).unwrap(),
        json!({"kind": "Offline"})
    );
    assert_eq!(
        serde_json::to_value(AppError::SignedOut).unwrap(),
        json!({"kind": "SignedOut"})
    );
    assert_eq!(
        serde_json::to_value(AppError::Api {
            status: 429,
            errors: vec![ApiFieldError {
                field: None,
                code: "too_many_requests".to_owned(),
                message: "Too many requests".to_owned(),
            }],
        })
        .unwrap(),
        json!({"kind": "Api", "status": 429, "errors": [{"field": null, "code": "too_many_requests", "message": "Too many requests"}]})
    );
    assert_eq!(
        serde_json::to_value(AppError::Internal).unwrap(),
        json!({"kind": "Internal"})
    );
    assert_eq!(
        serde_json::to_value(SessionState::SignedIn).unwrap(),
        json!("signed_in")
    );
    assert_eq!(
        serde_json::to_value(SessionState::SignedOut).unwrap(),
        json!("signed_out")
    );
}

impl Vault for MemoryVault {
    fn load(&self) -> Result<Option<String>, VaultError> {
        if self.read_denied.load(SeqCst) {
            return Err(VaultError);
        }
        Ok(self.token.lock().unwrap().clone())
    }

    fn save(&self, token: &str) -> Result<(), VaultError> {
        if self.write_denied.load(SeqCst) {
            return Err(VaultError);
        }
        self.writes.fetch_add(1, SeqCst);
        *self.token.lock().unwrap() = Some(token.to_owned());
        Ok(())
    }

    fn clear(&self) -> Result<(), VaultError> {
        if self.clear_denied.load(SeqCst) {
            return Err(VaultError);
        }
        *self.token.lock().unwrap() = None;
        Ok(())
    }
}

impl MemoryVault {
    fn has(&self, expected: &str) -> bool {
        self.load().unwrap().as_deref() == Some(expected)
    }
}

struct Server(Url, JoinHandle<()>);

impl Drop for Server {
    fn drop(&mut self) {
        self.1.abort();
    }
}

async fn serve(router: Router) -> Server {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = Url::parse(&format!("http://{}", listener.local_addr().unwrap())).unwrap();
    Server(
        url,
        tokio::spawn(async move { axum::serve(listener, router).await.unwrap() }),
    )
}

fn session_reply(access: &str, refresh: &str) -> Json<Value> {
    Json(json!({"status": true, "code": 200, "message": "success",
        "data": {"access_token": access, "refresh_token": refresh, "expires_in": 900}}))
}

fn ok() -> Json<Value> {
    Json(json!({"status": true, "code": 200, "message": "success", "data": [1, 2]}))
}

fn error(status: StatusCode, code: &str) -> impl IntoResponse {
    (
        status,
        Json(
            json!({"status": false, "code": status.as_u16(), "message": "error",
        "error": [{"code": code, "message": "Permintaan gagal"}]}),
        ),
    )
}

fn login_route() -> Router {
    Router::new().route(
        LOGIN,
        post(|Json(body): Json<Value>| async move {
            assert!(body["email"] == EMAIL && body["password"] == PASSWORD);
            session_reply(OLD_ACCESS, OLD_REFRESH)
        }),
    )
}

fn bearer(headers: &HeaderMap, token: &str) -> bool {
    headers
        .get(header::AUTHORIZATION)
        .and_then(|value| value.to_str().ok())
        == Some(format!("Bearer {token}").as_str())
}

async fn sign_in(server: &Server, vault: Arc<MemoryVault>) -> Client {
    let client = Client::new(server.0.clone(), vault).unwrap();
    client
        .login(EMAIL.to_owned(), PASSWORD.to_owned())
        .await
        .unwrap();
    client
}

async fn get_monitors(client: &Client) -> Result<Value, AppError> {
    client
        .api_request(Method::GET, MONITORS.to_owned(), None)
        .await
}

#[tokio::test]
async fn rejects_invalid_paths_and_methods_without_network() {
    let hits = Arc::new(AtomicUsize::new(0));
    let server = serve(Router::new().fallback({
        let hits = hits.clone();
        move || async move {
            hits.fetch_add(1, SeqCst);
            ok()
        }
    }))
    .await;
    let client = Client::new(server.0.clone(), Arc::new(MemoryVault::default())).unwrap();
    for path in [
        LOGIN,
        ROTATE,
        PASSWORD_CHANGE,
        LOGOUT,
        FORGOT,
        "/api/auth/password/reset",
        "/api/auth/register",
        "/healthcheck",
        "//evil.test/api/",
        "/api/../x",
        "/api/%2e%2e/x",
        "https://evil.test/api/",
        "\\",
        "/api/auth/%6cogin",
        "/api/auth/login?foo=bar",
        "/api/auth/x/../refresh",
        "/api//auth/password",
        "/api/auth%2frefresh",
        "/api/auth%252flogin",
        "/api/auth\\password",
        "/api/auth/%5clogin",
        "/api/auth/login;foo",
        "/api/auth/login#fragment",
    ] {
        assert_eq!(
            client.api_request(Method::GET, path.to_owned(), None).await,
            Err(AppError::Internal),
            "{path}"
        );
    }
    for method in [Method::PATCH, Method::HEAD, Method::OPTIONS] {
        assert_eq!(
            client.api_request(method, MONITORS.to_owned(), None).await,
            Err(AppError::Internal)
        );
    }
    assert_eq!(hits.load(SeqCst), 0);
}

#[tokio::test]
async fn overlapping_requests_refresh_once_and_retry_after_vault_save() {
    const REQUESTS: usize = 20;
    let vault = Arc::new(MemoryVault::default());
    let barrier = Arc::new(Barrier::new(REQUESTS));
    let refreshes = Arc::new(AtomicUsize::new(0));
    let server = serve(
        login_route()
            .route(
                MONITORS,
                get({
                    let (vault, barrier) = (vault.clone(), barrier.clone());
                    move |headers: HeaderMap| async move {
                        if bearer(&headers, OLD_ACCESS) {
                            barrier.wait().await;
                            return error(StatusCode::UNAUTHORIZED, "unauthorized").into_response();
                        }
                        assert!(bearer(&headers, ACCESS));
                        assert!(vault.has(REFRESH));
                        ok().into_response()
                    }
                }),
            )
            .route(
                ROTATE,
                post({
                    let refreshes = refreshes.clone();
                    move |Json(body): Json<Value>| async move {
                        assert!(body["refresh_token"] == OLD_REFRESH);
                        refreshes.fetch_add(1, SeqCst);
                        session_reply(ACCESS, REFRESH)
                    }
                }),
            ),
    )
    .await;
    let client = Arc::new(sign_in(&server, vault.clone()).await);
    timeout(Duration::from_secs(10), async {
        let tasks: Vec<_> = (0..REQUESTS)
            .map(|_| {
                let client = client.clone();
                tokio::spawn(async move { get_monitors(&client).await })
            })
            .collect();
        for task in tasks {
            assert_eq!(task.await.unwrap().unwrap(), ok().0);
        }
    })
    .await
    .unwrap();
    assert_eq!(refreshes.load(SeqCst), 1);
    assert!(vault.has(REFRESH));
}

#[tokio::test]
async fn refresh_finishes_after_caller_is_cancelled() {
    let vault = Arc::new(MemoryVault::default());
    let sent = Arc::new(Notify::new());
    let respond = Arc::new(Notify::new());
    let refreshes = Arc::new(AtomicUsize::new(0));
    let server = serve(
        login_route()
            .route(
                MONITORS,
                get(|headers: HeaderMap| async move {
                    if bearer(&headers, ACCESS) {
                        ok().into_response()
                    } else {
                        error(StatusCode::UNAUTHORIZED, "unauthorized").into_response()
                    }
                }),
            )
            .route(
                ROTATE,
                post({
                    let (sent, respond) = (sent.clone(), respond.clone());
                    let refreshes = refreshes.clone();
                    move || async move {
                        refreshes.fetch_add(1, SeqCst);
                        sent.notify_one();
                        respond.notified().await;
                        session_reply(ACCESS, REFRESH)
                    }
                }),
            ),
    )
    .await;
    let client = Arc::new(sign_in(&server, vault.clone()).await);
    let original = tokio::spawn({
        let client = client.clone();
        async move { get_monitors(&client).await }
    });
    timeout(Duration::from_secs(5), sent.notified())
        .await
        .unwrap();
    original.abort();
    assert!(original.await.unwrap_err().is_cancelled());
    respond.notify_one();
    timeout(Duration::from_secs(2), async {
        while !vault.has(REFRESH) {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .unwrap();
    assert_eq!(refreshes.load(SeqCst), 1);
}

#[tokio::test]
async fn vault_save_failure_keeps_rotated_tokens_in_memory() {
    let vault = Arc::new(MemoryVault::default());
    let retries = Arc::new(AtomicUsize::new(0));
    let server = serve(
        login_route()
            .route(
                MONITORS,
                get({
                    let retries = retries.clone();
                    move |headers: HeaderMap| async move {
                        if bearer(&headers, OLD_ACCESS) {
                            return error(StatusCode::UNAUTHORIZED, "unauthorized").into_response();
                        }
                        assert!(bearer(&headers, ACCESS) || bearer(&headers, "final-access"));
                        if bearer(&headers, ACCESS) && retries.fetch_add(1, SeqCst) == 0 {
                            return error(StatusCode::UNAUTHORIZED, "unauthorized").into_response();
                        }
                        ok().into_response()
                    }
                }),
            )
            .route(
                ROTATE,
                post(|Json(body): Json<Value>| async move {
                    if body["refresh_token"] == OLD_REFRESH {
                        session_reply(ACCESS, REFRESH)
                    } else {
                        assert!(body["refresh_token"] == REFRESH);
                        session_reply("final-access", "final-refresh")
                    }
                }),
            ),
    )
    .await;
    let client = sign_in(&server, vault.clone()).await;
    vault.write_denied.store(true, SeqCst);
    assert_eq!(get_monitors(&client).await, Err(AppError::Internal));
    assert_eq!(retries.load(SeqCst), 0);
    assert_eq!(client.session_state().await, Ok(SessionState::SignedIn));
    assert!(vault.has(OLD_REFRESH));
    vault.write_denied.store(false, SeqCst);
    assert_eq!(get_monitors(&client).await.unwrap(), ok().0);
    assert!(vault.has("final-refresh"));
}

#[tokio::test]
async fn only_refresh_refusal_clears_the_vault() {
    for (status, expected) in [
        (StatusCode::UNAUTHORIZED, AppError::SignedOut),
        (StatusCode::SERVICE_UNAVAILABLE, AppError::Offline),
    ] {
        let vault = Arc::new(MemoryVault::default());
        let server = serve(
            login_route()
                .route(
                    MONITORS,
                    get(|| async { error(StatusCode::UNAUTHORIZED, "unauthorized") }),
                )
                .route(
                    ROTATE,
                    post(move || async move { error(status, "unauthorized") }),
                ),
        )
        .await;
        let client = sign_in(&server, vault.clone()).await;
        assert_eq!(get_monitors(&client).await, Err(expected));
        assert_eq!(
            vault.load().unwrap().is_none(),
            status == StatusCode::UNAUTHORIZED
        );
    }
}

#[tokio::test]
async fn offline_and_denied_vault_have_distinct_session_states() {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = Url::parse(&format!("http://{}", listener.local_addr().unwrap())).unwrap();
    let vault = Arc::new(MemoryVault::default());
    vault.save(OLD_REFRESH).unwrap();
    vault.read_denied.store(true, SeqCst);
    let client = Client::new(url, vault.clone()).unwrap();
    assert_eq!(client.session_state().await, Err(AppError::Internal));
    vault.read_denied.store(false, SeqCst);
    let reject = tokio::spawn(async move {
        while let Ok((stream, _)) = listener.accept().await {
            drop(stream);
        }
    });
    assert_eq!(get_monitors(&client).await, Err(AppError::Offline));
    assert_eq!(client.session_state().await, Ok(SessionState::SignedIn));
    assert!(vault.has(OLD_REFRESH));
    assert_eq!(client.logout().await, Ok(()));
    assert!(vault.load().unwrap().is_none());
    assert_eq!(client.session_state().await, Ok(SessionState::SignedOut));
    reject.abort();
}

#[tokio::test]
async fn retry_stops_after_second_unauthorized_response() {
    let hits = Arc::new(AtomicUsize::new(0));
    let refreshes = Arc::new(AtomicUsize::new(0));
    let vault = Arc::new(MemoryVault::default());
    let server = serve(
        login_route()
            .route(
                MONITORS,
                get({
                    let hits = hits.clone();
                    move || async move {
                        hits.fetch_add(1, SeqCst);
                        error(StatusCode::UNAUTHORIZED, "unauthorized")
                    }
                }),
            )
            .route(
                ROTATE,
                post({
                    let refreshes = refreshes.clone();
                    move || async move {
                        refreshes.fetch_add(1, SeqCst);
                        session_reply(ACCESS, REFRESH)
                    }
                }),
            ),
    )
    .await;
    let client = sign_in(&server, vault.clone()).await;
    assert!(matches!(
        get_monitors(&client).await,
        Err(AppError::Api { status: 401, .. })
    ));
    assert_eq!(hits.load(SeqCst), 2);
    assert_eq!(refreshes.load(SeqCst), 1);
    assert!(vault.has(REFRESH));
}

#[tokio::test]
async fn redirects_never_reach_a_different_origin() {
    let hits = Arc::new(AtomicUsize::new(0));
    let target = serve(Router::new().fallback({
        let hits = hits.clone();
        move || async move {
            hits.fetch_add(1, SeqCst);
            ok()
        }
    }))
    .await;
    let location = target.0.as_str().to_owned();
    let server = serve(login_route().route(
        MONITORS,
        get(move |headers: HeaderMap| async move {
            assert!(bearer(&headers, OLD_ACCESS));
            (
                StatusCode::TEMPORARY_REDIRECT,
                [(header::LOCATION, location)],
                "redirect",
            )
        }),
    ))
    .await;
    let client = sign_in(&server, Arc::new(MemoryVault::default())).await;
    assert_eq!(get_monitors(&client).await, Err(AppError::Offline));
    assert_eq!(hits.load(SeqCst), 0);
}

#[tokio::test]
async fn logout_clears_vault_before_contacting_server() {
    let vault = Arc::new(MemoryVault::default());
    let attempted = Arc::new(AtomicBool::new(false));
    let server = serve(login_route().route(
        LOGOUT,
        post({
            let (vault, attempted) = (vault.clone(), attempted.clone());
            move |headers: HeaderMap| async move {
                assert!(bearer(&headers, OLD_ACCESS));
                assert!(vault.load().unwrap().is_none());
                attempted.store(true, SeqCst);
                error(StatusCode::SERVICE_UNAVAILABLE, "offline")
            }
        }),
    ))
    .await;
    let client = sign_in(&server, vault.clone()).await;
    assert_eq!(client.logout().await, Ok(()));
    assert!(attempted.load(SeqCst));
    assert!(vault.load().unwrap().is_none());
}

#[tokio::test]
async fn password_change_replaces_tokens_and_returns_only_unit() {
    let vault = Arc::new(MemoryVault::default());
    let server = serve(
        login_route()
            .route(
                PASSWORD_CHANGE,
                put(|headers: HeaderMap, Json(body): Json<Value>| async move {
                    assert!(bearer(&headers, OLD_ACCESS));
                    assert!(
                        body["current_password"] == PASSWORD
                            && body["new_password"] == "Another!Pass2"
                    );
                    session_reply(ACCESS, REFRESH)
                }),
            )
            .route(
                MONITORS,
                get(|headers: HeaderMap| async move {
                    assert!(bearer(&headers, ACCESS));
                    ok()
                }),
            ),
    )
    .await;
    let client = sign_in(&server, vault.clone()).await;
    let result = client
        .change_password(PASSWORD.to_owned(), "Another!Pass2".to_owned())
        .await;
    assert_eq!(result, Ok(()));
    assert!(vault.has(REFRESH));
    assert_eq!(get_monitors(&client).await.unwrap(), ok().0);
    assert_eq!(
        serde_json::to_value(client.session_state().await.unwrap()).unwrap(),
        "signed_in"
    );
}

#[tokio::test]
async fn envelope_errors_query_and_response_limit() {
    let server = serve(login_route().fallback(|request: Request| async move {
        match request.uri().path() {
            "/api/monitors" => {
                assert_eq!(request.uri().query(), Some("search=a%2Fb&limit=2"));
                ok().into_response()
            }
            "/api/rate-limit" => {
                error(StatusCode::TOO_MANY_REQUESTS, "too_many_requests").into_response()
            }
            "/api/proxy" => (StatusCode::BAD_GATEWAY, "Bad Gateway").into_response(),
            "/api/large" => "x".repeat(2 * 1024 * 1024 + 1).into_response(),
            _ => StatusCode::NOT_FOUND.into_response(),
        }
    }))
    .await;
    let client = sign_in(&server, Arc::new(MemoryVault::default())).await;
    let call = |path: &str| client.api_request(Method::GET, path.to_owned(), None);
    assert_eq!(
        call("/api/monitors?search=a%2Fb&limit=2").await.unwrap(),
        ok().0
    );
    assert_eq!(
        call("/api/rate-limit").await,
        Err(AppError::Api {
            status: 429,
            errors: vec![ApiFieldError {
                field: None,
                code: "too_many_requests".to_owned(),
                message: "Permintaan gagal".to_owned()
            }],
        })
    );
    assert_eq!(call("/api/proxy").await, Err(AppError::Offline));
    assert_eq!(call("/api/large").await, Err(AppError::Internal));
}

fn check_password(password: &str, name: &str, email: &str) {
    use unicode_casefold::UnicodeCaseFold;
    assert!(password.is_ascii() && password.len() == 24);
    assert!(password.bytes().any(|c| c.is_ascii_lowercase()));
    assert!(password.bytes().any(|c| c.is_ascii_uppercase()));
    assert!(password.bytes().any(|c| c.is_ascii_digit()));
    assert!(password.bytes().any(|c| !c.is_ascii_alphanumeric()));
    let folded = password.to_ascii_lowercase();
    for part in std::iter::once(name.trim())
        .chain(name.split(|c: char| !c.is_alphabetic() && !c.is_ascii_digit()))
        .chain(email.split('@').next())
    {
        let part_folded: String = part.case_fold().collect();
        assert!(part.chars().count() < 3 || !folded.contains(&part_folded));
    }
    for triple in folded.as_bytes().windows(3) {
        let same_class =
            triple.iter().all(u8::is_ascii_lowercase) || triple.iter().all(u8::is_ascii_digit);
        let first_step = i16::from(triple[1]) - i16::from(triple[0]);
        let second_step = i16::from(triple[2]) - i16::from(triple[1]);
        assert!(!same_class || first_step != second_step || first_step.abs() != 1);
        assert!(!triple[0].is_ascii_digit() || triple[0] != triple[1] || triple[1] != triple[2]);
    }
}

#[test]
fn one_thousand_generated_passwords_pass_authkit_policy() {
    let (name, email) = ("  Wesﬆ Éka!77  ", "wes@example.test");
    for _ in 0..1_000 {
        let password = crate::password::generate(name, email).unwrap();
        check_password(&password, name, email);
    }
}

#[tokio::test]
async fn invitation_retries_weak_password_and_reports_mail_request_failure() {
    for status in [StatusCode::OK, StatusCode::SERVICE_UNAVAILABLE] {
        let created = Arc::new(AtomicUsize::new(0));
        let mailed = Arc::new(AtomicUsize::new(0));
        let server = serve(
            login_route()
                .route(
                    "/api/users",
                    post({
                        let created = created.clone();
                        move |headers: HeaderMap, Json(body): Json<Value>| async move {
                            assert!(bearer(&headers, OLD_ACCESS));
                            assert!(body["name"] == "Wes" && body["email"] == EMAIL);
                            assert!(body["role_id"] == "00000000-0000-0000-0000-000000000003");
                            check_password(body["password"].as_str().unwrap(), "Wes", EMAIL);
                            if created.fetch_add(1, SeqCst) < 5 {
                                error(StatusCode::BAD_REQUEST, "weak_password").into_response()
                            } else {
                                (StatusCode::CREATED, ok()).into_response()
                            }
                        }
                    }),
                )
                .route(
                    FORGOT,
                    post({
                        let (created, mailed) = (created.clone(), mailed.clone());
                        move |Json(body): Json<Value>| async move {
                            assert_eq!(created.load(SeqCst), 6);
                            assert!(body["email"] == EMAIL);
                            mailed.fetch_add(1, SeqCst);
                            if status.is_success() {
                                ok().into_response()
                            } else {
                                error(status, "offline").into_response()
                            }
                        }
                    }),
                ),
        )
        .await;
        let client = sign_in(&server, Arc::new(MemoryVault::default())).await;
        let result = client.invite_user("Wes".to_owned(), EMAIL.to_owned()).await;
        if status.is_success() {
            assert_eq!(result, Ok(()));
        } else {
            let Err(AppError::Api {
                status: 502,
                errors,
            }) = result
            else {
                panic!("expected mail error");
            };
            assert_eq!(errors.len(), 1);
            assert_eq!(errors[0].code, "invite_mail_failed");
        }
        assert_eq!(mailed.load(SeqCst), 1);
    }
}

#[tokio::test]
async fn generic_requests_refuse_credential_envelopes() {
    let server = serve(login_route().route(
        MONITORS,
        get(|| async { session_reply(OLD_ACCESS, OLD_REFRESH) }),
    ))
    .await;
    let client = sign_in(&server, Arc::new(MemoryVault::default())).await;
    assert!(matches!(
        get_monitors(&client).await,
        Err(AppError::Internal)
    ));
}

#[test]
fn only_https_origins_use_system_proxy() {
    let localhost = Url::parse("http://localhost:8090").unwrap();
    let https = Url::parse("https://api.example.test").unwrap();
    assert!(!crate::http::uses_system_proxy(&localhost));
    assert!(crate::http::uses_system_proxy(&https));
}

#[test]
fn instance_locks_block_only_matching_origins_and_release_on_drop() {
    let temp =
        std::env::temp_dir().join(format!("keelwatch-instance-{}", getrandom::u64().unwrap()));
    let first = crate::acquire_instance_lock(&temp, "https://api.example.test")
        .unwrap()
        .unwrap();
    let matching = crate::acquire_instance_lock(&temp, "https://api.example.test").unwrap();
    let different = crate::acquire_instance_lock(&temp, "http://localhost:8090").unwrap();
    drop(first);
    let reopened = crate::acquire_instance_lock(&temp, "https://api.example.test").unwrap();
    let results = (matching.is_none(), different.is_some(), reopened.is_some());
    drop((matching, different, reopened));
    std::fs::remove_dir_all(temp).unwrap();
    assert_eq!(results, (true, true, true));
}

#[tokio::test]
async fn logout_revokes_with_one_refresh_and_never_saves_rotated_tokens() {
    for has_access in [false, true] {
        let vault = Arc::new(MemoryVault::default());
        let refreshes = Arc::new(AtomicUsize::new(0));
        let attempts = Arc::new(AtomicUsize::new(0));
        let server = serve(
            login_route()
                .route(
                    ROTATE,
                    post({
                        let (vault, refreshes) = (vault.clone(), refreshes.clone());
                        move |Json(body): Json<Value>| async move {
                            assert!(body["refresh_token"] == OLD_REFRESH);
                            assert!(vault.load().unwrap().is_none());
                            refreshes.fetch_add(1, SeqCst);
                            session_reply(ACCESS, REFRESH)
                        }
                    }),
                )
                .route(
                    LOGOUT,
                    post({
                        let (vault, attempts) = (vault.clone(), attempts.clone());
                        move |headers: HeaderMap| async move {
                            attempts.fetch_add(1, SeqCst);
                            assert!(vault.load().unwrap().is_none());
                            if bearer(&headers, OLD_ACCESS) {
                                return error(StatusCode::UNAUTHORIZED, "unauthorized")
                                    .into_response();
                            }
                            assert!(bearer(&headers, ACCESS));
                            ok().into_response()
                        }
                    }),
                ),
        )
        .await;
        let client = if has_access {
            sign_in(&server, vault.clone()).await
        } else {
            vault.save(OLD_REFRESH).unwrap();
            Client::new(server.0.clone(), vault.clone()).unwrap()
        };
        assert_eq!(client.logout().await, Ok(()));
        assert_eq!(refreshes.load(SeqCst), 1);
        assert_eq!(attempts.load(SeqCst), 1 + usize::from(has_access));
        assert_eq!(vault.writes.load(SeqCst), 1);
        assert_eq!(client.session_state().await, Ok(SessionState::SignedOut));
    }
}

#[tokio::test]
async fn logout_with_clear_error_still_revokes_without_blocking_login() {
    let vault = Arc::new(MemoryVault::default());
    let started = Arc::new(Notify::new());
    let release = Arc::new(Notify::new());
    let server = serve(
        Router::new()
            .route(
                LOGIN,
                post(|Json(body): Json<Value>| async move {
                    if body["email"] == EMAIL {
                        session_reply(OLD_ACCESS, OLD_REFRESH)
                    } else {
                        session_reply(ACCESS, REFRESH)
                    }
                }),
            )
            .route(
                LOGOUT,
                post({
                    let (started, release) = (started.clone(), release.clone());
                    move |headers: HeaderMap| async move {
                        assert!(bearer(&headers, OLD_ACCESS));
                        started.notify_one();
                        release.notified().await;
                        ok()
                    }
                }),
            ),
    )
    .await;
    let client = sign_in(&server, vault.clone()).await;
    vault.clear_denied.store(true, SeqCst);
    let logout = tokio::spawn({
        let client = client.clone();
        async move { client.logout().await }
    });
    timeout(Duration::from_secs(2), started.notified())
        .await
        .unwrap();
    vault.clear_denied.store(false, SeqCst);
    let logged_in = timeout(
        Duration::from_secs(2),
        client.login("next@example.test".into(), PASSWORD.into()),
    )
    .await;
    release.notify_one();
    assert_eq!(logged_in.unwrap(), Ok(()));
    assert_eq!(logout.await.unwrap(), Err(AppError::Internal));
    assert!(vault.has(REFRESH));
    assert_eq!(client.session_state().await, Ok(SessionState::SignedIn));
}

#[tokio::test]
async fn logout_finishes_when_the_server_hangs() {
    let server = serve(login_route().route(LOGOUT, post(std::future::pending::<StatusCode>))).await;
    let vault = Arc::new(MemoryVault::default());
    let client = sign_in(&server, vault.clone()).await;
    assert_eq!(
        timeout(Duration::from_secs(6), client.logout())
            .await
            .unwrap(),
        Ok(())
    );
    assert!(vault.load().unwrap().is_none());
}

#[tokio::test]
async fn old_session_replies_are_dropped_before_and_after_a_retry() {
    for (retry, status) in [
        (false, StatusCode::OK),
        (false, StatusCode::FORBIDDEN),
        (false, StatusCode::UNAUTHORIZED),
        (true, StatusCode::OK),
        (true, StatusCode::FORBIDDEN),
    ] {
        let ready = Arc::new(Notify::new());
        let release = Arc::new(Notify::new());
        let refreshes = Arc::new(AtomicUsize::new(0));
        let server = serve(
            login_route()
                .route(
                    MONITORS,
                    get({
                        let (ready, release) = (ready.clone(), release.clone());
                        move |headers: HeaderMap| async move {
                            if retry && bearer(&headers, OLD_ACCESS) {
                                return error(StatusCode::UNAUTHORIZED, "unauthorized")
                                    .into_response();
                            }
                            ready.notify_one();
                            release.notified().await;
                            if status.is_success() {
                                ok().into_response()
                            } else {
                                error(status, "earlier_session").into_response()
                            }
                        }
                    }),
                )
                .route(
                    ROTATE,
                    post({
                        let refreshes = refreshes.clone();
                        move || async move {
                            refreshes.fetch_add(1, SeqCst);
                            session_reply(ACCESS, REFRESH)
                        }
                    }),
                ),
        )
        .await;
        let client = sign_in(&server, Arc::new(MemoryVault::default())).await;
        let request = tokio::spawn({
            let client = client.clone();
            async move { get_monitors(&client).await }
        });
        timeout(Duration::from_secs(2), ready.notified())
            .await
            .unwrap();
        client.login(EMAIL.into(), PASSWORD.into()).await.unwrap();
        release.notify_one();
        assert_eq!(
            timeout(Duration::from_secs(2), request)
                .await
                .unwrap()
                .unwrap(),
            Err(AppError::SignedOut)
        );
        assert_eq!(refreshes.load(SeqCst), usize::from(retry));
    }
}

#[tokio::test]
async fn login_save_failure_keeps_the_existing_session_and_generation() {
    let vault = Arc::new(MemoryVault::default());
    let ready = Arc::new(Notify::new());
    let release = Arc::new(Notify::new());
    let server = serve(
        Router::new()
            .route(
                LOGIN,
                post(|Json(body): Json<Value>| async move {
                    if body["email"] == EMAIL {
                        session_reply(OLD_ACCESS, OLD_REFRESH)
                    } else {
                        session_reply(ACCESS, REFRESH)
                    }
                }),
            )
            .route(
                MONITORS,
                get({
                    let (ready, release) = (ready.clone(), release.clone());
                    move |headers: HeaderMap| async move {
                        assert!(bearer(&headers, OLD_ACCESS));
                        ready.notify_one();
                        release.notified().await;
                        ok()
                    }
                }),
            ),
    )
    .await;
    let client = sign_in(&server, vault.clone()).await;
    let request = tokio::spawn({
        let client = client.clone();
        async move { get_monitors(&client).await }
    });
    timeout(Duration::from_secs(2), ready.notified())
        .await
        .unwrap();
    vault.write_denied.store(true, SeqCst);
    assert_eq!(
        client
            .login("next@example.test".into(), PASSWORD.into())
            .await,
        Err(AppError::Internal)
    );
    assert!(vault.has(OLD_REFRESH));
    release.notify_one();
    assert_eq!(request.await.unwrap(), Ok(ok().0));
    let next = get_monitors(&client);
    release.notify_one();
    assert_eq!(
        timeout(Duration::from_secs(2), next).await.unwrap(),
        Ok(ok().0)
    );
}

#[tokio::test]
async fn successful_non_json_and_empty_replies_are_offline() {
    let server = serve(
        login_route()
            .route("/api/portal", get(|| async { "<html>Sign in</html>" }))
            .route("/api/empty", get(|| async { StatusCode::NO_CONTENT })),
    )
    .await;
    let client = sign_in(&server, Arc::new(MemoryVault::default())).await;
    for path in ["/api/portal", "/api/empty"] {
        assert_eq!(
            client.api_request(Method::GET, path.into(), None).await,
            Err(AppError::Offline)
        );
    }
}

fn api_error_message(message: String) -> impl IntoResponse {
    (
        StatusCode::BAD_REQUEST,
        Json(json!({
            "code": 400, "status": false, "error": [{"code": "weak_password", "message": message}],
        })),
    )
}

#[tokio::test]
async fn authkit_symbol_message_and_email_are_preserved() {
    const MESSAGE: &str = "password must contain at least 1 symbol (!@#$%^&*...)";
    let server = serve(
        Router::new()
            .route(
                LOGIN,
                post(|| async { api_error_message(MESSAGE.to_owned()) }),
            )
            .route(
                FORGOT,
                post(|| async { api_error_message(format!("Request for {EMAIL}")) }),
            ),
    )
    .await;
    let client = Client::new(server.0.clone(), Arc::new(MemoryVault::default())).unwrap();
    let login = client
        .login(EMAIL.into(), PASSWORD.into())
        .await
        .unwrap_err();
    let forgot = client.forgot_password(EMAIL.into()).await.unwrap_err();
    for (err, message) in [
        (login, MESSAGE.to_owned()),
        (forgot, format!("Request for {EMAIL}")),
    ] {
        let AppError::Api { errors, .. } = err else {
            panic!("expected API error")
        };
        assert_eq!(errors[0].message, message);
    }
}

#[tokio::test]
async fn error_output_redacts_each_credential_used_in_the_request() {
    let server = serve(
        Router::new()
            .route(
                LOGIN,
                post(|Json(body): Json<Value>| async move {
                    if body["password"] == PASSWORD {
                        session_reply(OLD_ACCESS, OLD_REFRESH).into_response()
                    } else {
                        api_error_message(format!(
                            "Rejected value {}",
                            body["password"].as_str().unwrap()
                        ))
                        .into_response()
                    }
                }),
            )
            .route(
                MONITORS,
                get(|| async { api_error_message(format!("Rejected value {OLD_ACCESS}")) }),
            )
            .route(
                ROTATE,
                post(|| async { api_error_message(format!("Rejected value {OLD_REFRESH}")) }),
            ),
    )
    .await;
    let vault = Arc::new(MemoryVault::default());
    let client = sign_in(&server, vault.clone()).await;
    let other = Client::new(server.0.clone(), vault).unwrap();
    let rejected_password = "rejected-pass-45";
    let errors = [
        (
            client
                .login(EMAIL.into(), rejected_password.into())
                .await
                .unwrap_err(),
            rejected_password,
        ),
        (get_monitors(&client).await.unwrap_err(), OLD_ACCESS),
        (other.session_state().await.unwrap_err(), OLD_REFRESH),
    ];
    for (error, credential) in errors {
        assert!(!serde_json::to_string(&error).unwrap().contains(credential));
        assert!(!format!("{error:?}").contains(credential));
    }
}
