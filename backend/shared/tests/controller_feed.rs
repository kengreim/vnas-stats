use serde_json::{Value, json};
use shared::vnas::datafeed::{DatafeedRoot, PositionType, Role, UserRating, VatsimFacilityType};

fn fixture() -> Value {
    serde_json::from_str(include_str!("fixtures/controller-feed.json")).unwrap()
}

#[test]
fn reads_current_stars_fields_and_known_enums() {
    let feed: DatafeedRoot = serde_json::from_value(fixture()).unwrap();
    let c = &feed.controllers[0];
    assert!(matches!(c.role, Role::Controller));
    assert!(matches!(c.vatsim_data.user_rating, UserRating::Controller1));
    assert!(matches!(
        c.vatsim_data.requested_rating,
        UserRating::Student3
    ));
    assert!(matches!(
        c.vatsim_data.facility_type,
        VatsimFacilityType::ApproachDeparture
    ));
    let p = &c.positions[0];
    assert!(matches!(p.position_type, PositionType::Tracon));
    assert_eq!(p.position_short_name.as_deref(), Some("APP"));
    assert_eq!(
        p.stars_data
            .as_ref()
            .unwrap()
            .assumed_tcps
            .as_ref()
            .unwrap(),
        &["1T", "1Z"]
    );
}

#[test]
fn distinguishes_missing_assignments_from_empty_and_accepts_eram() {
    let mut old = fixture()["controllers"][0]["positions"][0].clone();
    old.as_object_mut().unwrap().remove("positionShortName");
    old["starsData"]
        .as_object_mut()
        .unwrap()
        .remove("assumedTcps");
    let mut empty = old.clone();
    empty["positionShortName"] = Value::Null;
    empty["starsData"]["assumedTcps"] = json!([]);
    let mut eram = old.clone();
    eram["positionType"] = json!("Artcc");
    eram["starsData"] = Value::Null;
    eram["eramData"] = json!({"sectorId": "33"});
    let mut raw = fixture();
    raw["controllers"][0]["positions"] = json!([old, empty, eram]);
    let feed: DatafeedRoot = serde_json::from_value(raw).unwrap();
    let positions = &feed.controllers[0].positions;
    assert!(positions[0].position_short_name.is_none());
    assert!(
        positions[0]
            .stars_data
            .as_ref()
            .unwrap()
            .assumed_tcps
            .is_none()
    );
    assert!(positions[1].position_short_name.is_none());
    assert_eq!(
        positions[1].stars_data.as_ref().unwrap().assumed_tcps,
        Some(vec![])
    );
    assert_eq!(positions[2].eram_data.as_ref().unwrap().sector_id, "33");
}

#[test]
fn enum_extensions_round_trip_but_malformed_data_still_fails() {
    let mut raw = fixture();
    let c = &mut raw["controllers"][0];
    c["role"] = json!("NewRole");
    c["vatsimData"]["facilityType"] = json!("NewFacility");
    c["positions"][0]["positionType"] = json!("NewPosition");
    let feed: DatafeedRoot = serde_json::from_value(raw.clone()).unwrap();
    let encoded = serde_json::to_value(feed).unwrap();
    assert_eq!(encoded["controllers"], raw["controllers"]);
    raw["controllers"][0]["role"] = json!(false);
    assert!(serde_json::from_value::<DatafeedRoot>(raw).is_err());
    let mut invalid = fixture();
    invalid["controllers"][0]["loginTime"] = json!("bad");
    assert!(serde_json::from_value::<DatafeedRoot>(invalid).is_err());
}
