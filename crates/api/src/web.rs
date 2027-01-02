use std::io;
use std::path::{Component, Path};
use std::sync::Arc;

use axum::Router;
use axum::body::Bytes;
use axum::extract::rejection::PathRejection;
use axum::extract::{Path as RoutePath, Request, State};
use axum::http::header::{
    CACHE_CONTROL, CONTENT_SECURITY_POLICY, CONTENT_TYPE, REFERRER_POLICY, X_CONTENT_TYPE_OPTIONS,
};
use axum::http::{HeaderValue, StatusCode};
use axum::middleware::{Next, from_fn_with_state};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, get_service};
use tower_http::services::ServeDir;

use crate::error::ApiError;

const CONTENT_POLICY: &str = "default-src 'none'; script-src 'self'; style-src 'self'; connect-src 'self'; img-src 'self'; manifest-src 'self'; base-uri 'none'; form-action 'none'; frame-ancestors 'none'";
const ASSET_NOT_FOUND: ApiError = ApiError::NotFound("The route does not exist");

pub struct WebFiles {
    directory: Arc<Path>,
    index: Bytes,
}

impl WebFiles {
    pub fn load(dir: &Path) -> io::Result<Self> {
        let directory = dir.canonicalize()?;
        let index = directory.join("index.html");
        if !index.symlink_metadata()?.is_file() {
            return Err(io::Error::other("index.html must be a regular file"));
        }
        Ok(Self {
            index: std::fs::read(index)?.into(),
            directory: directory.into(),
        })
    }

    pub(crate) fn routes(self) -> Router {
        let pages = Router::new()
            .route("/", get(page))
            .route("/servers/{id}", get(page))
            .route("/servers/{id}/", get(page))
            .route("/services/{id}", get(page))
            .route("/services/{id}/", get(page))
            .route("/settings", get(page))
            .route("/settings/", get(page))
            .route("/settings/users", get(page))
            .route("/settings/users/", get(page))
            .with_state(self.index);
        let files = ServeDir::new(&self.directory).append_index_html_on_directories(false);
        let files = Router::new()
            .route("/assets/{*path}", get_service(files.clone()))
            .route("/icon-192.png", get_service(files.clone()))
            .route("/icon-512.png", get_service(files.clone()))
            .route("/apple-touch-icon.png", get_service(files.clone()))
            .route("/favicon.png", get_service(files.clone()))
            .route("/manifest.webmanifest", get_service(files))
            .route_layer(from_fn_with_state(self.directory, static_file));
        pages.merge(files)
    }
}

async fn page(State(index): State<Bytes>) -> Response {
    (
        [
            (CONTENT_TYPE, "text/html; charset=utf-8"),
            (CACHE_CONTROL, "no-cache"),
            (CONTENT_SECURITY_POLICY, CONTENT_POLICY),
            (X_CONTENT_TYPE_OPTIONS, "nosniff"),
            (REFERRER_POLICY, "no-referrer"),
        ],
        index,
    )
        .into_response()
}

async fn static_file(
    State(directory): State<Arc<Path>>,
    asset: Result<RoutePath<String>, PathRejection>,
    request: Request,
    next: Next,
) -> Response {
    let path = request.uri().path();
    let (relative, cache) = if path.starts_with("/assets/") {
        let Ok(RoutePath(asset)) = asset else {
            return ASSET_NOT_FOUND.into_response();
        };
        (
            format!("assets/{asset}"),
            "public, max-age=31536000, immutable",
        )
    } else {
        (path.trim_start_matches('/').to_owned(), "no-cache")
    };
    if Path::new(&relative)
        .components()
        .any(|component| !matches!(component, Component::Normal(_)))
    {
        return ASSET_NOT_FOUND.into_response();
    }
    let file = directory.join(relative);
    // ServeDir rejects traversal but follows symlinks. Serve only regular files at their original paths.
    if !tokio::fs::canonicalize(&file)
        .await
        .is_ok_and(|resolved| resolved == file)
        || !tokio::fs::metadata(&file)
            .await
            .is_ok_and(|metadata| metadata.is_file())
    {
        return ASSET_NOT_FOUND.into_response();
    }
    let mut response = next.run(request).await;
    if response.status().is_success() || response.status() == StatusCode::NOT_MODIFIED {
        let headers = response.headers_mut();
        headers.insert(CACHE_CONTROL, HeaderValue::from_static(cache));
        headers.insert(X_CONTENT_TYPE_OPTIONS, HeaderValue::from_static("nosniff"));
    }
    response
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::path::{Path, PathBuf};
    use std::sync::Arc;

    use authkit::{Kit, Scope};
    use axum::Router;
    use uuid::Uuid;

    use super::WebFiles;
    use crate::testing::{Ready, assert_error, get, options, request, router_as, send, services};

    const INDEX: &str = "<!doctype html><title>Keelwatch</title>";
    const PAGES: [&str; 9] = [
        "/",
        "/servers/a",
        "/servers/a/",
        "/services/a",
        "/services/a/",
        "/settings",
        "/settings/",
        "/settings/users",
        "/settings/users/",
    ];
    const CSP: &str = "default-src 'none'; script-src 'self'; style-src 'self'; connect-src 'self'; img-src 'self'; manifest-src 'self'; base-uri 'none'; form-action 'none'; frame-ancestors 'none'";
    const IMMUTABLE: &str = "public, max-age=31536000, immutable";

    struct Directory(PathBuf);

    impl Directory {
        fn new() -> Self {
            let dir = Self(std::env::temp_dir().join(format!("keelwatch-web-{}", Uuid::new_v4())));
            fs::create_dir(&dir.0).unwrap();
            fs::create_dir(dir.0.join("assets")).unwrap();
            fs::write(dir.0.join("index.html"), INDEX).unwrap();
            fs::write(dir.0.join("assets/app-abc.js"), "export {};").unwrap();
            fs::write(dir.0.join("icon-192.png"), "icon").unwrap();
            fs::write(dir.0.join("icon-512.png"), "icon-large").unwrap();
            fs::write(dir.0.join("apple-touch-icon.png"), "apple-icon").unwrap();
            fs::write(dir.0.join("favicon.png"), "favicon").unwrap();
            fs::write(dir.0.join("manifest.webmanifest"), "{}").unwrap();
            dir
        }
    }

    impl Drop for Directory {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn app(dir: &Path) -> Router {
        crate::router(
            services(),
            &Kit::for_test(None),
            &options(),
            Arc::new(Ready),
            Some(WebFiles::load(dir).unwrap()),
        )
    }

    #[tokio::test]
    async fn known_pages_return_the_index() {
        let dir = Directory::new();
        let app = app(&dir.0);
        fs::remove_file(dir.0.join("index.html")).unwrap();
        for path in PAGES {
            for (method, body) in [("GET", INDEX), ("HEAD", "")] {
                let reply = send(&app, request(method, path, "")).await;
                assert_eq!(reply.status, 200, "{method} {path}");
                assert_eq!(reply.raw_body, body);
                assert_eq!(reply.headers["content-type"], "text/html; charset=utf-8");
                assert_eq!(reply.headers["cache-control"], "no-cache");
                assert_eq!(reply.headers["content-security-policy"], CSP);
                assert_eq!(reply.headers["x-content-type-options"], "nosniff");
                assert_eq!(reply.headers["referrer-policy"], "no-referrer");
            }
        }
    }

    #[tokio::test]
    async fn unknown_paths_keep_the_json_404() {
        let dir = Directory::new();
        let app = app(&dir.0);
        fs::write(dir.0.join("private.txt"), "private").unwrap();
        for path in [
            "/api/none",
            "/none",
            "/servers",
            "/servers/a/b",
            "/private.txt",
        ] {
            let reply = send(&app, get(path)).await;
            assert_error(&reply, 404, "Resource not found", "not_found");
        }
    }

    #[tokio::test]
    async fn hashed_assets_are_cached_for_a_year() {
        let dir = Directory::new();
        let app = app(&dir.0);
        let reply = send(&app, get("/assets/app-abc.js")).await;
        assert_eq!(reply.status, 200);
        assert_eq!(reply.raw_body, "export {};");
        assert_eq!(reply.headers["cache-control"], IMMUTABLE);
        assert_eq!(reply.headers["content-type"], "text/javascript");
        assert_eq!(reply.headers["x-content-type-options"], "nosniff");

        let missing = send(&app, get("/assets/missing-abc.js")).await;
        assert_eq!(missing.status, 404);
        assert!(!missing.headers.contains_key("cache-control"));
    }

    #[tokio::test]
    async fn known_root_files_are_revalidated() {
        let dir = Directory::new();
        let app = app(&dir.0);
        for (path, content_type, body) in [
            ("/icon-192.png", "image/png", "icon"),
            ("/icon-512.png", "image/png", "icon-large"),
            ("/apple-touch-icon.png", "image/png", "apple-icon"),
            ("/favicon.png", "image/png", "favicon"),
            ("/manifest.webmanifest", "application/manifest+json", "{}"),
        ] {
            let reply = send(&app, get(path)).await;
            assert_eq!(reply.status, 200, "{path}");
            assert_eq!(reply.raw_body, body);
            assert_eq!(reply.headers["content-type"], content_type);
            assert_eq!(reply.headers["cache-control"], "no-cache");
            assert_eq!(reply.headers["x-content-type-options"], "nosniff");
        }
    }

    #[tokio::test]
    async fn files_outside_the_folder_are_not_served() {
        let dir = Directory::new();
        let outside = Directory::new();
        let assets = dir.0.join("assets");
        fs::write(assets.join("index.html"), INDEX).unwrap();
        std::os::unix::fs::symlink(outside.0.join("index.html"), assets.join("outside.html"))
            .unwrap();
        std::os::unix::fs::symlink(&outside.0, assets.join("outside")).unwrap();
        fs::remove_file(dir.0.join("icon-192.png")).unwrap();
        std::os::unix::fs::symlink(outside.0.join("icon-192.png"), dir.0.join("icon-192.png"))
            .unwrap();
        let app = app(&dir.0);
        for path in [
            "/assets/../index.html",
            "/assets/%2e%2e/%2e%2e/etc/passwd",
            "/assets/",
            "/assets/outside.html",
            "/assets/outside/index.html",
            "/icon-192.png",
        ] {
            let reply = send(&app, get(path)).await;
            assert_eq!(reply.status, 404, "{path}");
        }
    }

    #[tokio::test]
    async fn without_web_files_only_the_api_answers() {
        let app = router_as(services(), None);
        let reply = send(&app, get("/")).await;
        assert_error(&reply, 404, "Resource not found", "not_found");

        let dir = Directory::new();
        let with_web = self::app(&dir.0);
        for path in [
            "/healthcheck",
            "/readyz",
            "/workerz",
            "/reset-password",
            "/reset-password/page.css",
            "/reset-password/page.js",
        ] {
            let before = send(&app, get(path)).await;
            let after = send(&with_web, get(path)).await;
            assert_eq!(before.status, 200, "{path}");
            assert_eq!(before.status, after.status);
            assert_eq!(before.raw_body, after.raw_body);
            let mut headers = before.headers;
            let mut web_headers = after.headers;
            headers.remove("x-request-id");
            web_headers.remove("x-request-id");
            assert_eq!(headers, web_headers, "{path}");
        }
    }

    #[tokio::test]
    async fn api_replies_are_not_stored() {
        for (scope, status) in [(None, 401), (Some(Scope::for_test(&[])), 200)] {
            let app = router_as(services(), scope);
            let reply = send(&app, get("/api/auth/me")).await;
            assert_eq!(reply.status, status);
            assert_eq!(reply.headers["cache-control"], "no-store");
        }
    }
}
