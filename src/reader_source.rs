use crate::game_model::{
    AbilityUpgrade, Eligibility, GameMode, GameSnapshot, MatchContext, ObjectiveTimer,
    ObjectiveTimers, PlayerSample, Provenance, StructureKind, StructureSample, StructureState,
    Team, TeamSample, TimerSource,
};
use crate::game_source::{GameSource, SourceError};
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
                match map(sample.as_ref(), &self.heroes) {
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
    let mut locals = s.players.iter().filter(|row| row.is_local == Some(true));
    let local = locals.next()?;
    if locals.next().is_some() || local.is_spectator {
        return None;
    }
    local.team.filter(deadlock_reader::Team::is_playing)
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
        present: Some(state.contested(now)),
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

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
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
