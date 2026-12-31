//! Project explicitly allowed scalar fields before anything reaches disk.
//! The audio array is independent of the pilot array. Joining them here would
//! discard clients when the two feeds are published at different times.
use chrono::{DateTime, Utc};
use serde::Serialize;
use serde_json::Value;
use sha2::{Digest, Sha256};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Source {
    Network,
    Transceivers,
}

impl Source {
    pub fn name(self) -> &'static str {
        match self {
            Self::Network => "network",
            Self::Transceivers => "transceivers",
        }
    }

    pub fn url(self) -> &'static str {
        match self {
            Self::Network => "https://data.vatsim.net/v3/vatsim-data.json",
            Self::Transceivers => "https://data.vatsim.net/v3/transceivers-data.json",
        }
    }
}

pub struct Snapshot {
    pub data: Value,
    pub version: Option<DateTime<Utc>>,
    pub rows: usize,
    pub rejected_rows: usize,
    pub digest: String,
}

const PILOT: &[&str] = &[
    "cid",
    "callsign",
    "logon_time",
    "last_updated",
    "latitude",
    "longitude",
    "altitude",
    "groundspeed",
    "heading",
    "transponder",
    "qnh_i_hg",
    "qnh_mb",
    "pilot_rating",
    "military_rating",
    "simulator",
];
const PLAN: &[&str] = &[
    "revision_id",
    "flight_rules",
    "aircraft",
    "aircraft_faa",
    "aircraft_short",
    "departure",
    "arrival",
    "alternate",
    "route",
    "cruise_tas",
    "altitude",
    "deptime",
    "enroute_time",
    "fuel_time",
    "assigned_transponder",
];
const RADIO: &[&str] = &[
    "id",
    "frequency",
    "latDeg",
    "lonDeg",
    "heightAglM",
    "heightMslM",
    "rco",
];

fn retain_fields(row: &mut Value, fields: &[&str]) -> Result<(), &'static str> {
    row.as_object_mut()
        .ok_or("invalid_record")?
        .retain(|key, value| {
            fields.contains(&key.as_str()) && !value.is_array() && !value.is_object()
        });
    Ok(())
}

fn project_pilot(pilot: &mut Value) -> Result<(), &'static str> {
    let plan = pilot.as_object_mut().and_then(|p| p.remove("flight_plan"));
    retain_fields(pilot, PILOT)?;
    if !pilot["cid"].is_number() || !pilot["callsign"].is_string() {
        return Err("invalid_pilot");
    }
    if let Some(mut plan) = plan {
        if !plan.is_null() {
            retain_fields(&mut plan, PLAN)?;
        }
        pilot["flight_plan"] = plan;
    }
    Ok(())
}

fn project_client(client: &mut Value) -> Result<(), &'static str> {
    let mut radios = client
        .as_object_mut()
        .and_then(|c| c.remove("transceivers"))
        .ok_or("missing_transceivers")?;
    retain_fields(client, &["callsign"])?;
    if !client["callsign"].is_string() {
        return Err("invalid_callsign");
    }
    for radio in radios.as_array_mut().ok_or("invalid_transceivers")? {
        retain_fields(radio, RADIO)?;
    }
    client["transceivers"] = radios;
    Ok(())
}

pub fn project(source: Source, bytes: &[u8]) -> Result<Snapshot, &'static str> {
    let mut data: Value = serde_json::from_slice(bytes).map_err(|_| "invalid_json")?;
    let (version, rows, rejected_rows) = match source {
        Source::Network => {
            let root = data.as_object_mut().ok_or("invalid_network")?;
            root.retain(|key, _| matches!(key.as_str(), "general" | "pilots"));
            let general = root.get_mut("general").ok_or("missing_general")?;
            retain_fields(general, &["version", "update_timestamp", "update"])?;
            let version = general["update_timestamp"]
                .as_str()
                .and_then(|value| value.parse::<DateTime<Utc>>().ok())
                .ok_or("invalid_timestamp")?;
            let pilots = root
                .get_mut("pilots")
                .and_then(Value::as_array_mut)
                .ok_or("missing_pilots")?;
            let total = pilots.len();
            pilots.retain_mut(|row| project_pilot(row).is_ok());
            (Some(version), pilots.len(), total - pilots.len())
        }
        Source::Transceivers => {
            let clients = data.as_array_mut().ok_or("invalid_clients")?;
            let total = clients.len();
            clients.retain_mut(|row| project_client(row).is_ok());
            (None, clients.len(), total - clients.len())
        }
    };
    // A wholesale schema mismatch is never a successful empty feed.
    if rows == 0 && rejected_rows > 0 {
        return Err("all_records_invalid");
    }
    let digest = checksum(&serde_json::to_vec(&data).expect("JSON values serialize"));
    Ok(Snapshot {
        data,
        version,
        rows,
        rejected_rows,
        digest,
    })
}

pub fn checksum(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}
