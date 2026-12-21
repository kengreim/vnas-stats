use super::{Error, missing, selected};
use crate::state::Db;
use crate::v1::unwrapped::{
    db::reports,
    models::{Highlight, Personal, Source},
    router::Owner,
};
use axum::{
    Extension, Json,
    extract::{Path, State},
};

pub async fn me(
    State(db): State<Db>,
    Extension(source): Extension<Source>,
    Extension(Owner(cid)): Extension<Owner>,
    Path(year): Path<i32>,
) -> Result<Json<Personal>, Error> {
    let report = selected(&db, year, source).await?;
    let stats = reports::controller(&db.pool, report.report_id, cid)
        .await?
        .ok_or_else(|| missing("no eligible controlling time for this year"))?;
    let artccs = reports::local_activity(&db.pool, report.report_id, cid).await?;
    Ok(Json(Personal {
        report,
        highlight: Highlight::select(&stats),
        stats,
        artccs,
    }))
}
