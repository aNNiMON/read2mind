use std::{collections::HashSet, time::Duration};

use axum::{
    Json,
    extract::{Path, Query, State},
    http::StatusCode,
};
use serde::Deserialize;
use tokio::{sync::watch, time::timeout};

use crate::{
    AppState,
    error::AppError,
    jobs::resources_job::{self, DownloadResourcesJobState, IN_PROGRESS},
    routes::ai_generate::notify,
};

#[derive(Debug, Deserialize)]
pub struct DownloadResourcesRequest {
    pub urls: Vec<String>,
}

#[derive(Debug, Deserialize)]
pub struct Params {
    pub wait: Option<bool>,
}

pub async fn get_handler(
    State(state): State<AppState>,
    Path(path): Path<String>,
    Query(q): Query<Params>,
) -> Result<Json<DownloadResourcesJobState>, AppError> {
    let id = resources_job::job_id(&path);
    let fallback_err = || AppError::NotFound("Download resources job not found".to_owned());

    let mut job_state = resources_job::load_job_state(&state.db, &id)?.ok_or_else(fallback_err)?;
    if q.wait == Some(true) && job_state.status == IN_PROGRESS {
        let mut rx = {
            let mut map = state
                .job_signals
                .lock()
                .map_err(|e| AppError::DbError(format!("job signal lock: {e}")))?;
            map.entry(id.clone())
                .or_insert_with(|| watch::channel(0).0)
                .subscribe()
        };
        job_state = resources_job::load_job_state(&state.db, &id)?.ok_or_else(fallback_err)?;
        if job_state.status == IN_PROGRESS {
            let _ = timeout(Duration::from_secs(30), rx.changed()).await;
            job_state = resources_job::load_job_state(&state.db, &id)?.ok_or_else(fallback_err)?;
        }
    }

    Ok(Json(job_state))
}

pub async fn post_handler(
    State(state): State<AppState>,
    Path(path): Path<String>,
    Json(req): Json<DownloadResourcesRequest>,
) -> Result<(StatusCode, Json<DownloadResourcesJobState>), AppError> {
    let mut seen = HashSet::new();
    let urls: Vec<String> = req
        .urls
        .into_iter()
        .map(|u| u.trim().to_owned())
        .filter(|u| !u.is_empty() && seen.insert(u.clone()))
        .collect();

    if urls.is_empty() {
        return Err(AppError::InvalidRequest(
            "urls must not be empty".to_owned(),
        ));
    }

    let referer = {
        let storage = state.storage.read()?;
        let metadata = storage.read_metadata(&path)?;
        metadata.url
    };

    let id = resources_job::job_id(&path);
    if let Some(existing) = resources_job::load_job_state(&state.db, &id)?
        && existing.status == IN_PROGRESS
    {
        return Ok((StatusCode::ACCEPTED, Json(existing)));
    }

    let initial_state = DownloadResourcesJobState {
        id: id.clone(),
        status: IN_PROGRESS.to_owned(),
        total: urls.len(),
        completed: 0,
        failed: 0,
        downloaded: Vec::new(),
        errors: Vec::new(),
    };

    resources_job::save_job_state(&state.db, &initial_state)?;
    notify(&state, &id)?;

    let bg_state = state.clone();
    tokio::spawn(async move {
        resources_job::download(bg_state, path, referer, urls).await;
    });

    Ok((StatusCode::ACCEPTED, Json(initial_state)))
}
