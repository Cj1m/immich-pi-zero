//! Originals uploaded while object storage is configured are sealed before the PUT.
//! The default `cargo test` run skips this file unless `IMMICH_S3_ENDPOINT` is set.
//! CI starts an S3-compatible server and sets the `IMMICH_S3_*` variables.

use std::net::IpAddr;
use std::path::Path;
use std::time::Duration;

use axum::body::Body;
use chrono::Utc;
use hmac::{Hmac, Mac};
use http::Request;
use http_body_util::BodyExt;
use image::{ImageFormat, Rgb, RgbImage};
use immich_server::{App, Config, S3Config};
use serde_json::Value;
use sha2::{Digest, Sha256};
use tower::ServiceExt;

type HmacSha256 = Hmac<Sha256>;

const EMPTY_SHA256: &str = "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855";
const HEADER_LEN: usize = 25;
const CHUNK_SIZE: u32 = 1024 * 1024;

fn s3_from_env() -> Option<S3Config> {
    let endpoint = std::env::var("IMMICH_S3_ENDPOINT")
        .ok()
        .map(|value| value.trim().to_string())
        .filter(|value| !value.is_empty())?;
    Some(S3Config {
        endpoint,
        bucket: required_env("IMMICH_S3_BUCKET"),
        access_key_id: required_env("IMMICH_S3_ACCESS_KEY_ID"),
        secret_access_key: required_env("IMMICH_S3_SECRET_ACCESS_KEY"),
        region: std::env::var("IMMICH_S3_REGION")
            .ok()
            .filter(|value| !value.trim().is_empty())
            .unwrap_or_else(|| "us-east-1".to_string()),
        path_style: true,
    })
}

fn required_env(name: &str) -> String {
    std::env::var(name)
        .ok()
        .map(|value| value.trim().to_string())
        .filter(|value| !value.is_empty())
        .unwrap_or_else(|| panic!("{name} must be set when IMMICH_S3_ENDPOINT is set"))
}

fn config(dir: &Path, s3: S3Config) -> Config {
    Config {
        data_dir: dir.to_path_buf(),
        host: IpAddr::from([127, 0, 0, 1]),
        port: 0,
        admin_email: Some("admin@example.com".to_string()),
        admin_name: Some("Ada".to_string()),
        admin_password: Some("correct horse".to_string()),
        s3: Some(s3),
        web_root: dir.join("web"),
        machine_learning_url: "http://immich-machine-learning:3003".to_string(),
        machine_learning_enabled: false,
        config_file: None,
        log_level: None,
        config_overrides: Default::default(),
    }
}

async fn call(app: &App, request: Request<Body>) -> (http::StatusCode, Vec<u8>) {
    let response = immich_server::router(app.clone())
        .oneshot(request)
        .await
        .unwrap();
    let status = response.status();
    let bytes = response
        .into_body()
        .collect()
        .await
        .unwrap()
        .to_bytes()
        .to_vec();
    (status, bytes)
}

fn json_body(bytes: &[u8]) -> Value {
    serde_json::from_slice(bytes).unwrap()
}

fn jpeg() -> Vec<u8> {
    let mut image = RgbImage::new(32, 24);
    for pixel in image.pixels_mut() {
        *pixel = Rgb([11, 22, 33]);
    }
    let mut bytes = Vec::new();
    image::DynamicImage::ImageRgb8(image)
        .write_to(&mut std::io::Cursor::new(&mut bytes), ImageFormat::Jpeg)
        .unwrap();
    bytes
}

fn upload(cookie: &str, bytes: &[u8]) -> Request<Body> {
    let boundary = "immichboundary";
    let mut body = Vec::new();
    for (name, value) in [
        ("deviceAssetId", "s3-seal-1"),
        ("deviceId", "phone"),
        ("fileCreatedAt", "2020-01-02T03:04:05.000Z"),
        ("fileModifiedAt", "2020-01-02T03:04:05.000Z"),
        ("filename", "photo.jpg"),
    ] {
        body.extend(
            format!(
                "--{boundary}\r\nContent-Disposition: form-data; name=\"{name}\"\r\n\r\n{value}\r\n"
            )
            .into_bytes(),
        );
    }
    body.extend(
        format!("--{boundary}\r\nContent-Disposition: form-data; name=\"assetData\"; filename=\"photo.jpg\"\r\nContent-Type: image/jpeg\r\n\r\n")
            .into_bytes(),
    );
    body.extend_from_slice(bytes);
    body.extend(format!("\r\n--{boundary}--\r\n").into_bytes());
    Request::builder()
        .method("POST")
        .uri("/api/assets")
        .header(
            "content-type",
            format!("multipart/form-data; boundary={boundary}"),
        )
        .header("cookie", cookie)
        .body(Body::from(body))
        .unwrap()
}

async fn sign_in(app: &App) -> String {
    let response = immich_server::router(app.clone())
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/auth/login")
                .header("content-type", "application/json")
                .body(Body::from(
                    r#"{"email":"admin@example.com","password":"correct horse"}"#,
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(response.status(), 201);
    response
        .headers()
        .get_all("set-cookie")
        .iter()
        .filter_map(|value| value.to_str().ok())
        .find(|value| value.starts_with("immich_access_token="))
        .unwrap()
        .split(';')
        .next()
        .unwrap()
        .to_string()
}

fn hmac_sha256(key: &[u8], data: &str) -> Vec<u8> {
    let mut mac = HmacSha256::new_from_slice(key).expect("hmac accepts any key length");
    mac.update(data.as_bytes());
    mac.finalize().into_bytes().to_vec()
}

fn host_of(endpoint: &str) -> String {
    endpoint
        .trim_start_matches("https://")
        .trim_start_matches("http://")
        .split('/')
        .next()
        .unwrap_or("")
        .to_string()
}

fn authorization(s3: &S3Config, method: &str, canonical_uri: &str, amz_date: &str) -> String {
    let date_stamp = &amz_date[..8];
    let host = host_of(&s3.endpoint);
    let canonical_headers =
        format!("host:{host}\nx-amz-content-sha256:{EMPTY_SHA256}\nx-amz-date:{amz_date}\n");
    let signed_headers = "host;x-amz-content-sha256;x-amz-date";
    let canonical = format!(
        "{method}\n{canonical_uri}\n\n{canonical_headers}\n{signed_headers}\n{EMPTY_SHA256}"
    );
    let scope = format!("{date_stamp}/{}/s3/aws4_request", s3.region);
    let string_to_sign = format!(
        "AWS4-HMAC-SHA256\n{amz_date}\n{scope}\n{}",
        hex::encode(Sha256::digest(canonical.as_bytes()))
    );
    let secret = format!("AWS4{}", s3.secret_access_key);
    let date_key = hmac_sha256(secret.as_bytes(), date_stamp);
    let region_key = hmac_sha256(&date_key, &s3.region);
    let service_key = hmac_sha256(&region_key, "s3");
    let signing_key = hmac_sha256(&service_key, "aws4_request");
    let signature = hex::encode(hmac_sha256(&signing_key, &string_to_sign));
    format!(
        "AWS4-HMAC-SHA256 Credential={}/{scope}, SignedHeaders={signed_headers}, Signature={signature}",
        s3.access_key_id
    )
}

async fn s3_request(
    s3: &S3Config,
    method: reqwest::Method,
    canonical_uri: &str,
) -> reqwest::Response {
    let amz_date = Utc::now().format("%Y%m%dT%H%M%SZ").to_string();
    let url = format!("{}{canonical_uri}", s3.endpoint.trim_end_matches('/'));
    reqwest::Client::new()
        .request(method.clone(), url)
        .header("host", host_of(&s3.endpoint))
        .header("x-amz-date", &amz_date)
        .header("x-amz-content-sha256", EMPTY_SHA256)
        .header(
            "authorization",
            authorization(s3, method.as_str(), canonical_uri, &amz_date),
        )
        .send()
        .await
        .unwrap_or_else(|error| panic!("s3 {method} {canonical_uri}: {error}"))
}

async fn ensure_bucket(s3: &S3Config) {
    let uri = format!("/{}", s3.bucket);
    let response = s3_request(s3, reqwest::Method::PUT, &uri).await;
    let status = response.status();
    if status.is_success() || status.as_u16() == 409 {
        return;
    }
    let body = response.text().await.unwrap_or_default();
    panic!("create bucket {} failed: {status} {body}", s3.bucket);
}

async fn get_object(s3: &S3Config, key: &str) -> Vec<u8> {
    let uri = format!("/{}/{}", s3.bucket, key);
    let response = s3_request(s3, reqwest::Method::GET, &uri).await;
    let status = response.status();
    let bytes = response.bytes().await.unwrap().to_vec();
    assert!(
        status.is_success(),
        "GET {key} failed: {status} {}",
        String::from_utf8_lossy(&bytes)
    );
    bytes
}

fn sealed_len(plain_len: u64) -> u64 {
    let chunks = if plain_len == 0 {
        0
    } else {
        plain_len.div_ceil(u64::from(CHUNK_SIZE))
    };
    HEADER_LEN as u64 + plain_len + chunks * 16
}

async fn wait_until_spool_clears(dir: &Path, asset_id: &str) {
    let spool = dir.join("spool").join(asset_id).join("original");
    for _ in 0..80 {
        if !spool.exists() {
            return;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    panic!("spooled original {asset_id} was still on disk after sealing");
}

#[tokio::test]
async fn originals_are_sealed_before_they_reach_the_bucket() {
    let Some(s3) = s3_from_env() else {
        if std::env::var("IMMICH_CI_REQUIRE_S3").is_ok() {
            panic!("IMMICH_S3_ENDPOINT must be set when IMMICH_CI_REQUIRE_S3 is set");
        }
        eprintln!("skipping S3 seal test: IMMICH_S3_ENDPOINT is unset");
        return;
    };
    ensure_bucket(&s3).await;

    let dir = std::env::temp_dir().join(format!("immich-s3-seal-{}", uuid_like()));
    let _ = std::fs::remove_dir_all(&dir);
    let app = App::prepare(&config(&dir, s3.clone()))
        .await
        .expect("prepare");
    let cookie = sign_in(&app).await;
    let photo = jpeg();

    let (status, body) = call(&app, upload(&cookie, &photo)).await;
    let created = json_body(&body);
    assert_eq!(status, 201, "{created}");
    let asset_id = created["id"].as_str().unwrap().to_string();

    let (status, early) = call(
        &app,
        Request::builder()
            .uri(format!("/api/assets/{asset_id}/original"))
            .header("cookie", &cookie)
            .body(Body::empty())
            .unwrap(),
    )
    .await;
    assert_eq!(status, 200);
    assert_eq!(early, photo);

    wait_until_spool_clears(&dir, &asset_id).await;

    let key_path = dir.join("keys").join("aes-256.key");
    assert!(key_path.is_file(), "sealing key was not created");
    let local_original = dir.join("objects");
    assert!(
        !local_original.exists()
            || std::fs::read_dir(&local_original)
                .map(|entries| entries.count() == 0)
                .unwrap_or(true),
        "S3 mode wrote a local original under objects/"
    );

    let (status, me) = call(
        &app,
        Request::builder()
            .uri("/api/users/me")
            .header("cookie", &cookie)
            .body(Body::empty())
            .unwrap(),
    )
    .await;
    assert_eq!(status, 200);
    let owner = json_body(&me)["id"].as_str().unwrap().to_string();
    let object_key = format!("{owner}/{asset_id}/original");
    let sealed = get_object(&s3, &object_key).await;
    assert!(
        sealed.starts_with(b"IMMQ"),
        "bucket object is not sealed: {:?}",
        &sealed[..sealed.len().min(16)]
    );
    assert_eq!(sealed[4], 2, "sealed object version");
    assert_eq!(sealed.len() as u64, sealed_len(photo.len() as u64));
    assert_ne!(
        &sealed[HEADER_LEN..HEADER_LEN + 8.min(photo.len())],
        &photo[..8.min(photo.len())],
        "bucket object still contains plaintext JPEG bytes"
    );
    assert!(
        !sealed
            .windows(photo.len().min(32))
            .any(|window| window == &photo[..photo.len().min(32)]),
        "plaintext photo bytes were found in the sealed object"
    );

    let (status, downloaded) = call(
        &app,
        Request::builder()
            .uri(format!("/api/assets/{asset_id}/original"))
            .header("cookie", &cookie)
            .body(Body::empty())
            .unwrap(),
    )
    .await;
    assert_eq!(status, 200);
    assert_eq!(downloaded, photo);

    let (status, range) = call(
        &app,
        Request::builder()
            .uri(format!("/api/assets/{asset_id}/original"))
            .header("cookie", &cookie)
            .header("range", "bytes=0-2")
            .body(Body::empty())
            .unwrap(),
    )
    .await;
    assert_eq!(status, 206);
    assert_eq!(range, photo[..3]);

    let restarted = App::prepare(&config(&dir, s3.clone()))
        .await
        .expect("restart");
    let cookie = sign_in(&restarted).await;
    let (status, again) = call(
        &restarted,
        Request::builder()
            .uri(format!("/api/assets/{asset_id}/original"))
            .header("cookie", &cookie)
            .body(Body::empty())
            .unwrap(),
    )
    .await;
    assert_eq!(status, 200);
    assert_eq!(again, photo);

    let _ = std::fs::remove_dir_all(&dir);
}

fn uuid_like() -> String {
    use std::time::{SystemTime, UNIX_EPOCH};
    format!(
        "{}-{}",
        std::process::id(),
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    )
}
