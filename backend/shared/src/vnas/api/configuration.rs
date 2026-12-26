//! Configuration exports describe available assignments, including unpublished
//! alternatives. Only the live controller feed records observed staffing.
use super::{FixRule, Point, Sid};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AirportGroup {
    pub id: String,
    pub name: String,
    pub airport_ids: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CommonUrl {
    pub id: String,
    pub name: String,
    pub url: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AirspaceConfiguration {
    pub id: String,
    pub name: String,
    pub is_published: bool,
    pub sector_assignments: Vec<SectorAssignment>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SectorAssignment {
    pub owning_sector_id: String,
    // IDs can include leading zeros and facility identifiers.
    pub assigned_ids: Vec<String>,
    pub fav_overrides: Vec<String>,
    pub excluded_favs: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EramSector {
    pub id: String,
    pub sector_id: i32,
    pub name: String,
    pub short_name: Option<String>,
    pub is_from_eram_data: bool,
    pub is_excluded: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SaidConfiguration {
    pub vendor: String,
    pub saab_configuration: Option<SaabConfiguration>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SaabConfiguration {
    pub video_map_id: String,
    pub default_rotation: i16,
    pub default_zoom_range: i16,
    pub fix_rules: Vec<FixRule>,
    pub use_destination_id_as_fix: bool,
    pub tower_location: Point,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TdlsOpConfiguration {
    pub id: String,
    pub name: String,
    pub sids: Vec<Sid>,
    pub default_sid_id: Option<String>,
    pub default_transition_id: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Restriction {
    pub id: String,
    pub route: Option<String>,
    pub applicable_airports: Vec<String>,
    pub applicable_flows: Vec<String>,
    pub group_name: Option<String>,
    pub flight_type: Option<String>,
    pub applicable_aircraft_types: Vec<String>,
    pub owning_facility_id: String,
    pub owning_sector_ids: Vec<String>,
    pub requesting_facility_id: String,
    pub requesting_sector_ids: Vec<String>,
    pub altitude_restriction: Option<AltitudeRestriction>,
    pub heading_restriction: Option<HeadingRestriction>,
    pub speed_restriction: Option<SpeedRestriction>,
    pub location_restriction: Option<LocationRestriction>,
    pub route_restriction: Option<RouteRestriction>,
    pub notes: Vec<RestrictionNote>,
    pub display_order: i32,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AltitudeRestriction {
    #[serde(rename = "type")]
    pub kind: String,
    pub altitudes: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct HeadingRestriction {
    #[serde(rename = "type")]
    pub kind: String,
    pub headings: Vec<i16>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SpeedRestriction {
    #[serde(rename = "type")]
    pub kind: String,
    pub speeds: Vec<i32>,
    pub units: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LocationRestriction {
    #[serde(rename = "type")]
    pub kind: String,
    pub location: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RouteRestriction {
    pub route: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RestrictionNote {
    pub id: String,
    pub classification: String,
    pub message: String,
}
