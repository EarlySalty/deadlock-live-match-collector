use crate::game_model::{
    Eligibility, GameMode, GameSnapshot, LocalPlayer, MatchContext, ObjectiveTimer, PlayerSample,
    Provenance, RiftDetails, StreetBrawl, StructureKind, StructureState, Team, TeamSample,
    TimerSource, UrnCarry,
};
use serde::Serialize;
use uuid::Uuid;

use crate::limits;

const CAPABILITIES: &[&str] = &[
    "scoreboard",
    "teams",
    "own_loadout",
    "structures",
    "objectives",
    "timer_provenance",
];

#[derive(Debug, Clone, Copy, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Side {
    Own,
    Enemy,
    Unknown,
}

impl Side {
    pub fn of(team: Option<Team>, local: Team) -> Side {
        match team {
            Some(team) if team.is_playing() && team == local => Side::Own,
            Some(team) if local.opponent() == Some(team) => Side::Enemy,
            _ => Side::Unknown,
        }
    }
}

#[derive(Debug, Serialize, PartialEq)]
pub struct MatchDetails {
    pub schema_version: u8,
    pub capabilities: &'static [&'static str],
    pub scoreboard: Vec<ScoreboardRow>,
    pub teams: Vec<TeamRow>,
    pub own_loadout: OwnLoadout,
    pub structures: Vec<StructureRow>,
    pub objectives: ObjectiveRows,
}

#[derive(Debug, Serialize, PartialEq)]
pub struct ScoreboardRow {
    pub side: Side,
    pub is_local: bool,
    pub slot: Option<u32>,
    pub hero_id: Option<u32>,
    pub level: Option<u32>,
    pub souls: Option<u32>,
    pub kills: Option<u32>,
    pub deaths: Option<u32>,
    pub assists: Option<u32>,
    pub last_hits: Option<u32>,
    pub denies: Option<u32>,
    pub hero_damage: Option<u32>,
    pub objective_damage: Option<u32>,
    pub healing: Option<u32>,
    pub alive: Option<bool>,
}

#[derive(Debug, Serialize, PartialEq)]
pub struct TeamRow {
    pub side: Side,
    pub souls: Option<u32>,
    pub ability_points: Option<u32>,
    pub kills: Option<u32>,
    pub deaths: Option<u32>,
    pub assists: Option<u32>,
    pub last_hits: Option<u32>,
    pub denies: Option<u32>,
    pub hero_damage: Option<u32>,
    pub objective_damage: Option<u32>,
    pub healing: Option<u32>,
    pub rejuvenators: Option<u32>,
    pub structures_alive: Option<u32>,
    pub complete: bool,
}

#[derive(Debug, Serialize, PartialEq)]
pub struct OwnLoadout {
    pub level: Option<u32>,
    pub health: Option<i32>,
    pub max_health: Option<i32>,
    pub souls: Option<u32>,
    pub ability_points: Option<u32>,
    pub creep_souls: Option<u32>,
    pub secured_souls: Option<u32>,
    pub denied_souls: Option<u32>,
    pub neutral_souls: Option<u32>,
    pub farm_baseline: Option<u32>,
    pub kill_streak: Option<u32>,
    pub items: Option<Vec<u32>>,
    pub ability_upgrades: Option<Vec<AbilityRow>>,
}

#[derive(Debug, Serialize, PartialEq)]
pub struct AbilityRow {
    pub item_id: u32,
    pub unlocked: bool,
    pub points: u32,
}

#[derive(Debug, Serialize, PartialEq)]
pub struct StructureRow {
    pub side: Side,
    pub kind: &'static str,
    pub lane: Option<i32>,
    pub state: &'static str,
}

#[derive(Debug, Serialize, PartialEq)]
pub struct ObjectiveRows {
    pub midboss: Option<ObjectiveRow>,
    pub urn: Option<ObjectiveRow>,
    pub rift: Option<ObjectiveRow>,
    pub bridge_buffs: Option<ObjectiveRow>,
}

#[derive(Debug, Serialize, PartialEq)]
pub struct ObjectiveRow {
    pub present: Option<bool>,
    pub count: Option<usize>,
    pub source: &'static str,
    pub next_spawn_in_seconds: Option<u32>,
    pub estimated_spawn_in_seconds: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub carry: Option<UrnCarry>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub contest: Option<RiftDetails>,
}

fn objective(timer: Option<&ObjectiveTimer>, may_estimate: bool) -> Option<ObjectiveRow> {
    let timer = timer?;
    let seconds =
        limits::timer_seconds(timer.next_spawn_in).filter(|_| timer.present != Some(true));
    let observed = timer.source == TimerSource::Game;
    let estimated = may_estimate && timer.source == TimerSource::Schedule;
    Some(ObjectiveRow {
        present: timer.present,
        count: timer.count.filter(|n| *n <= limits::OBJECTIVE_COUNT),
        source: match timer.source {
            TimerSource::Game => "game",
            TimerSource::Schedule => "schedule",
            TimerSource::Unknown => "unknown",
        },
        next_spawn_in_seconds: seconds.filter(|_| observed),
        estimated_spawn_in_seconds: seconds.filter(|_| estimated),
        carry: None,
        contest: None,
    })
}

fn stat(value: Option<u32>) -> Option<u32> {
    limits::within(value, limits::STAT)
}

fn scoreboard(row: &PlayerSample, local: Team) -> ScoreboardRow {
    let is_local = row.is_local == Some(true);
    let own = |value: Option<u32>| stat(value).filter(|_| is_local);
    ScoreboardRow {
        side: Side::of(row.team, local),
        is_local,
        slot: row.slot.filter(|slot| limits::SLOTS.contains(slot)),
        hero_id: row.hero_id.filter(|id| *id > 0),
        level: limits::within(row.level, limits::LEVEL),
        souls: stat(row.souls),
        kills: stat(row.kills),
        deaths: stat(row.deaths),
        assists: stat(row.assists),
        last_hits: own(row.last_hits),
        denies: own(row.denies),
        hero_damage: own(row.hero_damage),
        objective_damage: own(row.objective_damage),
        healing: own(row.healing),
        alive: row.alive,
    }
}

fn sum_side(
    s: &GameSnapshot,
    team: Team,
    field: impl Fn(&PlayerSample) -> Option<u32>,
    limit: u32,
) -> Option<u32> {
    let mut rows = s
        .players
        .iter()
        .filter(|r| !r.is_spectator && r.team == Some(team))
        .peekable();
    rows.peek()?;
    let total = rows.try_fold(0u32, |sum, row| {
        sum.checked_add(limits::within(field(row), limit)?)
    })?;
    limits::within(Some(total), limit)
}

fn team(s: &GameSnapshot, stats: &TeamSample, local: Team) -> Option<TeamRow> {
    let side = Side::of(Some(stats.team), local);
    if side == Side::Unknown {
        return None;
    }
    let own = |value: Option<u32>| stat(value).filter(|_| side == Side::Own && stats.complete);
    Some(TeamRow {
        side,
        souls: sum_side(s, stats.team, |r| r.souls, limits::SOULS),
        ability_points: own(stats.ability_points),
        kills: sum_side(s, stats.team, |r| r.kills, limits::STAT),
        deaths: sum_side(s, stats.team, |r| r.deaths, limits::STAT),
        assists: sum_side(s, stats.team, |r| r.assists, limits::STAT),
        last_hits: own(stats.last_hits),
        denies: own(stats.denies),
        hero_damage: own(stats.hero_damage),
        objective_damage: own(stats.objective_damage),
        healing: own(stats.healing),
        rejuvenators: limits::within(stats.rejuvenators, limits::REJUVENATORS),
        structures_alive: limits::within(stats.structures_alive, limits::STRUCTURES_ALIVE),
        complete: stats.complete,
    })
}

fn teams(s: &GameSnapshot, local: Team) -> Vec<TeamRow> {
    if s.teams.len() > limits::TEAM_ROWS {
        return Vec::new();
    }
    let rows = s
        .teams
        .iter()
        .filter_map(|stats| team(s, stats, local))
        .collect::<Vec<_>>();
    let repeated = rows.len() == limits::TEAM_ROWS && rows[0].side == rows[1].side;
    if rows.len() > limits::TEAM_ROWS || repeated {
        return Vec::new();
    }
    rows
}

fn structure_kind(kind: StructureKind) -> Option<&'static str> {
    match kind {
        StructureKind::Guardian => Some("guardian"),
        StructureKind::Walker => Some("walker"),
        StructureKind::BaseGuardian => Some("base_guardian"),
        StructureKind::Patron => Some("patron"),
        StructureKind::Shrine => Some("shrine"),
        StructureKind::Midboss => Some("midboss"),
        StructureKind::Unknown => None,
    }
}

fn structures(s: &GameSnapshot, local: Team) -> Vec<StructureRow> {
    if s.structures.len() > limits::STRUCTURE_ROWS {
        return Vec::new();
    }
    let rows = s
        .structures
        .iter()
        .filter_map(|o| {
            Some(StructureRow {
                kind: structure_kind(o.kind)?,
                side: Side::of(o.team, local),
                lane: o.lane.filter(|n| limits::LANES.contains(n)),
                state: match o.state {
                    StructureState::Standing => "standing",
                    StructureState::Destroyed => "destroyed",
                    StructureState::Unknown => "unknown",
                },
            })
        })
        .collect::<Vec<_>>();
    if rows.len() > limits::STRUCTURE_ROWS {
        return Vec::new();
    }
    rows
}

fn objectives(s: &GameSnapshot) -> ObjectiveRows {
    let normal = s.game_mode == Some(GameMode::Normal);
    let row = |timer: &Option<ObjectiveTimer>, may_estimate: bool| {
        normal
            .then(|| objective(timer.as_ref(), may_estimate))
            .flatten()
    };
    let urn = row(
        &s.timers.urn,
        s.timers.urn.as_ref().and_then(|timer| timer.present) == Some(false),
    )
    .map(|mut urn| {
        urn.carry = s
            .extras
            .urn_carry
            .clone()
            .filter(|_| urn.present == Some(true));
        urn
    });
    let rift = row(&s.timers.rift, false).map(|mut rift| {
        rift.contest = s.extras.rift.clone();
        rift
    });
    ObjectiveRows {
        midboss: row(&s.timers.midboss, false),
        urn,
        rift,
        bridge_buffs: row(&s.timers.bridge_buffs, true),
    }
}

fn local_loadout(local: &PlayerSample) -> OwnLoadout {
    let items = local
        .items
        .as_ref()
        .filter(|v| v.len() <= limits::ITEMS)
        .map(|v| v.iter().copied().filter(|id| *id > 0).collect::<Vec<_>>())
        .filter(|v| v.len() <= limits::ITEMS);
    let ability_upgrades = local
        .ability_upgrades
        .as_ref()
        .filter(|v| v.len() <= limits::ABILITY_UPGRADES)
        .map(|v| {
            v.iter()
                .filter(|a| a.item_id > 0)
                .map(|a| AbilityRow {
                    item_id: a.item_id,
                    unlocked: a.unlocked,
                    points: a.points,
                })
                .collect::<Vec<_>>()
        })
        .filter(|v| {
            v.len() <= limits::ABILITY_UPGRADES
                && v.iter().all(|a| a.points <= limits::ABILITY_POINTS)
                && !v
                    .iter()
                    .enumerate()
                    .any(|(i, row)| v[..i].iter().any(|prev| prev.item_id == row.item_id))
        });
    OwnLoadout {
        level: limits::within(local.level, limits::LEVEL),
        health: local.health.filter(|n| limits::HEALTH.contains(n)),
        max_health: local.max_health.filter(|n| limits::MAX_HEALTH.contains(n)),
        souls: stat(local.souls),
        ability_points: stat(local.ability_points),
        creep_souls: stat(local.creep_souls),
        secured_souls: stat(local.secured_souls),
        denied_souls: stat(local.denied_souls),
        neutral_souls: stat(local.neutral_souls),
        farm_baseline: stat(local.farm_baseline),
        kill_streak: stat(local.kill_streak),
        items,
        ability_upgrades,
    }
}

pub fn collect(s: &GameSnapshot, local: &PlayerSample) -> Option<MatchDetails> {
    let local_team = local.team.filter(|team| *team == Team::Own)?;
    if !bounded_snapshot(s)
        || !std::ptr::eq(local_player(s).ok()?, local)
        || complete_roster(s, local).is_err()
    {
        return None;
    }
    let scoreboard = s
        .players
        .iter()
        .filter(|row| !row.is_spectator)
        .map(|row| scoreboard(row, local_team))
        .collect::<Vec<_>>();
    let locals = scoreboard.iter().filter(|row| row.is_local).count();
    let misplaced = scoreboard
        .iter()
        .any(|row| row.is_local && row.side != Side::Own);
    if !(1..=limits::SCOREBOARD_ROWS).contains(&scoreboard.len()) || locals != 1 || misplaced {
        return None;
    }
    Some(MatchDetails {
        schema_version: 1,
        capabilities: CAPABILITIES,
        scoreboard,
        teams: teams(s, local_team),
        own_loadout: local_loadout(local),
        structures: structures(s, local_team),
        objectives: objectives(s),
    })
}

#[derive(Debug, Serialize, PartialEq)]
struct MidbossTelemetry {
    present: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    next_spawn_in_seconds: Option<u32>,
    source: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    health: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    max_health: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    midboss_kills: Option<u32>,
}

#[derive(Debug, PartialEq)]
pub struct Observation {
    hero: String,
    game_seconds: u32,
    kills: Option<u32>,
    deaths: Option<u32>,
    assists: Option<u32>,
    team_souls: Option<u32>,
    enemy_souls: Option<u32>,
    game_mode: Option<&'static str>,
    details: Option<MatchDetails>,
    paused: Option<bool>,
    midboss: Option<MidbossTelemetry>,
    local_player: Option<LocalPlayer>,
    lobby_avg_rank: Option<u32>,
    street_brawl: Option<StreetBrawl>,
}

#[derive(Debug, Serialize, PartialEq)]
pub struct Payload {
    schema_version: u8,
    writer_id: Uuid,
    sequence: u64,
    match_epoch: u64,
    hero: String,
    game_seconds: u32,
    kills: Option<u32>,
    deaths: Option<u32>,
    assists: Option<u32>,
    team_souls: Option<u32>,
    enemy_souls: Option<u32>,
    game_mode: Option<&'static str>,
    details: Option<MatchDetails>,
    #[serde(skip_serializing_if = "Option::is_none")]
    paused: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    midboss: Option<MidbossTelemetry>,
    #[serde(skip_serializing_if = "Option::is_none")]
    local_player: Option<LocalPlayer>,
    #[serde(skip_serializing_if = "Option::is_none")]
    lobby_avg_rank: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    street_brawl: Option<StreetBrawl>,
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
            kills: observation.kills,
            deaths: observation.deaths,
            assists: observation.assists,
            team_souls: observation.team_souls,
            enemy_souls: observation.enemy_souls,
            game_mode: observation.game_mode,
            details: observation.details,
            paused: observation.paused,
            midboss: observation.midboss,
            local_player: observation.local_player,
            lobby_avg_rank: observation.lobby_avg_rank,
            street_brawl: observation.street_brawl,
        }
    }
}

/// Bounds core input before roster traversal; optional groups are bounded independently
/// and become unavailable instead of inventing values.
fn bounded_snapshot(s: &GameSnapshot) -> bool {
    s.players.len() <= limits::PLAYER_ROWS
        && s.players.iter().filter(|row| !row.is_spectator).count() <= limits::SCOREBOARD_ROWS
        && s.local_hero_name
            .as_ref()
            .is_none_or(|name| name.len() <= limits::HERO_NAME_BYTES + 16)
}

#[derive(Debug, Clone)]
pub(crate) struct Diagnostic {
    pub(crate) check: &'static str,
    pub(crate) message: &'static str,
    pub(crate) explanation: Box<str>,
    pub(crate) detail: String,
    pub(crate) state: String,
    pub(crate) context: Box<str>,
}

impl PartialEq for Diagnostic {
    fn eq(&self, other: &Self) -> bool {
        self.check == other.check
            && self.message == other.message
            && (self.check == "clock_seconds.range" || self.detail == other.detail)
    }
}

impl Diagnostic {
    pub(crate) fn new(
        check: &'static str,
        message: &'static str,
        detail: impl Into<String>,
    ) -> Self {
        Self {
            check,
            message,
            explanation: "".into(),
            detail: detail.into(),
            state: String::new(),
            context: "".into(),
        }
    }
    fn explain(mut self, explanation: String) -> Self {
        self.explanation = format!("{explanation} ").into_boxed_str();
        self
    }
}

pub(crate) fn snapshot_diagnostic(s: &GameSnapshot) -> (String, String) {
    let token = match s.match_token {
        None => "empty",
        Some(0) => "zero",
        Some(_) => "present",
    };
    let expected = match s.expected_player_count {
        None => "empty",
        Some(n) if (1..=limits::SCOREBOARD_ROWS as u32).contains(&n) => "present",
        Some(_) => "out_of_range",
    };
    let hero = match s.local_hero_name.as_deref() {
        None => "empty",
        Some(name) if limits::hero_name(name).is_some() => "present",
        Some(_) => "invalid",
    };
    let clock = match s.playing_seconds {
        None => "empty",
        value if limits::clock_seconds(value).is_some() => "present",
        _ => "out_of_range",
    };
    let mut state = format!("match_token={token} eligibility={:?} players={} expected_count={expected}:{:?} hero_name={hero} playing_seconds={clock}", s.eligibility, s.players.len(), s.expected_player_count);
    use std::fmt::Write as _;
    for (index, row) in s.players.iter().take(limits::PLAYER_ROWS).enumerate() {
        let slot = match row.slot {
            None => "empty",
            Some(n) if limits::SLOTS.contains(&n) => "present",
            Some(_) => "out_of_range",
        };
        let hero_id = match row.hero_id {
            None => "empty",
            Some(0) => "zero",
            Some(_) => "present",
        };
        let _ = write!(
            state,
            " row[{index}]:team={:?},local={:?},spectator={},slot={slot}:{:?},hero_id={hero_id}",
            row.team, row.is_local, row.is_spectator, row.slot
        );
    }
    let detail = format!(
        "playing_seconds={:?} hero_name_bytes={:?}",
        s.playing_seconds,
        s.local_hero_name.as_ref().map(String::len)
    );
    (state, detail)
}

fn local_player(s: &GameSnapshot) -> Result<&PlayerSample, Diagnostic> {
    let count = s
        .players
        .iter()
        .filter(|row| row.is_local == Some(true))
        .count();
    let player = s
        .players
        .iter()
        .find(|row| row.is_local == Some(true))
        .ok_or_else(|| Diagnostic::new("local_player.none", "Eigener Spieler fehlt", "count=0"))?;
    if count != 1 {
        return Err(Diagnostic::new(
            "local_player.multiple",
            "Mehrere eigene Spieler erkannt",
            format!("count={count}"),
        ));
    }
    if player.is_spectator {
        return Err(Diagnostic::new(
            "local_player.spectator",
            "Zuschauermodus erkannt",
            "count=1",
        ));
    }
    if player.team != Some(Team::Own) {
        return Err(Diagnostic::new(
            "local_player.team",
            "Eigenes Team fehlt",
            format!("team={:?}", player.team),
        ));
    }
    Ok(player)
}

fn complete_roster(s: &GameSnapshot, player: &PlayerSample) -> Result<(), Diagnostic> {
    let team = player
        .team
        .ok_or_else(|| Diagnostic::new("team", "Eigenes Team fehlt", "empty"))?;
    let opponent = team
        .opponent()
        .ok_or_else(|| Diagnostic::new("opponent", "Gegnerteam fehlt", "empty"))?;
    let mut slots = [[false; limits::SCOREBOARD_ROWS]; 2];
    let mut count = 0;
    let mut own = 0u32;
    let mut enemy = 0u32;
    for row in s.players.iter().filter(|row| !row.is_spectator) {
        count += 1;
        if let Some(slot) = row.slot.filter(|slot| limits::SLOTS.contains(slot)) {
            let side = usize::from(row.team != Some(team));
            let seen = &mut slots[side][slot as usize - 1];
            if *seen {
                return Err(Diagnostic::new(
                    "complete_roster.duplicate_slot",
                    "Spielerplatz doppelt",
                    format!("side={:?} slot={slot}", row.team),
                )
                .explain(format!(
                    "Platz {slot} {} ist doppelt belegt.",
                    if row.team == Some(team) {
                        "im eigenen Team"
                    } else {
                        "im Gegnerteam"
                    }
                )));
            }
            *seen = true;
        }
        match row.team {
            Some(side) if side == team => own += 1,
            Some(side) if side == opponent => enemy += 1,
            _ => {
                return Err(Diagnostic::new(
                    "complete_roster.team",
                    "Spielerteam fehlt",
                    format!("team={:?} slot={:?}", row.team, row.slot),
                )
                .explain(row.slot.map_or_else(
                    || "Ein Spieler hat kein gültiges Team.".to_owned(),
                    |slot| format!("Spielerplatz {slot} hat kein gültiges Team."),
                )))
            }
        }
    }
    if own == 0 || enemy == 0 {
        return Err(Diagnostic::new(
            "complete_roster.side",
            "Teamaufstellung fehlt",
            format!("own={own} enemy={enemy} count={count}"),
        )
        .explain(if own == 0 {
            "Die Aufstellung des eigenen Teams fehlt.".to_owned()
        } else {
            "Die Aufstellung des Gegnerteams fehlt.".to_owned()
        }));
    }
    if own != enemy {
        return Err(Diagnostic::new(
            "complete_roster.count",
            "Spielerliste unvollständig",
            format!("count={count} own={own} enemy={enemy}"),
        )
        .explain(format!(
            "Erkannt: {own} Spieler im eigenen Team, {enemy} im Gegnerteam."
        )));
    }
    Ok(())
}

fn midboss(s: &GameSnapshot) -> Option<MidbossTelemetry> {
    if s.game_mode != Some(GameMode::Normal) {
        return None;
    }
    let timer = s.timers.midboss.as_ref()?;
    if timer.source != TimerSource::Game {
        return None;
    }
    let present = timer.present?;
    let health = s.extras.midboss_health.filter(|_| present);
    Some(MidbossTelemetry {
        present,
        next_spawn_in_seconds: limits::timer_seconds(timer.next_spawn_in).filter(|_| !present),
        source: "game",
        health: health.map(|(current, _)| current),
        max_health: health.map(|(_, max)| max),
        midboss_kills: s.extras.midboss_kills,
    })
}

fn production_provenance(provenance: Provenance) -> bool {
    provenance == Provenance::Authorized
}

pub fn observation(s: &GameSnapshot) -> Option<Observation> {
    diagnosed_observation(s).ok()
}

pub(crate) fn match_token_diagnostic(s: &GameSnapshot) -> Diagnostic {
    Diagnostic::new(
        "match_token",
        "Match-Kennung fehlt",
        if s.match_token.is_none() {
            "empty"
        } else {
            "zero"
        },
    )
}

pub(crate) fn diagnosed_observation(s: &GameSnapshot) -> Result<Observation, Diagnostic> {
    if !production_provenance(s.provenance)
        && !(cfg!(test) && s.provenance == Provenance::Synthetic)
    {
        return Err(Diagnostic::new(
            "provenance",
            "Spieldaten nicht vertrauenswürdig",
            "invalid",
        ));
    }
    if s.context != MatchContext::LivePlaying {
        return Err(Diagnostic::new(
            "context",
            "Kein laufendes Match",
            "invalid",
        ));
    }
    if s.eligibility != Eligibility::Eligible {
        return Err(Diagnostic::new(
            "eligibility",
            "Statistikfreigabe fehlt",
            "unknown or excluded",
        ));
    }
    if !s.match_token.is_some_and(|token| token > 0) {
        return Err(match_token_diagnostic(s));
    }
    if !bounded_snapshot(s) {
        return Err(Diagnostic::new(
            "bounded_snapshot",
            "Spieldaten außerhalb der Grenzen",
            format!(
                "players={} hero_name_bytes={:?}",
                s.players.len(),
                s.local_hero_name.as_ref().map(String::len)
            ),
        ));
    }
    let player = local_player(s)?;
    complete_roster(s, player)?;
    player.hero_id.filter(|id| *id > 0).ok_or_else(|| {
        Diagnostic::new(
            "hero_id",
            "Held fehlt",
            if player.hero_id.is_none() {
                "empty"
            } else {
                "zero"
            },
        )
    })?;
    let name = s
        .local_hero_name
        .as_deref()
        .ok_or_else(|| Diagnostic::new("local_hero_name.missing", "Heldenname fehlt", "empty"))?;
    let hero = limits::hero_name(name)
        .ok_or_else(|| {
            Diagnostic::new(
                "local_hero_name.invalid",
                "Heldenname ungültig",
                format!("invalid bytes={}", name.len()),
            )
        })?
        .to_owned();
    let team = player
        .team
        .ok_or_else(|| Diagnostic::new("team", "Eigenes Team fehlt", "empty"))?;
    let opponent = team
        .opponent()
        .ok_or_else(|| Diagnostic::new("opponent", "Gegnerteam fehlt", "empty"))?;
    let game_seconds = limits::clock_seconds(s.playing_seconds).ok_or_else(|| {
        Diagnostic::new(
            if s.playing_seconds.is_none() {
                "clock_seconds.missing"
            } else {
                "clock_seconds.range"
            },
            if s.playing_seconds.is_none() {
                "Spielzeit fehlt"
            } else {
                "Spielzeit ungültig"
            },
            format!("playing_seconds={:?}", s.playing_seconds),
        )
    })?;
    let game_mode = match s.game_mode {
        Some(GameMode::Normal) => Some("normal"),
        Some(GameMode::StreetBrawl) => Some("street_brawl"),
        _ => None,
    };
    Ok(Observation {
        hero,
        kills: limits::within(player.kills, limits::SUMMARY_SCORE),
        deaths: limits::within(player.deaths, limits::SUMMARY_SCORE),
        assists: limits::within(player.assists, limits::SUMMARY_SCORE),
        team_souls: sum_side(s, team, |r| r.souls, limits::SOULS),
        enemy_souls: sum_side(s, opponent, |r| r.souls, limits::SOULS),
        game_mode,
        details: game_mode.and_then(|_| collect(s, player)),
        game_seconds,
        paused: s.paused,
        midboss: midboss(s),
        local_player: s.extras.local_player.clone(),
        lobby_avg_rank: s.extras.lobby_avg_rank,
        street_brawl: s.extras.street_brawl.clone(),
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
            kills: Some(limits::SUMMARY_SCORE),
            deaths: Some(limits::SUMMARY_SCORE),
            assists: Some(limits::SUMMARY_SCORE),
            team_souls: Some(limits::SOULS),
            enemy_souls: Some(limits::SOULS),
            game_mode: Some("normal"),
            details: None,
            paused: Some(false),
            local_player: None,
            lobby_avg_rank: None,
            street_brawl: None,
            midboss: Some(MidbossTelemetry {
                present: false,
                next_spawn_in_seconds: Some(limits::TIMER_SECONDS as u32),
                source: "game",
                health: None,
                max_health: None,
                midboss_kills: None,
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
        eprintln!("Extended summary wire shape: {} bytes", bytes.len());
    }
    fn timer(source: TimerSource) -> ObjectiveTimer {
        ObjectiveTimer {
            present: Some(false),
            count: Some(0),
            next_spawn_in: Some(45.1),
            source,
        }
    }

    #[test]
    fn estimated_timer_cannot_be_reported_as_game_timer() {
        let estimate = objective(Some(&timer(TimerSource::Schedule)), true).unwrap();
        assert_eq!(estimate.estimated_spawn_in_seconds, Some(46));
        assert_eq!(estimate.next_spawn_in_seconds, None);
        let unknown = objective(Some(&timer(TimerSource::Unknown)), true).unwrap();
        assert!(unknown.next_spawn_in_seconds.is_none());
        assert!(unknown.estimated_spawn_in_seconds.is_none());
    }

    #[test]
    fn urn_and_bridge_buffs_may_carry_an_estimate() {
        let mut s = GameSnapshot {
            game_mode: Some(GameMode::Normal),
            ..Default::default()
        };
        s.timers.midboss = Some(timer(TimerSource::Schedule));
        s.timers.urn = Some(timer(TimerSource::Schedule));
        s.timers.rift = Some(timer(TimerSource::Schedule));
        s.timers.bridge_buffs = Some(timer(TimerSource::Schedule));
        let rows = objectives(&s);
        for row in [rows.midboss, rows.rift] {
            let row = row.unwrap();
            assert_eq!(row.source, "schedule");
            assert_eq!(row.estimated_spawn_in_seconds, None);
            assert_eq!(row.next_spawn_in_seconds, None);
        }
        assert_eq!(rows.urn.unwrap().estimated_spawn_in_seconds, Some(46));
        let bridge = rows.bridge_buffs.unwrap();
        assert_eq!(bridge.estimated_spawn_in_seconds, Some(46));
        s.timers.urn = Some(timer(TimerSource::Game));
        assert_eq!(objectives(&s).urn.unwrap().next_spawn_in_seconds, Some(46));
    }

    #[test]
    fn a_side_is_own_or_enemy_only_for_the_two_playing_teams() {
        assert_eq!(Side::of(Some(Team::Own), Team::Own), Side::Own);
        assert_eq!(Side::of(Some(Team::Enemy), Team::Own), Side::Enemy);
        assert_eq!(Side::of(Some(Team::Own), Team::Enemy), Side::Enemy);
        assert_eq!(Side::of(Some(Team::Unknown), Team::Own), Side::Unknown);
        assert_eq!(Side::of(None, Team::Own), Side::Unknown);
    }

    #[test]
    fn no_private_identifiers_in_scoreboard_contract() {
        let row = ScoreboardRow {
            side: Side::Own,
            is_local: true,
            slot: Some(1),
            hero_id: Some(2),
            level: Some(4),
            souls: Some(1),
            kills: None,
            deaths: None,
            assists: None,
            last_hits: None,
            denies: None,
            hero_damage: None,
            objective_damage: None,
            healing: None,
            alive: None,
        };
        let data = serde_json::to_string(&row).unwrap();
        for field in [
            "steam_id",
            "controller",
            "pawn",
            "name",
            "position",
            "ultimate_cooldown",
        ] {
            assert!(!data.contains(field));
        }
    }
}
