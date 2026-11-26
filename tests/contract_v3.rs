#[path = "../src/contract.rs"]
mod contract;

use serde_json::{json, Value};

const VECTORS: &str = include_str!("../docs/contract/live-match-api-v3-vectors.json");
const SCHEMA: &str = include_str!("../docs/contract/live-match-api-v3.schema.json");

fn minimal() -> Value {
    json!({
        "schema_version": 2,
        "writer_id": "123e4567-e89b-42d3-a456-426614174000",
        "sequence": 1,
        "match_epoch": 1,
        "hero": "Infernus",
        "game_seconds": 60
    })
}

fn status(value: &Value) -> u16 {
    contract::body_status(&serde_json::to_vec(value).unwrap())
}

#[test]
fn agreed_vectors_match_independent_body_oracle() {
    let vectors: Value = serde_json::from_str(VECTORS).unwrap();
    assert_eq!(vectors["api_version"], 3);
    assert_eq!(vectors["schema_version"], 2);
    assert_eq!(vectors["upload_path"], "/twitch/api/v3/live-match");
    assert_eq!(vectors["max_body_bytes"], 2048);
    let cases = vectors["cases"].as_array().unwrap();
    assert_eq!(cases.len(), 22);
    for case in cases {
        assert_eq!(
            status(&case["body"]),
            case["status"].as_u64().unwrap() as u16,
            "{}",
            case["name"]
        );
    }
}

#[test]
fn documented_schema_is_closed_and_versioned() {
    let schema: Value = serde_json::from_str(SCHEMA).unwrap();
    assert_eq!(schema["properties"]["schema_version"]["const"], 2);
    assert_eq!(schema["additionalProperties"], false);
    assert_eq!(
        schema["properties"]["midboss"]["anyOf"][1]["additionalProperties"],
        false
    );
    let fields = schema["properties"].as_object().unwrap();
    assert_eq!(fields.len(), 8);
    for key in minimal().as_object().unwrap().keys() {
        assert!(fields.contains_key(key));
    }
    assert_eq!(schema["required"].as_array().unwrap().len(), 6);
}

#[test]
fn bytes_include_unicode_escaping_and_whitespace() {
    let mut value = minimal();
    value["hero"] = json!(format!("{}\\\"", "ä".repeat(39)));
    let bytes = serde_json::to_vec(&value).unwrap();
    assert_eq!(value["hero"].as_str().unwrap().len(), 80);
    assert_eq!(contract::body_status(&bytes), 204);
    for (size, expected) in [(2047, 204), (2048, 204), (2049, 413)] {
        let mut body = bytes.clone();
        body.resize(size, b' ');
        assert_eq!(contract::body_status(&body), expected);
    }
    value["hero"] = json!("ä".repeat(41));
    assert_eq!(status(&value), 400);
}

#[test]
fn hero_and_writer_require_canonical_text() {
    let mut value = minimal();
    for hero in [
        "",
        " Hero",
        "Hero ",
        "\u{a0}Hero",
        "Hero\u{85}X",
        "Hero\u{7f}X",
        "Hero\0X",
    ] {
        value["hero"] = json!(hero);
        assert_eq!(status(&value), 400, "{hero:?}");
    }
    value["hero"] = json!("英雄");
    assert_eq!(status(&value), 204);
    for writer in [
        "123E4567-e89b-42d3-a456-426614174000",
        "123e4567-e89b-12d3-a456-426614174000",
        "123e4567-e89b-42d3-7456-426614174000",
        "123e4567-e89b-42d3-a456-426614174000\n",
    ] {
        value["writer_id"] = json!(writer);
        assert_eq!(status(&value), 400);
    }
}

#[test]
fn all_legacy_and_nested_private_fields_are_rejected() {
    for field in [
        "match_id",
        "kills",
        "deaths",
        "assists",
        "team_souls",
        "enemy_souls",
        "game_mode",
        "details",
        "scoreboard",
        "teams",
        "own_loadout",
        "structures",
        "objectives",
        "capabilities",
        "player_id",
        "steam_id",
        "slot",
        "level",
        "alive",
        "raw_memory",
    ] {
        let mut value = minimal();
        value[field] = Value::Null;
        assert_eq!(status(&value), 422, "{field}");
    }
    let mut value = minimal();
    value["midboss"] = json!({"present": false, "source": "game", "slot": null});
    assert_eq!(status(&value), 422);
}

#[test]
fn optional_values_and_numeric_boundaries() {
    let mut value = minimal();
    value["sequence"] = json!(9_007_199_254_740_991_u64);
    value["match_epoch"] = json!(9_007_199_254_740_991_u64);
    value["game_seconds"] = json!(86400);
    value["paused"] = Value::Null;
    value["midboss"] = json!({"present": true, "source": "game", "next_spawn_in_seconds": null});
    assert_eq!(status(&value), 204);
    value["midboss"] = json!({"present": false, "source": "game", "next_spawn_in_seconds": 7200});
    assert_eq!(status(&value), 204);
    value["midboss"]["next_spawn_in_seconds"] = json!(7201);
    assert_eq!(status(&value), 400);
    value["midboss"] = Value::Null;
    value["match_epoch"] = json!(9_007_199_254_740_992_u64);
    assert_eq!(status(&value), 400);
}

#[test]
fn malformed_and_structurally_invalid_bodies_are_distinct() {
    assert_eq!(contract::body_status(b"{"), 400);
    assert_eq!(contract::body_status(b"null"), 422);
    assert_eq!(
        contract::body_status(
            br#"[2,"123e4567-e89b-42d3-a456-426614174000",1,1,"Infernus",60,null,null]"#
        ),
        422
    );
    let mut array_boss = minimal();
    array_boss["midboss"] = json!([false, "game", 90]);
    assert_eq!(status(&array_boss), 422);
    let duplicate = br#"{"schema_version":2,"schema_version":2,"writer_id":"123e4567-e89b-42d3-a456-426614174000","sequence":1,"match_epoch":1,"hero":"Infernus","game_seconds":60}"#;
    assert_eq!(contract::body_status(duplicate), 422);
    for field in minimal().as_object().unwrap().keys() {
        let mut value = minimal();
        value.as_object_mut().unwrap().remove(field);
        assert_eq!(status(&value), 422, "{field}");
    }
    let mut value = minimal();
    value["paused"] = json!("true");
    assert_eq!(status(&value), 422);
    value["paused"] = Value::Null;
    value["sequence"] = json!(1.5);
    assert_eq!(status(&value), 422);
}
