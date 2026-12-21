use super::{Error, aggregate, selected};
use crate::state::Db;
use crate::v1::unwrapped::{
    db::reports,
    models::{Network, Source},
};
use axum::{
    Extension, Json,
    extract::{Path, State},
};

pub async fn detail(
    State(db): State<Db>,
    Extension(source): Extension<Source>,
    Path(year): Path<i32>,
) -> Result<Json<Network>, Error> {
    let report = selected(&db, year, source).await?;
    let row = reports::network(&db.pool, report.report_id).await?;
    let artccs = reports::contributions(&db.pool, report.report_id).await?;
    Ok(Json(Network {
        report,
        stats: aggregate(row.stats),
        artccs,
        unattributed_seconds: row.unattributed_seconds,
        unattributed_at_network_peak: row.unattributed_at_network_peak,
    }))
}
