use crate::game_model::{
    AbilityUpgrade, ActiveBridgeBuff, BonusCounter, BonusCounters, DerivedTimer, Eligibility,
    GameMode, GameSnapshot, LocalPlayer, MatchContext, MatchExtras, ObjectiveTimer,
    ObjectiveTimers, PlayerSample, Provenance, RiftDetails, StreetBrawl, StructureKind,
    StructureSample, StructureState, Team, TeamSample, TimerSource, Ultimate, UrnCarry,
};
use crate::game_source::{GameSource, SourceError};
use crate::limits;
use deadlock_data::HeroCatalog;
use deadlock_reader::snapshot::{
    Context, LiveSnapshot, MatchClock, Objective, ObjectiveKind, Perspective, PlayerRow,
};
use deadlock_reader::supervise::{Attached, ReaderSupervisor, DEFAULT_RETRY_INTERVAL};
use deadlock_reader::{snapshot, timers, HeroNames};

const HEROES: &str = include_str!("../crates/deadlock-data/assets/heroes.json");

pub fn open_source() -> Result<Box<dyn GameSource>, SourceError> {
    ReaderSource::open().map(|source| Box::new(source) as Box<dyn GameSource>)
}

pub struct ReaderSource {
    supervisor: ReaderSupervisor,
    heroes: HeroCatalog,
    detached: SourceError,
    clock: Option<MatchClock>,
    estimates: Estimates,
}

impl ReaderSource {
    pub fn open() -> Result<Self, SourceError> {
        let heroes = HeroCatalog::from_json(HEROES).map_err(|_| SourceError::Incompatible)?;
        if heroes.is_empty() {
            return Err(SourceError::Incompatible);
        }
        Ok(Self {
            supervisor: ReaderSupervisor::new(DEFAULT_RETRY_INTERVAL),
            heroes,
            detached: SourceError::NotRunning,
            clock: None,
            estimates: Estimates::default(),
        })
    }

    /// Counts a reader whose schema walk failed or whose snapshot drifted as a failed read,
    /// so the supervisor drops it and the next attach walks the schema again.
    fn reject_reader(&mut self) -> SourceError {
        if self.supervisor.failed() {
            self.detached = SourceError::Incompatible;
        }
        SourceError::Incompatible
    }

    /// Counts a failed read against the attached reader. Once the budget runs out the
    /// source stays on [`SourceError::ReadFailed`] while the supervisor waits to retry,
    /// so a reader that keeps failing is reported as such rather than as a closed game.
    fn read_failed(&mut self) -> SourceError {
        if self.supervisor.failed() {
            self.detached = SourceError::ReadFailed;
        }
        SourceError::ReadFailed
    }
}

impl GameSource for ReaderSource {
    fn poll(&mut self) -> Result<Option<GameSnapshot>, SourceError> {
        self.clock = None;
        let reader = match self.supervisor.acquire() {
            Attached::Fresh(reader) | Attached::Held(reader) => reader,
            Attached::Absent => {
                self.detached = SourceError::NotRunning;
                return Err(self.detached);
            }
            Attached::Failed(_) => {
                self.detached = SourceError::AttachFailed;
                return Err(self.detached);
            }
            Attached::Waiting => return Err(self.detached),
        };
        if reader.schema_error().is_some() {
            return Err(self.reject_reader());
        }
        match reader.live_snapshot() {
            Ok(sample) => {
                self.clock = sample.as_ref().map(|s| s.clock);
                let mut mapped = map(sample.as_ref(), &self.heroes);
                if let (Ok(Some(game)), Some(s)) = (&mut mapped, &sample) {
                    if game.context == MatchContext::LivePlaying
                        && game.eligibility == Eligibility::Eligible
                    {
                        read_visible_modifiers(&reader, s, game);
                    }
                    self.estimates.observe(game);
                } else {
                    self.estimates = Estimates::default();
                }
                match mapped {
                    Err(SourceError::Incompatible) => Err(self.reject_reader()),
                    mapped => {
                        self.supervisor.succeeded();
                        mapped
                    }
                }
            }
            Err(_) => Err(self.read_failed()),
        }
    }
    fn diagnostic_context(&self) -> Option<(String, String)> {
        let clock = self.clock.as_ref()?;
        Some(clock_diagnostic(clock))
    }
}

pub(crate) fn map(
    sample: Option<&LiveSnapshot>,
    heroes: &impl HeroLookup,
) -> Result<Option<GameSnapshot>, SourceError> {
    let Some(s) = sample else {
        return Ok(None);
    };
    if !s.drift.is_empty() {
        return Err(SourceError::Incompatible);
    }
    let local = local_team(s);
    Ok(Some(GameSnapshot {
        match_token: s.match_id.filter(|id| *id > 0),
        context: if in_match(s) {
            MatchContext::LivePlaying
        } else {
            MatchContext::Other
        },
        eligibility: match s.dont_upload_stats {
            Some(false) => Eligibility::Eligible,
            Some(true) => Eligibility::Excluded,
            None => Eligibility::Unknown,
        },
        provenance: Provenance::Authorized,
        expected_player_count: s.expected_player_count,
        game_mode: match s.game_mode {
            Some(deadlock_reader::GameMode::Normal) => Some(GameMode::Normal),
            Some(deadlock_reader::GameMode::StreetBrawl) => Some(GameMode::StreetBrawl),
            _ => None,
        },
        playing_seconds: playing_seconds(&s.clock),
        paused: s.paused,
        local_hero_name: local_hero_name(s, heroes),
        players: s
            .players
            .iter()
            .filter(|row| row.is_playing() || row.is_spectator)
            .map(|row| player(row, local))
            .collect(),
        teams: s
            .teams
            .iter()
            .filter(|stats| stats.players > 0)
            .filter_map(|stats| team(stats, local))
            .collect(),
        structures: s
            .objectives
            .iter()
            .filter_map(|o| structure(o, local))
            .collect(),
        extras: extras(s, local),
        timers: ObjectiveTimers {
            midboss: s.timers.midboss.as_ref().map(timer),
            urn: s.timers.urn.as_ref().map(observed),
            rift: s
                .timers
                .rift
                .as_ref()
                .map(|t| contested_rift(t, &s.timers.rift_state, s.clock.now)),
            bridge_buffs: s.timers.bridge_buffs.as_ref().map(timer),
        },
    }))
}

pub(crate) trait HeroLookup {
    fn localised_name(&self, id: deadlock_reader::HeroId) -> Option<&str>;
}

impl HeroLookup for HeroCatalog {
    fn localised_name(&self, id: deadlock_reader::HeroId) -> Option<&str> {
        self.is_localised(id).then(|| self.hero_name(id)).flatten()
    }
}

fn in_match(s: &LiveSnapshot) -> bool {
    s.context == Context::Match
        && s.perspective == Perspective::Playing
        && s.game_state.is_some_and(|state| state.is_live())
}

fn local_team(s: &LiveSnapshot) -> Option<deadlock_reader::Team> {
    local_row(s)?.team.filter(deadlock_reader::Team::is_playing)
}

fn local_row(s: &LiveSnapshot) -> Option<&PlayerRow> {
    let mut locals = s.players.iter().filter(|row| row.is_local == Some(true));
    let local = locals.next()?;
    if locals.next().is_some() || local.is_spectator {
        return None;
    }
    Some(local)
}

fn side(team: Option<deadlock_reader::Team>, local: Option<deadlock_reader::Team>) -> Option<Team> {
    let local = local?;
    let team = team?;
    Some(if team == local {
        Team::Own
    } else if Some(team) == local.opponent() {
        Team::Enemy
    } else {
        Team::Unknown
    })
}

fn clock_diagnostic(clock: &MatchClock) -> (String, String) {
    let finite = |value: Option<f32>| match value {
        None => "empty",
        Some(v) if v.is_finite() => "present",
        Some(_) => "out_of_range",
    };
    let paused = if clock.total_paused_ticks.is_some() {
        "present"
    } else {
        "empty"
    };
    let rate = if clock.tick_rate.is_finite() && clock.tick_rate > 0.0 {
        "present"
    } else {
        "out_of_range"
    };
    let state = format!("reader_source.playing_seconds: m_flSimulationTime={} m_flGameStartTime={} m_nTotalPausedTicks={} tick_rate={}", finite(clock.now), finite(clock.game_start_time), paused, rate);
    let detail = format!(
        "now={:?} game_start_time={:?} total_paused_ticks={:?} tick_rate={}",
        clock.now, clock.game_start_time, clock.total_paused_ticks, clock.tick_rate
    );
    (state, detail)
}

fn playing_seconds(clock: &MatchClock) -> Option<f32> {
    let valid = clock.total_paused_ticks.is_some()
        && clock.now.is_some_and(f32::is_finite)
        && clock.game_start_time.is_some_and(f32::is_finite)
        && clock.tick_rate.is_finite()
        && clock.tick_rate > 0.0;
    valid
        .then(|| clock.playing_seconds())
        .flatten()
        .filter(|seconds| seconds.is_finite())
}

fn local_hero_name(s: &LiveSnapshot, heroes: &impl HeroLookup) -> Option<String> {
    let id = s.local_player()?.hero_id.filter(|id| id.0 > 0)?;
    heroes.localised_name(id).map(str::to_owned)
}

fn player(row: &PlayerRow, local: Option<deadlock_reader::Team>) -> PlayerSample {
    let is_local = row.is_local == Some(true) && local.is_some();
    let own = |value: Option<u32>| value.filter(|_| is_local);
    PlayerSample {
        team: side(row.team, local),
        is_local: row.is_local,
        is_spectator: row.is_spectator,
        slot: row.slot,
        hero_id: row.hero_id.map(|id| id.0),
        level: row.level,
        souls: row.net_worth,
        kills: row.kills,
        deaths: row.deaths,
        assists: row.assists,
        last_hits: own(row.last_hits),
        denies: own(row.denies),
        hero_damage: own(row.hero_damage),
        objective_damage: own(row.objective_damage),
        healing: own(row.healing),
        ability_points: own(row.ability_points),
        creep_souls: own(row.creep_souls),
        secured_souls: own(row.secured_souls),
        denied_souls: own(row.denied_souls),
        neutral_souls: own(row.neutral_souls),
        farm_baseline: own(row.farm_baseline),
        kill_streak: own(row.kill_streak),
        alive: row.is_alive,
        health: row.health.filter(|_| is_local),
        max_health: row.max_health.filter(|_| is_local),
        items: row.items.clone().filter(|_| is_local),
        ability_upgrades: row
            .ability_upgrades
            .as_ref()
            .filter(|_| is_local)
            .map(|upgrades| {
                upgrades
                    .iter()
                    .map(|a| AbilityUpgrade {
                        item_id: a.item_id,
                        unlocked: a.unlocked,
                        points: a.points,
                    })
                    .collect()
            }),
    }
}

fn team(stats: &snapshot::TeamStats, local: Option<deadlock_reader::Team>) -> Option<TeamSample> {
    let side = side(Some(stats.team), local)?;
    let own = |value: u32| (side == Team::Own).then_some(value);
    Some(TeamSample {
        team: side,
        complete: stats.complete,
        ability_points: own(stats.ability_points),
        last_hits: own(stats.last_hits),
        denies: own(stats.denies),
        hero_damage: own(stats.hero_damage),
        objective_damage: own(stats.objective_damage),
        healing: own(stats.healing),
        rejuvenators: stats.rejuvenators,
        structures_alive: stats.structures_known.then_some(stats.structures_alive),
    })
}

fn structure(o: &Objective, local: Option<deadlock_reader::Team>) -> Option<StructureSample> {
    let kind = match o.kind {
        ObjectiveKind::Guardian => StructureKind::Guardian,
        ObjectiveKind::Walker => StructureKind::Walker,
        ObjectiveKind::BaseGuardian => StructureKind::BaseGuardian,
        ObjectiveKind::Patron => StructureKind::Patron,
        ObjectiveKind::Shrine => StructureKind::Shrine,
        ObjectiveKind::Midboss => StructureKind::Midboss,
        ObjectiveKind::LaneTrooper
        | ObjectiveKind::NeutralCreep
        | ObjectiveKind::SinnersSacrifice => return None,
    };
    Some(StructureSample {
        team: side(o.team, local),
        kind,
        lane: o.lane,
        state: match o.state {
            snapshot::StructureState::Standing => StructureState::Standing,
            snapshot::StructureState::Destroyed => StructureState::Destroyed,
            snapshot::StructureState::Unknown => StructureState::Unknown,
        },
    })
}

fn observed(t: &timers::ObjectiveTimer) -> ObjectiveTimer {
    ObjectiveTimer {
        next_spawn_in: None,
        source: TimerSource::Game,
        ..timer(t)
    }
}

fn contested_rift(
    t: &timers::ObjectiveTimer,
    state: &timers::RiftState,
    now: Option<f32>,
) -> ObjectiveTimer {
    ObjectiveTimer {
        present: now.map(|_| state.contested(now)),
        ..observed(t)
    }
}

fn timer(t: &timers::ObjectiveTimer) -> ObjectiveTimer {
    ObjectiveTimer {
        present: t.present,
        count: t.count,
        next_spawn_in: t.next_spawn_in,
        source: match t.source {
            timers::TimerSource::Game => TimerSource::Game,
            timers::TimerSource::Schedule => TimerSource::Schedule,
            timers::TimerSource::Unknown => TimerSource::Unknown,
        },
    }
}

fn extras(s: &LiveSnapshot, local: Option<deadlock_reader::Team>) -> MatchExtras {
    let Some(team) = local.filter(|_| in_match(s)) else {
        return MatchExtras::default();
    };
    let normal = s.game_mode == Some(deadlock_reader::GameMode::Normal);
    let hp = &s.timers.midboss_state;
    let midboss_health = nonnegative(hp.health, 1_000_000)
        .zip(nonnegative(hp.max_health, 1_000_000))
        .filter(|&(health, max)| normal && max > 0 && health <= max);
    let rift = &s.timers.rift_state;
    let give_up = limits::timer_seconds(rift.seconds_until_give_up(s.clock.now));
    let enable_state = match rift.cash_in_enable_state {
        Some(0) => Some("pending"),
        Some(2) => Some("live"),
        _ => None,
    };
    let (own, enemy) = team_values(team, rift.amber_gold, rift.sapphire_gold);
    let rift_details =
        (normal && (give_up.is_some() || enable_state.is_some())).then(|| RiftDetails {
            scoring_team: give_up.and_then(|_| match side(rift.scoring_team, local) {
                Some(Team::Own) => Some("own"),
                Some(Team::Enemy) => Some("enemy"),
                _ => None,
            }),
            give_up_in_seconds: give_up,
            own_gold: nonnegative(own, limits::SOULS),
            enemy_gold: nonnegative(enemy, limits::SOULS),
            enable_state,
        });
    let street_brawl = s
        .street_brawl
        .as_ref()
        .filter(|_| s.game_mode == Some(deadlock_reader::GameMode::StreetBrawl))
        .map(|state| {
            let (own, enemy) = team_values(team, state.amber_score, state.sapphire_score);
            StreetBrawl {
                round: nonnegative(state.round, 1000),
                own_score: nonnegative(own, 1000),
                enemy_score: nonnegative(enemy, 1000),
                buy_countdown: nonnegative(state.last_buy_countdown, limits::TIMER_SECONDS as u32),
            }
        });
    MatchExtras {
        midboss_health,
        midboss_kills: limits::within(s.midboss_kills, 1000).filter(|_| normal),
        rift: rift_details,
        local_player: local_row(s).map(|row| local_player(row, s.clock.now)),
        lobby_avg_rank: normal.then(|| lobby_rank(s)).flatten(),
        street_brawl,
        ..MatchExtras::default()
    }
}

fn team_values<T>(team: deadlock_reader::Team, amber: T, sapphire: T) -> (T, T) {
    if team == deadlock_reader::Team::AMBER {
        (amber, sapphire)
    } else {
        (sapphire, amber)
    }
}

fn nonnegative(value: Option<i32>, max: u32) -> Option<u32> {
    limits::within(value.and_then(|n| u32::try_from(n).ok()), max)
}

fn remaining(end: Option<f32>, now: Option<f32>) -> Option<u32> {
    let seconds = end? - now?;
    limits::timer_seconds(seconds.is_finite().then(|| seconds.max(0.0)))
}

fn local_player(row: &PlayerRow, now: Option<f32>) -> LocalPlayer {
    let ultimate = row.ultimate_trained.map(|trained| {
        let cooldown = trained
            .then(|| remaining(row.ultimate_cooldown_end, now))
            .flatten();
        Ultimate {
            trained,
            ready: if trained {
                cooldown.map(|seconds| seconds == 0)
            } else {
                Some(false)
            },
            cooldown_in_seconds: cooldown,
        }
    });
    let bonus_counters = row
        .bonus_counters
        .as_ref()
        .filter(|c| c.pairing_holds() && c.abilities.len() <= 64 && c.modifiers.len() <= 64)
        .map(|c| BonusCounters {
            abilities: c
                .ability_counters()
                .map(|(id, value)| BonusCounter { id, value })
                .collect(),
            modifiers: c
                .modifier_counters()
                .map(|(id, value)| BonusCounter { id, value })
                .collect(),
        });
    LocalPlayer {
        respawn_in_seconds: remaining(row.respawn_time, now)
            .filter(|_| row.is_alive == Some(false)),
        ultimate,
        has_rejuvenator: row.has_rejuvenator,
        has_rebirth: row.has_rebirth,
        bonus_counters,
        ..LocalPlayer::default()
    }
}

fn lobby_rank(s: &LiveSnapshot) -> Option<u32> {
    let mut sum = 0;
    let mut count = 0;
    for row in s.players.iter().filter(|row| row.is_playing()) {
        let packed = row.packed_rank?;
        let (tier, subrank) = (packed / 10, packed % 10);
        if row.is_bot || !(1..=11).contains(&tier) || !(1..=6).contains(&subrank) {
            return None;
        }
        sum += (tier - 1) * 6 + (subrank - 1);
        count += 1;
    }
    if count == 0 || s.expected_player_count != Some(count) {
        return None;
    }
    let average = (sum + count / 2) / count;
    Some((average / 6 + 1) * 10 + average % 6 + 1)
}

fn read_visible_modifiers(
    reader: &deadlock_reader::Reader,
    s: &LiveSnapshot,
    game: &mut GameSnapshot,
) {
    if game.game_mode != Some(GameMode::Normal) {
        return;
    }
    let local = local_team(s);
    for row in s.players.iter().filter(|row| row.is_playing()) {
        let Some(modifiers) = row
            .pawn
            .and_then(|pawn| snapshot::read_modifiers(reader, pawn))
        else {
            continue;
        };
        if row.is_local == Some(true) {
            if let Some(player) = &mut game.extras.local_player {
                player.active_bridge_buffs =
                    s.clock.now.map(|now| active_bridge_buffs(&modifiers, now));
            }
        }
        if game.extras.urn_carry.is_none() {
            game.extras.urn_carry = modifiers
                .iter()
                .filter(|m| m.disabled != Some(true))
                .filter_map(|modifier| snapshot::read_urn_carry(reader, modifier))
                .find_map(|carry| visible_urn_carry(carry, row.team == local));
        }
    }
    if game.extras.urn_carry.is_some() {
        if let Some(urn) = &mut game.timers.urn {
            urn.present = Some(true);
        }
    }
}

fn visible_urn_carry(carry: snapshot::UrnCarry, friendly: bool) -> Option<UrnCarry> {
    (friendly || carry.revealed == Some(true)).then(|| UrnCarry {
        gold_value: nonnegative(carry.gold_value, limits::SOULS),
        revealed: carry.revealed,
    })
}

fn active_bridge_buffs(modifiers: &[snapshot::Modifier], now: f32) -> Vec<ActiveBridgeBuff> {
    [
        ("CCitadel_Modifier_PowerUp_Casting", "spirit"),
        ("CCitadel_Modifier_PowerUp_Gun", "gun"),
        ("CCitadel_Modifier_PowerUp_Movement", "movement"),
        ("CCitadel_Modifier_PowerUp_Survival", "survival"),
    ]
    .into_iter()
    .filter_map(|(class, kind)| {
        let remaining_seconds = modifiers
            .iter()
            .filter(|m| m.class.as_deref() == Some(class) && m.disabled == Some(false))
            .filter_map(|m| {
                let left = m.expires_at()? - now;
                limits::timer_seconds(Some(left)).filter(|seconds| *seconds > 0)
            })
            .max()?;
        Some(ActiveBridgeBuff {
            kind,
            remaining_seconds,
        })
    })
    .collect()
}

const DEFAULT_REJUV_BUFF_DURATION: u32 = 180;
const MAX_EDGE_GAP_SECONDS: u32 = 3;
const URN_FIRST_SPAWN_SECONDS: u32 = 600;
const URN_RESPAWN_SECONDS: u32 = 300;

#[derive(Default)]
struct Estimates {
    match_id: Option<u64>,
    clock: u32,
    urn_present: Option<bool>,
    urn_spawn: Option<u32>,
    rejuv_active: Option<bool>,
    rejuv_since: Option<u32>,
}

impl Estimates {
    fn observe(&mut self, game: &mut GameSnapshot) {
        let Some((id, now)) = game
            .match_token
            .zip(limits::clock_seconds(game.playing_seconds))
            .filter(|_| {
                game.context == MatchContext::LivePlaying
                    && game.eligibility == Eligibility::Eligible
            })
        else {
            *self = Self::default();
            return;
        };
        let consecutive = self.match_id == Some(id)
            && now
                .checked_sub(self.clock)
                .is_some_and(|gap| gap <= MAX_EDGE_GAP_SECONDS);
        if self.match_id != Some(id) || now < self.clock {
            *self = Self {
                match_id: Some(id),
                urn_spawn: (now < URN_FIRST_SPAWN_SECONDS).then_some(URN_FIRST_SPAWN_SECONDS),
                ..Self::default()
            };
        }
        self.clock = now;
        if game.game_mode == Some(GameMode::Normal) {
            self.urn(game.timers.urn.as_mut(), now, consecutive);
        }
        let Some(player) = &mut game.extras.local_player else {
            self.rejuv_active = None;
            self.rejuv_since = None;
            return;
        };
        if player.has_rejuvenator != Some(true) {
            self.rejuv_since = None;
        } else if consecutive && self.rejuv_active == Some(false) {
            self.rejuv_since = Some(now);
        }
        self.rejuv_active = player.has_rejuvenator;
        player.rejuvenator_remaining_seconds = self.rejuv_since.and_then(|since| {
            let seconds = DEFAULT_REJUV_BUFF_DURATION.checked_sub(now - since)?;
            (seconds > 0).then_some(DerivedTimer {
                source: "derived",
                seconds,
            })
        });
    }

    fn urn(&mut self, urn: Option<&mut ObjectiveTimer>, now: u32, consecutive: bool) {
        let present = urn.as_ref().and_then(|row| row.present);
        match (self.urn_present, present) {
            (_, Some(true)) => self.urn_spawn = None,
            (Some(true), Some(false)) if consecutive => {
                self.urn_spawn = Some(now + URN_RESPAWN_SECONDS)
            }
            _ => {}
        }
        self.urn_present = present;
        if let Some((urn, seconds)) =
            urn.zip(self.urn_spawn.and_then(|spawn| spawn.checked_sub(now)))
        {
            if present == Some(false) {
                urn.source = TimerSource::Schedule;
                urn.next_spawn_in = Some(seconds as f32);
            }
        }
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    #[test]
    fn objective_estimates_follow_observed_edges_and_reset_between_matches() {
        let mut estimates = Estimates::default();
        for (match_id, clock, present, rejuv, expected_urn, expected_rejuv) in [
            (8, 540, false, true, Some(60.0), None),
            (8, 600, true, false, None, None),
            (8, 601, false, true, Some(300.0), Some(180)),
            (8, 661, false, true, Some(240.0), Some(120)),
            (8, 781, false, true, Some(120.0), None),
            (8, 901, true, false, None, None),
            (8, 961, false, true, None, None),
            (8, 962, false, true, None, None),
            (9, 20, false, true, Some(580.0), None),
        ] {
            let mut game = GameSnapshot {
                match_token: Some(match_id),
                context: MatchContext::LivePlaying,
                eligibility: Eligibility::Eligible,
                playing_seconds: Some(clock as f32),
                game_mode: Some(GameMode::Normal),
                timers: ObjectiveTimers {
                    urn: Some(ObjectiveTimer {
                        present: Some(present),
                        source: TimerSource::Game,
                        ..Default::default()
                    }),
                    ..Default::default()
                },
                extras: MatchExtras {
                    local_player: Some(LocalPlayer {
                        has_rejuvenator: Some(rejuv),
                        ..Default::default()
                    }),
                    ..Default::default()
                },
                ..Default::default()
            };
            estimates.observe(&mut game);
            let urn = game.timers.urn.unwrap();
            assert_eq!(urn.next_spawn_in, expected_urn);
            assert_eq!(urn.source == TimerSource::Schedule, expected_urn.is_some());
            assert_eq!(
                game.extras
                    .local_player
                    .unwrap()
                    .rejuvenator_remaining_seconds
                    .map(|timer| timer.seconds),
                expected_rejuv
            );
        }
    }

    #[test]
    fn bridge_buff_uses_a_timed_local_powerup_class() {
        let buff = snapshot::Modifier {
            class: Some("CCitadel_Modifier_PowerUp_Movement".into()),
            creation_time: Some(5.0),
            duration: Some(160.0),
            disabled: Some(false),
            ..Default::default()
        };
        assert_eq!(
            active_bridge_buffs(std::slice::from_ref(&buff), 65.0),
            vec![ActiveBridgeBuff {
                kind: "movement",
                remaining_seconds: 100
            }]
        );
        assert!(active_bridge_buffs(&[buff], 165.0).is_empty());
    }

    use deadlock_reader::{GameState, HeroId, Team as Side};

    pub(crate) struct Names;

    impl HeroLookup for Names {
        fn localised_name(&self, id: HeroId) -> Option<&str> {
            (id.0 == 1).then_some("Infernus")
        }
    }

    pub(crate) const STEAM_ID: u64 = 76_561_198_123_456_789;
    pub(crate) const PLAYER_NAME: &str = "Geheimer Spielername";

    fn row(team: u32, hero: u32, local: bool) -> PlayerRow {
        PlayerRow {
            team: Some(Side(team)),
            hero_id: Some(HeroId(hero)),
            is_local: Some(local),
            steam_id: Some(STEAM_ID),
            name: Some(PLAYER_NAME.into()),
            level: Some(9),
            net_worth: Some(12_000),
            kills: Some(3),
            deaths: Some(1),
            assists: Some(4),
            last_hits: Some(80),
            denies: Some(7),
            hero_damage: Some(9_000),
            objective_damage: Some(2_000),
            healing: Some(500),
            ability_points: Some(6),
            creep_souls: Some(4_000),
            secured_souls: Some(3_000),
            denied_souls: Some(200),
            neutral_souls: Some(900),
            farm_baseline: Some(5_000),
            kill_streak: Some(2),
            is_alive: Some(true),
            health: Some(700),
            max_health: Some(1_000),
            items: Some(vec![11, 12]),
            ability_upgrades: Some(vec![deadlock_reader::snapshot::AbilityUpgrade {
                item_id: 21,
                raw: 0,
                unlocked: true,
                points: 2,
            }]),
            ..Default::default()
        }
    }

    fn stats(team: u32) -> snapshot::TeamStats {
        snapshot::TeamStats {
            team: Side(team),
            players: 1,
            complete: true,
            ability_points: 6,
            last_hits: 80,
            denies: 7,
            hero_damage: 9_000,
            objective_damage: 2_000,
            healing: 500,
            rejuvenators: Some(1),
            structures_alive: 10,
            structures_known: true,
            ..Default::default()
        }
    }

    pub(crate) fn live(local_team: u32) -> LiveSnapshot {
        let enemy_team = 5 - local_team;
        LiveSnapshot {
            match_id: Some(4_242),
            game_state: Some(GameState::GameInProgress),
            game_mode: Some(deadlock_reader::GameMode::Normal),
            context: Context::Match,
            perspective: Perspective::Playing,
            clock: MatchClock {
                game_start_time: Some(100.0),
                now: Some(400.0),
                total_paused_ticks: Some(0),
                ..Default::default()
            },
            dont_upload_stats: Some(false),
            expected_player_count: Some(2),
            paused: Some(false),
            players: vec![row(local_team, 1, true), row(enemy_team, 2, false)],
            teams: vec![stats(local_team), stats(enemy_team)],
            ..Default::default()
        }
    }

    fn mapped(s: &LiveSnapshot) -> GameSnapshot {
        map(Some(s), &Names)
            .expect("mapping succeeds")
            .expect("sample present")
    }

    #[test]
    fn reader_maps_normal_match_extensions_to_valid_wire_data() {
        let local = Side::SAPPHIRE;
        let mut s = live(local.0);
        s.players[0].packed_rank = Some(16);
        s.players[1].packed_rank = Some(21);
        s.players[0].is_alive = Some(false);
        s.players[0].respawn_time = Some(417.1);
        s.players[0].ultimate_trained = Some(true);
        s.players[0].ultimate_cooldown_end = Some(430.0);
        s.midboss_kills = Some(2);
        s.timers.midboss = Some(timers::ObjectiveTimer {
            present: Some(true),
            count: Some(1),
            next_spawn_in: None,
            source: timers::TimerSource::Game,
        });
        s.timers.midboss_state = timers::MidbossState {
            health: Some(4500),
            max_health: Some(8000),
        };
        s.timers.rift = s.timers.midboss.clone();
        s.timers.rift_state = timers::RiftState {
            scoring_team: Some(Side::AMBER),
            give_up_at: Some(460.0),
            amber_gold: Some(4200),
            sapphire_gold: Some(1700),
            cash_in_enable_state: Some(2),
            ..Default::default()
        };

        let game = mapped(&s);
        let observation = crate::telemetry::observation(&game).expect("eligible observation");
        let packet = crate::telemetry::Payload::new(uuid::Uuid::new_v4(), 1, 1, observation);
        let bytes = serde_json::to_vec(&packet).unwrap();
        assert_eq!(crate::model_wire_tests::contract::body_status(&bytes), 204);
        let wire: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(wire["midboss"]["health"], 4500);
        assert_eq!(wire["midboss"]["midboss_kills"], 2);
        assert_eq!(wire["lobby_avg_rank"], 21);
        assert_eq!(wire["local_player"]["respawn_in_seconds"], 18);
        assert_eq!(
            wire["local_player"]["ultimate"],
            serde_json::json!({
                "trained":true, "ready":false, "cooldown_in_seconds":30
            })
        );
        assert_eq!(
            wire["details"]["objectives"]["rift"]["contest"],
            serde_json::json!({
                "scoring_team":"enemy", "give_up_in_seconds":60,
                "own_gold":1700, "enemy_gold":4200, "enable_state":"live"
            })
        );

        s.players[0].is_alive = Some(true);
        s.players[0].ultimate_cooldown_end = Some(400.0);
        s.players[1].is_bot = true;
        let game = mapped(&s);
        let player = game.extras.local_player.unwrap();
        assert!(game.extras.lobby_avg_rank.is_none());
        assert_eq!(player.respawn_in_seconds, None);
        assert_eq!(player.ultimate.unwrap().ready, Some(true));

        s.game_mode = Some(deadlock_reader::GameMode::StreetBrawl);
        s.street_brawl = Some(snapshot::StreetBrawl {
            round: Some(3),
            amber_score: Some(2),
            sapphire_score: Some(1),
            last_buy_countdown: Some(8),
            ..Default::default()
        });
        let game = mapped(&s);
        assert!(game.extras.midboss_health.is_none());
        assert_eq!(
            game.extras.street_brawl,
            Some(StreetBrawl {
                round: Some(3),
                own_score: Some(1),
                enemy_score: Some(2),
                buy_countdown: Some(8),
            })
        );
    }

    #[test]
    fn only_friendly_or_revealed_urn_carries_are_sent() {
        for revealed in [None, Some(false), Some(true)] {
            let carry = snapshot::UrnCarry {
                gold_value: Some(3200),
                revealed,
            };
            let friendly = visible_urn_carry(carry, true).unwrap();
            assert_eq!(friendly.gold_value, Some(3200));
            assert_eq!(friendly.revealed, revealed);
            assert_eq!(
                visible_urn_carry(carry, false),
                (revealed == Some(true)).then_some(friendly)
            );
        }
    }

    #[test]
    fn rows_outside_the_playing_teams_are_not_players() {
        let mut s = live(3);
        s.players.push(row(0, 3, false));
        s.players.push(row(4, 4, false));
        let mut spectator = row(1, 5, false);
        spectator.is_spectator = true;
        s.players.push(spectator);
        let g = mapped(&s);
        assert_eq!(g.players.len(), 3);
        assert!(g.players[2].is_spectator);
    }

    #[test]
    fn enemy_rows_keep_only_scoreboard_values() {
        let g = mapped(&live(3));
        let enemy = &g.players[1];
        assert_eq!(enemy.team, Some(Team::Enemy));
        assert_eq!(
            (enemy.hero_id, enemy.level, enemy.souls, enemy.kills),
            (Some(2), Some(9), Some(12_000), Some(3))
        );
        assert_eq!(enemy.alive, Some(true));
        for hidden in [
            enemy.last_hits,
            enemy.denies,
            enemy.hero_damage,
            enemy.objective_damage,
            enemy.healing,
            enemy.ability_points,
            enemy.creep_souls,
            enemy.secured_souls,
            enemy.denied_souls,
            enemy.neutral_souls,
            enemy.farm_baseline,
            enemy.kill_streak,
        ] {
            assert_eq!(hidden, None);
        }
        assert_eq!((enemy.health, enemy.max_health), (None, None));
        assert_eq!(enemy.items, None);
        assert_eq!(enemy.ability_upgrades, None);
        let own = &g.players[0];
        assert_eq!(own.team, Some(Team::Own));
        assert_eq!((own.health, own.last_hits), (Some(700), Some(80)));
        assert_eq!(own.items, Some(vec![11, 12]));
        let enemy_team = g.teams.iter().find(|t| t.team == Team::Enemy).unwrap();
        assert_eq!(enemy_team.ability_points, None);
        assert_eq!(enemy_team.healing, None);
        let own_team = g.teams.iter().find(|t| t.team == Team::Own).unwrap();
        assert_eq!(own_team.ability_points, Some(6));
    }

    #[test]
    fn sides_are_relative_to_the_local_player_on_either_team() {
        for local in [Side::AMBER.0, Side::SAPPHIRE.0] {
            let g = mapped(&live(local));
            assert_eq!(g.players[0].team, Some(Team::Own));
            assert_eq!(g.players[1].team, Some(Team::Enemy));
        }
    }

    #[test]
    fn without_one_playing_local_row_no_side_and_no_private_value_is_kept() {
        let mut s = live(3);
        s.players[1].is_local = Some(true);
        let g = mapped(&s);
        assert!(g
            .players
            .iter()
            .all(|p| p.team.is_none() && p.health.is_none()));
        assert!(g.teams.is_empty());
        let mut s = live(3);
        s.players[0].is_spectator = true;
        assert!(mapped(&s).players.iter().all(|p| p.items.is_none()));
    }

    #[test]
    fn schema_drift_is_reported_as_an_outdated_reader() {
        let mut s = live(3);
        s.drift = vec![deadlock_reader::Drift::StaleOffset {
            class: "C_CitadelPlayerPawn".into(),
            field: "m_iHealth".into(),
        }];
        assert_eq!(map(Some(&s), &Names), Err(SourceError::Incompatible));
        assert_eq!(map(None, &Names), Ok(None));
    }

    #[test]
    fn unreadable_pause_stays_unknown_and_its_drift_blocks_the_sample() {
        let mut s = live(3);
        s.paused = s.pause.paused();
        assert_eq!(mapped(&s).paused, None);
        s.drift = vec![deadlock_reader::Drift::MissingField {
            class: "C_CitadelGameRules".into(),
            field: "m_bGamePaused".into(),
        }];
        assert_eq!(map(Some(&s), &Names), Err(SourceError::Incompatible));
        let mut s = live(3);
        s.pause.pause_start_tick = Some(7);
        s.paused = s.pause.paused();
        assert_eq!(mapped(&s).paused, Some(true));
    }

    #[test]
    fn eligibility_follows_the_game_flag_and_unknown_stays_unknown() {
        for (flag, expected) in [
            (Some(false), Eligibility::Eligible),
            (Some(true), Eligibility::Excluded),
            (None, Eligibility::Unknown),
        ] {
            let mut s = live(3);
            s.dont_upload_stats = flag;
            assert_eq!(mapped(&s).eligibility, expected);
        }
    }

    #[test]
    fn hideout_and_spectating_are_not_live_matches() {
        let mut s = live(3);
        s.context = Context::Hideout;
        assert_eq!(mapped(&s).context, MatchContext::Other);
        let mut s = live(3);
        s.perspective = Perspective::Spectating;
        assert_eq!(mapped(&s).context, MatchContext::Other);
        assert_eq!(mapped(&live(3)).context, MatchContext::LivePlaying);
    }

    #[test]
    fn hero_name_comes_only_from_the_localised_catalog() {
        assert_eq!(
            mapped(&live(3)).local_hero_name.as_deref(),
            Some("Infernus")
        );
        let mut s = live(3);
        s.players[0].hero_id = Some(HeroId(99));
        assert_eq!(mapped(&s).local_hero_name, None);
        let catalog = HeroCatalog::from_json(HEROES).unwrap();
        assert!(catalog.localised_name(HeroId(0)).is_none());
    }

    /// A reader that keeps failing to read is reported as such, not as a closed game,
    /// and the shown status gets there through the announcer's patience.
    #[test]
    fn a_reader_that_keeps_failing_is_shown_as_read_failed() {
        let mut source = ReaderSource::open().expect("the catalog loads");
        let _ = source.poll();
        let mut announcer = crate::Announcer::new();
        let mut shown = None;
        for _ in 0..deadlock_reader::supervise::DETACH_AFTER_FAILURES {
            let error = source.read_failed();
            shown = announcer.observe(crate::source_status(error)).or(shown);
        }
        while shown.is_none() {
            let error = source.poll().expect_err("no reader is attached");
            assert_eq!(error, SourceError::ReadFailed);
            shown = announcer.observe(crate::source_status(error));
        }
        assert_eq!(*announcer.shown(), crate::Status::ReadFailed);
    }

    #[test]
    fn clock_diagnostic_names_the_missing_source_field_without_estimation() {
        let mut s = live(3);
        s.clock.total_paused_ticks = None;
        let (state, detail) = clock_diagnostic(&s.clock);
        assert!(state.contains("m_nTotalPausedTicks=empty"));
        assert!(detail.contains("total_paused_ticks=None"));
        assert_eq!(mapped(&s).playing_seconds, None);
        s.clock.tick_rate = 0.0;
        let (state, _) = clock_diagnostic(&s.clock);
        assert!(state.contains("tick_rate=out_of_range"));
    }

    #[test]
    fn rift_presence_follows_the_contest_and_urn_presence_is_game_observed() {
        let seen = timers::ObjectiveTimer {
            present: Some(true),
            count: Some(1),
            next_spawn_in: None,
            source: timers::TimerSource::Unknown,
        };
        let mut s = live(3);
        s.timers.urn = Some(seen.clone());
        s.timers.rift = Some(seen);
        s.timers.rift_state = timers::RiftState {
            give_up_at: Some(450.0),
            scoring_team: Some(Side::AMBER),
            ..Default::default()
        };
        let running = mapped(&s).timers;
        let urn = running.urn.expect("urn row");
        assert_eq!((urn.present, urn.source), (Some(true), TimerSource::Game));
        let rift = running.rift.expect("rift row");
        assert_eq!((rift.present, rift.source), (Some(true), TimerSource::Game));
        s.timers.rift_state.give_up_at = Some(f32::MAX);
        let idle = mapped(&s).timers.rift.expect("rift row");
        assert_eq!(
            (idle.present, idle.source),
            (Some(false), TimerSource::Game)
        );
    }

    #[test]
    fn broken_clock_yields_no_game_seconds() {
        assert_eq!(mapped(&live(3)).playing_seconds, Some(300.0));
        let mut s = live(3);
        s.clock.tick_rate = 0.0;
        assert_eq!(mapped(&s).playing_seconds, None);
        let mut s = live(3);
        s.clock.now = Some(f32::NAN);
        assert_eq!(mapped(&s).playing_seconds, None);
        let mut s = live(3);
        s.clock.total_paused_ticks = None;
        assert_eq!(mapped(&s).playing_seconds, None);
    }
}
