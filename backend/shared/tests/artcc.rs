use serde_json::{Value, json};
use shared::vnas::api::ArtccRoot;

const CONFIG: &str = include_str!("fixtures/artcc.json");

#[test]
fn resolves_parent_tcp_and_preserves_configuration_identifiers() {
    let root: ArtccRoot = serde_json::from_str(CONFIG).unwrap();
    let position = &root.facility.child_facilities[0].child_facilities[0].positions[0];
    assert_eq!(position.short_name.as_deref(), Some("LC"));
    let mut stars = position.stars_configuration.clone().unwrap();
    assert_eq!(root.stars_assignment(&stars), Some((2, "A")));
    for id in ["", "unknown"] {
        stars.tcp_id = Some(id.to_owned());
        assert_eq!(root.stars_assignment(&stars), None);
    }
    let assignment = &root.airspace_configurations[0].sector_assignments[0];
    assert_eq!(assignment.owning_sector_id, "01");
    assert_eq!(assignment.assigned_ids, ["02", "NCT"]);
    assert_eq!(root.transceivers[0].rco, Some(true));
}

#[test]
fn reads_historical_inline_assignments_without_modern_fields() {
    let mut doc: Value = serde_json::from_str(CONFIG).unwrap();
    doc.as_object_mut()
        .unwrap()
        .remove("airspaceConfigurations");
    doc["transceivers"][0]
        .as_object_mut()
        .unwrap()
        .remove("rco");
    let tracon = &mut doc["facility"]["childFacilities"][0];
    tracon["starsConfiguration"]
        .as_object_mut()
        .unwrap()
        .remove("tcps");
    let pos = &mut tracon["childFacilities"][0]["positions"][0];
    pos.as_object_mut().unwrap().remove("shortName");
    pos["starsConfiguration"] = json!({
        "subset": 0, "sectorId": "B", "areaId": "area", "colorSet": "Tdw"
    });
    let root: ArtccRoot = serde_json::from_value(doc).unwrap();
    assert!(root.airspace_configurations.is_empty());
    assert_eq!(root.transceivers[0].rco, None);
    let pos = &root.facility.child_facilities[0].child_facilities[0].positions[0];
    let stars = pos.stars_configuration.as_ref().unwrap();
    assert_eq!(root.stars_assignment(stars), Some((0, "B")));
    assert!(serde_json::to_value(stars).unwrap().get("tcpId").is_none());
}
