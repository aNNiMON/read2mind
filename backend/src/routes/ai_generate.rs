use axum::{
    Json,
    extract::{Path, State},
    http::StatusCode,
};
use chrono::{Local, SecondsFormat};
use serde::{Deserialize, Serialize};
use tokio::sync::watch;

use crate::{
    AppState, db_index,
    error::AppError,
    jobs::ai_job::{self, COMPLETED, IN_PROGRESS, SKIPPED, job_id},
    model::{
        ai_features::AiFeature,
        attachment::CONTENT_FILE_NAME,
        item::{Item, ItemKind},
    },
};

#[derive(Debug, Deserialize)]
pub struct AiGenerateRequest {
    pub feature: AiFeature,
}

#[derive(Debug, Serialize)]
pub struct AiGenerateResponse {
    pub id: String,
    pub status: String,
    pub filename: String,
}

pub async fn handler(
    State(state): State<AppState>,
    Path(path): Path<String>,
    Json(req): Json<AiGenerateRequest>,
) -> Result<(StatusCode, Json<AiGenerateResponse>), AppError> {
    let ai_config = state
        .config
        .ai
        .clone()
        .ok_or_else(|| AppError::ConfigError("AI features are not enabled".to_owned()))?;

    // Input content for AI job
    let content = {
        let storage = state.storage.read()?;
        let metadata = storage.read_metadata(&path)?;
        match metadata.kind {
            ItemKind::Article | ItemKind::Video => {
                storage.read_attachment(&path, CONTENT_FILE_NAME)?
            }
            _ => {
                return Err(AppError::InvalidRequest(
                    "Item does not support AI processing".to_owned(),
                ));
            }
        }
    };

    let id = job_id(&path, req.feature);
    let filename = ai_job::output_filename(req.feature).to_owned();

    // Skip if job is already in progress
    if db_index::get_job(&state.db, &id)?.is_some_and(|r| r.status == IN_PROGRESS) {
        return Ok((
            StatusCode::ACCEPTED,
            Json(AiGenerateResponse {
                id,
                status: IN_PROGRESS.to_owned(),
                filename,
            }),
        ));
    }

    db_index::upsert_job(&state.db, &id, IN_PROGRESS)?;
    notify(&state, &id)?;

    let bg = state.clone();
    let task_id = id.clone();
    let task_path = path;
    let task_filename = filename.clone();
    let feature = req.feature;
    tokio::spawn(async move {
        let result = match feature {
            AiFeature::Summary => ai_job::summarize(&bg.client, &ai_config, &content).await,
            AiFeature::Mindmap => ai_job::mindmap(&bg.client, &ai_config, &content).await,
        };
        let status = match result {
            Err(e) => e,
            Ok(None) => SKIPPED.to_owned(),
            Ok(Some(text)) => match save_result(&bg, &task_path, &task_filename, &text) {
                Ok(_) => COMPLETED.to_owned(),
                Err(e) => e.to_string(),
            },
        };

        if let Err(error) = db_index::upsert_job(&bg.db, &task_id, &status) {
            tracing::error!(%task_id, "failed to record AI job result: {error}");
            return;
        }
        if let Err(error) = notify(&bg, &task_id) {
            tracing::error!(%task_id, "failed to notify AI job waiters: {error}");
        }
    });

    Ok((
        StatusCode::ACCEPTED,
        Json(AiGenerateResponse {
            id,
            status: IN_PROGRESS.to_owned(),
            filename,
        }),
    ))
}

pub fn notify(state: &AppState, id: &str) -> Result<(), AppError> {
    let signal = {
        let mut signals = state
            .job_signals
            .lock()
            .map_err(|e| AppError::DbError(format!("job signal lock: {e}")))?;
        signals
            .entry(id.to_owned())
            .or_insert_with(|| watch::channel(0).0)
            .clone()
    };
    signal.send_modify(|version| *version += 1);
    Ok(())
}

fn save_result(state: &AppState, path: &str, filename: &str, text: &str) -> Result<(), AppError> {
    let mut storage = state.storage.write()?;
    let mut metadata = storage.read_metadata(path)?;
    storage.save_attachment_by_item_path(path, filename, text.as_bytes())?;
    metadata.updated_at = Some(Local::now().to_rfc3339_opts(SecondsFormat::Secs, true));
    storage.save_metadata(&metadata, path)?;
    db_index::add_item(&state.db, &Item::from_metadata(metadata, path.to_owned()))
}
