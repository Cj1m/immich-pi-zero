//! Original upload, asset documents, trash, and stacks.
//! `libraryId` stays null. A duplicate checksum, including one in the trash, returns the existing Asset.

use base64::Engine;
use serde_json::{json, Value};

use crate::db::{new_id, new_update_id, now_iso, App, DbError};
use crate::exif_meta::{self, ExifMeta};
use crate::thumbs::{self, ThumbFiles};

const ASSET_SQL: &str = "SELECT
    asset.id AS id,
    asset.ownerId AS owner_id,
    asset.type AS asset_type,
    asset.originalPath AS original_path,
    asset.originalFileName AS original_file_name,
    asset.originalMimeType AS original_mime_type,
    asset.fileCreatedAt AS file_created_at,
    asset.fileModifiedAt AS file_modified_at,
    asset.localDateTime AS local_date_time,
    asset.isFavorite AS is_favorite,
    asset.duration AS duration,
    asset.checksum AS checksum,
    asset.livePhotoVideoId AS live_photo_video_id,
    asset.thumbhash AS thumbhash,
    asset.deletedAt AS deleted_at,
    asset.stackId AS stack_id,
    asset.duplicateId AS duplicate_id,
    asset.visibility AS visibility,
    asset.width AS width,
    asset.height AS height,
    asset.isEdited AS is_edited,
    asset.isOffline AS is_offline,
    asset.createdAt AS created_at,
    asset.updatedAt AS updated_at,
    asset.updateId AS update_id,
    asset_exif.fileSizeInByte AS file_size,
    asset_exif.description AS description,
    asset_exif.make AS make,
    asset_exif.model AS model,
    asset_exif.orientation AS orientation,
    asset_exif.dateTimeOriginal AS date_time_original,
    asset_exif.modifyDate AS modify_date,
    asset_exif.timeZone AS time_zone,
    asset_exif.lensModel AS lens_model,
    asset_exif.fNumber AS f_number,
    asset_exif.focalLength AS focal_length,
    asset_exif.iso AS iso,
    asset_exif.exposureTime AS exposure_time,
    asset_exif.latitude AS latitude,
    asset_exif.longitude AS longitude,
    asset_exif.city AS city,
    asset_exif.state AS state,
    asset_exif.country AS country,
    asset_exif.projectionType AS projection_type,
    asset_exif.rating AS rating,
    asset_exif.exifImageWidth AS exif_width,
    asset_exif.exifImageHeight AS exif_height
FROM asset
LEFT JOIN asset_exif ON asset_exif.assetId = asset.id";

#[derive(Debug, sqlx::FromRow)]
pub(crate) struct AssetRecord {
    pub id: String,
    pub owner_id: String,
    pub asset_type: String,
    pub original_path: String,
    pub original_file_name: String,
    pub original_mime_type: String,
    pub file_created_at: String,
    pub file_modified_at: String,
    pub local_date_time: String,
    pub is_favorite: i64,
    pub duration: Option<i64>,
    pub checksum: Vec<u8>,
    pub live_photo_video_id: Option<String>,
    pub thumbhash: Option<Vec<u8>>,
    pub deleted_at: Option<String>,
    pub stack_id: Option<String>,
    pub duplicate_id: Option<String>,
    pub visibility: String,
    pub width: Option<i64>,
    pub height: Option<i64>,
    pub is_edited: i64,
    pub is_offline: i64,
    pub created_at: String,
    pub updated_at: String,
    pub update_id: String,
    pub file_size: Option<i64>,
    pub description: Option<String>,
    pub make: Option<String>,
    pub model: Option<String>,
    pub orientation: Option<String>,
    pub date_time_original: Option<String>,
    pub modify_date: Option<String>,
    pub time_zone: Option<String>,
    pub lens_model: Option<String>,
    pub f_number: Option<f64>,
    pub focal_length: Option<f64>,
    pub iso: Option<i64>,
    pub exposure_time: Option<String>,
    pub latitude: Option<f64>,
    pub longitude: Option<f64>,
    pub city: Option<String>,
    pub state: Option<String>,
    pub country: Option<String>,
    pub projection_type: Option<String>,
    pub rating: Option<i64>,
    pub exif_width: Option<i64>,
    pub exif_height: Option<i64>,
}

pub struct IncomingOriginal {
    pub temp_path: std::path::PathBuf,
    pub checksum: Vec<u8>,
    pub byte_size: i64,
    pub filename: String,
    pub file_created_at: String,
    pub file_modified_at: String,
    pub is_favorite: bool,
    pub duration_ms: Option<i64>,
    pub visibility: String,
    pub live_photo_video_id: Option<String>,
    pub sidecar_temp: Option<std::path::PathBuf>,
}

pub enum IngestResult {
    Created(String),
    Duplicate(String),
}

pub fn classify_filename(filename: &str) -> (&'static str, &'static str) {
    let extension = filename
        .rsplit('.')
        .next()
        .unwrap_or("")
        .to_ascii_lowercase();
    match extension.as_str() {
        "jpg" | "jpeg" | "jfif" | "jpe" | "insp" | "mpo" => ("IMAGE", "image/jpeg"),
        "png" => ("IMAGE", "image/png"),
        "gif" => ("IMAGE", "image/gif"),
        "webp" => ("IMAGE", "image/webp"),
        "bmp" => ("IMAGE", "image/bmp"),
        "avif" => ("IMAGE", "image/avif"),
        "jxl" => ("IMAGE", "image/jxl"),
        "heic" => ("IMAGE", "image/heic"),
        "heif" | "hif" => ("IMAGE", "image/heif"),
        "dng" => ("IMAGE", "image/dng"),
        "tif" | "tiff" => ("IMAGE", "image/tiff"),
        "nef" | "nrw" => ("IMAGE", "image/nef"),
        "arw" | "sr2" | "srf" => ("IMAGE", "image/arw"),
        "cr2" => ("IMAGE", "image/cr2"),
        "cr3" => ("IMAGE", "image/cr3"),
        "raf" => ("IMAGE", "image/raf"),
        "rw2" => ("IMAGE", "image/rw2"),
        "orf" | "ori" => ("IMAGE", "image/orf"),
        "pef" => ("IMAGE", "image/pef"),
        "srw" => ("IMAGE", "image/srw"),
        "raw" => ("IMAGE", "image/raw"),
        "rwl" => ("IMAGE", "image/rwl"),
        "3fr" => ("IMAGE", "image/3fr"),
        "fff" => ("IMAGE", "image/fff"),
        "erf" => ("IMAGE", "image/erf"),
        "kdc" | "dcr" | "k25" => ("IMAGE", "image/kdc"),
        "mrw" => ("IMAGE", "image/mrw"),
        "x3f" => ("IMAGE", "image/x3f"),
        "iiq" | "cap" => ("IMAGE", "image/iiq"),
        "ari" => ("IMAGE", "image/ari"),
        "crw" => ("IMAGE", "image/crw"),
        "psd" => ("IMAGE", "image/vnd.adobe.photoshop"),
        "jp2" => ("IMAGE", "image/jp2"),
        "svg" => ("IMAGE", "image/svg"),
        "mp4" | "m4v" => ("VIDEO", "video/mp4"),
        "mov" => ("VIDEO", "video/quicktime"),
        "mkv" => ("VIDEO", "video/x-matroska"),
        "webm" => ("VIDEO", "video/webm"),
        "avi" => ("VIDEO", "video/x-msvideo"),
        "mp3" => ("AUDIO", "audio/mpeg"),
        "wav" => ("AUDIO", "audio/wav"),
        "m4a" => ("AUDIO", "audio/mp4"),
        _ => ("OTHER", "application/octet-stream"),
    }
}

pub fn checksum_base64(bytes: &[u8]) -> String {
    base64::engine::general_purpose::STANDARD.encode(bytes)
}

pub fn decode_checksum(value: &str) -> Option<Vec<u8>> {
    let bytes = if value.len() == 28 {
        base64::engine::general_purpose::STANDARD
            .decode(value)
            .ok()?
    } else {
        hex::decode(value).ok()?
    };
    if bytes.len() == 20 {
        Some(bytes)
    } else {
        None
    }
}

impl App {
    pub async fn ingest_original(
        &self,
        owner_id: &str,
        quota_size: Option<i64>,
        file: &IncomingOriginal,
    ) -> Result<IngestResult, DbError> {
        if let Some(limit) = quota_size {
            let usage = self.quota_usage(owner_id).await?;
            if usage.saturating_add(file.byte_size) > limit {
                return Err(DbError::Quota);
            }
        }
        if let Some(existing) = self.find_by_checksum(owner_id, &file.checksum).await? {
            return Ok(IngestResult::Duplicate(existing));
        }

        let asset_id = new_id();
        let key = format!("{owner_id}/{asset_id}/original");
        let (asset_type, mime) = classify_filename(&file.filename);
        if self.store().defers_upload() {
            return self
                .ingest_deferred(owner_id, file, asset_id, key, asset_type, mime)
                .await;
        }
        let (thumbs, exif) =
            generate_thumbs(self.data_dir(), &asset_id, &file.temp_path, asset_type).await;
        let sidecar_key = file.sidecar_temp.as_ref().map(|_| format!("{key}.xmp"));

        if let Err(error) = self.store().put_file(&key, &file.temp_path, mime).await {
            thumbs::remove_thumbs(self.data_dir(), &asset_id);
            return Err(error.into());
        }
        if let (Some(sidecar), Some(sidecar_key)) = (&file.sidecar_temp, &sidecar_key) {
            if let Err(error) = self
                .store()
                .put_file(sidecar_key, sidecar, "application/xml")
                .await
            {
                let _ = self.store().delete(&key).await;
                thumbs::remove_thumbs(self.data_dir(), &asset_id);
                return Err(error.into());
            }
        }

        if let Err(error) = self
            .commit_original(
                owner_id,
                &asset_id,
                asset_type,
                &key,
                mime,
                file,
                &thumbs,
                &exif,
                sidecar_key.as_deref(),
            )
            .await
        {
            let _ = self.store().delete(&key).await;
            if let Some(sidecar_key) = &sidecar_key {
                let _ = self.store().delete(sidecar_key).await;
            }
            thumbs::remove_thumbs(self.data_dir(), &asset_id);
            if is_unique(&error) {
                if let Some(existing) = self.find_by_checksum(owner_id, &file.checksum).await? {
                    return Ok(IngestResult::Duplicate(existing));
                }
            }
            return Err(error);
        }
        Ok(IngestResult::Created(asset_id))
    }

    /// The phone has 60 seconds to see a reply after the body arrives. Keep the bytes on the Pi,
    /// answer, then seal and PUT. A poster that is still running is stored by the background task.
    async fn ingest_deferred(
        &self,
        owner_id: &str,
        file: &IncomingOriginal,
        asset_id: String,
        key: String,
        asset_type: &str,
        mime: &str,
    ) -> Result<IngestResult, DbError> {
        let original = crate::spool::original_file(self.data_dir(), &asset_id);
        if let Err(error) = crate::spool::move_file(&file.temp_path, &original).await {
            crate::spool::remove_directory(self.data_dir(), &asset_id);
            return Err(error);
        }
        if let Some(sidecar) = &file.sidecar_temp {
            let dest = crate::spool::sidecar_file(self.data_dir(), &asset_id);
            if let Err(error) = crate::spool::move_file(sidecar, &dest).await {
                crate::spool::remove_directory(self.data_dir(), &asset_id);
                return Err(error);
            }
        }

        let data_dir = self.data_dir().to_path_buf();
        let thumb_id = asset_id.clone();
        let source = original.clone();
        let kind = asset_type.to_string();
        // Metadata has to be on the asset before the upload response. A timeout
        // here used to commit an empty EXIF row and fill thumbs in later.
        let (thumbs, exif) = generate_thumbs(&data_dir, &thumb_id, &source, &kind).await;
        let sidecar_key = file.sidecar_temp.as_ref().map(|_| format!("{key}.xmp"));
        if let Err(error) = self
            .commit_original(
                owner_id,
                &asset_id,
                asset_type,
                &key,
                mime,
                file,
                &thumbs,
                &exif,
                sidecar_key.as_deref(),
            )
            .await
        {
            crate::spool::remove_directory(self.data_dir(), &asset_id);
            thumbs::remove_thumbs(self.data_dir(), &asset_id);
            if is_unique(&error) {
                if let Some(existing) = self.find_by_checksum(owner_id, &file.checksum).await? {
                    return Ok(IngestResult::Duplicate(existing));
                }
            }
            return Err(error);
        }

        let app = self.clone();
        let background_id = asset_id.clone();
        tokio::spawn(async move {
            app.finish_spooled_upload(background_id).await;
        });
        Ok(IngestResult::Created(asset_id))
    }

    #[allow(clippy::too_many_arguments)]
    async fn commit_original(
        &self,
        owner_id: &str,
        asset_id: &str,
        asset_type: &str,
        key: &str,
        mime: &str,
        file: &IncomingOriginal,
        thumbs: &Option<ThumbFiles>,
        exif: &ExifMeta,
        sidecar_key: Option<&str>,
    ) -> Result<(), DbError> {
        let now = now_iso();
        let update_id = new_update_id();
        let (width, height, exif_width, exif_height) = image_dimensions(thumbs, exif);
        insert_asset(
            self,
            asset_id,
            owner_id,
            asset_type,
            key,
            &file.filename,
            mime,
            file,
            &update_id,
            &now,
            width,
            height,
            exif_width,
            exif_height,
            exif,
            sidecar_key,
            thumbs.as_ref(),
        )
        .await?;
        if asset_type == "IMAGE" && thumbs.is_some() && file.visibility != "hidden" {
            let preview = self
                .data_dir()
                .join("thumbs")
                .join(asset_id)
                .join("preview.jpg");
            if let Err(error) = crate::ml::encode_asset_clip(self, asset_id, &preview).await {
                eprintln!("clip encode: {error}");
            } else if let Err(error) = self.detect_duplicates(asset_id, false).await {
                eprintln!("duplicate detection: {error:?}");
            }
        }
        self.run_asset_workflows(owner_id, asset_id, "AssetCreate")
            .await;
        self.run_asset_workflows(owner_id, asset_id, "AssetMetadataExtraction")
            .await;
        Ok(())
    }

    /// Upload every spooled original that still has an asset row. Orphan directories are removed.
    pub async fn resume_spooled_uploads(&self) {
        let root = self.data_dir().join("spool");
        let mut dir = match tokio::fs::read_dir(&root).await {
            Ok(dir) => dir,
            Err(_) => return,
        };
        let mut ids = Vec::new();
        while let Ok(Some(entry)) = dir.next_entry().await {
            let name = entry.file_name().to_string_lossy().to_string();
            if uuid::Uuid::parse_str(&name).is_err()
                || !crate::spool::original_file(self.data_dir(), &name).is_file()
            {
                let _ = tokio::fs::remove_dir_all(entry.path()).await;
                continue;
            }
            match self.asset_by_id(&name).await {
                Ok(Some(_)) => ids.push(name),
                Ok(None) => crate::spool::remove_directory(self.data_dir(), &name),
                Err(error) => eprintln!("spool resume {name}: {error:?}"),
            }
        }
        for id in ids {
            self.finish_spooled_upload(id).await;
        }
    }

    async fn finish_spooled_upload(&self, asset_id: String) {
        if let Ok(Some(record)) = self.asset_by_id(&asset_id).await {
            if self
                .thumb_file(&asset_id, "thumbnail")
                .await
                .ok()
                .flatten()
                .is_none()
            {
                let _ = self.ensure_thumbs(&record).await;
            }
        }
        let mut delay = std::time::Duration::from_secs(2);
        loop {
            let _guard = self.upload_gate().lock().await;
            let record = match self.asset_by_id(&asset_id).await {
                Ok(Some(record)) => record,
                Ok(None) => {
                    crate::spool::remove_directory(self.data_dir(), &asset_id);
                    return;
                }
                Err(error) => {
                    drop(_guard);
                    eprintln!("spool upload {asset_id}: {error:?}");
                    tokio::time::sleep(delay).await;
                    delay = (delay * 2).min(std::time::Duration::from_secs(60));
                    continue;
                }
            };
            let original = crate::spool::original_file(self.data_dir(), &asset_id);
            if !original.is_file() {
                return;
            }
            if let Err(error) = self
                .store()
                .put_file(&record.original_path, &original, &record.original_mime_type)
                .await
            {
                drop(_guard);
                eprintln!("spool upload {asset_id}: {error}");
                tokio::time::sleep(delay).await;
                delay = (delay * 2).min(std::time::Duration::from_secs(60));
                continue;
            }
            let sidecar = crate::spool::sidecar_file(self.data_dir(), &asset_id);
            if sidecar.is_file() {
                let sidecar_key = format!("{}.xmp", record.original_path);
                if let Err(error) = self
                    .store()
                    .put_file(&sidecar_key, &sidecar, "application/xml")
                    .await
                {
                    drop(_guard);
                    eprintln!("spool sidecar {asset_id}: {error}");
                    tokio::time::sleep(delay).await;
                    delay = (delay * 2).min(std::time::Duration::from_secs(60));
                    continue;
                }
            }
            if self.asset_by_id(&asset_id).await.ok().flatten().is_none() {
                let _ = self.store().delete(&record.original_path).await;
                let _ = self
                    .store()
                    .delete(&format!("{}.xmp", record.original_path))
                    .await;
            }
            crate::spool::remove_directory(self.data_dir(), &asset_id);
            return;
        }
    }

    pub(crate) async fn asset_visibility(
        &self,
        owner_id: &str,
        id: &str,
    ) -> Result<Option<String>, DbError> {
        let visibility = sqlx::query_scalar(
            "SELECT visibility FROM asset WHERE id = ? AND ownerId = ? AND deletedAt IS NULL",
        )
        .bind(id)
        .bind(owner_id)
        .fetch_optional(self.pool())
        .await?;
        Ok(visibility)
    }

    pub async fn asset_json(&self, owner_id: &str, id: &str) -> Result<Value, DbError> {
        let record = self.asset_record(owner_id, id).await?;
        self.asset_value(&record).await
    }

    /// Asset document for a shared link. `strip` is the `showMetadata` false body.
    pub async fn share_asset_json(
        &self,
        owner_id: &str,
        id: &str,
        strip: bool,
    ) -> Result<Value, DbError> {
        let record = self.asset_record(owner_id, id).await?;
        if strip {
            return Ok(sanitized_asset(&record));
        }
        let mut value = self.asset_value(&record).await?;
        value["people"] = json!([]);
        if let Some(object) = value.as_object_mut() {
            object.remove("owner");
        }
        Ok(value)
    }

    pub(crate) async fn asset_record(
        &self,
        owner_id: &str,
        id: &str,
    ) -> Result<AssetRecord, DbError> {
        let sql = format!("{ASSET_SQL} WHERE asset.id = ? AND asset.ownerId = ?");
        let record = sqlx::query_as::<_, AssetRecord>(&sql)
            .bind(id)
            .bind(owner_id)
            .fetch_optional(self.pool())
            .await?;
        record.ok_or(DbError::NotFound)
    }

    pub(crate) async fn asset_by_id(&self, id: &str) -> Result<Option<AssetRecord>, DbError> {
        let sql = format!("{ASSET_SQL} WHERE asset.id = ?");
        let record = sqlx::query_as::<_, AssetRecord>(&sql)
            .bind(id)
            .fetch_optional(self.pool())
            .await?;
        Ok(record)
    }

    pub(crate) async fn changed_assets(
        &self,
        owner_id: &str,
        after: Option<&str>,
        before: &str,
    ) -> Result<Vec<AssetRecord>, DbError> {
        let sql = format!(
            "{ASSET_SQL} WHERE asset.ownerId = ? AND (? IS NULL OR asset.updateId > ?) AND asset.updateId < ? ORDER BY asset.updateId"
        );
        let rows = sqlx::query_as::<_, AssetRecord>(&sql)
            .bind(owner_id)
            .bind(after)
            .bind(after)
            .bind(before)
            .fetch_all(self.pool())
            .await?;
        Ok(rows)
    }

    /// Assets one partner already had at `until_inclusive`, excluding anything at or after `before`.
    pub(crate) async fn assets_owned_between(
        &self,
        owner_id: &str,
        after: Option<&str>,
        until_inclusive: &str,
        before: &str,
    ) -> Result<Vec<AssetRecord>, DbError> {
        let sql = format!(
            "{ASSET_SQL} WHERE asset.ownerId = ?
             AND asset.updateId <= ? AND asset.updateId < ?
             AND (? IS NULL OR asset.updateId > ?)
             ORDER BY asset.updateId"
        );
        let rows = sqlx::query_as::<_, AssetRecord>(&sql)
            .bind(owner_id)
            .bind(until_inclusive)
            .bind(before)
            .bind(after)
            .bind(after)
            .fetch_all(self.pool())
            .await?;
        Ok(rows)
    }

    /// Assets shared with `recipient_id`, newer than the partner-asset ack.
    pub(crate) async fn partner_assets_since(
        &self,
        recipient_id: &str,
        after: Option<&str>,
        before: &str,
    ) -> Result<Vec<AssetRecord>, DbError> {
        let sql = format!(
            "{ASSET_SQL} WHERE asset.ownerId IN (
                SELECT sharedById FROM partner WHERE sharedWithId = ?
             )
             AND (? IS NULL OR asset.updateId > ?) AND asset.updateId < ?
             ORDER BY asset.updateId"
        );
        let rows = sqlx::query_as::<_, AssetRecord>(&sql)
            .bind(recipient_id)
            .bind(after)
            .bind(after)
            .bind(before)
            .fetch_all(self.pool())
            .await?;
        Ok(rows)
    }

    pub(crate) async fn asset_value(&self, record: &AssetRecord) -> Result<Value, DbError> {
        let stack = if let Some(stack_id) = &record.stack_id {
            self.stack_summary(stack_id).await?
        } else {
            None
        };
        let mut value = asset_json(record, stack);
        value["tags"] = self.asset_tag_documents(&record.id).await?;
        value["people"] = self.asset_people(&record.id, &record.owner_id).await?;
        value["edits"] = self.edit_documents(&record.id).await?;
        value["owner"] = self.owner_brief(&record.owner_id).await?;
        Ok(value)
    }

    pub(crate) async fn owner_brief(&self, user_id: &str) -> Result<Value, DbError> {
        let Some(user) = self.read_user(user_id, true).await? else {
            return Ok(Value::Null);
        };
        Ok(json!({
            "id": user.id,
            "email": user.email,
            "name": user.name,
            "profileImagePath": user.profile_image_path,
            "avatarColor": user.avatar_color,
            "profileChangedAt": user.profile_changed_at,
        }))
    }

    /// `Ok` is the owner id. `Err(false)` means the row is missing. `Err(true)` means no read access.
    pub(crate) async fn asset_gate(
        &self,
        caller: &str,
        asset_id: &str,
    ) -> Result<std::result::Result<String, bool>, DbError> {
        let exists: Option<String> = sqlx::query_scalar("SELECT id FROM asset WHERE id = ?")
            .bind(asset_id)
            .fetch_optional(self.pool())
            .await?;
        if exists.is_none() {
            return Ok(Err(false));
        }
        let owner: Option<String> = sqlx::query_scalar(
            "SELECT ownerId FROM asset WHERE id = ? AND (
                ownerId = ?
                OR ownerId IN (
                    SELECT partner.sharedById FROM partner
                    JOIN user ON user.id = partner.sharedById
                    WHERE partner.sharedWithId = ? AND user.deletedAt IS NULL
                )
                OR EXISTS (
                    SELECT 1 FROM album_asset
                    JOIN album ON album.id = album_asset.albumId AND album.deletedAt IS NULL
                    JOIN album_user ON album_user.albumId = album.id AND album_user.userId = ?
                    WHERE album_asset.assetId = asset.id
                )
            )",
        )
        .bind(asset_id)
        .bind(caller)
        .bind(caller)
        .bind(caller)
        .fetch_optional(self.pool())
        .await?;
        Ok(match owner {
            Some(owner) => Ok(owner),
            None => Err(true),
        })
    }

    pub(crate) async fn asset_ocr(&self, asset_id: &str) -> Result<Value, DbError> {
        let rows: Vec<OcrRow> = sqlx::query_as(
            "SELECT id, assetId AS asset_id, text, textScore AS text_score, boxScore AS box_score,
                    x1, y1, x2, y2, x3, y3, x4, y4
             FROM asset_ocr WHERE assetId = ? AND isVisible = 1
             ORDER BY id",
        )
        .bind(asset_id)
        .fetch_all(self.pool())
        .await?;
        let regions = rows
            .into_iter()
            .map(|row| {
                json!({
                    "id": row.id,
                    "assetId": row.asset_id,
                    "text": row.text,
                    "textScore": row.text_score,
                    "boxScore": row.box_score,
                    "x1": row.x1,
                    "y1": row.y1,
                    "x2": row.x2,
                    "y2": row.y2,
                    "x3": row.x3,
                    "y3": row.y3,
                    "x4": row.x4,
                    "y4": row.y4,
                })
            })
            .collect();
        Ok(Value::Array(regions))
    }

    pub async fn update_asset(
        &self,
        owner_id: &str,
        id: &str,
        body: &Value,
    ) -> Result<Value, DbError> {
        self.apply_asset_update(owner_id, id, body).await?;
        self.asset_json(owner_id, id).await
    }

    pub async fn update_assets(&self, owner_id: &str, body: &Value) -> Result<(), DbError> {
        if !body.is_object() {
            return Err(DbError::Validation);
        }
        let ids = string_list(body.get("ids"))?;
        for id in &ids {
            if !is_uuid_v4(id) {
                return Err(DbError::Validation);
            }
        }
        if let Some(duplicate_id) = body.get("duplicateId") {
            if !duplicate_id.is_null() && duplicate_id.as_str().is_none() {
                return Err(DbError::Validation);
            }
        }
        for id in &ids {
            match self.asset_record(owner_id, id).await {
                Ok(record) if record.visibility != "locked" => {}
                Ok(_) | Err(DbError::NotFound) => {
                    return Err(DbError::BadRequest("Not found or no asset.update access"));
                }
                Err(error) => return Err(error),
            }
        }
        for id in &ids {
            self.apply_asset_update(owner_id, id, body).await?;
        }
        Ok(())
    }

    pub async fn delete_assets(
        &self,
        owner_id: &str,
        ids: &[String],
        force: bool,
    ) -> Result<(), DbError> {
        for id in ids {
            if force {
                self.purge_asset(owner_id, id).await?;
            } else {
                sqlx::query(
                    "UPDATE asset SET deletedAt = ?, updatedAt = ?, updateId = ?
                     WHERE id = ? AND ownerId = ? AND deletedAt IS NULL",
                )
                .bind(now_iso())
                .bind(now_iso())
                .bind(new_update_id())
                .bind(id)
                .bind(owner_id)
                .execute(self.pool())
                .await?;
            }
        }
        Ok(())
    }

    pub async fn restore_assets(
        &self,
        owner_id: &str,
        ids: Option<&[String]>,
    ) -> Result<i64, DbError> {
        let now = now_iso();
        if let Some(ids) = ids {
            let mut count = 0;
            for id in ids {
                let result = sqlx::query(
                    "UPDATE asset SET deletedAt = NULL, updatedAt = ?, updateId = ?
                     WHERE id = ? AND ownerId = ? AND deletedAt IS NOT NULL",
                )
                .bind(&now)
                .bind(new_update_id())
                .bind(id)
                .bind(owner_id)
                .execute(self.pool())
                .await?;
                count += result.rows_affected() as i64;
            }
            return Ok(count);
        }
        let result = sqlx::query(
            "UPDATE asset SET deletedAt = NULL, updatedAt = ?, updateId = ?
             WHERE ownerId = ? AND deletedAt IS NOT NULL",
        )
        .bind(&now)
        .bind(new_update_id())
        .bind(owner_id)
        .execute(self.pool())
        .await?;
        Ok(result.rows_affected() as i64)
    }

    pub async fn empty_trash(&self, owner_id: &str) -> Result<i64, DbError> {
        let ids: Vec<String> =
            sqlx::query_scalar("SELECT id FROM asset WHERE ownerId = ? AND deletedAt IS NOT NULL")
                .bind(owner_id)
                .fetch_all(self.pool())
                .await?;
        let count = ids.len() as i64;
        for id in ids {
            self.purge_asset(owner_id, &id).await?;
        }
        Ok(count)
    }

    pub async fn bulk_upload_check(&self, owner_id: &str, body: &Value) -> Result<Value, DbError> {
        let assets = body
            .get("assets")
            .and_then(|value| value.as_array())
            .ok_or(DbError::Validation)?;
        let mut results = Vec::new();
        for asset in assets {
            let id = asset
                .get("id")
                .and_then(|value| value.as_str())
                .unwrap_or("");
            let checksum = asset
                .get("checksum")
                .and_then(|value| value.as_str())
                .and_then(decode_checksum);
            let Some(checksum) = checksum else {
                results.push(json!({ "id": id, "action": "accept" }));
                continue;
            };
            let row: Option<(String, Option<String>)> = sqlx::query_as(
                "SELECT id, deletedAt FROM asset WHERE ownerId = ? AND checksum = ?",
            )
            .bind(owner_id)
            .bind(checksum.as_slice())
            .fetch_optional(self.pool())
            .await?;
            if let Some((asset_id, deleted_at)) = row {
                results.push(json!({
                    "id": id,
                    "action": "reject",
                    "reason": "duplicate",
                    "assetId": asset_id,
                    "isTrashed": deleted_at.is_some(),
                }));
            } else {
                results.push(json!({ "id": id, "action": "accept" }));
            }
        }
        Ok(json!({ "results": results }))
    }

    pub async fn run_asset_job(&self, owner_id: &str, body: &Value) -> Result<(), DbError> {
        let name = body
            .get("name")
            .and_then(|value| value.as_str())
            .unwrap_or("");
        if !matches!(
            name,
            "refresh-faces" | "refresh-metadata" | "regenerate-thumbnail" | "transcode-video"
        ) {
            return Err(DbError::Validation);
        }
        let ids = string_list(body.get("assetIds"))?;
        for id in &ids {
            let owned: Option<String> =
                sqlx::query_scalar("SELECT id FROM asset WHERE id = ? AND ownerId = ?")
                    .bind(id)
                    .bind(owner_id)
                    .fetch_optional(self.pool())
                    .await?;
            if owned.is_none() {
                return Err(DbError::BadRequest("Not found or no asset.update access"));
            }
        }
        // Face detection stays off this machine. `transcode-video` writes no encoded video.
        // Metadata is already read at upload. Thumbnail regeneration rewrites the local JPEG.
        if name == "regenerate-thumbnail" {
            for id in &ids {
                let Ok(record) = self.asset_record(owner_id, id).await else {
                    continue;
                };
                let _ = self.ensure_thumbs(&record).await;
            }
        }
        Ok(())
    }

    pub async fn create_stack(
        &self,
        owner_id: &str,
        asset_ids: &[String],
    ) -> Result<Value, DbError> {
        if asset_ids.len() < 2 {
            return Err(DbError::Validation);
        }
        let mut records = Vec::new();
        for id in asset_ids {
            records.push(self.asset_record(owner_id, id).await?);
        }
        let stack_id = new_id();
        let now = now_iso();
        let primary = &asset_ids[0];
        sqlx::query(
            "INSERT INTO stack (id, ownerId, primaryAssetId, createdAt, updatedAt, updateId)
             VALUES (?, ?, ?, ?, ?, ?)",
        )
        .bind(&stack_id)
        .bind(owner_id)
        .bind(primary)
        .bind(&now)
        .bind(&now)
        .bind(new_update_id())
        .execute(self.pool())
        .await?;
        for id in asset_ids {
            sqlx::query("UPDATE asset SET stackId = ?, updatedAt = ?, updateId = ? WHERE id = ? AND ownerId = ?")
                .bind(&stack_id)
                .bind(&now)
                .bind(new_update_id())
                .bind(id)
                .bind(owner_id)
                .execute(self.pool())
                .await?;
        }
        let mut assets = Vec::new();
        for id in asset_ids {
            assets.push(self.asset_json(owner_id, id).await?);
        }
        Ok(json!({
            "id": stack_id,
            "primaryAssetId": primary,
            "assets": assets,
        }))
    }

    pub async fn stack_json(&self, owner_id: &str, stack_id: &str) -> Result<Value, DbError> {
        let primary: Option<String> =
            sqlx::query_scalar("SELECT primaryAssetId FROM stack WHERE id = ? AND ownerId = ?")
                .bind(stack_id)
                .bind(owner_id)
                .fetch_optional(self.pool())
                .await?;
        let Some(primary) = primary else {
            return Err(DbError::NotFound);
        };
        let ids: Vec<String> = sqlx::query_scalar(
            "SELECT id FROM asset WHERE stackId = ? AND ownerId = ? ORDER BY id",
        )
        .bind(stack_id)
        .bind(owner_id)
        .fetch_all(self.pool())
        .await?;
        let mut assets = Vec::new();
        for id in ids {
            assets.push(self.asset_json(owner_id, &id).await?);
        }
        Ok(json!({
            "id": stack_id,
            "primaryAssetId": primary,
            "assets": assets,
        }))
    }

    pub async fn update_stack(
        &self,
        owner_id: &str,
        stack_id: &str,
        body: &Value,
    ) -> Result<Value, DbError> {
        let current = self.stack_json(owner_id, stack_id).await?;
        if let Some(primary) = body.get("primaryAssetId").and_then(Value::as_str) {
            let belongs: Option<String> = sqlx::query_scalar(
                "SELECT id FROM asset WHERE id = ? AND stackId = ? AND ownerId = ?",
            )
            .bind(primary)
            .bind(stack_id)
            .bind(owner_id)
            .fetch_optional(self.pool())
            .await?;
            if belongs.is_none() {
                return Err(DbError::Validation);
            }
            sqlx::query(
                "UPDATE stack SET primaryAssetId = ?, updatedAt = ?, updateId = ? WHERE id = ?",
            )
            .bind(primary)
            .bind(now_iso())
            .bind(new_update_id())
            .bind(stack_id)
            .execute(self.pool())
            .await?;
        }
        let _ = current;
        self.stack_json(owner_id, stack_id).await
    }

    pub async fn search_metadata(&self, owner_id: &str, body: &Value) -> Result<Value, DbError> {
        self.search_metadata_for(owner_id, body, false).await
    }

    pub async fn search_metadata_for(
        &self,
        owner_id: &str,
        body: &Value,
        strip: bool,
    ) -> Result<Value, DbError> {
        let page = body.get("page").and_then(Value::as_u64).unwrap_or(1).max(1) as usize;
        let size = body
            .get("size")
            .and_then(Value::as_u64)
            .unwrap_or(250)
            .clamp(1, 1000) as usize;
        let album_ids = optional_ids(body.get("albumIds"));
        let trashed = body.get("trashedBefore").is_some()
            || body.get("trashedAfter").is_some()
            || body.get("isTrashed").and_then(Value::as_bool) == Some(true);
        let mut sql = String::from(
            "SELECT asset.id, asset.ownerId FROM asset
             LEFT JOIN asset_exif ON asset_exif.assetId = asset.id
             WHERE 1 = 1",
        );
        let mut binds: Vec<SearchBind> = Vec::new();
        if album_ids.is_empty() {
            sql.push_str(" AND asset.ownerId = ?");
            binds.push(SearchBind::Text(owner_id.to_string()));
        } else {
            sql.push_str(" AND asset.id IN (SELECT assetId FROM album_asset WHERE albumId IN (");
            for (index, album_id) in album_ids.iter().enumerate() {
                if index > 0 {
                    sql.push(',');
                }
                sql.push('?');
                binds.push(SearchBind::Text(album_id.clone()));
            }
            sql.push_str("))");
        }
        if trashed {
            sql.push_str(" AND asset.deletedAt IS NOT NULL");
        } else {
            sql.push_str(" AND asset.deletedAt IS NULL");
        }
        if let Some(visibility) = body.get("visibility").and_then(Value::as_str) {
            sql.push_str(" AND asset.visibility = ?");
            binds.push(SearchBind::Text(visibility.to_string()));
        } else if !trashed {
            sql.push_str(" AND asset.visibility = 'timeline'");
        }
        if let Some(favorite) = body.get("isFavorite").and_then(Value::as_bool) {
            sql.push_str(" AND asset.isFavorite = ?");
            binds.push(SearchBind::Text(
                if favorite { "1" } else { "0" }.to_string(),
            ));
        }
        if let Some(kind) = body.get("type").and_then(Value::as_str) {
            if kind == "IMAGE" || kind == "VIDEO" {
                sql.push_str(" AND asset.type = ?");
                binds.push(SearchBind::Text(kind.to_string()));
            }
        }
        if let Some(id) = body.get("id").and_then(Value::as_str) {
            sql.push_str(" AND asset.id = ?");
            binds.push(SearchBind::Text(id.to_string()));
        }
        if let Some(checksum) = body.get("checksum").and_then(Value::as_str) {
            if let Some(bytes) = decode_checksum(checksum) {
                sql.push_str(" AND asset.checksum = ?");
                binds.push(SearchBind::Blob(bytes));
            } else {
                sql.push_str(" AND 0");
            }
        }
        push_like(
            &mut sql,
            &mut binds,
            "asset.originalFileName",
            body.get("originalFileName").and_then(Value::as_str),
        );
        push_like(
            &mut sql,
            &mut binds,
            "IFNULL(asset_exif.description, '')",
            body.get("description").and_then(Value::as_str),
        );
        if let Some(ocr) = body
            .get("ocr")
            .and_then(Value::as_str)
            .filter(|value| !value.is_empty())
        {
            sql.push_str(
                " AND asset.id IN (SELECT assetId FROM asset_ocr WHERE text LIKE ? AND isVisible = 1)",
            );
            binds.push(SearchBind::Text(format!("%{ocr}%")));
        }
        if let Some(query) = body
            .get("query")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|value| !value.is_empty())
        {
            sql.push_str(
                " AND (asset.originalFileName LIKE ? OR IFNULL(asset_exif.description, '') LIKE ?
                   OR asset.id IN (SELECT assetId FROM asset_ocr WHERE text LIKE ? AND isVisible = 1))",
            );
            let like = format!("%{query}%");
            binds.push(SearchBind::Text(like.clone()));
            binds.push(SearchBind::Text(like.clone()));
            binds.push(SearchBind::Text(like));
        }
        push_time(
            &mut sql,
            &mut binds,
            "asset.fileCreatedAt",
            "<",
            body.get("takenBefore"),
        );
        push_time(
            &mut sql,
            &mut binds,
            "asset.fileCreatedAt",
            ">",
            body.get("takenAfter"),
        );
        push_time(
            &mut sql,
            &mut binds,
            "asset.deletedAt",
            "<",
            body.get("trashedBefore"),
        );
        push_time(
            &mut sql,
            &mut binds,
            "asset.deletedAt",
            ">",
            body.get("trashedAfter"),
        );
        push_exif_filter(&mut sql, &mut binds, body, "city", "asset_exif.city");
        push_exif_filter(&mut sql, &mut binds, body, "state", "asset_exif.state");
        push_exif_filter(&mut sql, &mut binds, body, "country", "asset_exif.country");
        push_exif_filter(&mut sql, &mut binds, body, "make", "asset_exif.make");
        push_exif_filter(&mut sql, &mut binds, body, "model", "asset_exif.model");
        let order = if body.get("order").and_then(Value::as_str) == Some("asc") {
            "ASC"
        } else {
            "DESC"
        };
        sql.push_str(&format!(
            " ORDER BY asset.fileCreatedAt {order}, asset.id {order}"
        ));
        let mut query = sqlx::query_as::<_, (String, String)>(&sql);
        for bind in &binds {
            query = match bind {
                SearchBind::Text(value) => query.bind(value),
                SearchBind::Blob(value) => query.bind(value),
            };
        }
        let rows = query.fetch_all(self.pool()).await?;
        let start = (page - 1).saturating_mul(size);
        let page_rows: Vec<_> = rows.iter().skip(start).take(size + 1).cloned().collect();
        let has_next = page_rows.len() > size;
        let mut items = Vec::new();
        for (id, asset_owner) in page_rows.into_iter().take(size) {
            if strip || asset_owner != owner_id {
                items.push(self.share_asset_json(&asset_owner, &id, strip).await?);
            } else {
                items.push(self.asset_json(&asset_owner, &id).await?);
            }
        }
        let count = items.len();
        Ok(json!({
            "assets": {
                "total": rows.len(),
                "count": count,
                "items": items,
                "facets": [],
                "nextPage": has_next.then(|| (page + 1).to_string()),
                "nextCursor": null,
            }
        }))
    }

    pub async fn search_random(&self, owner_id: &str, body: &Value) -> Result<Value, DbError> {
        let size = body
            .get("size")
            .and_then(Value::as_u64)
            .unwrap_or(1)
            .clamp(1, 1000) as i64;
        let ids: Vec<String> = sqlx::query_scalar(
            "SELECT id FROM asset
             WHERE ownerId = ? AND deletedAt IS NULL AND visibility = 'timeline'
             ORDER BY RANDOM() LIMIT ?",
        )
        .bind(owner_id)
        .bind(size)
        .fetch_all(self.pool())
        .await?;
        let mut items = Vec::new();
        for id in ids {
            items.push(self.asset_json(owner_id, &id).await?);
        }
        Ok(Value::Array(items))
    }

    pub async fn list_asset_metadata(
        &self,
        owner_id: &str,
        asset_id: &str,
    ) -> Result<Value, DbError> {
        self.asset_record(owner_id, asset_id).await?;
        let rows: Vec<(String, String, String)> = sqlx::query_as(
            "SELECT key, value, updatedAt FROM asset_metadata WHERE assetId = ? ORDER BY key",
        )
        .bind(asset_id)
        .fetch_all(self.pool())
        .await?;
        Ok(Value::Array(
            rows.into_iter()
                .map(|(key, value, updated_at)| {
                    json!({
                        "key": key,
                        "value": serde_json::from_str::<Value>(&value).unwrap_or(Value::String(value)),
                        "updatedAt": updated_at,
                    })
                })
                .collect(),
        ))
    }

    pub async fn upsert_asset_metadata(
        &self,
        owner_id: &str,
        asset_id: &str,
        body: &Value,
    ) -> Result<Value, DbError> {
        self.asset_record(owner_id, asset_id).await?;
        let items = body
            .get("items")
            .and_then(Value::as_array)
            .ok_or(DbError::Validation)?;
        let now = now_iso();
        for item in items {
            let Some(key) = item.get("key").and_then(Value::as_str) else {
                return Err(DbError::Validation);
            };
            let value = item.get("value").cloned().unwrap_or(Value::Null);
            sqlx::query(
                "INSERT INTO asset_metadata (assetId, key, value, updatedAt, updateId)
                 VALUES (?, ?, ?, ?, ?)
                 ON CONFLICT(assetId, key) DO UPDATE SET
                    value = excluded.value, updatedAt = excluded.updatedAt, updateId = excluded.updateId",
            )
            .bind(asset_id)
            .bind(key)
            .bind(value.to_string())
            .bind(&now)
            .bind(new_update_id())
            .execute(self.pool())
            .await?;
        }
        self.list_asset_metadata(owner_id, asset_id).await
    }

    pub async fn bulk_upsert_asset_metadata(
        &self,
        owner_id: &str,
        body: &Value,
    ) -> Result<Value, DbError> {
        let items = body
            .get("items")
            .and_then(Value::as_array)
            .ok_or(DbError::Validation)?;
        let mut out = Vec::new();
        for item in items {
            let Some(asset_id) = item.get("assetId").and_then(Value::as_str) else {
                return Err(DbError::Validation);
            };
            let Some(key) = item.get("key").and_then(Value::as_str) else {
                return Err(DbError::Validation);
            };
            self.asset_record(owner_id, asset_id).await?;
            let value = item.get("value").cloned().unwrap_or(Value::Null);
            let now = now_iso();
            sqlx::query(
                "INSERT INTO asset_metadata (assetId, key, value, updatedAt, updateId)
                 VALUES (?, ?, ?, ?, ?)
                 ON CONFLICT(assetId, key) DO UPDATE SET
                    value = excluded.value, updatedAt = excluded.updatedAt, updateId = excluded.updateId",
            )
            .bind(asset_id)
            .bind(key)
            .bind(value.to_string())
            .bind(&now)
            .bind(new_update_id())
            .execute(self.pool())
            .await?;
            out.push(json!({
                "assetId": asset_id,
                "key": key,
                "value": value,
                "updatedAt": now,
            }));
        }
        Ok(Value::Array(out))
    }

    pub async fn original_response(
        &self,
        owner_id: &str,
        id: &str,
        range_header: Option<&str>,
    ) -> Result<axum::response::Response, DbError> {
        let record = self.asset_record(owner_id, id).await?;
        let spool = crate::spool::original_file(self.data_dir(), id);
        if spool.is_file() {
            let response = crate::store::plain_file_response(
                &spool,
                range_header,
                &record.original_mime_type,
                &record.original_file_name,
            )
            .await?;
            return response.ok_or(DbError::NotFound);
        }
        let response = self
            .store()
            .bytes_response(
                &record.original_path,
                range_header,
                &record.original_mime_type,
                &record.original_file_name,
            )
            .await?;
        response.ok_or(DbError::NotFound)
    }

    pub async fn thumbnail_response(
        &self,
        owner_id: &str,
        id: &str,
        size: &str,
        edited: bool,
        range_header: Option<&str>,
    ) -> Result<axum::response::Response, DbError> {
        let record = self.asset_record(owner_id, id).await?;
        let file_type = if size == "preview" {
            "preview"
        } else {
            "thumbnail"
        };
        let edited_path = if edited {
            self.thumb_file(&record.id, &format!("{file_type}-edited"))
                .await?
        } else {
            None
        };
        let relative = if let Some(path) = edited_path {
            path
        } else if let Some(path) = self.thumb_file(&record.id, file_type).await? {
            path
        } else {
            if self.ensure_thumbs(&record).await?.is_none() {
                return Err(DbError::NotFound);
            }
            if file_type == "preview" {
                format!("thumbs/{}/preview.jpg", record.id)
            } else {
                format!("thumbs/{}/thumbnail.jpg", record.id)
            }
        };
        let path = self.data_dir().join(&relative);
        let bytes = tokio::fs::read(&path)
            .await
            .map_err(|_| DbError::NotFound)?;
        Ok(jpeg_response(bytes, range_header))
    }

    /// Write the local JPEG poster when it is missing. An S3 original is decrypted to a temp file first.
    async fn ensure_thumbs(&self, record: &AssetRecord) -> Result<Option<ThumbFiles>, DbError> {
        let Some(source) = self.plain_original(&record.original_path).await? else {
            return Ok(None);
        };
        let (thumbs, _) = generate_thumbs(
            self.data_dir(),
            &record.id,
            source.path(),
            &record.asset_type,
        )
        .await;
        drop(source);
        if let Some(thumbs) = &thumbs {
            self.store_thumb_rows(&record.id, thumbs).await?;
        }
        Ok(thumbs)
    }

    async fn plain_original(&self, key: &str) -> Result<Option<PlainOriginal>, DbError> {
        if let Some(asset_id) = crate::spool::id_from_original_key(key) {
            let spool = crate::spool::original_file(self.data_dir(), asset_id);
            if spool.is_file() {
                return Ok(Some(PlainOriginal {
                    path: spool,
                    remove_on_drop: false,
                }));
            }
        }
        let local = self.data_dir().join("objects").join(key);
        if local.is_file() {
            return Ok(Some(PlainOriginal {
                path: local,
                remove_on_drop: false,
            }));
        }
        let path = self
            .data_dir()
            .join("tmp")
            .join(format!("frame-{}", new_id()));
        if let Some(parent) = path.parent() {
            tokio::fs::create_dir_all(parent)
                .await
                .map_err(|error| DbError::Store(error.to_string()))?;
        }
        match self.store().export_file(key, &path).await {
            Ok(true) => Ok(Some(PlainOriginal {
                path,
                remove_on_drop: true,
            })),
            Ok(false) => Ok(None),
            Err(error) => {
                let _ = tokio::fs::remove_file(&path).await;
                Err(error.into())
            }
        }
    }

    async fn thumb_file(&self, asset_id: &str, kind: &str) -> Result<Option<String>, DbError> {
        let path: Option<String> =
            sqlx::query_scalar("SELECT path FROM asset_file WHERE assetId = ? AND type = ?")
                .bind(asset_id)
                .bind(kind)
                .fetch_optional(self.pool())
                .await?;
        Ok(path.filter(|relative| self.data_dir().join(relative).is_file()))
    }

    async fn store_thumb_rows(&self, asset_id: &str, thumbs: &ThumbFiles) -> Result<(), DbError> {
        for (kind, relative) in [
            ("thumbnail", format!("thumbs/{asset_id}/thumbnail.jpg")),
            ("preview", format!("thumbs/{asset_id}/preview.jpg")),
        ] {
            sqlx::query(
                "INSERT INTO asset_file (id, assetId, type, path) VALUES (?, ?, ?, ?)
                 ON CONFLICT(assetId, type) DO UPDATE SET path = excluded.path",
            )
            .bind(new_id())
            .bind(asset_id)
            .bind(kind)
            .bind(relative)
            .execute(self.pool())
            .await?;
        }
        sqlx::query(
            "UPDATE asset SET width = ?, height = ?, updatedAt = ?, updateId = ? WHERE id = ?",
        )
        .bind(thumbs.width)
        .bind(thumbs.height)
        .bind(now_iso())
        .bind(new_update_id())
        .bind(asset_id)
        .execute(self.pool())
        .await?;
        let _ = thumbs;
        Ok(())
    }

    async fn apply_asset_update(
        &self,
        owner_id: &str,
        id: &str,
        body: &Value,
    ) -> Result<(), DbError> {
        let mut record = self.asset_record(owner_id, id).await?;
        if body.get("isFavorite").is_some() {
            record.is_favorite =
                i64::from(body["isFavorite"].as_bool().ok_or(DbError::Validation)?);
        }
        if let Some(visibility) = body.get("visibility") {
            let visibility = visibility.as_str().ok_or(DbError::Validation)?;
            if !matches!(visibility, "timeline" | "archive" | "hidden" | "locked") {
                return Err(DbError::Validation);
            }
            record.visibility = visibility.to_string();
        }
        if body.get("livePhotoVideoId").is_some() {
            record.live_photo_video_id = body["livePhotoVideoId"].as_str().map(str::to_string);
        }
        let has_latitude = body.get("latitude").is_some();
        let has_longitude = body.get("longitude").is_some();
        if has_latitude != has_longitude {
            return Err(DbError::Validation);
        }
        if has_latitude {
            record.latitude = json_f64(body.get("latitude"));
            record.longitude = json_f64(body.get("longitude"));
        }
        let mut lock_keys = Vec::new();
        if has_latitude {
            lock_keys.push("latitude");
            lock_keys.push("longitude");
        }
        if let Some(description) = body.get("description") {
            let Some(description) = description.as_str() else {
                return Err(DbError::Validation);
            };
            record.description = Some(description.to_string());
            lock_keys.push("description");
        }
        if let Some(rating) = body.get("rating") {
            if rating.is_null() {
                record.rating = None;
            } else {
                let rating = rating.as_i64().ok_or(DbError::Validation)?;
                if !matches!(rating, -1 | 1 | 2 | 3 | 4 | 5) {
                    return Err(DbError::Validation);
                }
                record.rating = Some(rating);
            }
            lock_keys.push("rating");
        }
        let has_original = body.get("dateTimeOriginal").is_some();
        let has_relative = body.get("dateTimeRelative").is_some();
        if has_original && has_relative {
            return Err(DbError::Validation);
        }
        if has_original {
            let Some(date) = body["dateTimeOriginal"].as_str() else {
                return Err(DbError::Validation);
            };
            let Some(normalized) = normalize_datetime(date) else {
                return Err(DbError::Validation);
            };
            record.date_time_original = Some(normalized);
            lock_keys.push("dateTimeOriginal");
            if let Some(zone) = offset_of(date) {
                record.time_zone = Some(zone);
                lock_keys.push("timeZone");
            }
        }
        if has_relative {
            let minutes = body["dateTimeRelative"]
                .as_i64()
                .ok_or(DbError::Validation)?;
            if minutes != 0 {
                if let Some(current) = record.date_time_original.clone() {
                    let parsed = chrono::DateTime::parse_from_rfc3339(&current)
                        .map_err(|_| DbError::Validation)?;
                    let shifted = parsed + chrono::Duration::minutes(minutes);
                    record.date_time_original =
                        Some(exif_meta::format_api_datetime(&shifted.to_rfc3339()));
                }
                lock_keys.push("dateTimeOriginal");
                lock_keys.push("timeZone");
            }
        }
        if let Some(zone) = body.get("timeZone") {
            let Some(zone) = zone.as_str() else {
                return Err(DbError::Validation);
            };
            record.time_zone = Some(zone.to_string());
            lock_keys.push("timeZone");
        }
        let duplicate_id = match body.get("duplicateId") {
            None => record.duplicate_id.clone(),
            Some(value) if value.is_null() => None,
            Some(value) => Some(value.as_str().ok_or(DbError::Validation)?.to_string()),
        };
        let now = now_iso();
        let update_id = new_update_id();
        let existing_locked: Option<String> =
            sqlx::query_scalar("SELECT lockedProperties FROM asset_exif WHERE assetId = ?")
                .bind(id)
                .fetch_optional(self.pool())
                .await?
                .flatten();
        let locked = crate::duplicates::append_locked(existing_locked.as_deref(), &lock_keys);
        sqlx::query(
            "UPDATE asset SET isFavorite = ?, visibility = ?, livePhotoVideoId = ?, duplicateId = ?, updatedAt = ?, updateId = ?
             WHERE id = ? AND ownerId = ?",
        )
        .bind(record.is_favorite)
        .bind(&record.visibility)
        .bind(&record.live_photo_video_id)
        .bind(&duplicate_id)
        .bind(&now)
        .bind(&update_id)
        .bind(id)
        .bind(owner_id)
        .execute(self.pool())
        .await?;
        sqlx::query(
            "UPDATE asset_exif
             SET description = ?, latitude = ?, longitude = ?, rating = ?,
                 dateTimeOriginal = ?, timeZone = ?, lockedProperties = ?, updatedAt = ?, updateId = ?
             WHERE assetId = ?",
        )
        .bind(record.description.as_deref().unwrap_or(""))
        .bind(record.latitude)
        .bind(record.longitude)
        .bind(record.rating)
        .bind(&record.date_time_original)
        .bind(&record.time_zone)
        .bind(&locked)
        .bind(&now)
        .bind(new_update_id())
        .bind(id)
        .execute(self.pool())
        .await?;
        if body.get("visibility").and_then(Value::as_str) == Some("locked") {
            self.detach_locked_asset(owner_id, id).await?;
        }
        if !lock_keys.is_empty() {
            if let Err(error) = self.write_locked_sidecar(id).await {
                eprintln!("sidecar write: {error:?}");
            }
        }
        Ok(())
    }

    async fn detach_locked_asset(&self, owner_id: &str, asset_id: &str) -> Result<(), DbError> {
        let albums: Vec<String> =
            sqlx::query_scalar("SELECT albumId FROM album_asset WHERE assetId = ?")
                .bind(asset_id)
                .fetch_all(self.pool())
                .await?;
        for album_id in albums {
            sqlx::query("DELETE FROM album_asset WHERE albumId = ? AND assetId = ?")
                .bind(&album_id)
                .bind(asset_id)
                .execute(self.pool())
                .await?;
            sqlx::query("DELETE FROM activity WHERE albumId = ? AND assetId = ?")
                .bind(&album_id)
                .bind(asset_id)
                .execute(self.pool())
                .await?;
            sqlx::query(
                "INSERT INTO album_asset_audit (id, albumId, assetId, ownerId, updateId)
                 VALUES (?, ?, ?, ?, ?)",
            )
            .bind(new_id())
            .bind(&album_id)
            .bind(asset_id)
            .bind(owner_id)
            .bind(new_update_id())
            .execute(self.pool())
            .await?;
            sqlx::query(
                "UPDATE album
                 SET albumThumbnailAssetId = CASE
                       WHEN albumThumbnailAssetId = ? THEN NULL
                       ELSE albumThumbnailAssetId
                     END,
                     updatedAt = ?, updateId = ?
                 WHERE id = ?",
            )
            .bind(asset_id)
            .bind(now_iso())
            .bind(new_update_id())
            .bind(&album_id)
            .execute(self.pool())
            .await?;
        }
        Ok(())
    }

    pub(crate) async fn purge_asset(&self, owner_id: &str, id: &str) -> Result<bool, DbError> {
        let Some(record) = ({
            let sql = format!("{ASSET_SQL} WHERE asset.id = ? AND asset.ownerId = ?");
            sqlx::query_as::<_, AssetRecord>(&sql)
                .bind(id)
                .bind(owner_id)
                .fetch_optional(self.pool())
                .await?
        }) else {
            return Ok(false);
        };
        let links: Vec<String> =
            sqlx::query_scalar("SELECT albumId FROM album_asset WHERE assetId = ?")
                .bind(id)
                .fetch_all(self.pool())
                .await?;
        for album_id in &links {
            sqlx::query(
                "INSERT INTO album_asset_audit (id, albumId, assetId, ownerId, updateId) VALUES (?, ?, ?, ?, ?)",
            )
            .bind(new_id())
            .bind(album_id)
            .bind(id)
            .bind(owner_id)
            .bind(new_update_id())
            .execute(self.pool())
            .await?;
        }
        sqlx::query("DELETE FROM album_asset WHERE assetId = ?")
            .bind(id)
            .execute(self.pool())
            .await?;
        sqlx::query("INSERT INTO asset_audit (id, assetId, ownerId, updateId) VALUES (?, ?, ?, ?)")
            .bind(new_id())
            .bind(id)
            .bind(owner_id)
            .bind(new_update_id())
            .execute(self.pool())
            .await?;
        sqlx::query("DELETE FROM asset WHERE id = ? AND ownerId = ?")
            .bind(id)
            .bind(owner_id)
            .execute(self.pool())
            .await?;
        let _ = self.store().delete(&record.original_path).await;
        let _ = self
            .store()
            .delete(&format!("{}.xmp", record.original_path))
            .await;
        crate::spool::remove_directory(self.data_dir(), id);
        thumbs::remove_thumbs(self.data_dir(), id);
        if let Some(size) = record.file_size {
            sqlx::query(
                "UPDATE user SET quotaUsageInBytes = MAX(quotaUsageInBytes - ?, 0) WHERE id = ?",
            )
            .bind(size)
            .bind(owner_id)
            .execute(self.pool())
            .await?;
        }
        Ok(true)
    }

    async fn find_by_checksum(
        &self,
        owner_id: &str,
        checksum: &[u8],
    ) -> Result<Option<String>, DbError> {
        let id: Option<String> =
            sqlx::query_scalar("SELECT id FROM asset WHERE ownerId = ? AND checksum = ?")
                .bind(owner_id)
                .bind(checksum)
                .fetch_optional(self.pool())
                .await?;
        Ok(id)
    }

    async fn quota_usage(&self, owner_id: &str) -> Result<i64, DbError> {
        let usage: i64 = sqlx::query_scalar("SELECT quotaUsageInBytes FROM user WHERE id = ?")
            .bind(owner_id)
            .fetch_one(self.pool())
            .await?;
        Ok(usage)
    }

    async fn stack_summary(&self, stack_id: &str) -> Result<Option<Value>, DbError> {
        let primary: Option<String> =
            sqlx::query_scalar("SELECT primaryAssetId FROM stack WHERE id = ?")
                .bind(stack_id)
                .fetch_optional(self.pool())
                .await?;
        let Some(primary) = primary else {
            return Ok(None);
        };
        let count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM asset WHERE stackId = ?")
            .bind(stack_id)
            .fetch_one(self.pool())
            .await?;
        Ok(Some(json!({
            "id": stack_id,
            "primaryAssetId": primary,
            "assetCount": count,
        })))
    }
}

#[allow(clippy::too_many_arguments)]
async fn insert_asset(
    app: &App,
    asset_id: &str,
    owner_id: &str,
    asset_type: &str,
    key: &str,
    filename: &str,
    mime: &str,
    file: &IncomingOriginal,
    update_id: &str,
    now: &str,
    width: Option<i64>,
    height: Option<i64>,
    exif_width: Option<i64>,
    exif_height: Option<i64>,
    exif: &ExifMeta,
    sidecar_key: Option<&str>,
    thumbs: Option<&ThumbFiles>,
) -> Result<(), DbError> {
    let created_owned = exif.date_time_original.as_deref().map(zulu_datetime);
    let created_at = created_owned
        .as_deref()
        .unwrap_or(file.file_created_at.as_str());
    let local_at = exif
        .local_date_time
        .as_deref()
        .unwrap_or(file.file_created_at.as_str());
    let mut transaction = app.pool().begin().await?;
    sqlx::query(
        "INSERT INTO asset (
            id, ownerId, type, originalPath, originalFileName, originalMimeType,
            fileCreatedAt, fileModifiedAt, localDateTime, isFavorite, duration,
            checksum, checksumAlgorithm, livePhotoVideoId, thumbhash, isOffline,
            libraryId, isExternal, deletedAt, stackId, duplicateId, status,
            updateId, visibility, width, height, isEdited, createdAt, updatedAt
        ) VALUES (
            ?, ?, ?, ?, ?, ?,
            ?, ?, ?, ?, ?,
            ?, 'sha1', ?, NULL, 0,
            NULL, 0, NULL, NULL, NULL, 'active',
            ?, ?, ?, ?, 0, ?, ?
        )",
    )
    .bind(asset_id)
    .bind(owner_id)
    .bind(asset_type)
    .bind(key)
    .bind(filename)
    .bind(mime)
    .bind(created_at)
    .bind(&file.file_modified_at)
    .bind(local_at)
    .bind(i64::from(file.is_favorite))
    .bind(file.duration_ms)
    .bind(file.checksum.as_slice())
    .bind(&file.live_photo_video_id)
    .bind(update_id)
    .bind(&file.visibility)
    .bind(width)
    .bind(height)
    .bind(now)
    .bind(now)
    .execute(&mut *transaction)
    .await?;
    let modify_date = exif.parsed.then_some(file.file_modified_at.as_str());
    sqlx::query(
        "INSERT INTO asset_exif (
            assetId, fileSizeInByte, exifImageWidth, exifImageHeight, description,
            make, model, orientation, dateTimeOriginal, modifyDate, timeZone,
            lensModel, fNumber, focalLength, iso, exposureTime,
            latitude, longitude, rating, updatedAt, updateId
        ) VALUES (
            ?, ?, ?, ?, ?,
            ?, ?, ?, ?, ?, ?,
            ?, ?, ?, ?, ?,
            ?, ?, ?, ?, ?
        )",
    )
    .bind(asset_id)
    .bind(file.byte_size)
    .bind(exif_width)
    .bind(exif_height)
    .bind(&exif.description)
    .bind(&exif.make)
    .bind(&exif.model)
    .bind(exif.orientation.map(|value| value.to_string()))
    .bind(&exif.date_time_original)
    .bind(modify_date)
    .bind(&exif.time_zone)
    .bind(&exif.lens_model)
    .bind(exif.f_number)
    .bind(exif.focal_length)
    .bind(exif.iso)
    .bind(&exif.exposure_time)
    .bind(exif.latitude)
    .bind(exif.longitude)
    .bind(exif.rating)
    .bind(now)
    .bind(update_id)
    .execute(&mut *transaction)
    .await?;
    sqlx::query("INSERT INTO asset_job_status (assetId, metadataExtractedAt) VALUES (?, ?)")
        .bind(asset_id)
        .bind(now)
        .execute(&mut *transaction)
        .await?;
    if let Some(thumbs) = thumbs {
        for (kind, relative) in [
            ("thumbnail", format!("thumbs/{asset_id}/thumbnail.jpg")),
            ("preview", format!("thumbs/{asset_id}/preview.jpg")),
        ] {
            let _ = thumbs;
            sqlx::query("INSERT INTO asset_file (id, assetId, type, path) VALUES (?, ?, ?, ?)")
                .bind(new_id())
                .bind(asset_id)
                .bind(kind)
                .bind(relative)
                .execute(&mut *transaction)
                .await?;
        }
    }
    if let Some(sidecar_key) = sidecar_key {
        sqlx::query("INSERT INTO asset_file (id, assetId, type, path) VALUES (?, ?, 'sidecar', ?)")
            .bind(new_id())
            .bind(asset_id)
            .bind(sidecar_key)
            .execute(&mut *transaction)
            .await?;
    }
    sqlx::query("UPDATE user SET quotaUsageInBytes = quotaUsageInBytes + ? WHERE id = ?")
        .bind(file.byte_size)
        .bind(owner_id)
        .execute(&mut *transaction)
        .await?;
    transaction.commit().await?;
    Ok(())
}

struct PlainOriginal {
    path: std::path::PathBuf,
    remove_on_drop: bool,
}

impl PlainOriginal {
    fn path(&self) -> &std::path::Path {
        &self.path
    }
}

impl Drop for PlainOriginal {
    fn drop(&mut self) {
        if self.remove_on_drop {
            let _ = std::fs::remove_file(&self.path);
        }
    }
}

fn image_dimensions(
    thumbs: &Option<ThumbFiles>,
    exif: &ExifMeta,
) -> (Option<i64>, Option<i64>, Option<i64>, Option<i64>) {
    let (raw_width, raw_height) = match thumbs {
        Some(thumbs) => (Some(thumbs.raw_width), Some(thumbs.raw_height)),
        None => (exif.pixel_width, exif.pixel_height),
    };
    let (width, height) = match thumbs {
        Some(thumbs) => (Some(thumbs.width), Some(thumbs.height)),
        None if exif_meta::is_sidewards(exif.orientation) => (raw_height, raw_width),
        None => (raw_width, raw_height),
    };
    (width, height, raw_width, raw_height)
}

async fn generate_thumbs(
    data_dir: &std::path::Path,
    asset_id: &str,
    source: &std::path::Path,
    asset_type: &str,
) -> (Option<ThumbFiles>, ExifMeta) {
    let data_dir = data_dir.to_path_buf();
    let asset_id = asset_id.to_string();
    let source = source.to_path_buf();
    let asset_type = asset_type.to_string();
    let joined = tokio::task::spawn_blocking(move || {
        if asset_type == "IMAGE" {
            let exif = exif_meta::read_path(&source);
            let thumbs =
                thumbs::write_image_thumbs(&data_dir, &asset_id, &source, exif.orientation);
            (thumbs, exif)
        } else if asset_type == "VIDEO" {
            (
                thumbs::write_video_frame(&data_dir, &asset_id, &source),
                ExifMeta::default(),
            )
        } else {
            (None, ExifMeta::default())
        }
    })
    .await;
    joined.unwrap_or_else(|_| (None, ExifMeta::default()))
}

pub(crate) fn sanitized_asset(record: &AssetRecord) -> Value {
    json!({
        "id": record.id,
        "type": record.asset_type,
        "originalMimeType": record.original_mime_type,
        "thumbhash": record.thumbhash.as_ref().map(|bytes| checksum_base64(bytes)),
        "localDateTime": record.local_date_time,
        "duration": record.duration,
        "livePhotoVideoId": record.live_photo_video_id,
        "hasMetadata": false,
        "width": record.width,
        "height": record.height,
    })
}

fn jpeg_response(bytes: Vec<u8>, range_header: Option<&str>) -> axum::response::Response {
    use axum::http::{header, HeaderValue, StatusCode};
    use axum::response::IntoResponse;
    const CACHE: &str = "private, max-age=86400, no-transform, stale-while-revalidate=2592000, stale-if-error=2592000";
    let len = bytes.len() as u64;
    if let Some(header_value) = range_header {
        let Some((start, end)) = crate::store::parse_range(header_value, len) else {
            let mut response = (
                StatusCode::RANGE_NOT_SATISFIABLE,
                [(
                    header::CONTENT_RANGE,
                    HeaderValue::from_str(&format!("bytes */{len}")).expect("range"),
                )],
            )
                .into_response();
            response
                .headers_mut()
                .insert(header::CACHE_CONTROL, HeaderValue::from_static(CACHE));
            return response;
        };
        let slice = bytes[start as usize..=end as usize].to_vec();
        let slice_len = slice.len();
        let mut response = (
            StatusCode::PARTIAL_CONTENT,
            [(header::CONTENT_TYPE, HeaderValue::from_static("image/jpeg"))],
            slice,
        )
            .into_response();
        let headers = response.headers_mut();
        headers.insert(
            header::CONTENT_LENGTH,
            HeaderValue::from_str(&slice_len.to_string()).expect("length"),
        );
        headers.insert(header::ACCEPT_RANGES, HeaderValue::from_static("bytes"));
        headers.insert(header::CACHE_CONTROL, HeaderValue::from_static(CACHE));
        headers.insert(
            header::CONTENT_RANGE,
            HeaderValue::from_str(&format!("bytes {start}-{end}/{len}")).expect("range"),
        );
        return response;
    }
    let byte_len = bytes.len();
    let mut response = (
        StatusCode::OK,
        [(header::CONTENT_TYPE, HeaderValue::from_static("image/jpeg"))],
        bytes,
    )
        .into_response();
    let headers = response.headers_mut();
    headers.insert(
        header::CONTENT_LENGTH,
        HeaderValue::from_str(&byte_len.to_string()).expect("length"),
    );
    headers.insert(header::ACCEPT_RANGES, HeaderValue::from_static("bytes"));
    headers.insert(header::CACHE_CONTROL, HeaderValue::from_static(CACHE));
    response
}

#[derive(sqlx::FromRow)]
struct OcrRow {
    id: String,
    asset_id: String,
    text: String,
    text_score: f64,
    box_score: f64,
    x1: f64,
    y1: f64,
    x2: f64,
    y2: f64,
    x3: f64,
    y3: f64,
    x4: f64,
    y4: f64,
}

fn asset_json(record: &AssetRecord, stack: Option<Value>) -> Value {
    let mut value = json!({
        "id": record.id,
        "type": record.asset_type,
        "thumbhash": record.thumbhash.as_ref().map(|bytes| checksum_base64(bytes)),
        "originalMimeType": record.original_mime_type,
        "localDateTime": record.local_date_time,
        "duration": record.duration,
        "livePhotoVideoId": record.live_photo_video_id,
        "hasMetadata": true,
        "width": record.width,
        "height": record.height,
        "createdAt": record.created_at,
        "ownerId": record.owner_id,
        "libraryId": null,
        "originalPath": record.original_path,
        "originalFileName": record.original_file_name,
        "fileCreatedAt": record.file_created_at,
        "fileModifiedAt": record.file_modified_at,
        "updatedAt": record.updated_at,
        "isFavorite": record.is_favorite != 0,
        "isArchived": record.visibility == "archive",
        "isTrashed": record.deleted_at.is_some(),
        "isOffline": record.is_offline != 0,
        "visibility": record.visibility,
        "checksum": checksum_base64(&record.checksum),
        "isEdited": record.is_edited != 0,
        "duplicateId": record.duplicate_id,
        "stack": stack,
    });
    value["exifInfo"] = exif_json(record);
    value
}

fn exif_json(record: &AssetRecord) -> Value {
    json!({
        "make": record.make,
        "model": record.model,
        "exifImageWidth": record.exif_width.or(record.width),
        "exifImageHeight": record.exif_height.or(record.height),
        "fileSizeInByte": record.file_size,
        "orientation": record.orientation,
        "dateTimeOriginal": record.date_time_original.as_deref().map(exif_meta::format_api_datetime),
        "modifyDate": record.modify_date,
        "timeZone": record.time_zone,
        "lensModel": record.lens_model,
        "fNumber": record.f_number,
        "focalLength": record.focal_length,
        "iso": record.iso,
        "exposureTime": record.exposure_time,
        "latitude": record.latitude,
        "longitude": record.longitude,
        "city": record.city,
        "state": record.state,
        "country": record.country,
        "description": record.description.clone().unwrap_or_default(),
        "projectionType": record.projection_type,
        "rating": record.rating,
    })
}

pub(crate) fn sync_asset_json(record: &AssetRecord) -> Value {
    json!({
        "id": record.id,
        "ownerId": record.owner_id,
        "originalFileName": record.original_file_name,
        "thumbhash": record.thumbhash.as_ref().map(|bytes| checksum_base64(bytes)),
        "checksum": checksum_base64(&record.checksum),
        "fileCreatedAt": record.file_created_at,
        "fileModifiedAt": record.file_modified_at,
        "createdAt": record.created_at,
        "localDateTime": record.local_date_time,
        "duration": record.duration,
        "type": record.asset_type,
        "deletedAt": record.deleted_at,
        "isFavorite": record.is_favorite != 0,
        "visibility": record.visibility,
        "livePhotoVideoId": record.live_photo_video_id,
        "stackId": record.stack_id,
        "libraryId": null,
        "width": record.width,
        "height": record.height,
        "isEdited": record.is_edited != 0,
    })
}

pub(crate) fn sync_exif_json(record: &AssetRecord) -> Value {
    json!({
        "assetId": record.id,
        "description": record.description.clone().unwrap_or_default(),
        "exifImageWidth": record.exif_width.or(record.width),
        "exifImageHeight": record.exif_height.or(record.height),
        "fileSizeInByte": record.file_size,
        "orientation": record.orientation,
        "dateTimeOriginal": record.date_time_original.as_deref().map(exif_meta::format_api_datetime),
        "modifyDate": record.modify_date,
        "timeZone": record.time_zone,
        "latitude": record.latitude,
        "longitude": record.longitude,
        "projectionType": record.projection_type,
        "city": record.city,
        "state": record.state,
        "country": record.country,
        "make": record.make,
        "model": record.model,
        "lensModel": record.lens_model,
        "fNumber": record.f_number,
        "focalLength": record.focal_length,
        "iso": record.iso,
        "exposureTime": record.exposure_time,
        "profileDescription": null,
        "rating": record.rating,
        "fps": null,
    })
}

fn is_uuid_v4(value: &str) -> bool {
    uuid::Uuid::parse_str(value).is_ok_and(|id| id.get_version() == Some(uuid::Version::Random))
}

fn string_list(value: Option<&Value>) -> Result<Vec<String>, DbError> {
    let list = value
        .and_then(|item| item.as_array())
        .ok_or(DbError::Validation)?;
    let mut ids = Vec::new();
    for item in list {
        ids.push(item.as_str().ok_or(DbError::Validation)?.to_string());
    }
    Ok(ids)
}

fn offset_of(value: &str) -> Option<String> {
    if value.ends_with('Z') || value.ends_with("+00:00") {
        return Some("UTC".to_string());
    }
    let tail = value.get(value.len().saturating_sub(6)..)?;
    if (tail.starts_with('+') || tail.starts_with('-')) && tail.as_bytes().get(3) == Some(&b':') {
        let hours: i32 = tail[1..3].parse().ok()?;
        let minutes: i32 = tail[4..6].parse().ok()?;
        let sign = if tail.starts_with('-') { '-' } else { '+' };
        if minutes == 0 {
            return Some(format!("UTC{sign}{hours}"));
        }
        return Some(format!("UTC{sign}{hours}:{minutes:02}"));
    }
    None
}

fn normalize_datetime(value: &str) -> Option<String> {
    let parsed = chrono::DateTime::parse_from_rfc3339(value).ok()?;
    Some(exif_meta::format_api_datetime(&parsed.to_rfc3339()))
}

fn zulu_datetime(value: &str) -> String {
    let Ok(parsed) = chrono::DateTime::parse_from_rfc3339(value) else {
        return value.to_string();
    };
    parsed
        .with_timezone(&chrono::Utc)
        .to_rfc3339_opts(chrono::SecondsFormat::Millis, true)
}

fn json_f64(value: Option<&Value>) -> Option<f64> {
    value.and_then(|item| {
        item.as_f64()
            .or_else(|| item.as_i64().map(|number| number as f64))
    })
}

enum SearchBind {
    Text(String),
    Blob(Vec<u8>),
}

fn optional_ids(value: Option<&Value>) -> Vec<String> {
    value
        .and_then(Value::as_array)
        .map(|items| {
            items
                .iter()
                .filter_map(Value::as_str)
                .map(str::to_string)
                .collect()
        })
        .unwrap_or_default()
}

fn push_like(sql: &mut String, binds: &mut Vec<SearchBind>, column: &str, value: Option<&str>) {
    let Some(value) = value.filter(|item| !item.is_empty()) else {
        return;
    };
    sql.push_str(&format!(" AND {column} LIKE ?"));
    binds.push(SearchBind::Text(format!("%{value}%")));
}

fn push_time(
    sql: &mut String,
    binds: &mut Vec<SearchBind>,
    column: &str,
    op: &str,
    value: Option<&Value>,
) {
    let Some(text) = value
        .and_then(Value::as_str)
        .filter(|item| !item.is_empty())
    else {
        return;
    };
    sql.push_str(&format!(" AND {column} {op} ?"));
    binds.push(SearchBind::Text(text.to_string()));
}

fn push_exif_filter(
    sql: &mut String,
    binds: &mut Vec<SearchBind>,
    body: &Value,
    key: &str,
    column: &str,
) {
    let Some(value) = body.get(key) else {
        return;
    };
    let include_null = body.get("includeNull").and_then(Value::as_bool) == Some(true);
    if value.is_null() {
        if include_null {
            sql.push_str(&format!(" AND ({column} IS NULL OR {column} = '')"));
        } else {
            sql.push_str(&format!(" AND {column} IS NULL"));
        }
        return;
    }
    let Some(text) = value.as_str() else {
        return;
    };
    sql.push_str(&format!(" AND {column} = ?"));
    binds.push(SearchBind::Text(text.to_string()));
    let _ = include_null;
}

fn is_unique(error: &DbError) -> bool {
    let DbError::Database(sqlx::Error::Database(database)) = error else {
        return false;
    };
    database
        .code()
        .as_deref()
        .is_some_and(|code| code == "2067" || code == "1555")
        || database.message().contains("UNIQUE constraint failed")
}
