//! The v4.0.0 admin config document. Object-storage credentials are not keys of this document.
//! `email` and `realtimeTranscoding` on the feature list stay false even when this document says otherwise.

use std::collections::{BTreeMap, HashMap};
use std::path::Path;
use std::sync::OnceLock;
use std::time::Duration;

use serde_json::{json, Map, Value};
use sqlx::SqlitePool;

use crate::config::StartupError;
use crate::db::{App, DbError};

const DEFAULTS_JSON: &str = include_str!("system_config_defaults.json");
const METADATA_KEY: &str = "system-config";

pub(crate) enum ConfigError {
    Db(DbError),
    Message(String),
    Validation(Vec<Value>),
}

impl ConfigError {
    fn message(text: impl Into<String>) -> Self {
        Self::Message(text.into())
    }
}

impl From<DbError> for ConfigError {
    fn from(error: DbError) -> Self {
        Self::Db(error)
    }
}

const CLIP_MODELS: &[&str] = &[
    "RN101__openai",
    "RN101__yfcc15m",
    "ViT-B-16__laion400m_e31",
    "ViT-B-16__laion400m_e32",
    "ViT-B-16__openai",
    "ViT-B-32__laion2b-s34b-b79k",
    "ViT-B-32__laion2b_e16",
    "ViT-B-32__laion400m_e31",
    "ViT-B-32__laion400m_e32",
    "ViT-B-32__openai",
    "XLM-Roberta-Base-ViT-B-32__laion5b_s13b_b90k",
    "XLM-Roberta-Large-Vit-B-32",
    "RN50x4__openai",
    "ViT-B-16-plus-240__laion400m_e31",
    "ViT-B-16-plus-240__laion400m_e32",
    "XLM-Roberta-Large-Vit-B-16Plus",
    "LABSE-Vit-L-14",
    "RN50x16__openai",
    "ViT-B-16-SigLIP-256__webli",
    "ViT-B-16-SigLIP-384__webli",
    "ViT-B-16-SigLIP-512__webli",
    "ViT-B-16-SigLIP-i18n-256__webli",
    "ViT-B-16-SigLIP__webli",
    "ViT-L-14-336__openai",
    "ViT-L-14-quickgelu__dfn2b",
    "ViT-L-14__laion2b-s32b-b82k",
    "ViT-L-14__laion400m_e31",
    "ViT-L-14__laion400m_e32",
    "ViT-L-14__openai",
    "XLM-Roberta-Large-Vit-L-14",
    "nllb-clip-base-siglip__mrl",
    "nllb-clip-base-siglip__v1",
    "RN50__cc12m",
    "RN50__openai",
    "RN50__yfcc15m",
    "RN50x64__openai",
    "ViT-H-14-378-quickgelu__dfn5b",
    "ViT-H-14-quickgelu__dfn5b",
    "ViT-H-14__laion2b-s32b-b79k",
    "ViT-L-16-SigLIP-256__webli",
    "ViT-L-16-SigLIP-384__webli",
    "ViT-g-14__laion2b-s12b-b42k",
    "XLM-Roberta-Large-ViT-H-14__frozen_laion5b_s13b_b90k",
    "ViT-SO400M-14-SigLIP-384__webli",
    "nllb-clip-large-siglip__mrl",
    "nllb-clip-large-siglip__v1",
    "ViT-B-16-SigLIP2__webli",
    "ViT-B-32-SigLIP2-256__webli",
    "ViT-L-16-SigLIP2-256__webli",
    "ViT-L-16-SigLIP2-384__webli",
    "ViT-L-16-SigLIP2-512__webli",
    "ViT-SO400M-14-SigLIP2__webli",
    "ViT-SO400M-14-SigLIP2-378__webli",
    "ViT-SO400M-16-SigLIP2-256__webli",
    "ViT-SO400M-16-SigLIP2-384__webli",
    "ViT-SO400M-16-SigLIP2-512__webli",
    "ViT-gopt-16-SigLIP2-256__webli",
    "ViT-gopt-16-SigLIP2-384__webli",
];

/// Embedding length for each name in `CLIP_MODELS`, from v3.3.6 `CLIP_MODEL_INFO`.
const CLIP_DIMS: &[usize] = &[
    512, 512, 512, 512, 512, 512, 512, 512, 512, 512, 512, 512, 640, 640, 640, 640, 768, 768, 768,
    768, 768, 768, 768, 768, 768, 768, 768, 768, 768, 768, 768, 768, 1024, 1024, 1024, 1024, 1024,
    1024, 1024, 1024, 1024, 1024, 1024, 1152, 1152, 1152, 768, 768, 1024, 1024, 1024, 1152, 1152,
    1152, 1152, 1152, 1536, 1536,
];

const _: () = assert!(CLIP_MODELS.len() == CLIP_DIMS.len());

pub(crate) fn clip_dimensions(name: &str) -> Option<usize> {
    let token = name.rsplit('/').next().unwrap_or("");
    if token.is_empty() {
        return None;
    }
    let cleaned = token.replace(':', "_");
    let index = CLIP_MODELS.iter().position(|model| *model == cleaned)?;
    CLIP_DIMS.get(index).copied()
}

const DATE_TOKENS: &[&str] = &[
    "s", "ss", "SSS", "m", "mm", "d", "dd", "W", "WW", "h", "hh", "H", "HH", "y", "yy", "M", "MM",
    "MMM", "MMMM",
];

pub(crate) fn storage_template_options() -> Value {
    json!({
        "secondOptions": ["s", "ss", "SSS"],
        "minuteOptions": ["m", "mm"],
        "dayOptions": ["d", "dd"],
        "weekOptions": ["W", "WW"],
        "hourOptions": ["h", "hh", "H", "HH"],
        "yearOptions": ["y", "yy"],
        "monthOptions": ["M", "MM", "MMM", "MMMM"],
        "presetOptions": [
            "{{y}}/{{y}}-{{MM}}-{{dd}}/{{filename}}",
            "{{y}}/{{MM}}-{{dd}}/{{filename}}",
            "{{y}}/{{MMMM}}-{{dd}}/{{filename}}",
            "{{y}}/{{MM}}/{{filename}}",
            "{{y}}/{{#if album}}{{album}}{{else}}Other/{{MM}}{{/if}}/{{filename}}",
            "{{#if album}}{{album-startDate-y}}/{{album}}{{else}}{{y}}/Other/{{MM}}{{/if}}/{{filename}}",
            "{{y}}/{{MMM}}/{{filename}}",
            "{{y}}/{{MMMM}}/{{filename}}",
            "{{y}}/{{MM}}/{{dd}}/{{filename}}",
            "{{y}}/{{MMMM}}/{{dd}}/{{filename}}",
            "{{y}}/{{y}}-{{MM}}/{{y}}-{{MM}}-{{dd}}/{{filename}}",
            "{{y}}-{{MM}}-{{dd}}/{{filename}}",
            "{{y}}-{{MMM}}-{{dd}}/{{filename}}",
            "{{y}}-{{MMMM}}-{{dd}}/{{filename}}",
            "{{y}}/{{y}}-{{MM}}/{{filename}}",
            "{{y}}/{{y}}-{{WW}}/{{filename}}",
            "{{y}}/{{y}}-{{MM}}-{{dd}}/{{assetId}}",
            "{{y}}/{{y}}-{{MM}}/{{assetId}}",
            "{{y}}/{{y}}-{{WW}}/{{assetId}}",
            "{{album}}/{{filename}}",
            "{{make}}/{{model}}/{{lensModel}}/{{filename}}"
        ]
    })
}

impl App {
    pub(crate) fn config_defaults(&self) -> Value {
        let mut defaults = base_defaults();
        if let Some(machine_learning) = defaults.get_mut("machineLearning") {
            machine_learning["enabled"] = json!(self.machine_learning_enabled());
            machine_learning["urls"] = json!([self.machine_learning_url()]);
        }
        defaults
    }

    pub(crate) async fn admin_config(&self) -> Result<Value, DbError> {
        Ok(self.resolved_config().await?.0)
    }

    pub(crate) async fn resolved_config(
        &self,
    ) -> Result<(Value, Vec<(String, Vec<Value>, bool)>), DbError> {
        let defaults = self.config_defaults();
        let stored = self.stored_config().await?;
        let database = sanitize_layer(&defaults, &stored, true);
        let mut merged = merge(&defaults, &database);
        let mut sources = layer_sources(&defaults, &database, "database");
        if let Some(file) = self.config_file_layer() {
            merged = merge(&merged, file);
            push_layer_sources(&mut sources, file, "file");
        }
        let env_layer = decode_overrides(&defaults, self.config_overrides());
        if env_layer
            .as_object()
            .is_some_and(|object| !object.is_empty())
        {
            merged = merge(&merged, &env_layer);
            push_layer_sources(&mut sources, &env_layer, "env");
        }
        Ok((finish_config(merged), sources))
    }

    pub(crate) async fn replace_admin_config(&self, body: &Value) -> Result<Value, ConfigError> {
        let defaults = self.config_defaults();
        let (current, sources) = self.resolved_config().await?;
        let incoming = document_or_error(&defaults, body)?;
        let locked: Vec<String> = sources
            .iter()
            .filter(|(_, _, editable)| !*editable)
            .map(|(key, _, _)| key.clone())
            .filter(|key| get_path(&incoming, key) != get_path(&current, key))
            .collect();
        if !locked.is_empty() {
            return Err(ConfigError::message(format!(
                "Cannot update properties set by the config file or an environment variable: {}",
                locked.join(", ")
            )));
        }
        validate_config(self, &current, &incoming).await?;
        let mut partial = diff_from_defaults(&defaults, &incoming);
        let stored = self.stored_config().await?;
        for (key, _, editable) in &sources {
            if *editable {
                continue;
            }
            if let Some(value) = get_path(&stored, key) {
                set_path(&mut partial, key, value.clone());
            } else {
                clear_path(&mut partial, key);
            }
        }
        self.write_config(&partial).await?;
        let saved = self.admin_config().await?;
        clear_clip_on_model_change(self, &current, &saved).await;
        Ok(saved)
    }

    pub(crate) fn feature_flags(&self, config: &Value) -> Value {
        let machine_learning = &config["machineLearning"];
        let enabled = machine_learning["enabled"].as_bool().unwrap_or(false);
        let clip = enabled
            && machine_learning["clip"]["enabled"]
                .as_bool()
                .unwrap_or(false);
        json!({
            "smartSearch": clip,
            "duplicateDetection": clip && machine_learning["duplicateDetection"]["enabled"].as_bool().unwrap_or(false),
            "configFile": self.config_file_locked(),
            "facialRecognition": enabled && machine_learning["facialRecognition"]["enabled"].as_bool().unwrap_or(false),
            "map": config["map"]["enabled"].as_bool().unwrap_or(false),
            "trash": config["trash"]["enabled"].as_bool().unwrap_or(false),
            "reverseGeocoding": config["reverseGeocoding"]["enabled"].as_bool().unwrap_or(false),
            "importFaces": config["metadata"]["faces"]["import"].as_bool().unwrap_or(false),
            "oauth": config["oauth"]["enabled"].as_bool().unwrap_or(false),
            "oauthAutoLaunch": config["oauth"]["autoLaunch"].as_bool().unwrap_or(false),
            "passwordLogin": config["passwordLogin"]["enabled"].as_bool().unwrap_or(true),
            "sidecar": true,
            "search": true,
            "email": false,
            "ocr": enabled && machine_learning["ocr"]["enabled"].as_bool().unwrap_or(false),
            "realtimeTranscoding": false,
        })
    }

    pub(crate) fn server_config_body(&self, config: &Value, onboarded: bool) -> Value {
        json!({
            "loginPageMessage": config["server"]["loginPageMessage"].as_str().unwrap_or(""),
            "trashDays": config["trash"]["days"].as_i64().unwrap_or(30),
            "userDeleteDelay": config["user"]["deleteDelay"].as_i64().unwrap_or(7),
            "oauthButtonText": config["oauth"]["buttonText"].as_str().unwrap_or("Login with OAuth"),
            "oauthAccountManagementUrl": config["oauth"]["accountManagementUrl"].as_str().unwrap_or(""),
            "isInitialized": true,
            "isOnboarded": onboarded,
            "externalDomain": config["server"]["externalDomain"].as_str().unwrap_or(""),
            "publicUsers": config["server"]["publicUsers"].as_bool().unwrap_or(true),
            "mapDarkStyleUrl": config["map"]["darkStyle"].as_str().unwrap_or(""),
            "mapLightStyleUrl": config["map"]["lightStyle"].as_str().unwrap_or(""),
            "maintenanceMode": false,
            "minFaces": config["machineLearning"]["facialRecognition"]["minFaces"].as_i64().unwrap_or(3),
        })
    }

    /// The login page reads this. It is the public slice of the admin document.
    pub(crate) fn public_config_body(&self, config: &Value) -> Value {
        json!({
            "ffmpeg": {
                "realtime": {
                    // The v3.4.2 player requests HLS when this is true. This server does not transcode.
                    "enabled": false,
                },
            },
            "map": {
                "enabled": config["map"]["enabled"].as_bool().unwrap_or(false),
                "lightStyle": config["map"]["lightStyle"].as_str().unwrap_or(""),
                "darkStyle": config["map"]["darkStyle"].as_str().unwrap_or(""),
            },
            "oauth": {
                "autoLaunch": config["oauth"]["autoLaunch"].as_bool().unwrap_or(false),
                "buttonText": config["oauth"]["buttonText"].as_str().unwrap_or("Login with OAuth"),
                "enabled": config["oauth"]["enabled"].as_bool().unwrap_or(false),
            },
            "passkey": {
                "enabled": false,
            },
            "passwordLogin": {
                "enabled": config["passwordLogin"]["enabled"].as_bool().unwrap_or(true),
            },
            "server": {
                "loginPageMessage": config["server"]["loginPageMessage"].as_str().unwrap_or(""),
            },
            "theme": {
                "customCss": config["theme"]["customCss"].as_str().unwrap_or(""),
            },
        })
    }

    /// The signed-in web UI reads this slice of the admin document.
    pub(crate) fn user_config_body(&self, config: &Value) -> Value {
        json!({
            "ffmpeg": {
                "realtime": {
                    "enabled": false,
                    "videoCodecs": config["ffmpeg"]["realtime"]["videoCodecs"].clone(),
                    "resolutions": config["ffmpeg"]["realtime"]["resolutions"].clone(),
                },
            },
            "image": {
                "thumbnail": { "size": config["image"]["thumbnail"]["size"].as_i64().unwrap_or(250) },
                "preview": { "size": config["image"]["preview"]["size"].as_i64().unwrap_or(1440) },
                "fullsize": { "enabled": false },
            },
            "machineLearning": {
                "enabled": config["machineLearning"]["enabled"].as_bool().unwrap_or(false),
                "clip": { "enabled": config["machineLearning"]["clip"]["enabled"].as_bool().unwrap_or(false) },
                "duplicateDetection": {
                    "enabled": config["machineLearning"]["duplicateDetection"]["enabled"].as_bool().unwrap_or(false),
                },
                "facialRecognition": {
                    "enabled": config["machineLearning"]["facialRecognition"]["enabled"].as_bool().unwrap_or(false),
                    "minFaces": config["machineLearning"]["facialRecognition"]["minFaces"].as_i64().unwrap_or(3),
                },
                "ocr": { "enabled": config["machineLearning"]["ocr"]["enabled"].as_bool().unwrap_or(false) },
            },
            "map": {
                "enabled": config["map"]["enabled"].as_bool().unwrap_or(false),
                "lightStyle": config["map"]["lightStyle"].as_str().unwrap_or(""),
                "darkStyle": config["map"]["darkStyle"].as_str().unwrap_or(""),
            },
            "notifications": {
                "smtp": { "enabled": false },
                "apprise": { "enabled": false },
            },
            "oauth": {
                "autoLaunch": config["oauth"]["autoLaunch"].as_bool().unwrap_or(false),
                "buttonText": config["oauth"]["buttonText"].as_str().unwrap_or("Login with OAuth"),
                "enabled": config["oauth"]["enabled"].as_bool().unwrap_or(false),
                "accountManagementUrl": config["oauth"]["accountManagementUrl"].as_str().unwrap_or(""),
            },
            "passkey": { "enabled": false },
            "passwordLogin": {
                "enabled": config["passwordLogin"]["enabled"].as_bool().unwrap_or(true),
            },
            "reverseGeocoding": {
                "enabled": config["reverseGeocoding"]["enabled"].as_bool().unwrap_or(false),
            },
            "server": {
                "externalDomain": config["server"]["externalDomain"].as_str().unwrap_or(""),
                "loginPageMessage": config["server"]["loginPageMessage"].as_str().unwrap_or(""),
                "publicUsers": config["server"]["publicUsers"].as_bool().unwrap_or(true),
            },
            "trash": {
                "enabled": config["trash"]["enabled"].as_bool().unwrap_or(true),
                "days": config["trash"]["days"].as_i64().unwrap_or(30),
            },
            "user": {
                "deleteDelay": config["user"]["deleteDelay"].as_i64().unwrap_or(7),
            },
        })
    }

    pub(crate) async fn config_fields_body(&self) -> Result<Value, DbError> {
        let (config, sources) = self.resolved_config().await?;
        let defaults = self.config_defaults();
        let mut fields = Vec::new();
        flatten_fields("", &config, &defaults, &sources, &mut fields);
        Ok(Value::Array(fields))
    }

    async fn stored_config(&self) -> Result<Value, DbError> {
        let value: Option<String> =
            sqlx::query_scalar("SELECT value FROM system_metadata WHERE key = ?")
                .bind(METADATA_KEY)
                .fetch_optional(self.pool())
                .await?;
        let Some(value) = value else {
            return Ok(json!({}));
        };
        Ok(serde_json::from_str(&value).unwrap_or_else(|_| json!({})))
    }

    async fn write_config(&self, partial: &Value) -> Result<(), DbError> {
        let text = partial.to_string();
        sqlx::query(
            "INSERT INTO system_metadata (key, value) VALUES (?, ?)
             ON CONFLICT(key) DO UPDATE SET value = excluded.value",
        )
        .bind(METADATA_KEY)
        .bind(text)
        .execute(self.pool())
        .await?;
        Ok(())
    }
}

pub(crate) fn load_config_file(path: &Path) -> Result<Value, StartupError> {
    let text = std::fs::read_to_string(path).map_err(StartupError::Io)?;
    let parsed = parse_config_text(&text).map_err(|error| {
        StartupError::Config(format!("Invalid config file {}: {error}", path.display()))
    })?;
    let defaults = base_defaults();
    let errors = layer_errors(&defaults, &parsed);
    if !errors.is_empty() {
        return Err(StartupError::Config(format!(
            "Invalid config file {}:\n{}",
            path.display(),
            errors.join("\n")
        )));
    }
    Ok(sanitize_layer(&defaults, &parsed, false))
}

pub(crate) fn validate_config_overrides(
    overrides: &std::collections::BTreeMap<String, String>,
) -> Result<(), StartupError> {
    let defaults = base_defaults();
    let mut errors = Vec::new();
    let known = env_paths(&defaults);
    for (name, value) in overrides {
        let Some(path) = known.get(name) else {
            eprintln!("Unknown configuration environment variable: {name}");
            continue;
        };
        if decode_override_value(&defaults, path, value).is_none() {
            errors.push(format!("  {name}={value}: invalid value"));
        }
    }
    if errors.is_empty() {
        Ok(())
    } else {
        Err(StartupError::Config(format!(
            "Invalid config environment variables:\n{}",
            errors.join("\n")
        )))
    }
}

pub(crate) async fn keep_clip_model_for_existing_instances(
    pool: &SqlitePool,
    user_count: i64,
) -> Result<(), StartupError> {
    let flag: Option<String> =
        sqlx::query_scalar("SELECT value FROM system_metadata WHERE key = ?")
            .bind("clip-default-v4")
            .fetch_optional(pool)
            .await
            .map_err(StartupError::Database)?;
    if flag.is_some() {
        return Ok(());
    }
    if user_count > 0 {
        let stored: Option<String> =
            sqlx::query_scalar("SELECT value FROM system_metadata WHERE key = ?")
                .bind(METADATA_KEY)
                .fetch_optional(pool)
                .await
                .map_err(StartupError::Database)?;
        let mut partial = stored
            .as_deref()
            .and_then(|text| serde_json::from_str::<Value>(text).ok())
            .unwrap_or_else(|| json!({}));
        if get_path(&partial, "machineLearning.clip.modelName").is_none() {
            set_path(
                &mut partial,
                "machineLearning.clip.modelName",
                json!("ViT-B-32__openai"),
            );
            let text = partial.to_string();
            sqlx::query(
                "INSERT INTO system_metadata (key, value) VALUES (?, ?)
                 ON CONFLICT(key) DO UPDATE SET value = excluded.value",
            )
            .bind(METADATA_KEY)
            .bind(text)
            .execute(pool)
            .await
            .map_err(StartupError::Database)?;
        }
    }
    sqlx::query(
        "INSERT INTO system_metadata (key, value) VALUES (?, ?)
         ON CONFLICT(key) DO UPDATE SET value = excluded.value",
    )
    .bind("clip-default-v4")
    .bind("true")
    .execute(pool)
    .await
    .map_err(StartupError::Database)?;
    Ok(())
}

fn base_defaults() -> Value {
    static PARSED: OnceLock<Value> = OnceLock::new();
    PARSED
        .get_or_init(|| serde_json::from_str(DEFAULTS_JSON).expect("admin config defaults parse"))
        .clone()
}

fn document_or_error(defaults: &Value, body: &Value) -> Result<Value, ConfigError> {
    let Value::Object(_) = body else {
        return Err(ConfigError::message("Invalid system config"));
    };
    let mut leaves = Vec::new();
    collect_leaves(defaults, "", &mut leaves);
    for (path, default_value) in leaves {
        let Some(incoming) = get_path(body, &path) else {
            return Err(ConfigError::message("Invalid system config"));
        };
        if !same_leaf(&path, default_value, incoming) {
            return Err(ConfigError::message("Invalid system config"));
        }
    }
    if let Some(domain) = body["server"]["externalDomain"].as_str() {
        normalize_domain(domain).map_err(ConfigError::message)?;
    }
    Ok(body.clone())
}

fn same_leaf(path: &str, default_value: &Value, incoming: &Value) -> bool {
    if path == "oauth.defaultStorageQuota" {
        return incoming.is_null()
            || incoming.as_i64().is_some_and(|number| number >= 0)
            || incoming.as_u64().is_some();
    }
    match (default_value, incoming) {
        (Value::Bool(_), Value::Bool(_)) | (Value::String(_), Value::String(_)) => true,
        (Value::Number(default_number), Value::Number(incoming_number)) => {
            if default_number.is_f64() && !default_number.is_i64() {
                incoming_number.as_f64().is_some()
            } else {
                incoming_number.as_i64().is_some() || incoming_number.as_u64().is_some()
            }
        }
        (Value::Array(defaults), Value::Array(incoming)) => match defaults.first() {
            Some(Value::Number(_)) => incoming.iter().all(|item| item.is_number()),
            Some(Value::String(_)) => incoming.iter().all(|item| item.is_string()),
            Some(_) => false,
            None => true,
        },
        (Value::Null, Value::Null) => true,
        _ => false,
    }
}

async fn validate_config(app: &App, current: &Value, incoming: &Value) -> Result<(), ConfigError> {
    let template = incoming["storageTemplate"]["template"]
        .as_str()
        .unwrap_or("");
    if !valid_storage_template(template) {
        return Err(ConfigError::message("Invalid storage template"));
    }
    let model = incoming["machineLearning"]["clip"]["modelName"]
        .as_str()
        .unwrap_or("");
    if !known_clip_model(model) {
        return Err(ConfigError::message(format!(
            "Unknown CLIP model: {model}. Please check the model name for typos and confirm this is a supported model."
        )));
    }
    if app.log_level_locked() && incoming["logging"] != current["logging"] {
        return Err(ConfigError::message(
            "Logging cannot be changed while the environment variable IMMICH_LOG_LEVEL is set.",
        ));
    }
    let smtp_on = incoming["notifications"]["smtp"]["enabled"]
        .as_bool()
        .unwrap_or(false);
    if smtp_on && incoming["notifications"]["smtp"] != current["notifications"]["smtp"] {
        verify_smtp(&incoming["notifications"]["smtp"]["transport"]).await?;
    }
    let mut issues = Vec::new();
    if let Some(timeout) = incoming["oauth"]["timeout"].as_i64() {
        if timeout < 1 {
            issues.push(json!({
                "code": "too_small",
                "path": ["oauth", "timeout"],
                "message": "Too small: expected number to be >=1",
                "minimum": 1,
                "inclusive": true,
            }));
        }
    }
    if let Some(issuer) = incoming["oauth"]["issuerUrl"].as_str() {
        if !issuer.is_empty() && !(issuer.starts_with("https://") || issuer.starts_with("http://"))
        {
            issues.push(json!({
                "code": "custom",
                "path": ["oauth", "issuerUrl"],
                "message": "Issuer URL must be an empty string or a valid URL",
            }));
        }
    }
    if !issues.is_empty() {
        return Err(ConfigError::Validation(issues));
    }
    Ok(())
}

async fn verify_smtp(transport: &Value) -> Result<(), ConfigError> {
    let host = transport["host"].as_str().unwrap_or("").trim();
    let port = transport["port"].as_u64().unwrap_or(0);
    if host.is_empty() || port == 0 || port > u16::MAX as u64 {
        return Err(ConfigError::message("Invalid SMTP configuration"));
    }
    let address = format!("{host}:{port}");
    match tokio::time::timeout(
        Duration::from_secs(3),
        tokio::net::TcpStream::connect(&address),
    )
    .await
    {
        Ok(Ok(_)) => Ok(()),
        _ => Err(ConfigError::message("Invalid SMTP configuration")),
    }
}

async fn clear_clip_on_model_change(app: &App, previous: &Value, saved: &Value) {
    let enabled = saved["machineLearning"]["enabled"]
        .as_bool()
        .unwrap_or(false)
        && saved["machineLearning"]["clip"]["enabled"]
            .as_bool()
            .unwrap_or(false);
    let previous_name = previous["machineLearning"]["clip"]["modelName"].as_str();
    let saved_name = saved["machineLearning"]["clip"]["modelName"].as_str();
    if !enabled || previous_name == saved_name {
        return;
    }
    let table: Option<String> = sqlx::query_scalar(
        "SELECT name FROM sqlite_master WHERE type = 'table' AND name = 'asset_clip'",
    )
    .fetch_optional(app.pool())
    .await
    .ok()
    .flatten();
    if table.is_none() {
        return;
    }
    let _ = sqlx::query("DELETE FROM asset_clip")
        .execute(app.pool())
        .await;
}

fn known_clip_model(name: &str) -> bool {
    let Some(token) = name.rsplit('/').next() else {
        return false;
    };
    if token.is_empty() {
        return false;
    }
    let cleaned = token.replace(':', "_");
    CLIP_MODELS.contains(&cleaned.as_str())
}

fn valid_storage_template(template: &str) -> bool {
    let bytes = template.as_bytes();
    let mut index = 0;
    while index < bytes.len() {
        if bytes[index] != b'{' {
            index += 1;
            continue;
        }
        if index + 1 >= bytes.len() || bytes[index + 1] != b'{' {
            return false;
        }
        let Some(end) = template[index + 2..].find("}}") else {
            return false;
        };
        let token = template[index + 2..index + 2 + end].trim();
        if !known_template_token(token) {
            return false;
        }
        index += 2 + end + 2;
    }
    true
}

fn known_template_token(token: &str) -> bool {
    let trimmed = token.trim();
    let closing = trimmed.starts_with('/');
    let token = trimmed.trim_start_matches(['#', '/']).trim();
    if token.is_empty() {
        return false;
    }
    let mut parts = token.split_whitespace();
    let name = parts.next().unwrap_or("");
    let argument = parts.next();
    if parts.next().is_some() {
        return false;
    }
    if matches!(name, "if" | "unless" | "each" | "with") {
        if closing {
            return argument.is_none();
        }
        return argument.is_some_and(known_template_name);
    }
    if name == "else" {
        return argument.is_none();
    }
    argument.is_none() && known_template_name(name)
}

fn known_template_name(name: &str) -> bool {
    matches!(
        name,
        "filename"
            | "ext"
            | "filetype"
            | "filetypefull"
            | "assetId"
            | "assetIdShort"
            | "album"
            | "make"
            | "model"
            | "lensModel"
    ) || DATE_TOKENS.contains(&name)
        || album_date_token(name)
}

fn album_date_token(name: &str) -> bool {
    let Some(token) = name
        .strip_prefix("album-startDate-")
        .or_else(|| name.strip_prefix("album-endDate-"))
    else {
        return false;
    };
    DATE_TOKENS.contains(&token)
}

fn finish_config(mut config: Value) -> Value {
    if let Some(domain) = config["server"]["externalDomain"].as_str() {
        if let Ok(normalized) = normalize_domain(domain) {
            config["server"]["externalDomain"] = json!(normalized);
        }
    }
    include_target_codec(&mut config, "targetVideoCodec", "acceptedVideoCodecs");
    include_target_codec(&mut config, "targetAudioCodec", "acceptedAudioCodecs");
    config
}

fn include_target_codec(config: &mut Value, target_key: &str, accepted_key: &str) {
    let Some(target) = config["ffmpeg"][target_key].as_str().map(str::to_string) else {
        return;
    };
    let Some(accepted) = config["ffmpeg"][accepted_key].as_array_mut() else {
        return;
    };
    if !accepted
        .iter()
        .any(|item| item.as_str() == Some(target.as_str()))
    {
        accepted.push(json!(target));
    }
}

fn normalize_domain(value: &str) -> Result<String, String> {
    if value.is_empty() {
        return Ok(String::new());
    }
    let (scheme, rest) = if let Some(rest) = value.strip_prefix("https://") {
        ("https", rest)
    } else if let Some(rest) = value.strip_prefix("http://") {
        ("http", rest)
    } else {
        return Err("External domain must be an empty string or a valid URL".to_string());
    };
    let authority = rest.split(['/', '?', '#']).next().unwrap_or("");
    if authority.is_empty() || authority.contains(' ') {
        return Err("External domain must be an empty string or a valid URL".to_string());
    }
    let (userinfo, host) = match authority.rsplit_once('@') {
        Some((userinfo, host)) if !host.is_empty() => (Some(userinfo), host),
        _ => (None, authority),
    };
    if host.is_empty() {
        return Err("External domain must be an empty string or a valid URL".to_string());
    }
    if let Some(userinfo) = userinfo {
        if let Some((user, password)) = userinfo.split_once(':') {
            if !user.is_empty() && !password.is_empty() {
                return Ok(format!("{scheme}://{user}:{password}@{host}"));
            }
        }
    }
    Ok(format!("{scheme}://{host}"))
}

fn diff_from_defaults(defaults: &Value, incoming: &Value) -> Value {
    let mut leaves = Vec::new();
    collect_leaves(defaults, "", &mut leaves);
    let mut partial = json!({});
    for (path, default_value) in leaves {
        let Some(incoming_value) = get_path(incoming, &path) else {
            continue;
        };
        if incoming_value.is_null() || incoming_value.as_str().is_some_and(str::is_empty) {
            continue;
        }
        if incoming_value == default_value {
            continue;
        }
        set_path(&mut partial, &path, incoming_value.clone());
    }
    partial
}

fn merge(defaults: &Value, partial: &Value) -> Value {
    let mut merged = defaults.clone();
    let mut leaves = Vec::new();
    collect_leaves(partial, "", &mut leaves);
    for (path, value) in leaves {
        set_path(&mut merged, &path, value.clone());
    }
    merged
}

fn collect_leaves<'a>(value: &'a Value, path: &str, out: &mut Vec<(String, &'a Value)>) {
    let Value::Object(map) = value else {
        return;
    };
    let mut keys: Vec<&String> = map.keys().collect();
    keys.sort();
    for key in keys {
        let child = &map[key];
        let next = if path.is_empty() {
            key.clone()
        } else {
            format!("{path}.{key}")
        };
        if child.is_object() {
            collect_leaves(child, &next, out);
        } else {
            out.push((next, child));
        }
    }
}

fn get_path<'a>(value: &'a Value, path: &str) -> Option<&'a Value> {
    let mut current = value;
    for part in path.split('.') {
        current = current.get(part)?;
    }
    Some(current)
}

fn set_path(node: &mut Value, path: &str, value: Value) {
    let Some((key, rest)) = path.split_once('.') else {
        if let Value::Object(map) = node {
            map.insert(path.to_string(), value);
        }
        return;
    };
    if let Value::Object(map) = node {
        let child = map.entry(key.to_string()).or_insert_with(|| json!({}));
        set_path(child, rest, value);
    }
}

pub(crate) fn parse_yaml(text: &str) -> Result<Value, String> {
    let lines = yaml_lines(text)?;
    let (value, next) = parse_block(&lines, 0)?;
    if next != lines.len() {
        return Err("yaml did not consume every line".to_string());
    }
    Ok(value)
}

struct YamlLine {
    indent: usize,
    text: String,
}

fn yaml_lines(text: &str) -> Result<Vec<YamlLine>, String> {
    let mut lines = Vec::new();
    for raw in text.lines() {
        if raw.trim().is_empty() || raw.trim_start().starts_with('#') {
            continue;
        }
        if raw.starts_with('\t') {
            return Err("yaml tabs are not supported".to_string());
        }
        let indent = raw
            .chars()
            .take_while(|character| *character == ' ')
            .count();
        let text = strip_yaml_comment(raw.trim()).trim().to_string();
        if text.is_empty() {
            continue;
        }
        lines.push(YamlLine { indent, text });
    }
    Ok(lines)
}

fn strip_yaml_comment(text: &str) -> &str {
    let mut quote: Option<char> = None;
    let bytes = text.as_bytes();
    let mut index = 0;
    while index < bytes.len() {
        let character = bytes[index] as char;
        if quote.is_some() {
            if character == quote.unwrap() {
                quote = None;
            }
            index += 1;
            continue;
        }
        if character == '"' || character == '\'' {
            quote = Some(character);
            index += 1;
            continue;
        }
        if character == '#' && (index == 0 || bytes[index - 1] == b' ') {
            return text[..index].trim_end();
        }
        index += 1;
    }
    text
}

fn parse_block(lines: &[YamlLine], index: usize) -> Result<(Value, usize), String> {
    if index >= lines.len() {
        return Ok((json!({}), index));
    }
    if lines[index].text.starts_with("- ") || lines[index].text == "-" {
        parse_list(lines, index)
    } else {
        parse_map(lines, index)
    }
}

fn parse_map(lines: &[YamlLine], index: usize) -> Result<(Value, usize), String> {
    let indent = lines[index].indent;
    let mut map = Map::new();
    let mut cursor = index;
    while cursor < lines.len()
        && lines[cursor].indent == indent
        && !lines[cursor].text.starts_with('-')
    {
        let (key, inline) = split_yaml_key(&lines[cursor].text)?;
        cursor += 1;
        let value = if inline.is_empty() {
            if cursor < lines.len() && lines[cursor].indent > indent {
                let (child, next) = parse_block(lines, cursor)?;
                cursor = next;
                child
            } else {
                Value::Null
            }
        } else {
            parse_scalar(inline)?
        };
        map.insert(key, value);
    }
    Ok((Value::Object(map), cursor))
}

fn parse_list(lines: &[YamlLine], index: usize) -> Result<(Value, usize), String> {
    let indent = lines[index].indent;
    let mut items = Vec::new();
    let mut cursor = index;
    while cursor < lines.len()
        && lines[cursor].indent == indent
        && (lines[cursor].text.starts_with("- ") || lines[cursor].text == "-")
    {
        let rest = lines[cursor].text.trim_start_matches("- ").trim();
        let rest = if lines[cursor].text == "-" { "" } else { rest };
        cursor += 1;
        if rest.is_empty() {
            if cursor < lines.len() && lines[cursor].indent > indent {
                let (child, next) = parse_block(lines, cursor)?;
                cursor = next;
                items.push(child);
            } else {
                items.push(Value::Null);
            }
        } else {
            items.push(parse_scalar(rest)?);
        }
    }
    Ok((Value::Array(items), cursor))
}

fn split_yaml_key(text: &str) -> Result<(String, &str), String> {
    let Some((key, value)) = text.split_once(':') else {
        return Err(format!("yaml key missing: {text}"));
    };
    let key = key.trim();
    if key.is_empty() {
        return Err("yaml key is empty".to_string());
    }
    Ok((key.to_string(), value.trim()))
}

fn parse_scalar(text: &str) -> Result<Value, String> {
    if text == "null" || text == "~" || text == "Null" {
        return Ok(Value::Null);
    }
    if text == "true" || text == "True" {
        return Ok(Value::Bool(true));
    }
    if text == "false" || text == "False" {
        return Ok(Value::Bool(false));
    }
    if let Some(quoted) = text
        .strip_prefix('"')
        .and_then(|rest| rest.strip_suffix('"'))
    {
        return Ok(Value::String(quoted.to_string()));
    }
    if let Some(quoted) = text
        .strip_prefix('\'')
        .and_then(|rest| rest.strip_suffix('\''))
    {
        return Ok(Value::String(quoted.to_string()));
    }
    if let Ok(number) = text.parse::<i64>() {
        return Ok(json!(number));
    }
    if text.contains('.') {
        if let Ok(number) = text.parse::<f64>() {
            return Ok(json!(number));
        }
    }
    Ok(Value::String(text.to_string()))
}

fn flatten_fields(
    prefix: &str,
    value: &Value,
    defaults: &Value,
    sources: &[(String, Vec<Value>, bool)],
    out: &mut Vec<Value>,
) {
    match value {
        Value::Object(map) => {
            for (key, child) in map {
                let path = if prefix.is_empty() {
                    key.clone()
                } else {
                    format!("{prefix}.{key}")
                };
                flatten_fields(&path, child, defaults, sources, out);
            }
        }
        _ => {
            let default = pointer(defaults, prefix).cloned().unwrap_or(Value::Null);
            let (field_sources, editable) = sources
                .iter()
                .find(|(key, _, _)| key == prefix)
                .map(|(_, items, editable)| (items.clone(), *editable))
                .unwrap_or_else(|| {
                    (
                        vec![json!({ "source": "default", "value": default.clone() })],
                        true,
                    )
                });
            out.push(json!({
                "key": prefix,
                "envName": env_name(prefix),
                "value": value,
                "sources": field_sources,
                "isEditable": editable,
            }));
        }
    }
}

fn parse_config_text(text: &str) -> Result<Value, String> {
    let trimmed = text.trim_start();
    if trimmed.starts_with('{') {
        serde_json::from_str(trimmed).map_err(|error| error.to_string())
    } else {
        parse_yaml(text)
    }
}

fn layer_errors(defaults: &Value, partial: &Value) -> Vec<String> {
    let mut leaves = Vec::new();
    collect_leaves(partial, "", &mut leaves);
    let mut errors = Vec::new();
    for (path, value) in leaves {
        let Some(default_value) = get_path(defaults, &path) else {
            continue;
        };
        if !same_leaf(&path, default_value, value) {
            errors.push(format!("  {path}: invalid value"));
        }
    }
    errors
}

fn sanitize_layer(defaults: &Value, partial: &Value, log_invalid: bool) -> Value {
    let mut leaves = Vec::new();
    collect_leaves(partial, "", &mut leaves);
    let mut clean = json!({});
    for (path, value) in leaves {
        let Some(default_value) = get_path(defaults, &path) else {
            continue;
        };
        if same_leaf(&path, default_value, value) {
            set_path(&mut clean, &path, value.clone());
        } else if log_invalid {
            eprintln!("Ignoring invalid database config: {path}");
        }
    }
    clean
}

fn layer_sources(
    defaults: &Value,
    database: &Value,
    source: &str,
) -> Vec<(String, Vec<Value>, bool)> {
    let mut leaves = Vec::new();
    collect_leaves(defaults, "", &mut leaves);
    leaves
        .into_iter()
        .map(|(path, default_value)| {
            let mut items = vec![json!({ "source": "default", "value": default_value })];
            if let Some(value) = get_path(database, &path) {
                items.push(json!({ "source": source, "value": value }));
            }
            (path, items, true)
        })
        .collect()
}

fn push_layer_sources(sources: &mut [(String, Vec<Value>, bool)], layer: &Value, source: &str) {
    for (path, items, editable) in sources {
        if let Some(value) = get_path(layer, path) {
            items.push(json!({ "source": source, "value": value }));
            *editable = false;
        }
    }
}

fn decode_overrides(defaults: &Value, overrides: &BTreeMap<String, String>) -> Value {
    let known = env_paths(defaults);
    let mut layer = json!({});
    for (name, value) in overrides {
        let Some(path) = known.get(name) else {
            continue;
        };
        if let Some(decoded) = decode_override_value(defaults, path, value) {
            set_path(&mut layer, path, decoded);
        }
    }
    layer
}

fn decode_override_value(defaults: &Value, path: &str, value: &str) -> Option<Value> {
    let default_value = get_path(defaults, path)?;
    let mut candidates = vec![Value::String(value.to_string())];
    if let Ok(parsed) = serde_json::from_str::<Value>(value) {
        candidates.push(parsed);
    }
    if value.contains(',') {
        candidates.push(Value::Array(
            value
                .split(',')
                .map(|item| Value::String(item.trim().to_string()))
                .filter(|item| item.as_str().is_some_and(|text| !text.is_empty()))
                .collect(),
        ));
    }
    for candidate in candidates {
        let coerced = coerce_leaf(default_value, &candidate);
        if same_leaf(path, default_value, &coerced) {
            return Some(coerced);
        }
    }
    None
}

fn coerce_leaf(default_value: &Value, incoming: &Value) -> Value {
    match (default_value, incoming) {
        (Value::Bool(_), Value::String(text)) if text == "true" => json!(true),
        (Value::Bool(_), Value::String(text)) if text == "false" => json!(false),
        (Value::Number(number), Value::String(text)) => {
            if number.is_f64() && !number.is_i64() {
                text.parse::<f64>()
                    .ok()
                    .map(|value| json!(value))
                    .unwrap_or_else(|| incoming.clone())
            } else {
                text.parse::<i64>()
                    .ok()
                    .map(|value| json!(value))
                    .unwrap_or_else(|| incoming.clone())
            }
        }
        (Value::Array(_), Value::String(text)) => Value::Array(
            text.split(',')
                .map(|item| Value::String(item.trim().to_string()))
                .filter(|item| item.as_str().is_some_and(|part| !part.is_empty()))
                .collect(),
        ),
        _ => incoming.clone(),
    }
}

fn env_paths(defaults: &Value) -> HashMap<String, String> {
    let mut leaves = Vec::new();
    collect_leaves(defaults, "", &mut leaves);
    leaves
        .into_iter()
        .map(|(path, _)| (env_name(&path), path))
        .collect()
}

fn env_name(path: &str) -> String {
    let mut name = String::from("IMMICH_CONFIG_");
    for (index, part) in path.split('.').enumerate() {
        if index > 0 {
            name.push('_');
        }
        for (offset, ch) in part.chars().enumerate() {
            if ch.is_uppercase() && offset > 0 {
                name.push('_');
            }
            name.push(ch.to_ascii_uppercase());
        }
    }
    name
}

fn clear_path(node: &mut Value, path: &str) {
    let Some((key, rest)) = path.split_once('.') else {
        if let Value::Object(map) = node {
            map.remove(path);
        }
        return;
    };
    if let Some(child) = node.get_mut(key) {
        clear_path(child, rest);
    }
}

fn pointer<'a>(value: &'a Value, path: &str) -> Option<&'a Value> {
    let mut current = value;
    for part in path.split('.') {
        current = current.get(part)?;
    }
    Some(current)
}
