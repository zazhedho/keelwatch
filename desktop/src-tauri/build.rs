use std::{env, process::ExitCode};

use url::Url;

fn main() -> ExitCode {
    println!("cargo:rerun-if-env-changed=KEELWATCH_API_URL");
    let valid = match env::var("KEELWATCH_API_URL") {
        Ok(value) => valid_api_url(&value),
        Err(env::VarError::NotPresent) => true,
        Err(env::VarError::NotUnicode(_)) => false,
    };
    if !valid {
        eprintln!("KEELWATCH_API_URL harus berupa origin HTTPS atau HTTP localhost.");
        return ExitCode::FAILURE;
    }
    match tauri_build::try_build(tauri_build::Attributes::new().app_manifest(
        tauri_build::AppManifest::new().commands(&[
            "session_state",
            "login",
            "logout",
            "change_password",
            "forgot_password",
            "invite_user",
            "api_request",
        ]),
    )) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("{error:#}");
            ExitCode::FAILURE
        }
    }
}

fn valid_api_url(value: &str) -> bool {
    Url::parse(value).is_ok_and(|url| {
        (url.scheme() == "https" || (url.scheme() == "http" && url.host_str() == Some("localhost")))
            && url.has_host()
            && url.username().is_empty()
            && url.password().is_none()
            && url.path() == "/"
            && url.query().is_none()
            && url.fragment().is_none()
    })
}
