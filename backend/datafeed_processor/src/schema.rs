//! Report schema changes once in the processor. Both fetchers can validate the
//! same poll repeatedly during recovery, so keep telemetry out of the DTOs.
use parking_lot::Mutex;
use serde_json::Value;
use shared::vnas::datafeed::{DatafeedRoot, PositionType, Role, VatsimFacilityType};
use std::collections::HashSet;
use std::sync::LazyLock;

static REPORTED: LazyLock<Mutex<HashSet<String>>> = LazyLock::new(Mutex::default);
const MAX_WARNINGS: usize = 128;

pub fn decode(payload: &Value) -> serde_json::Result<DatafeedRoot> {
    inspect(payload, |path, kind| {
        let first = remember(&mut REPORTED.lock(), path);
        if first {
            tracing::warn!(
                field = path,
                kind,
                "unrecognized vNAS controller feed schema"
            );
        }
    })
}

// Bound both log volume and retained field names if an upstream key is dynamic.
fn remember(seen: &mut HashSet<String>, path: &str) -> bool {
    seen.len() < MAX_WARNINGS && seen.insert(path.chars().take(256).collect())
}

fn inspect(
    payload: &Value,
    mut report: impl FnMut(&str, &'static str),
) -> serde_json::Result<DatafeedRoot> {
    let feed: DatafeedRoot = serde_ignored::deserialize(payload, |path| {
        // Strip sequence indices and Serde's option markers. Report field
        // names only, never the associated controller or the field values.
        let field = path
            .to_string()
            .split('.')
            .filter(|part| *part != "?" && part.parse::<usize>().is_err())
            .collect::<Vec<_>>()
            .join(".");
        report(&field, "unknown field");
    })?;
    for controller in &feed.controllers {
        if matches!(controller.role, Role::Unknown(_)) {
            report("controllers.role", "unknown enum value");
        }
        if matches!(
            controller.vatsim_data.facility_type,
            VatsimFacilityType::Unknown(_)
        ) {
            report("controllers.vatsimData.facilityType", "unknown enum value");
        }
        for position in &controller.positions {
            if matches!(position.position_type, PositionType::Unknown(_)) {
                report("controllers.positions.positionType", "unknown enum value");
            }
        }
    }
    Ok(feed)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn reports_once_per_path_across_positions_controllers_and_polls() {
        let mut payload: Value = serde_json::from_str(include_str!(
            "../../shared/tests/fixtures/controller-feed.json"
        ))
        .unwrap();
        inspect(&payload, |path, _| panic!("unexpected field {path}")).unwrap();
        let c = &mut payload["controllers"][0];
        c["role"] = json!("FutureRole");
        c["positions"][0]["starsData"]["future"] = json!({"nested": "private"});
        c["positions"][0]["positionType"] = json!("FutureType");
        c["vatsimData"]["facilityType"] = json!("FutureFacility");
        let position = c["positions"][0].clone();
        c["positions"].as_array_mut().unwrap().push(position);
        let controller = c.clone();
        payload["controllers"]
            .as_array_mut()
            .unwrap()
            .push(controller);
        let mut seen = HashSet::new();
        let mut emitted = Vec::new();
        for _ in 0..2 {
            inspect(&payload, |path, _| {
                if remember(&mut seen, path) {
                    emitted.push(path.to_owned());
                }
            })
            .unwrap();
        }
        emitted.sort();
        assert_eq!(
            emitted,
            [
                "controllers.positions.positionType",
                "controllers.positions.starsData.future",
                "controllers.role",
                "controllers.vatsimData.facilityType"
            ]
        );
    }
}
