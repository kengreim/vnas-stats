//! Live processing and archive replay share the same interval transitions.
//! A position can be assigned but inactive. TCP order has no significance.
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use shared::vnas::datafeed::{Controller, Position, PositionType, Role, VatsimFacilityType};
use sqlx::{PgConnection, types::Json};
use std::collections::{HashMap, HashSet};
use uuid::Uuid;

pub mod backfill;
#[cfg(test)]
mod tests;

type Time = DateTime<Utc>;

#[derive(Serialize)]
pub struct Opening<'a> {
    pub artcc_id: &'a str,
    pub primary_facility_id: &'a str,
    pub role: &'a str,
    pub facility_type: &'a str,
    pub primary_frequency: i32,
}

impl<'a> From<&'a Controller> for Opening<'a> {
    fn from(c: &'a Controller) -> Self {
        Self {
            artcc_id: &c.artcc_id,
            primary_facility_id: &c.primary_facility_id,
            role: match &c.role {
                Role::Controller => "Controller",
                Role::Student => "Student",
                Role::Instructor => "Instructor",
                Role::Observer => "Observer",
                Role::Unknown(s) => s,
            },
            facility_type: match &c.vatsim_data.facility_type {
                VatsimFacilityType::Observer => "Observer",
                VatsimFacilityType::FlightServiceStation => "FlightServiceStation",
                VatsimFacilityType::ClearanceDelivery => "ClearanceDelivery",
                VatsimFacilityType::Ground => "Ground",
                VatsimFacilityType::Tower => "Tower",
                VatsimFacilityType::ApproachDeparture => "ApproachDeparture",
                VatsimFacilityType::Center => "Center",
                VatsimFacilityType::Unknown(s) => s,
            },
            primary_frequency: c.vatsim_data.primary_frequency,
        }
    }
}

#[derive(Serialize, Deserialize, PartialEq)]
struct Details {
    facility_id: String,
    facility_name: String,
    position_id: String,
    position_name: String,
    position_short_name: Option<String>,
    position_type: String,
    radio_name: String,
    default_callsign: String,
    frequency: i32,
    is_primary: bool,
    is_position_active: bool,
    eram_sector_id: Option<String>,
    stars_subset: Option<i32>,
    stars_sector_id: Option<String>,
    stars_area_id: Option<String>,
    tcp_data_available: bool,
}

impl From<&Position> for Details {
    fn from(p: &Position) -> Self {
        let stars = p.stars_data.as_ref();
        Self {
            facility_id: p.facility_id.clone(),
            facility_name: p.facility_name.clone(),
            position_id: p.position_id.clone(),
            position_name: p.position_name.clone(),
            position_short_name: p.position_short_name.clone(),
            position_type: match &p.position_type {
                PositionType::Artcc => "Artcc",
                PositionType::Atct => "Atct",
                PositionType::Tracon => "Tracon",
                PositionType::Unknown(s) => s,
            }
            .to_owned(),
            radio_name: p.radio_name.clone(),
            default_callsign: p.default_callsign.clone(),
            frequency: p.frequency,
            is_primary: p.is_primary,
            is_position_active: p.is_active,
            eram_sector_id: p.eram_data.as_ref().map(|d| d.sector_id.clone()),
            stars_subset: stars.map(|s| s.subset),
            stars_sector_id: stars.map(|s| s.sector_id.clone()),
            stars_area_id: stars.map(|s| s.area_id.clone()),
            tcp_data_available: stars.is_some_and(|s| s.assumed_tcps.is_some()),
        }
    }
}

#[derive(Serialize, Deserialize)]
struct Assignment {
    id: Uuid,
    controller_session_id: Uuid,
    start_time: Time,
    end_time: Option<Time>,
    #[serde(flatten)]
    details: Details,
}

#[derive(Serialize, Deserialize)]
struct Tcp {
    id: Uuid,
    position_assignment_id: Uuid,
    tcp: String,
    start_time: Time,
    end_time: Option<Time>,
}

struct Open {
    position: Assignment,
    tcps: HashMap<String, Tcp>,
}

#[derive(Default)]
pub struct Timeline {
    open: HashMap<Uuid, HashMap<String, Open>>,
    positions: Vec<Assignment>,
    tcps: Vec<Tcp>,
}

impl Timeline {
    // Reload inside the feed transaction. Retries, restarts and catch-up
    // batches see the same state as the existing session processor.
    pub async fn load(conn: &mut PgConnection) -> Result<Self, sqlx::Error> {
        let rows = sqlx::query_as::<_, (Json<Assignment>, Json<Vec<Tcp>>)>(
            "SELECT to_jsonb(p), coalesce((SELECT jsonb_agg(t)
             FROM controller_tcp_assignments t
             WHERE t.position_assignment_id=p.id AND t.end_time IS NULL), '[]')
             FROM controller_position_assignments p WHERE p.end_time IS NULL",
        )
        .fetch_all(conn)
        .await?;
        let mut state = Self::default();
        for (Json(position), Json(children)) in rows {
            let tcps = children.into_iter().map(|t| (t.tcp.clone(), t)).collect();
            state
                .open
                .entry(position.controller_session_id)
                .or_default()
                .insert(
                    position.details.position_id.clone(),
                    Open { position, tcps },
                );
        }
        Ok(state)
    }

    fn finish(&mut self, mut open: Open, at: Time) {
        open.position.end_time = Some(at);
        self.positions.push(open.position);
        for mut tcp in open.tcps.into_values() {
            tcp.end_time = Some(at);
            self.tcps.push(tcp);
        }
    }

    pub fn close(&mut self, session: Uuid, at: Time) {
        if let Some(positions) = self.open.remove(&session) {
            for open in positions.into_values() {
                self.finish(open, at);
            }
        }
    }

    pub fn observe(&mut self, session: Uuid, controller: &Controller, at: Time) {
        let mut previous = self.open.remove(&session).unwrap_or_default();
        let mut next = HashMap::new();
        for p in &controller.positions {
            if next.contains_key(&p.position_id) {
                // Keep the first occurrence. Duplicates cannot form two
                // simultaneous intervals for the same session and position.
                continue;
            }
            let details = Details::from(p);
            let mut current = match previous.remove(&p.position_id) {
                Some(open) if open.position.details == details => open,
                other => {
                    if let Some(old) = other {
                        self.finish(old, at);
                    }
                    Open {
                        position: Assignment {
                            id: Uuid::now_v7(),
                            controller_session_id: session,
                            details,
                            start_time: at,
                            end_time: None,
                        },
                        tcps: HashMap::new(),
                    }
                }
            };
            let assumed: HashSet<&String> = p
                .stars_data
                .as_ref()
                .and_then(|s| s.assumed_tcps.as_ref())
                .into_iter()
                .flatten()
                .collect();
            for (_, mut removed) in current.tcps.extract_if(|key, _| !assumed.contains(key)) {
                removed.end_time = Some(at);
                self.tcps.push(removed);
            }
            for key in assumed {
                current.tcps.entry(key.clone()).or_insert_with(|| Tcp {
                    id: Uuid::now_v7(),
                    position_assignment_id: current.position.id,
                    tcp: key.clone(),
                    start_time: at,
                    end_time: None,
                });
            }
            next.insert(p.position_id.clone(), current);
        }
        for old in previous.into_values() {
            self.finish(old, at);
        }
        self.open.insert(session, next);
    }

    // Live processing calls this after exactly one distinct feed version.
    // An interval carried over from an earlier version needs no write.
    pub async fn save_live(mut self, conn: &mut PgConnection, at: Time) -> Result<(), sqlx::Error> {
        for positions in self.open.drain().map(|(_, p)| p) {
            for open in positions.into_values() {
                if open.position.start_time == at {
                    self.positions.push(open.position);
                }
                self.tcps
                    .extend(open.tcps.into_values().filter(|t| t.start_time == at));
            }
        }
        self.save(conn).await
    }

    // Closed intervals precede new open intervals in both vectors. Bulk
    // insert replayed history and update only end_time on live closures.
    async fn save(self, conn: &mut PgConnection) -> Result<(), sqlx::Error> {
        if !self.positions.is_empty() {
            sqlx::query(
                "INSERT INTO controller_position_assignments
                 (id,controller_session_id,facility_id,facility_name,position_id,
                  position_name,position_short_name,position_type,radio_name,
                  default_callsign,frequency,is_primary,is_position_active,eram_sector_id,
                  stars_subset,stars_sector_id,stars_area_id,tcp_data_available,start_time,end_time)
                 SELECT id,controller_session_id,facility_id,facility_name,position_id,
                  position_name,position_short_name,position_type,radio_name,
                  default_callsign,frequency,is_primary,is_position_active,eram_sector_id,
                  stars_subset,stars_sector_id,stars_area_id,tcp_data_available,start_time,end_time
                 FROM jsonb_populate_recordset(NULL::controller_position_assignments,$1)
                 ORDER BY end_time NULLS LAST
                 ON CONFLICT (id) DO UPDATE SET end_time=excluded.end_time",
            )
            .bind(Json(self.positions))
            .execute(&mut *conn)
            .await?;
        }
        if !self.tcps.is_empty() {
            sqlx::query(
                "INSERT INTO controller_tcp_assignments
                 (id,position_assignment_id,tcp,start_time,end_time)
                 SELECT id,position_assignment_id,tcp,start_time,end_time
                 FROM jsonb_populate_recordset(NULL::controller_tcp_assignments,$1)
                 ORDER BY end_time NULLS LAST
                 ON CONFLICT (id) DO UPDATE SET end_time=excluded.end_time",
            )
            .bind(Json(self.tcps))
            .execute(&mut *conn)
            .await?;
        }
        Ok(())
    }
}
