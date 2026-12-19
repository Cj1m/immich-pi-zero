use axum::body::Body;
use axum::extract::{DefaultBodyLimit, Request, State};
use axum::http::{header, HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::Router;
use serde::Deserialize;
use serde_json::{json, Value};

use crate::db::{App, ClientDevice, DbError, UserDocument};

pub(crate) const COOKIE_MAX_AGE_SECONDS: u64 = 400 * 24 * 60 * 60;
pub(crate) const SERVER_MAJOR: i64 = 4;
pub(crate) const SERVER_MINOR: i64 = 0;
pub(crate) const SERVER_PATCH: i64 = 0;
/// Album pinning. Resumable uploads stay off on this Pi build.
pub(crate) const SERVER_FEATURE_LEVEL: i64 = 4;

pub(crate) fn server_version_json() -> Value {
    json!({
        "major": SERVER_MAJOR,
        "minor": SERVER_MINOR,
        "patch": SERVER_PATCH,
        "prerelease": null,
        "featureLevel": SERVER_FEATURE_LEVEL,
    })
}

pub fn router(app: App) -> Router {
    Router::new()
        .route("/.well-known/immich", get(well_known))
        .route("/api/server/ping", get(ping))
        .route("/api/server/version", get(version))
        .route("/api/server/features", get(features))
        .route("/api/server/config", get(server_config))
        .route("/api/auth/login", post(login))
        .route("/api/auth/admin-sign-up", post(admin_sign_up))
        .route("/api/auth/validateToken", post(validate_token))
        .route("/api/auth/logout", post(logout))
        .route(
            "/api/users/me",
            get(current_user)
                .put(crate::http_users::update_me)
                .patch(crate::http_users::update_me),
        )
        .route(
            "/api/users/me/preferences",
            get(preferences)
                .put(crate::http_users::update_preferences)
                .patch(crate::http_users::update_preferences),
        )
        .route("/api/users", get(crate::http_users::list_users))
        .route("/api/users/{id}", get(crate::http_users::public_user))
        .route("/api/server/media-types", get(media_types))
        .route("/api/server/version-history", get(version_history))
        .route(
            "/api/futo-backups/integrations/immich/status",
            get(futo_backup_status),
        )
        .route("/api/futo-backups/socket.io", get(futo_backup_socket))
        .route("/api/futo-backups/socket.io/", get(futo_backup_socket))
        .route(
            "/api/futo-backups/{*path}",
            get(futo_backup_disabled)
                .post(futo_backup_disabled)
                .put(futo_backup_disabled)
                .patch(futo_backup_disabled)
                .delete(futo_backup_disabled),
        )
        .merge(crate::http_users::routes())
        .merge(crate::http_account::routes())
        .merge(crate::http_config::routes())
        .merge(crate::http_search::routes())
        .merge(crate::http_memories::routes())
        .merge(crate::http_activity::routes())
        .merge(crate::http_browse::routes())
        .merge(crate::http_people::routes())
        .merge(crate::http_partners::routes())
        .merge(crate::http_duplicates::routes())
        .merge(crate::http_tags::routes())
        .merge(crate::http_pin::routes())
        .merge(crate::http_plugins::routes())
        .merge(crate::http_workflows::routes())
        .merge(crate::http_clusters::routes())
        .merge(crate::http_admin::routes())
        .merge(crate::http_libraries::routes())
        .merge(crate::http_oauth::routes())
        .merge(crate::http_media::routes())
        .merge(crate::http_shares::routes())
        .route("/custom.css", get(custom_css))
        .fallback(crate::web::browser_document)
        .layer(DefaultBodyLimit::disable())
        .layer(axum::middleware::from_fn_with_state(
            app.clone(),
            security_headers,
        ))
        .with_state(app)
}

async fn security_headers(
    State(app): State<App>,
    request: Request,
    next: axum::middleware::Next,
) -> Response {
    let mut response = next.run(request).await;
    let headers = response.headers_mut();
    headers.insert(
        header::HeaderName::from_static("x-content-type-options"),
        header::HeaderValue::from_static("nosniff"),
    );
    headers.insert(
        header::HeaderName::from_static("referrer-policy"),
        header::HeaderValue::from_static("same-origin"),
    );
    headers.insert(
        header::HeaderName::from_static("x-frame-options"),
        header::HeaderValue::from_static("SAMEORIGIN"),
    );
    // Plain HTTP on the LAN must keep working, so CSP does not upgrade requests.
    if let Ok(value) = header::HeaderValue::from_str(&csp_header(app.web_root())) {
        headers.insert(
            header::HeaderName::from_static("content-security-policy"),
            value,
        );
    }
    response
}

fn csp_header(web_root: &std::path::Path) -> String {
    let mut script = String::from("'self' 'wasm-unsafe-eval' https://www.gstatic.com");
    let style = String::from("'self' 'unsafe-inline'");
    if let Ok(text) = std::fs::read_to_string(web_root.join(".csp.json")) {
        if let Ok(json) = serde_json::from_str::<Value>(&text) {
            if let Some(hashes) = json.get("script-src").and_then(Value::as_array) {
                for hash in hashes.iter().filter_map(Value::as_str) {
                    script.push(' ');
                    script.push_str(hash);
                }
            }
            // Keep 'unsafe-inline' for styles. Adding hashes would disable it and
            // block the UI's style attributes.
        }
    } else {
        script.push_str(" 'unsafe-inline'");
    }
    format!(
        "default-src 'self'; script-src {script}; style-src {style}; img-src 'self' data: blob:; media-src 'self' data: blob:; connect-src 'self' blob: https://pay.futo.org https://static.immich.cloud https://tiles.immich.cloud; worker-src 'self' blob:; frame-src 'self'; object-src 'none'; base-uri 'self'"
    )
}

async fn custom_css(State(app): State<App>) -> Response {
    let css = match app.admin_config().await {
        Ok(config) => config["theme"]["customCss"]
            .as_str()
            .unwrap_or("")
            .to_string(),
        Err(_) => String::new(),
    };
    ([(header::CONTENT_TYPE, "text/css; charset=utf-8")], css).into_response()
}

async fn well_known() -> Response {
    json_ok(json!({ "api": { "endpoint": "/api" } }))
}

async fn ping() -> Response {
    json_ok(json!({ "res": "pong" }))
}

async fn version() -> Response {
    json_ok(json!({
        "major": 4,
        "minor": 0,
        "patch": 0,
        "prerelease": null,
        "featureLevel": SERVER_FEATURE_LEVEL,
    }))
}

async fn version_history() -> Response {
    json_ok(json!([]))
}

async fn futo_backup_status() -> Response {
    json_ok(json!({ "resticAvailable": false }))
}

async fn futo_backup_disabled() -> Response {
    message(
        StatusCode::NOT_FOUND,
        "FUTO Backups is not available on this server",
    )
}

async fn futo_backup_socket(ws: axum::extract::ws::WebSocketUpgrade) -> Response {
    ws.on_upgrade(|mut socket| async move {
        let open = format!(
            "0{{\"sid\":\"{}\",\"upgrades\":[],\"pingInterval\":25000,\"pingTimeout\":20000,\"maxPayload\":1000000}}",
            crate::db::new_id()
        );
        let _ = socket
            .send(axum::extract::ws::Message::Text(open.into()))
            .await;
        while let Some(Ok(message)) = socket.recv().await {
            if let axum::extract::ws::Message::Text(text) = message {
                if text.starts_with('2') {
                    let _ = socket
                        .send(axum::extract::ws::Message::Text("3".into()))
                        .await;
                } else if text.starts_with("40") {
                    let ack = format!("40{}", json!({ "sid": crate::db::new_id() }));
                    let _ = socket
                        .send(axum::extract::ws::Message::Text(ack.into()))
                        .await;
                }
            }
        }
    })
}

async fn features(State(app): State<App>) -> Response {
    // `email` stays false (no mail is sent) and `realtimeTranscoding` stays false (no encoded video).
    let config = match app.admin_config().await {
        Ok(config) => config,
        Err(error) => return db_error(error),
    };
    json_ok(app.feature_flags(&config))
}

async fn server_config(State(app): State<App>) -> Response {
    let config = match app.admin_config().await {
        Ok(config) => config,
        Err(error) => return db_error(error),
    };
    json_ok(app.server_config_body(&config, app.admin_onboarded().await))
}

async fn admin_sign_up(State(app): State<App>, request: Request) -> Response {
    let Ok(bytes) = axum::body::to_bytes(request.into_body(), 64 * 1024).await else {
        return message(StatusCode::BAD_REQUEST, "Validation failed");
    };
    let body: Value = match serde_json::from_slice(&bytes) {
        Ok(body) => body,
        Err(_) => return message(StatusCode::BAD_REQUEST, "Validation failed"),
    };
    match app.admin_sign_up(&body).await {
        Ok(user) => (StatusCode::CREATED, axum::Json(user_json(&user))).into_response(),
        Err(error) => crate::http_users::sign_up_error(error),
    }
}

async fn login(State(app): State<App>, request: Request) -> Response {
    let secure = request_is_secure(&request);
    let headers = request.headers().clone();
    let Ok(bytes) = axum::body::to_bytes(request.into_body(), 64 * 1024).await else {
        return message(StatusCode::BAD_REQUEST, "Validation failed");
    };
    let credentials: LoginBody = match serde_json::from_slice(&bytes) {
        Ok(credentials) => credentials,
        Err(_) => return message(StatusCode::BAD_REQUEST, "Validation failed"),
    };
    if !valid_email(&credentials.email) {
        let mut issue = validation_issue("invalid_format", &["email"], "Invalid email");
        issue["format"] = json!("email");
        return validation_failed(vec![issue]);
    }
    if credentials.password.is_empty() {
        return validation_failed(vec![empty_password_issue()]);
    }
    let device = client_device(&headers);
    match app
        .login(&credentials.email, &credentials.password, &device)
        .await
    {
        Ok(success) => login_response(success.token, &success.user, secure, "password"),
        Err(error) => db_error(error),
    }
}

async fn validate_token(State(app): State<App>, request: Request) -> Response {
    if let Err(response) = require_session(&app, request.headers()).await {
        return response;
    }
    json_ok(json!({ "authStatus": true }))
}

async fn logout(State(app): State<App>, request: Request) -> Response {
    let session = match require_session(&app, request.headers()).await {
        Ok(session) => session,
        Err(response) => return response,
    };
    let auth_type = cookie(request.headers(), "immich_auth_type").unwrap_or_default();
    let bearer = if auth_type == "oauth" {
        match app.oauth_session_bearer(&session.session_id).await {
            Ok(bearer) => bearer,
            Err(error) => return crate::http_oauth::oauth_error(error),
        }
    } else {
        None
    };
    if let Err(error) = app.logout(&session.session_id).await {
        return db_error(error);
    }
    let redirect = match app
        .oauth_logout_redirect(&auth_type, bearer.as_deref())
        .await
    {
        Ok(redirect) => redirect,
        Err(error) => return crate::http_oauth::oauth_error(error),
    };
    let mut response = json_ok(json!({
        "successful": true,
        "redirectUri": redirect,
    }));
    let headers = response.headers_mut();
    for cookie in [
        "immich_access_token",
        "immich_auth_type",
        "immich_is_authenticated",
    ] {
        headers.append(
            header::SET_COOKIE,
            format!("{cookie}=; Path=/; Max-Age=0; Expires=Thu, 01 Jan 1970 00:00:00 GMT")
                .parse()
                .expect("clear cookie"),
        );
    }
    response
}

async fn current_user(State(app): State<App>, request: Request) -> Response {
    let session = match require_session(&app, request.headers()).await {
        Ok(session) => session,
        Err(response) => return response,
    };
    let mut body = user_json(&session.user);
    match app.user_license_value(&session.user.id).await {
        Ok(license) => body["license"] = license,
        Err(error) => return db_error(error),
    }
    json_ok(body)
}

async fn preferences(State(app): State<App>, request: Request) -> Response {
    let session = match require_session(&app, request.headers()).await {
        Ok(session) => session,
        Err(response) => return response,
    };
    match app.preferences_for(&session.user.id).await {
        Ok(body) => json_ok(body),
        Err(error) => db_error(error),
    }
}

async fn media_types() -> Response {
    json_ok(json!({
        "image": [
            ".avif", ".bmp", ".gif", ".jfif", ".jpeg", ".jpg", ".png", ".webp",
            ".3fr", ".ari", ".arw", ".cap", ".cin", ".cr2", ".cr3", ".crw", ".dcr", ".dng",
            ".erf", ".fff", ".iiq", ".k25", ".kdc", ".mrw", ".nef", ".nrw", ".orf", ".ori",
            ".pef", ".psd", ".raf", ".raw", ".rw2", ".rwl", ".sr2", ".srf", ".srw", ".x3f",
            ".heic", ".heif", ".hif", ".insp", ".jp2", ".jpe", ".jxl", ".mpo", ".svg", ".tif", ".tiff",
        ],
        "video": [
            ".3gp", ".3gpp", ".avi", ".flv", ".insv", ".m2t", ".m2ts", ".m4v", ".mkv", ".mov",
            ".mp4", ".mpe", ".mpeg", ".mpg", ".mts", ".mxf", ".ts", ".vob", ".webm", ".wmv",
        ],
        "sidecar": [".xmp"],
    }))
}

#[derive(Deserialize)]
struct LoginBody {
    email: String,
    password: String,
}

pub(crate) async fn require_session(
    app: &App,
    headers: &HeaderMap,
) -> Result<crate::db::CurrentSession, Response> {
    // Cookie sessions stay origin-checked. API keys and Bearer tokens are used by
    // the official CLI and the upstream e2e suite.
    if cookie(headers, "immich_access_token").is_some() && cookie_cross_origin(headers) {
        return Err(message(
            StatusCode::FORBIDDEN,
            "Cross-origin request blocked",
        ));
    }
    if let Some(token) = cookie(headers, "immich_access_token") {
        return finish_session(app, headers, &token).await;
    }
    if let Some(token) = bearer_token(headers) {
        return finish_session(app, headers, &token).await;
    }
    if let Some(key) = header_text(headers, "x-api-key") {
        return api_key_session(app, &key).await;
    }
    Err(message(StatusCode::UNAUTHORIZED, "Authentication required"))
}

async fn finish_session(
    app: &App,
    headers: &HeaderMap,
    token: &str,
) -> Result<crate::db::CurrentSession, Response> {
    let session = match app.session_user(token).await {
        Ok(session) => session,
        Err(error) => return Err(db_error(error)),
    };
    let device = client_device(headers);
    if let Err(error) = app
        .touch_session(
            &session.session_id,
            &device,
            &session.updated_at,
            session.app_version.as_deref(),
        )
        .await
    {
        return Err(db_error(error));
    }
    Ok(session)
}

async fn api_key_session(app: &App, key: &str) -> Result<crate::db::CurrentSession, Response> {
    let found = match app.lookup_api_key(key).await {
        Ok(found) => found,
        Err(error) => return Err(db_error(error)),
    };
    let Some(found) = found else {
        return Err(message(StatusCode::UNAUTHORIZED, "Invalid API key"));
    };
    let user = match app.read_user(&found.user_id, false).await {
        Ok(Some(user)) => user,
        Ok(None) => return Err(message(StatusCode::UNAUTHORIZED, "Authentication required")),
        Err(error) => return Err(db_error(error)),
    };
    Ok(crate::db::CurrentSession {
        session_id: format!("api-key:{}", user.id),
        updated_at: crate::db::now_iso(),
        app_version: None,
        expires_at: None,
        pin_expires_at: None,
        elevated: true,
        user,
    })
}

fn bearer_token(headers: &HeaderMap) -> Option<String> {
    let value = header_text(headers, "authorization")?;
    value
        .strip_prefix("Bearer ")
        .or_else(|| value.strip_prefix("bearer "))
        .map(str::trim)
        .filter(|token| !token.is_empty())
        .map(str::to_string)
}

fn header_text(headers: &HeaderMap, name: &str) -> Option<String> {
    headers
        .get(name)
        .and_then(|value| value.to_str().ok())
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_string)
}

pub(crate) fn login_response(
    token: String,
    user: &UserDocument,
    secure: bool,
    auth_type: &str,
) -> Response {
    let mut response = (
        StatusCode::CREATED,
        axum::Json(json!({
            "accessToken": token,
            "userId": user.id,
            "userEmail": user.email,
            "name": user.name,
            "profileImagePath": user.profile_image_path,
            "isAdmin": user.is_admin,
            "shouldChangePassword": user.should_change_password,
            "isOnboarded": user.is_onboarded,
        })),
    )
        .into_response();
    let secure_flag = if secure { "; Secure" } else { "" };
    let common = format!("Max-Age={COOKIE_MAX_AGE_SECONDS}; Path=/; SameSite=Lax{secure_flag}");
    let headers = response.headers_mut();
    append_cookie(
        headers,
        format!("immich_access_token={token}; {common}; HttpOnly"),
    );
    append_cookie(
        headers,
        format!("immich_auth_type={auth_type}; {common}; HttpOnly"),
    );
    append_cookie(headers, format!("immich_is_authenticated=true; {common}"));
    response
}

pub(crate) fn user_json(user: &UserDocument) -> Value {
    json!({
        "id": user.id,
        "name": user.name,
        "email": user.email,
        "profileImagePath": user.profile_image_path,
        "avatarColor": user.avatar_color,
        "profileChangedAt": user.profile_changed_at,
        "clusterGroupId": user.cluster_group_id,
        "storageLabel": user.storage_label,
        "shouldChangePassword": user.should_change_password,
        "isAdmin": user.is_admin,
        "createdAt": user.created_at,
        "deletedAt": user.deleted_at,
        "updatedAt": user.updated_at,
        "oauthId": user.oauth_id,
        "quotaSizeInBytes": user.quota_size_in_bytes,
        "quotaUsageInBytes": user.quota_usage_in_bytes,
        "status": user.status,
        "license": null,
    })
}

pub(crate) fn client_device(headers: &HeaderMap) -> ClientDevice {
    let user_agent = header_str(headers, "user-agent").unwrap_or("");
    let app_version = immich_app_version(user_agent);
    let (browser, os) = browser_and_os(user_agent);
    let device_model = header_str(headers, "devicemodel").unwrap_or("");
    let device_header = header_str(headers, "devicetype").unwrap_or("");
    ClientDevice {
        device_type: if browser.is_empty() {
            device_model.to_string()
        } else {
            browser
        },
        device_os: if os.is_empty() {
            device_header.to_string()
        } else {
            os
        },
        app_version,
    }
}

fn immich_app_version(user_agent: &str) -> Option<String> {
    let rest = user_agent
        .strip_prefix("immich-android/")
        .or_else(|| user_agent.strip_prefix("immich-ios/"))
        .or_else(|| user_agent.strip_prefix("immich-unknown/"))
        .or_else(|| user_agent.strip_prefix("Immich_Android_"))
        .or_else(|| user_agent.strip_prefix("Immich_iOS_"))
        .or_else(|| user_agent.strip_prefix("Immich_Unknown_"))?;
    let version = rest.split_whitespace().next().unwrap_or(rest);
    if version.is_empty() {
        None
    } else {
        Some(version.to_string())
    }
}

fn browser_and_os(user_agent: &str) -> (String, String) {
    let browser = if user_agent.contains("Edg/") {
        "Edge"
    } else if user_agent.contains("Chrome/") && !user_agent.contains("Chromium/") {
        "Chrome"
    } else if user_agent.contains("Firefox/") {
        "Firefox"
    } else if user_agent.contains("Safari/") && !user_agent.contains("Chrome/") {
        "Safari"
    } else {
        ""
    };
    let os = if user_agent.contains("Android") {
        "Android"
    } else if user_agent.contains("iPhone")
        || user_agent.contains("iPad")
        || user_agent.contains("iOS")
    {
        "iOS"
    } else if user_agent.contains("Mac OS X") {
        "Mac OS"
    } else if user_agent.contains("Windows") {
        "Windows"
    } else if user_agent.contains("Linux") {
        "Linux"
    } else {
        ""
    };
    (browser.to_string(), os.to_string())
}

pub(crate) fn request_is_secure(request: &Request<Body>) -> bool {
    if request.uri().scheme_str() == Some("https") {
        return true;
    }
    header_str(request.headers(), "x-forwarded-proto")
        .and_then(|value| value.split(',').next())
        .is_some_and(|value| value.trim().eq_ignore_ascii_case("https"))
}

pub(crate) fn cookie(headers: &HeaderMap, name: &str) -> Option<String> {
    let header = headers.get(header::COOKIE)?.to_str().ok()?;
    for part in header.split(';') {
        let Some((key, value)) = part.trim().split_once('=') else {
            continue;
        };
        if key == name {
            return Some(value.to_string());
        }
    }
    None
}

fn header_str<'a>(headers: &'a HeaderMap, name: &str) -> Option<&'a str> {
    headers.get(name).and_then(|value| value.to_str().ok())
}

fn valid_email(email: &str) -> bool {
    let Some((local, domain)) = email.split_once('@') else {
        return false;
    };
    !local.is_empty()
        && !domain.is_empty()
        && !email.contains(char::is_whitespace)
        && !domain.contains('@')
}

pub(crate) fn append_cookie(headers: &mut HeaderMap, value: String) {
    headers.append(header::SET_COOKIE, value.parse().expect("set-cookie"));
}

pub(crate) fn json_ok(body: Value) -> Response {
    (StatusCode::OK, axum::Json(body)).into_response()
}

pub(crate) fn message(status: StatusCode, message: impl Into<String>) -> Response {
    let text = message.into();
    if status == StatusCode::BAD_REQUEST && text == "Validation failed" {
        return validation_failed(vec![validation_issue("custom", &[], "Validation failed")]);
    }
    (status, axum::Json(json!({ "message": text }))).into_response()
}

pub(crate) fn empty_password_issue() -> Value {
    json!({
        "code": "too_small",
        "path": ["password"],
        "message": "Too small: expected string to have >=1 characters",
        "minimum": 1,
        "inclusive": true,
        "origin": "string",
    })
}

pub(crate) fn validation_issue(code: &str, path: &[&str], message: &str) -> Value {
    json!({
        "code": code,
        "path": path,
        "message": message,
    })
}

pub(crate) fn validation_failed(errors: Vec<Value>) -> Response {
    (
        StatusCode::BAD_REQUEST,
        axum::Json(json!({
            "message": "Validation failed",
            "errors": errors,
        })),
    )
        .into_response()
}

fn cookie_cross_origin(headers: &HeaderMap) -> bool {
    if cookie(headers, "immich_access_token").is_none() {
        return false;
    }
    if let Some(site) = header_str(headers, "sec-fetch-site") {
        return site != "same-origin" && site != "none";
    }
    let Some(origin) = header_str(headers, "origin") else {
        return false;
    };
    let Some(host) = header_str(headers, "host") else {
        return true;
    };
    origin_host(origin).is_none_or(|origin_host| origin_host != host)
}

fn origin_host(origin: &str) -> Option<&str> {
    let rest = origin
        .strip_prefix("https://")
        .or_else(|| origin.strip_prefix("http://"))?;
    Some(rest.split('/').next().unwrap_or(rest))
}

pub(crate) fn db_error(error: DbError) -> Response {
    match error {
        DbError::InvalidCredentials => {
            message(StatusCode::UNAUTHORIZED, "Incorrect email or password")
        }
        DbError::InvalidToken => message(StatusCode::UNAUTHORIZED, "Invalid user token"),
        DbError::NotFound => message(StatusCode::NOT_FOUND, "Not found"),
        DbError::Validation => {
            validation_failed(vec![validation_issue("custom", &[], "Validation failed")])
        }
        DbError::Quota => message(StatusCode::BAD_REQUEST, "Quota has been exceeded!"),
        DbError::BadRequest(text) => message(StatusCode::BAD_REQUEST, text),
        DbError::Store(error) => {
            eprintln!("store: {error}");
            message(StatusCode::INTERNAL_SERVER_ERROR, "Internal server error")
        }
        DbError::Database(error) => internal(error),
    }
}

fn internal(error: sqlx::Error) -> Response {
    eprintln!("database: {error}");
    message(StatusCode::INTERNAL_SERVER_ERROR, "Internal server error")
}
