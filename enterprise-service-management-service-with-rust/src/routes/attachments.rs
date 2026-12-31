//! Case and knowledge article attachments with fail-closed MIME allow-list,
//! magic-byte verification, built-in EICAR & optional `ClamAV` `INSTREAM` scanning,
//! and retention/erasure coverage (spec §6.8, §6.15, §12).

use std::fmt::Write as _;

use axa::prelude::*;
use axum::http::{StatusCode, header};
use base64::Engine as _;
use serde::Deserialize;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use uuid::Uuid;

use super::{
    cases::{self, Access},
    id as parse_id, invalid, knowledge,
};
use crate::{
    audit,
    auth::{Caller, forbidden},
    db,
};

/// The largest file, chosen so that its base64 form and the fields around it fit the 2,000,000-byte
/// request body.
pub(crate) const MAX_BYTES: usize = 1_499_000;
const EICAR_SIGNATURE: &[u8] =
    b"X5O!P%@AP[4\\PZX54(P^)7CC)7}$EICAR-STANDARD-ANTIVIRUS-TEST-FILE!$H+H*";

const ALLOWED_TYPES: &[&str] = &[
    "application/pdf",
    "image/png",
    "image/jpeg",
    "image/webp",
    "text/plain",
    "text/csv",
    "application/vnd.openxmlformats-officedocument.wordprocessingml.document",
    "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet",
];

pub(super) fn routes() -> Routes {
    Routes::new()
        .prefix("/api")
        .add("/cases/{id}/attachments", get(list_case).post(upload_case))
        .add(
            "/knowledge/{id}/attachments",
            get(list_article).post(upload_article),
        )
        .add("/attachments/{id}", get(download).delete(remove))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct UploadInput {
    filename: String,
    content_type: String,
    data_base64: String,
}

fn sanitize_filename(raw: &str) -> std::result::Result<String, &'static str> {
    let base = raw.trim().rsplit(['/', '\\']).next().unwrap_or("").trim();
    if base.is_empty() || base.len() > 200 || base == "." || base == ".." {
        return Err("filename must be 1 to 200 safe characters");
    }
    if base
        .bytes()
        .any(|b| b < 0x20 || b == 0x7f || b == b'"' || b == b';')
    {
        return Err("filename contains disallowed characters");
    }
    Ok(base.to_owned())
}

fn verify_magic_bytes(content_type: &str, bytes: &[u8]) -> bool {
    match content_type {
        "application/pdf" => bytes.starts_with(b"%PDF-"),
        "image/png" => bytes.starts_with(b"\x89PNG\r\n\x1a\n"),
        "image/jpeg" => {
            bytes.len() >= 3 && bytes[0] == 0xFF && bytes[1] == 0xD8 && bytes[2] == 0xFF
        }
        "image/webp" => bytes.len() >= 12 && &bytes[..4] == b"RIFF" && &bytes[8..12] == b"WEBP",
        "application/vnd.openxmlformats-officedocument.wordprocessingml.document"
        | "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet" => {
            bytes.starts_with(b"PK\x03\x04")
        }
        "text/plain" | "text/csv" => !bytes.contains(&0) && std::str::from_utf8(bytes).is_ok(),
        _ => false,
    }
}

fn contains_eicar(bytes: &[u8]) -> bool {
    bytes
        .windows(EICAR_SIGNATURE.len())
        .any(|w| w == EICAR_SIGNATURE)
}

/// Scans `bytes` over `ClamAV`'s `zINSTREAM\0` TCP protocol. Returns `Ok(true)` when clean,
/// `Ok(false)` when `ClamAV` reports `FOUND`, or `Err` on transport/protocol failure (fail-closed).
pub(crate) async fn scan_clamav(addr: &str, bytes: &[u8]) -> std::result::Result<bool, String> {
    let mut stream = tokio::time::timeout(
        std::time::Duration::from_secs(10),
        tokio::net::TcpStream::connect(addr),
    )
    .await
    .map_err(|_| "malware scanner timed out".to_owned())?
    .map_err(|e| format!("malware scanner unavailable: {e}"))?;

    stream
        .write_all(b"zINSTREAM\0")
        .await
        .map_err(|e| e.to_string())?;
    for chunk in bytes.chunks(16_384) {
        let len = u32::try_from(chunk.len()).map_err(|_| "chunk overflow".to_owned())?;
        stream
            .write_all(&len.to_be_bytes())
            .await
            .map_err(|e| e.to_string())?;
        stream.write_all(chunk).await.map_err(|e| e.to_string())?;
    }
    stream
        .write_all(&0u32.to_be_bytes())
        .await
        .map_err(|e| e.to_string())?;
    stream.flush().await.map_err(|e| e.to_string())?;

    let mut reply = Vec::with_capacity(128);
    tokio::time::timeout(
        std::time::Duration::from_secs(10),
        stream.read_to_end(&mut reply),
    )
    .await
    .map_err(|_| "malware scanner reply timed out".to_owned())?
    .map_err(|e| e.to_string())?;
    let text = String::from_utf8_lossy(&reply);
    let trimmed = text.trim_end_matches('\0').trim();
    if trimmed.ends_with("OK") {
        Ok(true)
    } else if trimmed.contains("FOUND") {
        Ok(false)
    } else {
        Err(format!("unexpected malware scanner reply: {trimmed}"))
    }
}

struct ValidatedUpload {
    filename: String,
    content_type: String,
    bytes: Vec<u8>,
    sha256: String,
    scan_status: &'static str,
}

async fn validate_upload(input: &UploadInput) -> Result<ValidatedUpload> {
    let filename = sanitize_filename(&input.filename).map_err(|why| {
        Error::CustomError(
            StatusCode::UNPROCESSABLE_ENTITY,
            axa::error::ErrorDetail::new("invalid", why),
        )
    })?;
    let content_type = input.content_type.trim().to_ascii_lowercase();
    if !ALLOWED_TYPES.contains(&content_type.as_str()) {
        return invalid(
            "disallowed content_type; allowed: PDF, PNG, JPEG, WebP, plain text, CSV, DOCX, XLSX",
        );
    }
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(input.data_base64.trim())
        .map_err(|_| {
            Error::CustomError(
                StatusCode::UNPROCESSABLE_ENTITY,
                axa::error::ErrorDetail::new("invalid", "data_base64 is not valid base64"),
            )
        })?;
    if bytes.is_empty() || bytes.len() > MAX_BYTES {
        return invalid("attachment must be between 1 byte and 1,499,000 bytes");
    }
    if !verify_magic_bytes(&content_type, &bytes) {
        return invalid("attachment bytes do not match declared content_type");
    }
    if contains_eicar(&bytes) {
        return invalid("attachment rejected by malware check");
    }

    let scan_status = if let Ok(addr) = std::env::var("ESM_CLAMAV_ADDR")
        && !addr.trim().is_empty()
    {
        match scan_clamav(addr.trim(), &bytes).await {
            Ok(true) => "clean",
            Ok(false) => return invalid("attachment rejected by malware scanner"),
            Err(why) => {
                tracing::warn!(%why, "ClamAV scan failed");
                return Err(Error::CustomError(
                    StatusCode::SERVICE_UNAVAILABLE,
                    axa::error::ErrorDetail::new(
                        "scanner_unavailable",
                        "malware scanner unavailable",
                    ),
                ));
            }
        }
    } else {
        // The built-in test-file check above is not a scan.
        "unscanned"
    };

    let digest = Sha256::digest(&bytes);
    let mut sha256 = String::with_capacity(64);
    for b in digest {
        let _ = write!(sha256, "{b:02x}");
    }
    Ok(ValidatedUpload {
        filename,
        content_type,
        bytes,
        sha256,
        scan_status,
    })
}

async fn list_case(
    State(ctx): State<AppContext>,
    caller: Caller,
    Path(case): Path<String>,
) -> Result<Response> {
    let case_id = parse_id(&case)?;
    let mut tx = db::begin(&ctx.db, &caller.tenant).await?;
    let (_, access) = cases::load(&mut tx, &caller, case_id, false).await?;
    if access == Access::Tasks {
        return forbidden("task-only callers cannot read case attachments");
    }
    let items: Vec<Value> = sqlx::query_scalar(
        "SELECT jsonb_build_object( \
           'id', id, 'filename', filename, 'content_type', content_type, \
           'size_bytes', size_bytes, 'sha256', sha256, 'scan_status', scan_status, \
           'uploaded_by', uploaded_by, 'created_at', created_at) \
         FROM attachments WHERE case_id = $1 ORDER BY created_at, id",
    )
    .bind(case_id)
    .fetch_all(&mut *tx)
    .await?;
    format::json(json!({"items": items}))
}

async fn upload_case(
    State(ctx): State<AppContext>,
    caller: Caller,
    Path(case): Path<String>,
    Json(input): Json<UploadInput>,
) -> Result<Response> {
    let case_id = parse_id(&case)?;
    let file = validate_upload(&input).await?;
    let mut tx = db::begin(&ctx.db, &caller.tenant).await?;
    let (_, access) = cases::load(&mut tx, &caller, case_id, false).await?;
    if matches!(access, Access::Tasks | Access::Observer) {
        return forbidden("only the requester or owning-department staff may upload attachments");
    }
    let size = i32::try_from(file.bytes.len()).map_err(|_| Error::string("size overflow"))?;
    let id: Uuid = sqlx::query_scalar(
        "INSERT INTO attachments \
           (case_id, filename, content_type, size_bytes, sha256, scan_status, content, uploaded_by) \
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8) RETURNING id",
    )
    .bind(case_id)
    .bind(&file.filename)
    .bind(&file.content_type)
    .bind(size)
    .bind(&file.sha256)
    .bind(file.scan_status)
    .bind(&file.bytes)
    .bind(&caller.sub)
    .fetch_one(&mut *tx)
    .await?;
    audit::record(
        &mut tx,
        &caller.sub,
        "attachment.added",
        &id.to_string(),
        json!({
            "case_id": case_id,
            "content_type": file.content_type,
            "size_bytes": size,
            "sha256": file.sha256,
            "scan_status": file.scan_status,
        }),
    )
    .await?;
    tx.commit().await?;
    Ok((
        StatusCode::CREATED,
        Json(json!({
            "id": id,
            "filename": file.filename,
            "content_type": file.content_type,
            "size_bytes": size,
            "sha256": file.sha256,
            "scan_status": file.scan_status,
        })),
    )
        .into_response())
}

async fn article_access(
    tx: &mut db::Tx,
    caller: &Caller,
    article_id: Uuid,
    write: bool,
) -> Result<()> {
    let row: Option<(bool, bool, Option<String>)> = sqlx::query_as(
        "SELECT a.published, COALESCE(d.restricted, false), d.key FROM knowledge_articles a \
         LEFT JOIN departments d ON d.id = a.department_id WHERE a.id = $1",
    )
    .bind(article_id)
    .fetch_optional(&mut **tx)
    .await?;
    let Some((published, restricted, dept)) = row else {
        return Err(Error::NotFound);
    };
    if knowledge::hidden_draft(caller, published, restricted, dept.as_deref()) {
        return Err(Error::NotFound);
    }
    let can_edit = caller.admin || dept.as_deref().is_some_and(|d| caller.works_in(d));
    if write {
        if !can_edit {
            return forbidden("only the owning department's staff may manage article attachments");
        }
        return Ok(());
    }
    if !published && !can_edit {
        return Err(Error::NotFound);
    }
    Ok(())
}

async fn list_article(
    State(ctx): State<AppContext>,
    caller: Caller,
    Path(article): Path<String>,
) -> Result<Response> {
    let article_id = parse_id(&article)?;
    let mut tx = db::begin(&ctx.db, &caller.tenant).await?;
    article_access(&mut tx, &caller, article_id, false).await?;
    let items: Vec<Value> = sqlx::query_scalar(
        "SELECT jsonb_build_object( \
           'id', id, 'filename', filename, 'content_type', content_type, \
           'size_bytes', size_bytes, 'sha256', sha256, 'scan_status', scan_status, \
           'uploaded_by', uploaded_by, 'created_at', created_at) \
         FROM attachments WHERE article_id = $1 ORDER BY created_at, id",
    )
    .bind(article_id)
    .fetch_all(&mut *tx)
    .await?;
    format::json(json!({"items": items}))
}

async fn upload_article(
    State(ctx): State<AppContext>,
    caller: Caller,
    Path(article): Path<String>,
    Json(input): Json<UploadInput>,
) -> Result<Response> {
    let article_id = parse_id(&article)?;
    let file = validate_upload(&input).await?;
    let mut tx = db::begin(&ctx.db, &caller.tenant).await?;
    article_access(&mut tx, &caller, article_id, true).await?;
    let size = i32::try_from(file.bytes.len()).map_err(|_| Error::string("size overflow"))?;
    let id: Uuid = sqlx::query_scalar(
        "INSERT INTO attachments \
           (article_id, filename, content_type, size_bytes, sha256, scan_status, content, uploaded_by) \
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8) RETURNING id",
    )
    .bind(article_id)
    .bind(&file.filename)
    .bind(&file.content_type)
    .bind(size)
    .bind(&file.sha256)
    .bind(file.scan_status)
    .bind(&file.bytes)
    .bind(&caller.sub)
    .fetch_one(&mut *tx)
    .await?;
    audit::record(
        &mut tx,
        &caller.sub,
        "attachment.added",
        &id.to_string(),
        json!({
            "article_id": article_id,
            "content_type": file.content_type,
            "size_bytes": size,
            "sha256": file.sha256,
            "scan_status": file.scan_status,
        }),
    )
    .await?;
    tx.commit().await?;
    Ok((
        StatusCode::CREATED,
        Json(json!({
            "id": id,
            "filename": file.filename,
            "content_type": file.content_type,
            "size_bytes": size,
            "sha256": file.sha256,
            "scan_status": file.scan_status,
        })),
    )
        .into_response())
}

#[derive(sqlx::FromRow)]
struct StoredAttachment {
    case_id: Option<Uuid>,
    article_id: Option<Uuid>,
    filename: String,
    content_type: String,
    scan_status: String,
    content: Vec<u8>,
    sha256: String,
}

async fn download(
    State(ctx): State<AppContext>,
    caller: Caller,
    Path(id): Path<String>,
) -> Result<Response> {
    let id = parse_id(&id)?;
    let mut tx = db::begin(&ctx.db, &caller.tenant).await?;
    let row: Option<StoredAttachment> = sqlx::query_as(
        "SELECT case_id, article_id, filename, content_type, scan_status, content, sha256 \
         FROM attachments WHERE id = $1",
    )
    .bind(id)
    .fetch_optional(&mut *tx)
    .await?;
    let Some(row) = row else {
        return Err(Error::NotFound);
    };
    if let Some(case_id) = row.case_id {
        let (_, access) = cases::load(&mut tx, &caller, case_id, false).await?;
        if access == Access::Tasks {
            return Err(Error::NotFound);
        }
    } else if let Some(article_id) = row.article_id {
        article_access(&mut tx, &caller, article_id, false).await?;
    }
    if row.scan_status == "quarantined" {
        return invalid("quarantined attachments cannot be downloaded");
    }
    let disposition = format!("attachment; filename=\"{}\"", row.filename);
    Ok(axum::response::IntoResponse::into_response((
        [
            (header::CONTENT_TYPE, row.content_type),
            (header::CONTENT_DISPOSITION, disposition),
            (header::X_CONTENT_TYPE_OPTIONS, "nosniff".to_owned()),
            (header::CACHE_CONTROL, "no-store".to_owned()),
        ],
        row.content,
    )))
}

async fn remove(
    State(ctx): State<AppContext>,
    caller: Caller,
    Path(id): Path<String>,
) -> Result<Response> {
    let id = parse_id(&id)?;
    // The retention lock: a hold cannot be placed while the file is being removed.
    let mut tx = db::begin_retention(&ctx.db, &caller.tenant).await?;
    let row: Option<StoredAttachment> = sqlx::query_as(
        "SELECT case_id, article_id, filename, content_type, scan_status, content, sha256 \
         FROM attachments WHERE id = $1 FOR UPDATE",
    )
    .bind(id)
    .fetch_optional(&mut *tx)
    .await?;
    let Some(row) = row else {
        return Err(Error::NotFound);
    };
    if let Some(case_id) = row.case_id {
        let (found, access) = cases::load(&mut tx, &caller, case_id, false).await?;
        caller.require_admin()?;
        if access != Access::Agent {
            return forbidden("only an owning-department administrator may delete attachments");
        }
        if found["legal_hold"] == true {
            return invalid("the case is under legal hold, so its files are kept");
        }
    } else if let Some(article_id) = row.article_id {
        article_access(&mut tx, &caller, article_id, true).await?;
    }
    sqlx::query("DELETE FROM attachments WHERE id = $1")
        .bind(id)
        .execute(&mut *tx)
        .await?;
    audit::record(
        &mut tx,
        &caller.sub,
        "attachment.deleted",
        &id.to_string(),
        json!({
            "case_id": row.case_id,
            "article_id": row.article_id,
            "sha256": row.sha256,
        }),
    )
    .await?;
    tx.commit().await?;
    Ok(StatusCode::NO_CONTENT.into_response())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validates_magic_bytes_and_rejects_dangerous_types_and_eicar() {
        assert!(verify_magic_bytes("application/pdf", b"%PDF-1.7\n"));
        assert!(!verify_magic_bytes("application/pdf", b"<html>nope</html>"));
        assert!(verify_magic_bytes("image/png", b"\x89PNG\r\n\x1a\nrest"));
        assert!(!verify_magic_bytes("image/svg+xml", b"<svg/>"));
        assert!(verify_magic_bytes("text/plain", b"hello world"));
        assert!(!verify_magic_bytes("text/plain", b"bad\x00byte"));
        assert!(contains_eicar(EICAR_SIGNATURE));
        assert!(!contains_eicar(b"harmless document"));
        assert_eq!(
            sanitize_filename("../dir/report.pdf").unwrap(),
            "report.pdf"
        );
        assert!(sanitize_filename("bad\"name.pdf").is_err());
    }

    #[tokio::test]
    async fn clamav_instream_client_distinguishes_clean_and_found() {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let server = tokio::spawn(async move {
            for _ in 0..2 {
                let (mut sock, _) = listener.accept().await.unwrap();
                let mut cmd = [0u8; 10];
                sock.read_exact(&mut cmd).await.unwrap();
                assert_eq!(&cmd, b"zINSTREAM\0");
                let mut payload = Vec::new();
                loop {
                    let mut len_buf = [0u8; 4];
                    sock.read_exact(&mut len_buf).await.unwrap();
                    let len = u32::from_be_bytes(len_buf) as usize;
                    if len == 0 {
                        break;
                    }
                    let mut chunk = vec![0u8; len];
                    sock.read_exact(&mut chunk).await.unwrap();
                    payload.extend_from_slice(&chunk);
                }
                let reply = if payload.windows(5).any(|w| w == b"VIRUS") {
                    b"stream: Test.Malware FOUND\0".as_slice()
                } else {
                    b"stream: OK\0".as_slice()
                };
                sock.write_all(reply).await.unwrap();
            }
        });
        assert!(scan_clamav(&addr.to_string(), b"clean file").await.unwrap());
        assert!(
            !scan_clamav(&addr.to_string(), b"has VIRUS inside")
                .await
                .unwrap()
        );
        server.await.unwrap();
    }
}
