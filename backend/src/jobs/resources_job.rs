use std::{collections::HashMap, sync::Arc};

use chrono::{Local, SecondsFormat};
use reqwest::Url;
use serde::{Deserialize, Serialize};
use tokio::{sync::Semaphore, task::JoinSet};

use crate::{
    AppState,
    db_index::{self, DbIndex},
    error::AppError,
    jobs::{
        download_job::{self, DownloadJob},
        md_resources::MdResources,
    },
    model::{attachment::CONTENT_FILE_NAME, item::Item},
    routes::ai_generate::notify,
    validate,
};

pub const IN_PROGRESS: &str = "in_progress";
pub const COMPLETED: &str = "completed";
pub const FAILED: &str = "failed";

const MAX_CONCURRENT_DOWNLOADS: usize = 5;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct DownloadedResource {
    pub url: String,
    pub filename: String,
    pub size: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ResourceDownloadError {
    pub url: String,
    pub error: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct DownloadResourcesJobState {
    pub id: String,
    pub status: String,
    pub total: usize,
    pub completed: usize,
    pub failed: usize,
    pub downloaded: Vec<DownloadedResource>,
    pub errors: Vec<ResourceDownloadError>,
}

pub fn job_id(path: &str) -> String {
    format!("download-resources:{path}")
}

pub fn load_job_state(
    db: &DbIndex,
    id: &str,
) -> Result<Option<DownloadResourcesJobState>, AppError> {
    let Some(record) = db_index::get_job(db, id)? else {
        return Ok(None);
    };
    let payload = record.payload.ok_or_else(|| {
        AppError::DbError(format!("Missing payload for download resources job {id}"))
    })?;
    let state: DownloadResourcesJobState = serde_json::from_str(&payload)
        .map_err(|e| AppError::DbError(format!("Invalid job payload for {id}: {e}")))?;
    Ok(Some(state))
}

pub fn save_job_state(db: &DbIndex, job: &DownloadResourcesJobState) -> Result<(), AppError> {
    let payload = serde_json::to_string(job)
        .map_err(|e| AppError::DbError(format!("Failed to serialize job state: {e}")))?;
    db_index::upsert_job_with_payload(db, &job.id, &job.status, Some(&payload))
}

pub async fn download(
    state: AppState,
    item_path: String,
    referer: Option<String>,
    urls: Vec<String>,
) {
    let task_id = job_id(&item_path);
    let mut job_state = DownloadResourcesJobState {
        id: task_id.clone(),
        status: IN_PROGRESS.to_owned(),
        total: urls.len(),
        completed: 0,
        failed: 0,
        downloaded: Vec::new(),
        errors: Vec::new(),
    };

    let semaphore = Arc::new(Semaphore::new(MAX_CONCURRENT_DOWNLOADS));
    let mut join_set = JoinSet::new();

    for url in urls {
        let client = state.client.clone();
        let referer = referer.clone();
        let permit_sem = Arc::clone(&semaphore);

        join_set.spawn(async move {
            let _permit = match permit_sem.acquire_owned().await {
                Ok(permit) => permit,
                Err(e) => return (url, Err(format!("semaphore closed: {e}"))),
            };

            let is_http = Url::parse(&url)
                .map(|parsed| matches!(parsed.scheme(), "http" | "https"))
                .unwrap_or(false);
            if !is_http {
                return (url.clone(), Err(format!("invalid external URL: {url}")));
            }

            let result = DownloadJob::new(client, url.clone())
                .with_referer(referer)
                .download()
                .await;
            (url, result)
        });
    }

    let mut fatal_error: Option<String> = None;

    while let Some(joined) = join_set.join_next().await {
        match joined {
            Ok((url, Ok(downloaded))) => {
                let base_name = MdResources::suggested_filename_for_url(&url);
                let with_ext = download_job::apply_content_type_extension(
                    &base_name,
                    downloaded.content_type.as_deref(),
                );
                let sanitized = validate::sanitize_attachment_filename(&with_ext);

                match save_downloaded_attachment(&state, &item_path, &sanitized, &downloaded.bytes)
                {
                    Ok(final_filename) => {
                        job_state.completed += 1;
                        job_state.downloaded.push(DownloadedResource {
                            url,
                            filename: final_filename,
                            size: downloaded.bytes.len(),
                        });
                    }
                    Err(AppError::NotFound(msg)) => {
                        fatal_error = Some(msg.clone());
                        job_state.failed += 1;
                        job_state
                            .errors
                            .push(ResourceDownloadError { url, error: msg });
                        break;
                    }
                    Err(e) => {
                        job_state.failed += 1;
                        job_state.errors.push(ResourceDownloadError {
                            url,
                            error: e.to_string(),
                        });
                    }
                }
            }
            Ok((url, Err(err))) => {
                job_state.failed += 1;
                job_state
                    .errors
                    .push(ResourceDownloadError { url, error: err });
            }
            Err(join_err) => {
                fatal_error = Some(format!("download task panicked: {join_err}"));
                break;
            }
        }

        if let Err(error) = save_job_state(&state.db, &job_state) {
            tracing::error!(%task_id, "failed to persist download resources progress: {error}");
        }
        if let Err(error) = notify(&state, &task_id) {
            tracing::error!(%task_id, "failed to notify download resources waiters: {error}");
        }
    }

    if fatal_error.is_none() && !job_state.downloaded.is_empty() {
        let url_map: HashMap<String, String> = job_state
            .downloaded
            .iter()
            .map(|d| (d.url.clone(), d.filename.clone()))
            .collect();

        if let Err(err) = rewrite_content_and_update_item(&state, &item_path, &url_map) {
            tracing::error!(%task_id, "failed to rewrite content.md: {err}");
            fatal_error = Some(err.to_string());
        }
    }

    job_state.status = if fatal_error.is_some()
        || (job_state.downloaded.is_empty() && !job_state.errors.is_empty())
    {
        FAILED.to_owned()
    } else {
        COMPLETED.to_owned()
    };

    if let Err(error) = save_job_state(&state.db, &job_state) {
        tracing::error!(%task_id, "failed to record download resources job result: {error}");
        return;
    }
    if let Err(error) = notify(&state, &task_id) {
        tracing::error!(%task_id, "failed to notify download resources waiters: {error}");
    }
}

fn save_downloaded_attachment(
    state: &AppState,
    item_path: &str,
    sanitized_filename: &str,
    bytes: &[u8],
) -> Result<String, AppError> {
    let mut storage = state.storage.write()?;
    let _ = storage.read_metadata(item_path)?;
    let final_filename =
        storage.resolve_unique_attachment_filename(item_path, sanitized_filename)?;
    storage.save_attachment_by_item_path(item_path, &final_filename, bytes)?;
    Ok(final_filename)
}

fn rewrite_content_and_update_item(
    state: &AppState,
    item_path: &str,
    url_map: &HashMap<String, String>,
) -> Result<(), AppError> {
    let mut storage = state.storage.write()?;
    let mut metadata = storage.read_metadata(item_path)?;
    let content = storage.read_attachment(item_path, CONTENT_FILE_NAME)?;
    let rewritten = MdResources::rewrite(&content, url_map);
    storage.save_attachment_by_item_path(item_path, CONTENT_FILE_NAME, rewritten.as_bytes())?;
    metadata.updated_at = Some(Local::now().to_rfc3339_opts(SecondsFormat::Secs, true));
    storage.save_metadata(&metadata, item_path)?;
    db_index::add_item(
        &state.db,
        &Item::from_metadata(metadata, item_path.to_owned()),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        config::Config,
        model::item::{ItemKind, ItemMetadata, ItemStatus},
        storage::Storage,
    };
    use reqwest::Client;
    use std::{
        fs,
        path::PathBuf,
        sync::Mutex,
        time::{SystemTime, UNIX_EPOCH},
    };
    use tokio::{
        io::{AsyncReadExt, AsyncWriteExt},
        net::TcpListener,
    };

    struct TempDirGuard(PathBuf);

    impl Drop for TempDirGuard {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn temp_state() -> (AppState, TempDirGuard) {
        let unique = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("read2mind-resources-job-{unique}"));
        fs::create_dir_all(&dir).unwrap();
        let state = AppState {
            client: Client::new(),
            config: Arc::new(Config::default()),
            db: Arc::new(Mutex::new(db_index::open().unwrap())),
            storage: Arc::new(Storage::new(dir.clone())),
            job_signals: Arc::new(Mutex::new(HashMap::new())),
        };
        (state, TempDirGuard(dir))
    }

    fn create_article(state: &AppState, item_path: &str, content: &str) {
        let metadata = ItemMetadata {
            kind: ItemKind::Article,
            title: "Test Article".to_owned(),
            url: Some("https://example.com/article".to_owned()),
            tags: vec![],
            author: None,
            status: ItemStatus::New,
            created_at: "2026-12-06T12:00:00Z".to_owned(),
            updated_at: None,
            published_at: None,
        };
        let mut storage = state.storage.write().unwrap();
        storage.save_metadata(&metadata, item_path).unwrap();
        storage
            .save_attachment_by_item_path(item_path, CONTENT_FILE_NAME, content.as_bytes())
            .unwrap();
        db_index::add_item(
            &state.db,
            &Item::from_metadata(metadata, item_path.to_owned()),
        )
        .unwrap();
    }

    async fn spawn_mock_server() -> (String, tokio::task::JoinHandle<()>) {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let handle = tokio::spawn(async move {
            loop {
                let Ok((mut socket, _)) = listener.accept().await else {
                    break;
                };
                tokio::spawn(async move {
                    let mut buf = [0u8; 2048];
                    let n = socket.read(&mut buf).await.unwrap_or(0);
                    let req = String::from_utf8_lossy(&buf[..n]);
                    let path = req
                        .lines()
                        .next()
                        .and_then(|line| line.split_whitespace().nth(1))
                        .unwrap_or("/");

                    let response: &[u8] = match path {
                        "/img-no-ext" => {
                            b"HTTP/1.1 200 OK\r\nContent-Type: image/webp\r\nContent-Length: 4\r\nConnection: close\r\n\r\nWEBP"
                        }
                        "/photo.png" => {
                            b"HTTP/1.1 200 OK\r\nContent-Type: image/png\r\nContent-Length: 3\r\nConnection: close\r\n\r\nPNG"
                        }
                        _ => {
                            b"HTTP/1.1 404 Not Found\r\nContent-Length: 9\r\nConnection: close\r\n\r\nnot found"
                        }
                    };
                    let _ = socket.write_all(response).await;
                });
            }
        });
        (format!("http://{addr}"), handle)
    }

    #[tokio::test]
    async fn downloads_resources_rewrites_content_and_preserves_failures() {
        let (state, _guard) = temp_state();
        let (base_url, server_handle) = spawn_mock_server().await;
        let item_path = "20261206 Test Article";

        let img_url = format!("{base_url}/img-no-ext");
        let png_url = format!("{base_url}/photo.png");
        let missing_url = format!("{base_url}/missing.jpg");

        let content =
            format!("![first]({img_url})\n![second]({png_url})\n![missing]({missing_url})\n");
        create_article(&state, item_path, &content);

        // Pre-create photo.png to verify collision resolution
        {
            let mut storage = state.storage.write().unwrap();
            storage
                .save_attachment_by_item_path(item_path, "photo.png", b"old")
                .unwrap();
        }

        let id = job_id(item_path);
        save_job_state(
            &state.db,
            &DownloadResourcesJobState {
                id: id.clone(),
                status: IN_PROGRESS.to_owned(),
                total: 3,
                completed: 0,
                failed: 0,
                downloaded: vec![],
                errors: vec![],
            },
        )
        .unwrap();

        download(
            state.clone(),
            item_path.to_owned(),
            Some("https://example.com/article".to_owned()),
            vec![img_url.clone(), png_url.clone(), missing_url.clone()],
        )
        .await;

        server_handle.abort();

        let job = load_job_state(&state.db, &id).unwrap().unwrap();
        assert_eq!(job.status, COMPLETED);
        assert_eq!(job.total, 3);
        assert_eq!(job.completed, 2);
        assert_eq!(job.failed, 1);
        assert_eq!(job.downloaded.len(), 2);
        assert_eq!(job.errors.len(), 1);
        assert_eq!(job.errors[0].url, missing_url);

        let storage = state.storage.read().unwrap();
        let updated_content = storage
            .read_attachment(item_path, CONTENT_FILE_NAME)
            .unwrap();
        assert!(updated_content.contains("![first](img-no-ext.webp)"));
        assert!(updated_content.contains("![second](photo_1.png)"));
        assert!(updated_content.contains(&format!("![missing]({missing_url})")));
        assert_eq!(
            storage
                .read_attachment(item_path, "img-no-ext.webp")
                .unwrap(),
            "WEBP"
        );
        assert_eq!(
            storage.read_attachment(item_path, "photo_1.png").unwrap(),
            "PNG"
        );
        let metadata = storage.read_metadata(item_path).unwrap();
        assert!(metadata.updated_at.is_some());
    }

    #[tokio::test]
    async fn marks_job_failed_when_all_downloads_fail() {
        let (state, _guard) = temp_state();
        let (base_url, server_handle) = spawn_mock_server().await;
        let item_path = "20261206 Failed Article";
        let missing_url = format!("{base_url}/missing.jpg");
        let original_content = format!("![missing]({missing_url})\n");
        create_article(&state, item_path, &original_content);

        download(state.clone(), item_path.to_owned(), None, vec![missing_url]).await;

        server_handle.abort();

        let job = load_job_state(&state.db, &job_id(item_path))
            .unwrap()
            .unwrap();
        assert_eq!(job.status, FAILED);
        assert_eq!(job.completed, 0);
        assert_eq!(job.failed, 1);

        let storage = state.storage.read().unwrap();
        let content = storage
            .read_attachment(item_path, CONTENT_FILE_NAME)
            .unwrap();
        assert_eq!(content, original_content);
    }
}
