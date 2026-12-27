use super::{ArtccRoot, Facility, Point, PositionStarsConfiguration};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StarsTcp {
    pub id: String,
    pub subset: i16,
    pub sector_id: String,
    pub parent_tcp_id: Option<String>,
    pub terminal_sector: Option<String>,
}

impl ArtccRoot {
    /// A tower position can reference a TCP defined at its parent TRACON.
    /// Use the entire ARTCC tree and never match an unassigned (empty) ID.
    pub fn stars_tcp(&self, id: &str) -> Option<&StarsTcp> {
        fn find<'a>(facility: &'a Facility, id: &str) -> Option<&'a StarsTcp> {
            facility
                .stars_configuration
                .as_ref()
                .and_then(|stars| stars.tcps.iter().find(|tcp| tcp.id == id))
                .or_else(|| {
                    facility
                        .child_facilities
                        .iter()
                        .find_map(|child| find(child, id))
                })
        }
        if id.is_empty() {
            return None;
        }
        find(&self.facility, id)
    }

    pub fn stars_assignment<'a>(
        &'a self,
        position: &'a PositionStarsConfiguration,
    ) -> Option<(i16, &'a str)> {
        if let Some(id) = position.tcp_id.as_deref() {
            let tcp = self.stars_tcp(id)?;
            return Some((tcp.subset, &tcp.sector_id));
        }
        Some((position.subset?, position.sector_id.as_deref()?))
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct StarsConfigurationPlan {
    pub key: String,
    pub id: String,
    pub name: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RouteBasedCoordination {
    pub id: String,
    #[serde(rename = "type")]
    pub kind: String,
    pub route_id: String,
    pub coordination_fixes: Vec<CoordinationFix>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CoordinationFix {
    pub id: String,
    pub adapted_coordination_fix: String,
    pub coordination_fix_ref: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StarsList {
    pub id: String,
    pub title: String,
    pub show_title: String,
    pub number_of_entries: i32,
    pub persistent_entries: bool,
    pub show_more: bool,
    pub coordination_channel: Option<CoordinationChannel>,
    pub show_line_numbers: bool,
    pub sort_field: String,
    pub sort_is_ascending: bool,
    pub secondary_sort_is_ascending: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CoordinationChannel {
    pub id: String,
    pub flight_type: String,
    pub sending_tcp_ids: Vec<String>,
    pub receivers: Vec<CoordinationReceiver>,
    pub airport_id: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CoordinationReceiver {
    pub key: String,
    pub receiving_tcp_id: String,
    pub auto_acknowledge: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AtpaVolume {
    pub id: String,
    pub airport_id: String,
    pub volume_id: String,
    pub name: String,
    pub runway_threshold: Point,
    pub ceiling: i32,
    pub floor: i32,
    pub magnetic_heading: i16,
    pub maximum_heading_deviation: i16,
    pub length: f64,
    pub width_left: i32,
    pub width_right: i32,
    pub two_point_five_approach_distance: Option<f64>,
    pub two_point_five_approach_enabled: bool,
    pub scratchpads: Vec<AtpaScratchpad>,
    pub tcps: Vec<AtpaTcp>,
    pub excluded_tcp_ids: Vec<String>,
    // The source has supplied only empty lists so far.
    pub leader_directions: Vec<serde_json::Value>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AtpaScratchpad {
    pub id: String,
    pub entry: String,
    pub scratch_pad_number: String,
    #[serde(rename = "type")]
    pub kind: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AtpaTcp {
    pub id: String,
    pub tcp_id: String,
    pub cone_type: String,
}
