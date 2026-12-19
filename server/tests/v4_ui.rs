//! Routes the Immich v4.0.0 web UI calls that the v3.4.2 server did not cover.

use std::net::IpAddr;
use std::path::Path;

use axum::body::Body;
use http::Request;
use http_body_util::BodyExt;
use image::{ImageFormat, Rgb, RgbImage};
use immich_server::{App, Config};
use serde_json::{json, Value};
use tower::ServiceExt;

fn config(dir: &Path) -> Config {
    Config {
        data_dir: dir.to_path_buf(),
        host: IpAddr::from([127, 0, 0, 1]),
        port: 0,
        admin_email: Some("admin@example.com".to_string()),
        admin_name: Some("Ada".to_string()),
        admin_password: Some("correct horse".to_string()),
        s3: None,
        web_root: dir.join("web"),
        machine_learning_url: "http://immich-machine-learning:3003".to_string(),
        machine_learning_enabled: false,
        config_file: None,
        log_level: None,
        config_overrides: Default::default(),
    }
}

async fn prepare(dir: &Path) -> App {
    App::prepare(&config(dir)).await.expect("prepare")
}

async fn call(app: &App, request: Request<Body>) -> (http::StatusCode, Value) {
    let response = immich_server::router(app.clone())
        .oneshot(request)
        .await
        .expect("response");
    let status = response.status();
    let bytes = response
        .into_body()
        .collect()
        .await
        .expect("body")
        .to_bytes();
    let json = if bytes.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&bytes).unwrap_or(Value::Null)
    };
    (status, json)
}

fn json_request(
    method: &str,
    path: &str,
    body: Option<&str>,
    cookie: Option<&str>,
) -> Request<Body> {
    let mut builder = Request::builder().method(method).uri(path);
    if body.is_some() {
        builder = builder.header("content-type", "application/json");
    }
    if let Some(cookie) = cookie {
        builder = builder.header("cookie", cookie);
    }
    builder
        .body(Body::from(body.unwrap_or("").to_string()))
        .expect("request")
}

async fn login(app: &App) -> String {
    let response = immich_server::router(app.clone())
        .oneshot(json_request(
            "POST",
            "/api/auth/login",
            Some(r#"{"email":"admin@example.com","password":"correct horse"}"#),
            None,
        ))
        .await
        .unwrap();
    response
        .headers()
        .get_all("set-cookie")
        .iter()
        .filter_map(|value| value.to_str().ok())
        .find(|value| value.starts_with("immich_access_token="))
        .expect("cookie")
        .split(';')
        .next()
        .unwrap()
        .to_string()
}

fn jpeg() -> Vec<u8> {
    let image = RgbImage::from_pixel(16, 10, Rgb([12, 40, 90]));
    let mut bytes = Vec::new();
    image::DynamicImage::ImageRgb8(image)
        .write_to(&mut std::io::Cursor::new(&mut bytes), ImageFormat::Jpeg)
        .unwrap();
    bytes
}

async fn upload(app: &App, cookie: &str, name: &str) -> String {
    let boundary = "immichboundary";
    let bytes = jpeg();
    let mut body = Vec::new();
    body.extend(
        format!("--{boundary}\r\nContent-Disposition: form-data; name=\"deviceAssetId\"\r\n\r\n{name}\r\n")
            .into_bytes(),
    );
    body.extend(
        format!(
            "--{boundary}\r\nContent-Disposition: form-data; name=\"deviceId\"\r\n\r\nphone\r\n"
        )
        .into_bytes(),
    );
    body.extend(
        format!("--{boundary}\r\nContent-Disposition: form-data; name=\"fileCreatedAt\"\r\n\r\n2020-05-04T03:02:01.000Z\r\n")
            .into_bytes(),
    );
    body.extend(
        format!("--{boundary}\r\nContent-Disposition: form-data; name=\"fileModifiedAt\"\r\n\r\n2020-05-04T03:02:01.000Z\r\n")
            .into_bytes(),
    );
    body.extend(
        format!("--{boundary}\r\nContent-Disposition: form-data; name=\"assetData\"; filename=\"{name}\"\r\nContent-Type: image/jpeg\r\n\r\n")
            .into_bytes(),
    );
    body.extend_from_slice(&bytes);
    body.extend(format!("\r\n--{boundary}--\r\n").into_bytes());
    let response = immich_server::router(app.clone())
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/assets")
                .header(
                    "content-type",
                    format!("multipart/form-data; boundary={boundary}"),
                )
                .header("cookie", cookie)
                .body(Body::from(body))
                .unwrap(),
        )
        .await
        .unwrap();
    let bytes = response.into_body().collect().await.unwrap().to_bytes();
    let json: Value = serde_json::from_slice(&bytes).unwrap();
    json["id"].as_str().unwrap().to_string()
}

#[tokio::test]
async fn v4_web_ui_reads_version_config_and_profile() {
    let dir = std::env::temp_dir().join(format!("immich-v4-profile-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let app = prepare(&dir).await;
    let cookie = login(&app).await;

    let (status, version) =
        call(&app, json_request("GET", "/api/server/version", None, None)).await;
    assert_eq!(status, 200, "{version}");
    assert_eq!(version["major"], 4);
    assert_eq!(version["featureLevel"], 4);

    let (status, config) = call(
        &app,
        json_request("GET", "/api/config", None, Some(&cookie)),
    )
    .await;
    assert_eq!(status, 200, "{config}");
    assert_eq!(config["machineLearning"]["clip"]["enabled"], true);
    assert_eq!(config["server"]["publicUsers"], true);

    let (status, users) = call(&app, json_request("GET", "/api/users", None, Some(&cookie))).await;
    assert_eq!(status, 200, "{users}");
    assert_eq!(users[0]["email"], "admin@example.com");

    let (status, updated) = call(
        &app,
        json_request(
            "PATCH",
            "/api/users/me",
            Some(r#"{"name":"Ada Lovelace","email":"ada@example.com","avatarColor":"pink"}"#),
            Some(&cookie),
        ),
    )
    .await;
    assert_eq!(status, 200, "{updated}");
    assert_eq!(updated["name"], "Ada Lovelace");
    assert_eq!(updated["email"], "ada@example.com");
    assert_eq!(updated["avatarColor"], "pink");
}

#[tokio::test]
async fn metadata_search_stacks_tags_and_album_leave() {
    let dir = std::env::temp_dir().join(format!("immich-v4-library-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let app = prepare(&dir).await;
    let cookie = login(&app).await;
    let first = upload(&app, &cookie, "cat.jpg").await;
    let second = upload(&app, &cookie, "dog.jpg").await;

    let (status, search) = call(
        &app,
        json_request(
            "POST",
            "/api/search/metadata",
            Some(r#"{"originalFileName":"cat"}"#),
            Some(&cookie),
        ),
    )
    .await;
    assert_eq!(status, 200, "{search}");
    assert_eq!(search["assets"]["items"][0]["id"], first);
    assert_eq!(search["assets"]["count"], 1);

    let (status, stack) = call(
        &app,
        json_request(
            "POST",
            "/api/stacks",
            Some(&format!(r#"{{"assetIds":["{first}","{second}"]}}"#)),
            Some(&cookie),
        ),
    )
    .await;
    assert_eq!(status, 201, "{stack}");
    let stack_id = stack["id"].as_str().unwrap();
    let (status, fetched) = call(
        &app,
        json_request(
            "GET",
            &format!("/api/stacks/{stack_id}"),
            None,
            Some(&cookie),
        ),
    )
    .await;
    assert_eq!(status, 200, "{fetched}");
    assert_eq!(fetched["primaryAssetId"], first);
    let (status, updated) = call(
        &app,
        json_request(
            "PATCH",
            &format!("/api/stacks/{stack_id}"),
            Some(&format!(r#"{{"primaryAssetId":"{second}"}}"#)),
            Some(&cookie),
        ),
    )
    .await;
    assert_eq!(status, 200, "{updated}");
    assert_eq!(updated["primaryAssetId"], second);

    let (status, tag) = call(
        &app,
        json_request(
            "POST",
            "/api/tags",
            Some(r#"{"name":"Pets"}"#),
            Some(&cookie),
        ),
    )
    .await;
    assert_eq!(status, 201, "{tag}");
    let tag_id = tag["id"].as_str().unwrap();
    let (status, tagged) = call(
        &app,
        json_request(
            "PUT",
            "/api/tags/assets",
            Some(&format!(
                r#"{{"assetIds":["{first}"],"tagIds":["{tag_id}"]}}"#
            )),
            Some(&cookie),
        ),
    )
    .await;
    assert_eq!(status, 200, "{tagged}");
    let (status, queried) = call(
        &app,
        json_request(
            "POST",
            "/api/tags/assets/search",
            Some(&format!(r#"{{"assetIds":["{first}"]}}"#)),
            Some(&cookie),
        ),
    )
    .await;
    assert_eq!(status, 200, "{queried}");
    assert_eq!(queried[0]["tagId"], tag_id);
    let (status, untagged) = call(
        &app,
        json_request(
            "DELETE",
            "/api/tags/assets",
            Some(&format!(
                r#"{{"assetIds":["{first}"],"tagIds":["{tag_id}"]}}"#
            )),
            Some(&cookie),
        ),
    )
    .await;
    assert_eq!(status, 200, "{untagged}");
    assert_eq!(untagged["count"], 1);

    let (status, album) = call(
        &app,
        json_request(
            "POST",
            "/api/albums",
            Some(r#"{"albumName":"Trip"}"#),
            Some(&cookie),
        ),
    )
    .await;
    assert_eq!(status, 201, "{album}");
    assert_eq!(album["isPinned"], false);
    let album_id = album["id"].as_str().unwrap();
    let (status, pinned) = call(
        &app,
        json_request(
            "PATCH",
            &format!("/api/albums/{album_id}"),
            Some(r#"{"isPinned":true}"#),
            Some(&cookie),
        ),
    )
    .await;
    assert_eq!(status, 200, "{pinned}");
    assert_eq!(pinned["isPinned"], true);

    let (status, stats) = call(
        &app,
        json_request("GET", "/api/albums/statistics", None, Some(&cookie)),
    )
    .await;
    assert_eq!(status, 200, "{stats}");
    assert_eq!(stats["owned"], 1);

    let (status, guest) = call(
        &app,
        json_request(
            "POST",
            "/api/admin/users",
            Some(r#"{"email":"guest@example.com","password":"guest-pass","name":"Guest"}"#),
            Some(&cookie),
        ),
    )
    .await;
    assert_eq!(status, 201, "{guest}");
    let guest_id = guest["id"].as_str().unwrap();
    let (status, _) = call(
        &app,
        json_request(
            "PUT",
            &format!("/api/albums/{album_id}/users"),
            Some(&format!(r#"{{"albumUsers":[{{"userId":"{guest_id}"}}]}}"#)),
            Some(&cookie),
        ),
    )
    .await;
    assert_eq!(status, 200);
    let guest_cookie = {
        let response = immich_server::router(app.clone())
            .oneshot(json_request(
                "POST",
                "/api/auth/login",
                Some(r#"{"email":"guest@example.com","password":"guest-pass"}"#),
                None,
            ))
            .await
            .unwrap();
        response
            .headers()
            .get_all("set-cookie")
            .iter()
            .filter_map(|value| value.to_str().ok())
            .find(|value| value.starts_with("immich_access_token="))
            .expect("cookie")
            .split(';')
            .next()
            .unwrap()
            .to_string()
    };
    let (status, left) = call(
        &app,
        json_request(
            "DELETE",
            &format!("/api/albums/{album_id}/user/{guest_id}"),
            None,
            Some(&guest_cookie),
        ),
    )
    .await;
    assert_eq!(status, 204, "{left}");

    let (status, meta) = call(
        &app,
        json_request(
            "PUT",
            &format!("/api/assets/{first}/metadata"),
            Some(r#"{"items":[{"key":"mobile-app","value":{"iCloudId":"abc"}}]}"#),
            Some(&cookie),
        ),
    )
    .await;
    assert_eq!(status, 200, "{meta}");
    assert_eq!(meta[0]["key"], "mobile-app");

    let (status, backups) = call(
        &app,
        json_request(
            "GET",
            "/api/futo-backups/integrations/immich/status",
            None,
            Some(&cookie),
        ),
    )
    .await;
    assert_eq!(status, 200, "{backups}");
    assert_eq!(backups["resticAvailable"], false);
}

#[tokio::test]
async fn shared_link_upload_defaults_off_and_cross_origin_cookie_is_blocked() {
    let dir = std::env::temp_dir().join(format!("immich-v4-share-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let app = prepare(&dir).await;
    let cookie = login(&app).await;
    let asset = upload(&app, &cookie, "share.jpg").await;
    let (status, link) = call(
        &app,
        json_request(
            "POST",
            "/api/shared-links",
            Some(&format!(
                r#"{{"type":"INDIVIDUAL","assetIds":["{asset}"]}}"#
            )),
            Some(&cookie),
        ),
    )
    .await;
    assert_eq!(status, 201, "{link}");
    assert_eq!(link["allowUpload"], false);

    let response = immich_server::router(app.clone())
        .oneshot(
            Request::builder()
                .method("GET")
                .uri("/api/users/me")
                .header("cookie", &cookie)
                .header("origin", "http://evil.example")
                .header("host", "127.0.0.1:2283")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(response.status(), 403);
}

#[tokio::test]
async fn e2e_gaps_search_random_api_key_upload_and_album_editor() {
    let dir = std::env::temp_dir().join(format!("immich-v4-e2e-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let app = prepare(&dir).await;
    let cookie = login(&app).await;
    let first = upload(&app, &cookie, "one.jpg").await;
    let _second = upload(&app, &cookie, "two.jpg").await;

    let (status, random) = call(
        &app,
        json_request(
            "POST",
            "/api/search/random",
            Some(r#"{"size":1}"#),
            Some(&cookie),
        ),
    )
    .await;
    assert_eq!(status, 200, "{random}");
    assert_eq!(random.as_array().unwrap().len(), 1);

    let (status, key) = call(
        &app,
        json_request(
            "POST",
            "/api/api-keys",
            Some(r#"{"name":"cli","permissions":["all"]}"#),
            Some(&cookie),
        ),
    )
    .await;
    assert_eq!(status, 201, "{key}");
    let secret = key["secret"].as_str().unwrap();
    let response = immich_server::router(app.clone())
        .oneshot(
            Request::builder()
                .method("GET")
                .uri("/api/users/me")
                .header("x-api-key", secret)
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(response.status(), 200);
    let response = immich_server::router(app.clone())
        .oneshot(
            Request::builder()
                .method("GET")
                .uri("/api/api-keys/me")
                .header("x-api-key", secret)
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(response.status(), 200);

    let (status, signup) = call(
        &app,
        json_request(
            "POST",
            "/api/auth/admin-sign-up",
            Some(r#"{"email":"other@example.com","password":"password","name":"Other"}"#),
            None,
        ),
    )
    .await;
    assert_eq!(status, 400, "{signup}");

    let (status, guest) = call(
        &app,
        json_request(
            "POST",
            "/api/admin/users",
            Some(r#"{"email":"editor@example.com","password":"editor-pass","name":"Editor"}"#),
            Some(&cookie),
        ),
    )
    .await;
    assert_eq!(status, 201, "{guest}");
    let guest_id = guest["id"].as_str().unwrap();
    let (status, album) = call(
        &app,
        json_request(
            "POST",
            "/api/albums",
            Some(r#"{"albumName":"Shared"}"#),
            Some(&cookie),
        ),
    )
    .await;
    assert_eq!(status, 201, "{album}");
    let album_id = album["id"].as_str().unwrap();
    let (status, _) = call(
        &app,
        json_request(
            "PUT",
            &format!("/api/albums/{album_id}/users"),
            Some(&format!(
                r#"{{"albumUsers":[{{"userId":"{guest_id}","role":"editor"}}]}}"#
            )),
            Some(&cookie),
        ),
    )
    .await;
    assert_eq!(status, 200);
    let editor_cookie = {
        let response = immich_server::router(app.clone())
            .oneshot(json_request(
                "POST",
                "/api/auth/login",
                Some(r#"{"email":"editor@example.com","password":"editor-pass"}"#),
                None,
            ))
            .await
            .unwrap();
        response
            .headers()
            .get_all("set-cookie")
            .iter()
            .filter_map(|value| value.to_str().ok())
            .find(|value| value.starts_with("immich_access_token="))
            .expect("cookie")
            .split(';')
            .next()
            .unwrap()
            .to_string()
    };
    let editor_asset = upload(&app, &editor_cookie, "editor.jpg").await;
    let (status, added) = call(
        &app,
        json_request(
            "PUT",
            &format!("/api/albums/{album_id}/assets"),
            Some(&format!(r#"{{"ids":["{editor_asset}"]}}"#)),
            Some(&editor_cookie),
        ),
    )
    .await;
    assert_eq!(status, 200, "{added}");
    assert_eq!(added[0]["success"], true);
    let _ = first;
}

#[tokio::test]
async fn validation_failures_include_v4_error_issues() {
    let dir = std::env::temp_dir().join(format!("immich-v4-validation-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let app = prepare(&dir).await;
    let cookie = login(&app).await;
    let (status, config) = call(
        &app,
        json_request("GET", "/api/system-config", None, Some(&cookie)),
    )
    .await;
    assert_eq!(status, 200, "{config}");
    let mut body = config;
    body["oauth"]["timeout"] = json!(0);
    body["oauth"]["issuerUrl"] = json!("e2e-secret-value");
    body["oauth"]["clientSecret"] = json!("e2e-secret-value");
    let (status, failed) = call(
        &app,
        json_request(
            "PUT",
            "/api/system-config",
            Some(&body.to_string()),
            Some(&cookie),
        ),
    )
    .await;
    assert_eq!(status, 400, "{failed}");
    assert_eq!(failed["message"], "Validation failed");
    assert_eq!(failed["errors"][0]["code"], "too_small");
    assert_eq!(failed["errors"][0]["path"], json!(["oauth", "timeout"]));
    assert_eq!(failed["errors"][0]["minimum"], 1);
    assert_eq!(failed["errors"][1]["code"], "custom");
    assert_eq!(failed["errors"][1]["path"], json!(["oauth", "issuerUrl"]));
    assert!(!failed.to_string().contains("e2e-secret-value"));
}
