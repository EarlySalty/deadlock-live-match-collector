use serde::Deserialize;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Upload {
    schema_version: u64,
    writer_id: String,
    sequence: u64,
    match_epoch: u64,
    hero: String,
    game_seconds: u64,
    paused: Option<bool>,
    midboss: Option<Midboss>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Midboss {
    present: bool,
    source: String,
    next_spawn_in_seconds: Option<u64>,
}

fn canonical_writer(value: &str) -> bool {
    let bytes = value.as_bytes();
    bytes.len() == 36
        && bytes.iter().enumerate().all(|(i, b)| match i {
            8 | 13 | 18 | 23 => *b == b'-',
            14 => *b == b'4',
            19 => matches!(b, b'8' | b'9' | b'a' | b'b'),
            _ => b.is_ascii_digit() || (b'a'..=b'f').contains(b),
        })
}

pub fn body_status(body: &[u8]) -> u16 {
    if body.len() > 2048 {
        return 413;
    }
    let shape: serde_json::Value = match serde_json::from_slice(body) {
        Ok(shape) => shape,
        Err(_) => return 400,
    };
    if !shape.is_object()
        || shape
            .get("midboss")
            .is_some_and(|boss| !boss.is_null() && !boss.is_object())
    {
        return 422;
    }
    let data: Upload = match serde_json::from_slice(body) {
        Ok(data) => data,
        Err(error) if error.is_data() => return 422,
        Err(_) => return 400,
    };
    let counter_valid = |value| (1..=9_007_199_254_740_991).contains(&value);
    let hero_valid = (1..=80).contains(&data.hero.len())
        && data.hero.trim() == data.hero
        && !data.hero.chars().any(char::is_control);
    let boss_valid = data.midboss.as_ref().is_none_or(|boss| {
        boss.source == "game"
            && boss
                .next_spawn_in_seconds
                .is_none_or(|seconds| !boss.present && seconds <= 7200)
    });
    let _observed_pause = data.paused;
    if data.schema_version == 2
        && canonical_writer(&data.writer_id)
        && counter_valid(data.sequence)
        && counter_valid(data.match_epoch)
        && hero_valid
        && data.game_seconds <= 86_400
        && boss_valid
    {
        204
    } else {
        400
    }
}
