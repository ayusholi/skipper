//! The body's scripts and the brain's picking metadata must describe the same activities.

use std::collections::BTreeMap;

const BODY: &str = include_str!("../../skipper/assets/choreography.toml");
const BRAIN: &str = include_str!("../assets/activities.toml");

fn body_flags() -> BTreeMap<String, bool> {
    let table: toml::Table = BODY.parse().expect("choreography.toml parses");
    table
        .into_iter()
        .map(|(id, v)| {
            let quiet = v.get("quiet_ok").and_then(|q| q.as_bool()).unwrap_or(false);
            (id, quiet)
        })
        .collect()
}

fn brain_flags() -> BTreeMap<String, bool> {
    let table: toml::Table = BRAIN.parse().expect("activities.toml parses");
    table["activity"]
        .as_array()
        .expect("[[activity]] entries")
        .iter()
        .map(|a| {
            let id = a["id"].as_str().expect("id").to_string();
            let quiet = a.get("quiet_ok").and_then(|q| q.as_bool()).unwrap_or(false);
            (id, quiet)
        })
        .collect()
}

#[test]
fn every_activity_has_a_script_and_the_other_way_round() {
    let body = body_flags();
    let brain = brain_flags();
    assert_eq!(
        body.keys().collect::<Vec<_>>(),
        brain.keys().collect::<Vec<_>>(),
        "body scripts and brain activities differ"
    );
}

#[test]
fn quiet_ok_matches_between_body_and_brain() {
    let body = body_flags();
    for (id, quiet) in brain_flags() {
        assert_eq!(body.get(&id), Some(&quiet), "quiet_ok differs for {id}");
    }
}
