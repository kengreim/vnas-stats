use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

#[derive(Serialize, sqlx::FromRow)]
#[serde(rename_all = "camelCase")]
pub struct Edition {
    pub year: i32,
    pub report_id: Uuid,
    pub cutoff: DateTime<Utc>,
    pub calculation_version: String,
    pub schema_version: i32,
}

#[derive(Serialize, Deserialize)]
pub struct Artcc {
    pub id: String,
    pub name: String,
}

#[derive(Serialize, sqlx::FromRow)]
pub struct Directory {
    #[sqlx(flatten)]
    pub report: Edition,
    #[sqlx(json)]
    pub artccs: Vec<Artcc>,
}
