use deadlock_data::HeroCatalog;
use deadlock_reader::snapshot::{GameMode, LiveSnapshot, PlayerRow};
use deadlock_reader::timers::TimerSource;
use deadlock_reader::HeroNames;
use serde::Serialize;
use uuid::Uuid;

use crate::limits;

#[derive(Debug, Serialize, PartialEq)]
struct MidbossTelemetry {
    present: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    next_spawn_in_seconds: Option<u32>,
    source: &'static str,
}

#[derive(Debug, PartialEq)]
pub struct Observation {
    hero: String,
    game_seconds: u32,
    paused: Option<bool>,
    midboss: Option<MidbossTelemetry>,
}

#[derive(Debug, Serialize, PartialEq)]
pub struct Payload {
    schema_version: u8,
    writer_id: Uuid,
    sequence: u64,
    match_epoch: u64,
    hero: String,
    game_seconds: u32,
    #[serde(skip_serializing_if = "Option::is_none")]
    paused: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    midboss: Option<MidbossTelemetry>,
}

impl Payload {
    pub fn new(writer_id: Uuid, sequence: u64, match_epoch: u64, observation: Observation) -> Self {
        Self {
            schema_version: limits::SCHEMA_VERSION,
            writer_id,
            sequence,
            match_epoch,
            hero: observation.hero,
            game_seconds: observation.game_seconds,
            paused: observation.paused,
            midboss: observation.midboss,
        }
    }
}

fn local_player(s: &LiveSnapshot) -> Option<&PlayerRow> {
    let mut locals = s.players.iter().filter(|row| row.is_local == Some(true));
    let player = locals.next()?;
    (locals.next().is_none() && player.is_playing() && !player.is_spectator).then_some(player)
}

fn complete_roster(s: &LiveSnapshot, player: &PlayerRow) -> bool {
    let Some(team) = player.team else {
        return false;
    };
    let Some(opponent) = team.opponent() else {
        return false;
    };
    let mut count = 0;
    let mut own = false;
    let mut enemy = false;
    for row in s.scoreboard().filter(|row| !row.is_spectator) {
        count += 1;
        match row.team {
            Some(side) if side == team => own = true,
            Some(side) if side == opponent => enemy = true,
            _ => return false,
        }
    }
    s.expected_player_count == Some(count) && own && enemy
}

fn midboss(s: &LiveSnapshot) -> Option<MidbossTelemetry> {
    if s.game_mode != Some(GameMode::Normal) {
        return None;
    }
    let timer = s.timers.midboss.as_ref()?;
    if timer.source != TimerSource::Game {
        return None;
    }
    let present = timer.present?;
    Some(MidbossTelemetry {
        present,
        next_spawn_in_seconds: limits::timer_seconds(timer.next_spawn_in).filter(|_| !present),
        source: "game",
    })
}

pub fn observation(s: &LiveSnapshot, heroes: &HeroCatalog) -> Option<Observation> {
    let player = local_player(s)?;
    if !complete_roster(s, player) {
        return None;
    }
    let hero_id = player.hero_id.filter(|id| id.0 > 0)?;
    if !heroes.is_localised(hero_id) {
        return None;
    }
    let hero = limits::hero_name(heroes.hero_name(hero_id)?)?.to_owned();
    let clock = &s.clock;
    if !clock.now?.is_finite()
        || !clock.game_start_time?.is_finite()
        || !clock.tick_rate.is_finite()
        || clock.tick_rate <= 0.0
    {
        return None;
    }
    Some(Observation {
        hero,
        game_seconds: limits::clock_seconds(clock.playing_seconds())?,
        paused: s.paused,
        midboss: midboss(s),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn maximal_wire_shape_fits_limit() {
        let observation = Observation {
            hero: "\"".repeat(limits::HERO_NAME_BYTES),
            game_seconds: limits::CLOCK_SECONDS as u32,
            paused: Some(false),
            midboss: Some(MidbossTelemetry {
                present: false,
                next_spawn_in_seconds: Some(limits::TIMER_SECONDS as u32),
                source: "game",
            }),
        };
        let packet = Payload::new(
            Uuid::new_v4(),
            limits::MAX_COUNTER,
            limits::MAX_COUNTER,
            observation,
        );
        let bytes = crate::encode_body(&packet).unwrap();
        assert!(bytes.len() <= limits::BODY_BYTES);
        assert_eq!(
            serde_json::from_slice::<serde_json::Value>(&bytes).unwrap()["hero"]
                .as_str()
                .unwrap()
                .len(),
            limits::HERO_NAME_BYTES
        );
        eprintln!("Maximal schema-2 wire shape: {} bytes", bytes.len());
    }
}
