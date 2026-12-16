use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use uuid::Uuid;

#[derive(Clone, Copy)]
pub enum Source {
    Published,
    #[cfg(any(test, feature = "unwrapped-preview"))]
    Preview(Uuid),
}

#[derive(Serialize, sqlx::FromRow)]
#[serde(rename_all = "camelCase")]
pub struct Edition {
    pub year: i32,
    pub report_id: Uuid,
    pub cutoff: DateTime<Utc>,
    pub calculation_version: String,
    pub schema_version: i32,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub preview: bool,
}

#[derive(Serialize, Deserialize, sqlx::FromRow)]
pub struct Artcc {
    pub id: String,
    pub name: String,
}

#[derive(Serialize)]
pub struct Directory {
    pub report: Edition,
    pub artccs: Vec<Artcc>,
}

#[derive(Serialize, sqlx::FromRow)]
#[serde(rename_all = "camelCase")]
pub struct Contribution {
    pub id: String,
    pub name: String,
    pub total_seconds: Option<f64>,
    pub hours_percent: Option<f64>,
    pub controllers_at_network_peak: Option<i32>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Network {
    pub report: Edition,
    pub stats: Value,
    pub artccs: Vec<Contribution>,
    pub unattributed_seconds: f64,
    pub unattributed_at_network_peak: i32,
}

#[derive(Serialize, sqlx::FromRow)]
pub struct Local {
    pub id: String,
    pub name: String,
    pub stats: Value,
}

#[derive(Serialize)]
pub struct Area {
    pub report: Edition,
    #[serde(flatten)]
    pub artcc: Local,
}

#[derive(Serialize)]
pub struct Personal {
    pub report: Edition,
    pub stats: Value,
    pub artccs: Vec<Local>,
    pub highlight: Highlight,
}

#[derive(Serialize, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub enum Highlight {
    ShortVisit,
    Solo,
    ArtccPeak,
    BiggestCrew,
    Activity,
}

impl Highlight {
    pub fn select(stats: &Value) -> Self {
        let crew = &stats["biggestCrew"];
        if stats["activity"]["activeDays"] == 1 {
            Self::ShortVisit
        } else if crew["count"] == 1 {
            Self::Solo
        } else if crew["matchedArtccPeak"] == true {
            Self::ArtccPeak
        } else if crew["count"].as_u64().is_some_and(|n| n > 1) {
            Self::BiggestCrew
        } else {
            Self::Activity
        }
    }
}
