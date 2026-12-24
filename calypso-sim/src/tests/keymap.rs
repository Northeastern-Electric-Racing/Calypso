//! Scenario logic that a refactor could silently break: the `untagged` step
//! shape disambiguation, and the load-time validation (unknown/looping invokes,
//! publish value/type checks) that keeps replays terminating and well-formed.

use crate::keymap::{Prim, Step, flatten, parse_scenario, validate};
use crate::proto::serverdata::server_data::Data;

#[test]
fn step_shapes_are_unambiguous() {
    let scenario = parse_scenario(
        r#"{
            "a": { "steps": ["other", {"topic": "T", "value": 1.0}, {"sleep_ms": 50}] },
            "other": { "steps": [{"topic": "U", "value": 0.0}] }
        }"#,
    )
    .expect("valid scenario");

    // A bare string is an invoke, an object with `topic` is a publish, and an
    // object with `sleep_ms` is a sleep — distinguished by shape, so unlike the
    // old keymap enum this does not depend on variant order.
    let steps = &scenario["a"].steps;
    assert!(matches!(steps[0], Step::Invoke(_)), "bare string -> invoke");
    assert!(
        matches!(steps[1], Step::Publish { .. }),
        "object with topic -> publish"
    );
    assert!(
        matches!(steps[2], Step::Sleep { .. }),
        "object with sleep_ms -> sleep"
    );
}

#[test]
fn validate_rejects_unknown_invoke_and_cycles() {
    let unknown = parse_scenario(r#"{ "a": { "steps": ["ghost"] } }"#).unwrap();
    assert!(
        validate(&unknown).is_err(),
        "invoking a missing action must fail"
    );

    let self_cycle = parse_scenario(r#"{ "a": { "steps": ["a"] } }"#).unwrap();
    assert!(
        validate(&self_cycle).is_err(),
        "a self-invoking action is a cycle"
    );

    let indirect = parse_scenario(r#"{ "a": {"steps":["b"]}, "b": {"steps":["a"]} }"#).unwrap();
    assert!(validate(&indirect).is_err(), "a -> b -> a is a cycle");
}

#[test]
fn validate_rejects_duplicate_keys() {
    let dup = parse_scenario(
        r#"{ "a": {"key":"x","steps":[{"topic":"T","value":1.0}]},
             "b": {"key":"x","steps":[{"topic":"U","value":2.0}]} }"#,
    )
    .unwrap();
    // Two actions on the same key is rejected at load, not just in interactive
    // mode, so the invariant holds for `--play` too.
    assert!(
        validate(&dup).is_err(),
        "two actions bound to the same key must fail validation"
    );
}

#[test]
fn validate_requires_a_value_valid_for_its_type() {
    let neither = parse_scenario(r#"{ "a": {"steps":[{"topic":"T"}]} }"#).unwrap();
    assert!(
        validate(&neither).is_err(),
        "a publish with no value must fail"
    );

    // The old array form is gone with the repeated proto field
    let array = parse_scenario(r#"{ "a": {"steps":[{"topic":"T","values":[1.0,2.0]}]} }"#).unwrap();
    assert!(validate(&array).is_err(), "`values` alone must fail");

    let fractional_int =
        parse_scenario(r#"{ "a": {"steps":[{"topic":"T","value":1.5,"type":"int"}]} }"#).unwrap();
    assert!(validate(&fractional_int).is_err(), "int must be whole");

    let huge_int =
        parse_scenario(r#"{ "a": {"steps":[{"topic":"T","value":3000000000,"type":"int"}]} }"#)
            .unwrap();
    assert!(validate(&huge_int).is_err(), "int must fit in i32");

    let bad_type = parse_scenario(r#"{ "a": {"steps":[{"topic":"T","value":1,"type":"bool"}]} }"#);
    assert!(bad_type.is_err(), "an unknown type must not parse");

    let ok = parse_scenario(
        r#"{ "a": {"steps":[{"topic":"T","value":1.5},{"topic":"U","value":2,"type":"int"}]} }"#,
    )
    .unwrap();
    assert!(
        validate(&ok).is_ok(),
        "float default and whole int are valid"
    );
}

#[test]
fn flatten_publishes_the_requested_type() {
    let scenario = parse_scenario(
        r#"{ "a": {"steps":[{"topic":"F","value":2},{"topic":"I","value":2,"type":"int"}]} }"#,
    )
    .unwrap();
    validate(&scenario).unwrap();

    let mut prims = Vec::new();
    flatten(&scenario, "a", &mut prims);
    // `type` defaults to float even for a whole-number literal
    assert!(
        matches!(&prims[0], Prim::Publish { data: Data::ValF(f), .. } if (*f - 2.0).abs() < f32::EPSILON),
        "got {prims:?}"
    );
    assert!(
        matches!(
            &prims[1],
            Prim::Publish {
                data: Data::ValI(2),
                ..
            }
        ),
        "got {prims:?}"
    );
}

#[test]
fn flatten_inlines_invoked_actions() {
    let scenario = parse_scenario(
        r#"{
            "big": { "steps": ["small", {"topic": "A", "value": 1.0}] },
            "small": { "steps": [{"topic": "B", "value": 1.0}, {"sleep_ms": 5}] }
        }"#,
    )
    .unwrap();
    validate(&scenario).unwrap();

    // Flattening "big" must inline "small"'s steps in place, so a replay runs
    // an invoked action's publishes and sleeps, not just the invoker's own.
    let mut prims = Vec::new();
    flatten(&scenario, "big", &mut prims);
    let topics: Vec<&str> = prims
        .iter()
        .filter_map(|p| match p {
            Prim::Publish { topic, .. } => Some(topic.as_str()),
            Prim::Sleep(_) => None,
        })
        .collect();
    assert_eq!(
        topics,
        ["B", "A"],
        "invoked action's publish must be inlined before the invoker's own"
    );
    assert!(
        prims.iter().any(|p| matches!(p, Prim::Sleep(5))),
        "invoked action's sleep must be inlined too, got {prims:?}"
    );
}
