//! Advisory validation only. Directory writes depend on the minimal model,
//! and the archive always uses the complete source document.
use parking_lot::Mutex;
use serde_json::Value;
use shared::vnas::api::ArtccRoot;
use std::collections::HashSet;
use std::sync::LazyLock;

static REPORTED: LazyLock<Mutex<HashSet<String>>> = LazyLock::new(Mutex::default);
const MAX_WARNINGS: usize = 128;

pub fn check(root: &Value, artcc: &str) {
    inspect(root, |field, kind| {
        let first = remember(&mut REPORTED.lock(), field);
        if first {
            tracing::warn!(
                artcc,
                field,
                kind,
                "unrecognized vNAS ARTCC configuration schema"
            );
        }
    });
}

fn remember(seen: &mut HashSet<String>, field: &str) -> bool {
    seen.len() < MAX_WARNINGS && seen.insert(field.to_owned())
}

// Serde's two adapters use different index notation. Strip both, as well as
// Option markers, so a new property on every position produces one warning.
fn field_path(path: &str) -> String {
    if path == "." {
        return "<root>".to_owned();
    }
    path.split(['.', '[', ']'])
        .filter(|s| !s.is_empty() && *s != "?" && s.parse::<usize>().is_err())
        .collect::<Vec<_>>()
        .join(".")
        .chars()
        .take(256)
        .collect()
}

fn inspect(root: &Value, mut report: impl FnMut(&str, &'static str)) {
    let mut track = serde_path_to_error::Track::new();
    let deserializer = serde_path_to_error::Deserializer::new(root, &mut track);
    let result: serde_json::Result<ArtccRoot> = serde_ignored::deserialize(deserializer, |path| {
        report(&field_path(&path.to_string()), "unknown field");
    });
    if result.is_err() {
        // Deserialization errors can contain configuration values. Log only
        // the affected field or the containing object for a missing field.
        report(&field_path(&track.path().to_string()), "incompatible data");
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn identifies_missing_root_properties_without_logging_values() {
        let mut doc: Value =
            serde_json::from_str(include_str!("../../shared/tests/fixtures/artcc.json")).unwrap();
        doc.as_object_mut().unwrap().remove("videoMaps");
        let mut warnings = Vec::new();
        inspect(&doc, |path, kind| warnings.push((path.to_owned(), kind)));
        assert_eq!(warnings, [("<root>".to_owned(), "incompatible data")]);
    }

    #[test]
    fn warns_once_per_field_and_keeps_directory_updates_independent() {
        let mut doc: Value =
            serde_json::from_str(include_str!("../../shared/tests/fixtures/artcc.json")).unwrap();
        inspect(&doc, |path, _| panic!("unexpected warning at {path}"));
        let tcps = &mut doc["facility"]["childFacilities"][0]["starsConfiguration"]["tcps"];
        tcps[0]["future"] = json!({"nested": "private"});
        let second = tcps[0].clone();
        tcps.as_array_mut().unwrap().push(second);
        assert!(serde_json::from_value::<ArtccRoot>(doc.clone()).is_ok());
        doc["transceivers"][0]["rco"] = json!("unexpected");
        let mut seen = HashSet::new();
        let mut warnings = vec![];
        for _ in 0..2 {
            inspect(&doc, |field, kind| {
                if remember(&mut seen, field) {
                    warnings.push((field.to_string(), kind));
                }
            });
        }
        assert_eq!(
            warnings,
            [
                (
                    "facility.childFacilities.starsConfiguration.tcps.future".to_owned(),
                    "unknown field"
                ),
                ("transceivers.rco".to_owned(), "incompatible data")
            ]
        );
        let configs = crate::archive::parse(&serde_json::to_vec(&[doc]).unwrap()).unwrap();
        assert_eq!(configs[0].directory.id, "ZOA");
    }
}
