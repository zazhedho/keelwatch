#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod client;
mod http;
mod password;
mod vault;

#[cfg(test)]
mod tests;

use std::{process::ExitCode, sync::Arc};

use serde::Deserialize;
use serde_json::Value;
use tauri::State;
use url::Url;

use client::{Client, SessionState};
use http::AppError;
use vault::KeyringVault;

const API_URL: &str = match option_env!("KEELWATCH_API_URL") {
    Some(url) => url,
    None => "http://localhost:8090",
};

#[derive(Deserialize)]
#[serde(transparent)]
struct Method(String);

#[tauri::command]
async fn session_state(client: State<'_, Client>) -> Result<SessionState, AppError> {
    client.session_state().await
}

#[tauri::command]
async fn login(client: State<'_, Client>, email: String, password: String) -> Result<(), AppError> {
    client.login(email, password).await
}

#[tauri::command]
async fn logout(client: State<'_, Client>) -> Result<(), AppError> {
    client.logout().await
}

#[tauri::command]
async fn change_password(
    client: State<'_, Client>,
    current_password: String,
    new_password: String,
) -> Result<(), AppError> {
    client.change_password(current_password, new_password).await
}

#[tauri::command]
async fn forgot_password(client: State<'_, Client>, email: String) -> Result<(), AppError> {
    client.forgot_password(email).await
}

#[tauri::command]
async fn invite_user(
    client: State<'_, Client>,
    name: String,
    email: String,
) -> Result<(), AppError> {
    client.invite_user(name, email).await
}

#[tauri::command]
async fn api_request(
    client: State<'_, Client>,
    method: Method,
    path: String,
    body: Option<Value>,
) -> Result<Value, AppError> {
    let method =
        reqwest::Method::from_bytes(method.0.as_bytes()).map_err(|_| AppError::Internal)?;
    client.api_request(method, path, body).await
}

fn main() -> ExitCode {
    let client = Url::parse(API_URL)
        .map_err(|_| AppError::Internal)
        .and_then(|base| {
            let account = base.origin().ascii_serialization();
            Client::new(base, Arc::new(KeyringVault(account)))
        });
    let Ok(client) = client else {
        eprintln!("Klien API Keelwatch gagal dimulai.");
        return ExitCode::FAILURE;
    };
    let result = tauri::Builder::default()
        .manage(client)
        .invoke_handler(tauri::generate_handler![
            session_state,
            login,
            logout,
            change_password,
            forgot_password,
            invite_user,
            api_request
        ])
        .run(tauri::generate_context!());
    if result.is_err() {
        eprintln!("Aplikasi Keelwatch gagal dimulai.");
        return ExitCode::FAILURE;
    }
    ExitCode::SUCCESS
}
