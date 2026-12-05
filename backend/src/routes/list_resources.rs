use axum::{
    Json,
    extract::{Path, State},
};
use serde::Serialize;

use crate::{
    AppState,
    error::AppError,
    jobs::md_resources::{ExternalResource, MdResources},
    model::attachment::CONTENT_FILE_NAME,
};

#[derive(Debug, Serialize)]
pub struct ResourcesResponse {
    pub resources: Vec<ExternalResource>,
}

pub async fn handler(
    State(state): State<AppState>,
    Path(path): Path<String>,
) -> Result<Json<ResourcesResponse>, AppError> {
    let content = {
        let storage = state.storage.read()?;
        storage.read_attachment(&path, CONTENT_FILE_NAME)?
    };

    let resources = MdResources::extract(&content);
    Ok(Json(ResourcesResponse { resources }))
}
