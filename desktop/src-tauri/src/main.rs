#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod client;
mod http;
mod password;
mod vault;

#[cfg(test)]
mod tests;

use std::{
    fs::{self, File, TryLockError},
    io,
    path::Path,
    process::ExitCode,
    sync::Arc,
};

use percent_encoding::{NON_ALPHANUMERIC, utf8_percent_encode};
use serde::Deserialize;
use serde_json::Value;
use tauri::{Manager, State};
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
    let Ok(base) = Url::parse(API_URL) else {
        eprintln!("Klien API Keelwatch gagal dimulai.");
        return ExitCode::FAILURE;
    };
    let app = tauri::Builder::default()
        .invoke_handler(tauri::generate_handler![
            session_state,
            login,
            logout,
            change_password,
            forgot_password,
            invite_user,
            api_request
        ])
        .build(tauri::generate_context!());
    let Ok(app) = app else {
        eprintln!("Aplikasi Keelwatch gagal dimulai.");
        return ExitCode::FAILURE;
    };
    let Ok(local_data) = app.path().app_local_data_dir() else {
        eprintln!("Folder data lokal Keelwatch tidak tersedia.");
        return ExitCode::FAILURE;
    };
    let origin = base.origin().ascii_serialization();
    let _instance_lock = match acquire_instance_lock(&local_data, &origin) {
        Ok(Some(lock)) => lock,
        Ok(None) => {
            eprintln!("Keelwatch sudah berjalan untuk server ini.");
            return ExitCode::FAILURE;
        }
        Err(_) => {
            eprintln!("Keelwatch gagal mengunci sesi untuk server ini.");
            return ExitCode::FAILURE;
        }
    };
    let Ok(client) = Client::new(base, Arc::new(KeyringVault(origin))) else {
        eprintln!("Klien API Keelwatch gagal dimulai.");
        return ExitCode::FAILURE;
    };
    app.manage(client);
    app.run(|_, _| {});
    ExitCode::SUCCESS
}

fn acquire_instance_lock(local_data: &Path, origin: &str) -> io::Result<Option<File>> {
    let name = utf8_percent_encode(origin, NON_ALPHANUMERIC).to_string();
    let mut path = local_data.join("instances");
    // Keep each component below the filesystem limit even for long encoded origins.
    for start in (0..name.len()).step_by(120) {
        path.push(&name[start..(start + 120).min(name.len())]);
    }
    let parent = path.parent().ok_or(io::ErrorKind::InvalidInput)?;
    fs::create_dir_all(parent)?;
    let file = File::options()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(path.with_extension("lock"))?;
    match file.try_lock() {
        Ok(()) => Ok(Some(file)),
        Err(TryLockError::WouldBlock) => Ok(None),
        Err(TryLockError::Error(error)) => Err(error),
    }
}
