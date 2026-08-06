use crate::state::{DatafeedCache, HttpClients};
use crate::v1::error::ApiError;
use axum::Json;
use axum::extract::State;
use axum::http::StatusCode;
use axum::response::IntoResponse;
use serde::{Deserialize, Serialize};
use shared::vnas::datafeed::{DatafeedRoot, UserRating, parse_callsign};
use std::collections::HashSet;

#[derive(Deserialize)]
pub struct ActiveControllersRequest {
    callsigns: Vec<String>,
}

#[derive(Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct ActiveControllerProfileDto {
    pub callsign: String,
    pub cid: String,
    pub name: String,
    pub rating: UserRating,
    pub controller_info: String,
}

fn filter_active_controllers(
    feed: &DatafeedRoot,
    requested: &HashSet<String>,
) -> Vec<ActiveControllerProfileDto> {
    feed.controllers
        .iter()
        .filter_map(|c| {
            let (prefix, _infix, suffix) = parse_callsign(&c.vatsim_data.callsign).ok()?;
            let callsign = format!("{prefix}_{suffix}");
            requested.contains(&callsign.to_uppercase()).then_some((c, callsign))
        })
        .map(|(c, callsign)| ActiveControllerProfileDto {
            callsign,
            cid: c.vatsim_data.cid.clone(),
            name: c.vatsim_data.real_name.clone(),
            rating: c.vatsim_data.user_rating,
            controller_info: c.vatsim_data.controller_info.clone(),
        })
        .collect()
}

/// On success, returns a [`axum::response::Response`] with [`StatusCode::OK`] and a JSON array of [`ActiveControllerProfileDto`]
pub async fn get_active_controllers(
    State(http_clients): State<HttpClients>,
    State(cache): State<DatafeedCache>,
    Json(body): Json<ActiveControllersRequest>,
) -> Result<impl IntoResponse, ApiError> {
    let requested: HashSet<String> = body
        .callsigns
        .iter()
        .map(|s| s.trim().to_uppercase())
        .filter(|s| !s.is_empty())
        .collect();
    let feed = cache.get_or_fetch(&http_clients.standard).await?;
    let profiles = filter_active_controllers(&feed, &requested);

    Ok((StatusCode::OK, Json(profiles)))
}
