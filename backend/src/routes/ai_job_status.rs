use crate::{
    AppState,
    db_index::get_job,
    error::AppError,
    jobs::ai_job::{self, IN_PROGRESS, job_id},
    model::ai_features::AiFeature,
};
use axum::{
    Json,
    extract::{Path, Query, State},
};
use serde::{Deserialize, Serialize};
use std::time::Duration;
use tokio::sync::watch;
use tokio::time::timeout;

#[derive(Deserialize)]
pub struct Params {
    wait: Option<bool>,
}

#[derive(Serialize)]
pub struct Response {
    id: String,
    status: String,
    filename: String,
}

pub async fn handler(
    State(state): State<AppState>,
    Path((path, feature)): Path<(String, AiFeature)>,
    Query(q): Query<Params>,
) -> Result<Json<Response>, AppError> {
    let id = job_id(&path, feature);
    let fallback_err = || AppError::NotFound("AI job not found".into());
    let mut record = get_job(&state.db, &id)?.ok_or_else(fallback_err)?;
    if q.wait == Some(true) && record.status == IN_PROGRESS {
        let mut rx = {
            let mut map = state
                .job_signals
                .lock()
                .map_err(|e| AppError::DbError(e.to_string()))?;
            map.entry(id.clone())
                .or_insert_with(|| watch::channel(0).0)
                .subscribe()
        };
        record = get_job(&state.db, &id)?.ok_or_else(fallback_err)?;
        if record.status == IN_PROGRESS {
            let _ = timeout(Duration::from_secs(30), rx.changed()).await;
            record = get_job(&state.db, &id)?.ok_or_else(fallback_err)?;
        }
    }

    Ok(Json(Response {
        id: record.id,
        status: record.status,
        filename: ai_job::output_filename(feature).into(),
    }))
}
