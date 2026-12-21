use super::{Error, missing, selected};
use crate::browser::Origin;
use crate::state::Db;
use crate::v1::unwrapped::{
    db::{reports, sharing},
    models::{CreateLink, CreatedLink, Field, Fields, Link, Selection, SharedRecap, Source},
    router::Owner,
};
use axum::{
    Extension, Json,
    extract::{Path, State},
    http::StatusCode,
};
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use chrono::{DateTime, Utc};
use rand::{RngCore, rngs::OsRng};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use uuid::Uuid;

fn validate(fields: &Fields) -> Result<(), Error> {
    if fields.is_empty() {
        return Err(Error::Request(
            (StatusCode::BAD_REQUEST, "select at least one field").into(),
        ));
    }
    Ok(())
}

// Project nested items explicitly so newly added private metadata cannot
// appear on previously issued links, even after a report correction.
fn project(year: i32, cutoff: DateTime<Utc>, stats: &Value, fields: &Fields) -> SharedRecap {
    let activity = &stats["activity"];
    let comparisons = &stats["comparisons"];
    let mut result = SharedRecap {
        year,
        cutoff,
        stats: Default::default(),
    };
    for &field in fields {
        let value = match field {
            Field::TotalSeconds => &activity["totalSeconds"],
            Field::ActiveDays => &activity["activeDays"],
            Field::PositionCount => &activity["positionCount"],
            Field::LongestActiveDayStreak => &activity["longestActiveDayStreak"],
            Field::LongestSessionSeconds => &stats["longestSessionSeconds"],
            Field::CoworkerCount => &stats["coworkerCount"],
            Field::ArtccPeaksWitnessed => &stats["artccPeaksWitnessed"],
            Field::PresentAtNetworkPeak => &stats["presentAtNetworkPeak"],
            Field::TimePercentile => &comparisons["totalSeconds"]["percentile"],
            Field::ActiveDaysPercentile => &comparisons["activeDays"]["percentile"],
            Field::PositionCountPercentile => &comparisons["positionCount"]["percentile"],
            Field::TopCallsigns => {
                let callsigns = activity["topCallsigns"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .take(3)
                    .filter_map(|item| {
                        let callsign = item["callsign"].as_str()?;
                        let seconds = item["seconds"].as_f64()?;
                        Some(json!({ "callsign": callsign, "seconds": seconds }))
                    })
                    .collect();
                result.stats.insert(field, Value::Array(callsigns));
                continue;
            }
            Field::BiggestCrew => {
                let crew = &stats["biggestCrew"];
                if let (Some(id), Some(count), Some(matched)) = (
                    crew["artccId"].as_str(),
                    crew["count"].as_u64(),
                    crew["matchedArtccPeak"].as_bool(),
                ) {
                    result.stats.insert(
                        field,
                        json!({"artccId":id,"count":count,"matchedArtccPeak":matched}),
                    );
                }
                continue;
            }
        };
        if value.is_number() || value.is_boolean() {
            result.stats.insert(field, value.clone());
        }
    }
    result
}

pub async fn list(
    State(db): State<Db>,
    Extension(Owner(cid)): Extension<Owner>,
    Path(year): Path<i32>,
) -> Result<Json<Vec<Link>>, Error> {
    Ok(Json(sharing::list(&db.pool, year, cid).await?))
}

pub async fn preview(
    State(db): State<Db>,
    Extension(Owner(cid)): Extension<Owner>,
    Path(year): Path<i32>,
    Json(selection): Json<Selection>,
) -> Result<Json<SharedRecap>, Error> {
    validate(&selection.fields)?;
    let report = selected(&db, year, Source::Published).await?;
    let stats = reports::controller(&db.pool, report.report_id, cid)
        .await?
        .ok_or_else(|| missing("no eligible controlling time for this year"))?;
    Ok(Json(project(
        year,
        report.cutoff,
        &stats,
        &selection.fields,
    )))
}

pub async fn create(
    State(db): State<Db>,
    Extension(Owner(cid)): Extension<Owner>,
    Extension(origin): Extension<Origin>,
    Path(year): Path<i32>,
    Json(options): Json<CreateLink>,
) -> Result<(StatusCode, Json<CreatedLink>), Error> {
    validate(&options.fields)?;
    if options.expires_at.is_some_and(|end| end <= Utc::now()) {
        return Err(Error::Request(
            (StatusCode::BAD_REQUEST, "expiry must be in the future").into(),
        ));
    }
    let mut secret = [0u8; 32];
    OsRng.fill_bytes(&mut secret);
    let token = URL_SAFE_NO_PAD.encode(secret);
    let hash = Sha256::digest(token.as_bytes());
    let link = sharing::create(&db.pool, year, cid, &hash, &options)
        .await?
        .ok_or_else(|| {
            Error::Request(
                (
                    StatusCode::CONFLICT,
                    "a published recap and a matching share state are required",
                )
                    .into(),
            )
        })?;
    let url = format!("{}/unwrapped/{year}/share/{token}", origin.0);
    Ok((StatusCode::CREATED, Json(CreatedLink { link, url })))
}

pub async fn edit(
    State(db): State<Db>,
    Extension(Owner(cid)): Extension<Owner>,
    Path((year, id)): Path<(i32, Uuid)>,
    Json(selection): Json<Selection>,
) -> Result<Json<Link>, Error> {
    validate(&selection.fields)?;
    sharing::edit(&db.pool, year, cid, id, &selection.fields)
        .await?
        .map(Json)
        .ok_or_else(|| missing("share unavailable"))
}

pub async fn revoke(
    State(db): State<Db>,
    Extension(Owner(cid)): Extension<Owner>,
    Path((year, id)): Path<(i32, Uuid)>,
) -> Result<StatusCode, Error> {
    if !sharing::revoke(&db.pool, year, cid, id).await? {
        return Err(missing("share unavailable"));
    }
    Ok(StatusCode::NO_CONTENT)
}

pub async fn read(
    State(db): State<Db>,
    Path((year, token)): Path<(i32, String)>,
) -> Result<Json<SharedRecap>, Error> {
    let hash = Sha256::digest(token.as_bytes());
    let (fields, stats, cutoff) = sharing::resolve(&db.pool, year, &hash)
        .await?
        .ok_or_else(|| missing("share unavailable"))?;
    Ok(Json(project(year, cutoff, &stats, &fields)))
}
