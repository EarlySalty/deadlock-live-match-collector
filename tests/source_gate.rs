#[cfg(not(windows))]
use std::process::{Command, Stdio};

#[cfg(not(windows))]
#[test]
fn binary_opens_the_reader_then_refuses_a_missing_key_without_starting() {
    let output = Command::new(env!("CARGO_BIN_EXE_live-match-collector"))
        .stdin(Stdio::null())
        .output()
        .expect("start built collector");
    assert_eq!(output.status.code(), Some(1));
    assert!(output.stdout.is_empty());
    let stderr = String::from_utf8(output.stderr).unwrap();
    let refusal = if cfg!(feature = "internal-test") {
        "test-ca.pem neben der EXE erforderlich"
    } else {
        "Verbindungsschlüssel konnte nicht gelesen werden"
    };
    assert!(stderr.contains(refusal));
    assert!(!stderr.contains("nicht direkt aus dem Spielprozess"));
    assert!(!stderr.contains("verändert"));
    assert!(!stderr.contains("Beenden mit Strg+C"));
}

#[cfg(not(windows))]
#[test]
fn binary_rejects_arguments_before_source_or_key_input() {
    let output = Command::new(env!("CARGO_BIN_EXE_live-match-collector"))
        .arg("--help")
        .stdin(Stdio::null())
        .output()
        .expect("start built collector");
    assert_eq!(output.status.code(), Some(2));
    assert!(output.stdout.is_empty());
    let stderr = String::from_utf8(output.stderr).unwrap();
    assert!(stderr.contains("keine Befehlszeilenargumente"));
    assert!(!stderr.contains("Verbindungsschlüssel"));
}

#[test]
fn reader_source_opens_and_never_yields_data_without_an_attached_game() {
    use live_match_collector::{
        game_source::{GameSource, SourceError},
        reader_source::ReaderSource,
    };
    let mut source = ReaderSource::open().expect("bundled hero catalog parses");
    assert!(matches!(
        source.poll(),
        Err(SourceError::NotRunning | SourceError::AttachFailed)
    ));
}

#[test]
fn production_rejects_synthetic_and_unknown_provenance() {
    use live_match_collector::{
        game_model::{
            Eligibility, GameMode, GameSnapshot, MatchContext, PlayerSample, Provenance, Team,
        },
        telemetry,
    };
    let mut snapshot = GameSnapshot {
        match_token: Some(1),
        context: MatchContext::LivePlaying,
        eligibility: Eligibility::Eligible,
        provenance: Provenance::Synthetic,
        expected_player_count: Some(2),
        game_mode: Some(GameMode::Normal),
        playing_seconds: Some(42.0),
        local_hero_name: Some("Infernus".into()),
        players: vec![
            PlayerSample {
                team: Some(Team::Own),
                is_local: Some(true),
                hero_id: Some(1),
                ..Default::default()
            },
            PlayerSample {
                team: Some(Team::Enemy),
                hero_id: Some(2),
                ..Default::default()
            },
        ],
        ..Default::default()
    };
    assert!(telemetry::observation(&snapshot).is_none());
    snapshot.provenance = Provenance::Unknown;
    assert!(telemetry::observation(&snapshot).is_none());
}
