use super::{Error, aggregate, missing, selected};
use crate::state::Db;
use crate::v1::unwrapped::{
    db::reports,
    models::{Area, Directory, Source},
};
use axum::{
    Extension, Json,
    extract::{Path, State},
};

pub async fn artccs(
    State(db): State<Db>,
    Extension(source): Extension<Source>,
    Path(year): Path<i32>,
) -> Result<Json<Directory>, Error> {
    let report = selected(&db, year, source).await?;
    let artccs = reports::directory(&db.pool, report.report_id).await?;
    Ok(Json(Directory { report, artccs }))
}

pub async fn detail(
    State(db): State<Db>,
    Extension(source): Extension<Source>,
    Path((year, id)): Path<(i32, String)>,
) -> Result<Json<Area>, Error> {
    let report = selected(&db, year, source).await?;
    let mut artcc = reports::area(&db.pool, report.report_id, &id.to_ascii_uppercase())
        .await?
        .ok_or_else(|| missing("unknown ARTCC for this year"))?;
    artcc.stats = aggregate(artcc.stats);
    Ok(Json(Area { report, artcc }))
}
