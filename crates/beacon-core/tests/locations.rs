use beacon_core::locations::Locations;
use beacon_core::parse_cutoff;

const EXAMPLE: &[u8] = include_bytes!("../../../fixtures/three-bank/locations.json");

#[test]
fn mapping_is_bound_to_a_scope_and_available_at_the_cutoff() {
    let locations = Locations::parse(EXAMPLE).unwrap();
    assert!(locations.matches(
        "three-bank-example",
        parse_cutoff("2025-01-02T09:00:00Z").unwrap()
    ));
    assert!(!locations.matches("three-bank-example", parse_cutoff("2025-01-01").unwrap()));
    assert!(!locations.matches("other-network", parse_cutoff("2025-01-06").unwrap()));
}

#[test]
fn ambiguous_or_invalid_locations_are_refused() {
    let mut input: serde_json::Value = serde_json::from_slice(EXAMPLE).unwrap();
    input["institutions"][0]["latitude"] = serde_json::json!(90.000001);
    assert!(Locations::parse(&serde_json::to_vec(&input).unwrap()).is_err());
    input["institutions"][0]["latitude"] = serde_json::json!(40.71);
    input["institutions"][1]["institution"] = serde_json::json!("A");
    assert!(Locations::parse(&serde_json::to_vec(&input).unwrap()).is_err());
}
