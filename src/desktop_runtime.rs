use super::*;
use std::time::Instant;
use zeroize::Zeroizing;

pub(crate) const IDLE: Duration = Duration::from_secs(2);
const ATTACHING: &str = "Deadlock läuft. Der Collector verbindet sich mit dem Spiel.";
/// Pause before the game source is opened again after an attach attempt failed.
const SOURCE_RETRY: Duration = Duration::from_secs(5);
/// Pause after the HTTPS client could not be set up.
const SETUP_RETRY: Duration = SOURCE_RETRY.saturating_mul(2);
/// Interval of the backend connection probe.
#[cfg(windows)]
const PROBE_INTERVAL: Duration = SOURCE_RETRY.saturating_mul(3);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Phase {
    CheckFailed,
    Closed,
    NoKey,
    Attaching,
    AttachFailed,
    ReadFailed,
    Outdated,
    Attached,
    Excluded,
    Incomplete,
    UnknownHero,
    InMatch,
    Uploading,
    BackendError,
    MatchOver,
    Stopped,
}

impl Phase {
    fn of(status: &Status) -> Self {
        match status {
            Status::Waiting => Phase::Attached,
            Status::GameClosed => Phase::Attaching,
            Status::AttachFailed => Phase::AttachFailed,
            Status::ReadFailed => Phase::ReadFailed,
            Status::Outdated => Phase::Outdated,
            Status::Excluded => Phase::Excluded,
            Status::UnknownHero(_) => Phase::UnknownHero,
            Status::Untrusted
            | Status::Unreadable(_)
            | Status::InvalidBody
            | Status::BodyTooLarge => Phase::Incomplete,
            Status::EpochExpired | Status::OldMatch => Phase::MatchOver,
            Status::CounterExhausted => Phase::Stopped,
            Status::Sending => Phase::Uploading,
            Status::Rejected(_) | Status::Unreachable => Phase::BackendError,
        }
    }

    #[cfg(windows)]
    pub(crate) fn label(self) -> &'static str {
        match self {
            Phase::CheckFailed => "Spielstatus nicht verfügbar",
            Phase::Closed => "Wartet auf Deadlock",
            Phase::NoKey => "Deadlock läuft · Schlüssel fehlt",
            Phase::Attaching => "Deadlock läuft · Spiel wird verbunden …",
            Phase::AttachFailed => "Spiel nicht lesbar · Rechte oder Update prüfen",
            Phase::ReadFailed => "Spieldaten gerade nicht lesbar",
            Phase::Outdated => "Spielversion nicht unterstützt · Update prüfen",
            Phase::Attached => "Mit Deadlock verbunden · kein Match",
            Phase::Excluded => "Match ohne Statistik-Upload · nichts gesendet",
            Phase::Incomplete => "Match erkannt · Daten unvollständig",
            Phase::UnknownHero => "Held unbekannt · Collector-Update prüfen",
            Phase::InMatch => "Match läuft · Übertragung startet …",
            Phase::Uploading => "Live-Daten werden übertragen",
            Phase::BackendError => "Match läuft · Server-Fehler",
            Phase::MatchOver => "Match beendet · wartet auf das nächste",
            Phase::Stopped => "Übertragung gestoppt",
        }
    }

    #[cfg(windows)]
    pub(crate) fn connection_state(self) -> &'static str {
        match self {
            Phase::Closed => "waiting_for_game",
            Phase::CheckFailed
            | Phase::NoKey
            | Phase::Attaching
            | Phase::AttachFailed
            | Phase::ReadFailed
            | Phase::Outdated => "waiting_for_source",
            Phase::Attached
            | Phase::Excluded
            | Phase::Incomplete
            | Phase::UnknownHero
            | Phase::InMatch
            | Phase::Uploading
            | Phase::BackendError
            | Phase::MatchOver
            | Phase::Stopped => "running",
        }
    }
}

pub(crate) struct Runtime {
    pid: Option<u32>,
    source: Option<Box<dyn GameSource>>,
    token: Option<Zeroizing<String>>,
    client: Option<Client>,
    writer: Writer,
    leased: bool,
    session_next: Instant,
    pacing: RetryPacing,
    next: Instant,
    announcer: Announcer,
    status: String,
    phase: Phase,
    fatal: Option<String>,
    #[cfg(all(windows, not(test)))]
    log: crate::diagnostic_log::DiagnosticLog,
}
impl Runtime {
    pub(crate) fn new(token: Option<Zeroizing<String>>) -> Self {
        Self {
            pid: None,
            source: None,
            token,
            client: None,
            writer: Writer::new(),
            leased: false,
            session_next: Instant::now(),
            pacing: RetryPacing::new(),
            next: Instant::now(),
            announcer: Announcer::new(),
            status: "Warte auf Deadlock.".into(),
            phase: Phase::Closed,
            fatal: None,
            #[cfg(all(windows, not(test)))]
            log: crate::diagnostic_log::DiagnosticLog::new(),
        }
    }
    #[cfg(windows)]
    pub(crate) fn phase(&self) -> Phase {
        self.phase
    }
    fn show(&mut self, phase: Phase, status: impl Into<String>) -> &str {
        #[cfg(all(windows, not(test)))]
        self.log.phase(phase);
        self.phase = phase;
        self.status = status.into();
        &self.status
    }
    fn announce(&mut self, status: Status) -> &str {
        self.announcer.observe(status);
        let (phase, message) = match self.announcer.settled() {
            Some(shown) => (Phase::of(shown), shown.message()),
            None => (Phase::Attaching, ATTACHING.to_owned()),
        };
        self.show(phase, message)
    }
    pub(crate) fn set_token(&mut self, token: Option<Zeroizing<String>>) {
        if self.token.as_deref() == token.as_deref() {
            return;
        }
        self.token = token;
        self.status = "Spielstatus wird neu geprüft.".into();
        self.announcer = Announcer::new();
        self.client = None;
        self.source = None;
        self.writer = Writer::new();
        self.leased = false;
        self.session_next = Instant::now();
        self.pacing = RetryPacing::new();
        self.fatal = None;
        self.next = Instant::now();
    }
    pub(crate) fn poll_delay(&self, now: Instant) -> Duration {
        if self.pid.is_some() && self.token.is_some() && self.fatal.is_none() {
            IDLE.min(self.next.saturating_duration_since(now))
        } else {
            IDLE
        }
    }

    pub(crate) fn tick(
        &mut self,
        pid: Result<Option<u32>, ()>,
        now: Instant,
        open: impl FnOnce() -> Result<Box<dyn GameSource>, SourceError>,
    ) -> &str {
        self.tick_with_session(pid, now, open, acquire_live, send_live)
    }
    fn tick_with_session(
        &mut self,
        pid: Result<Option<u32>, ()>,
        now: Instant,
        open: impl FnOnce() -> Result<Box<dyn GameSource>, SourceError>,
        acquire: impl FnOnce(&mut Option<Client>, &str) -> Result<SessionReply, SendError>,
        send: impl FnOnce(
            &mut Option<Client>,
            &str,
            &Payload,
        ) -> Result<(Status, Option<Duration>), SendError>,
    ) -> &str {
        let pid = match pid {
            Ok(pid) => pid,
            Err(()) => {
                self.source = None;
                self.client = None;
                self.pid = None;
                self.announcer = Announcer::new();
                return self.show(
                    Phase::CheckFailed,
                    "Deadlock-Prozessprüfung fehlgeschlagen. Keine Übertragung; erneuter Versuch.",
                );
            }
        };
        if pid != self.pid {
            self.source = None;
            self.client = None;
            self.pid = pid;
            self.next = now;
            self.pacing = RetryPacing::new();
            self.announcer = Announcer::new();
        }
        if pid.is_none() {
            #[cfg(all(windows, not(test)))]
            self.log.observation(None);
            return self.show(Phase::Closed, "Wartemodus – Deadlock ist geschlossen.");
        }
        let Some(token) = self.token.clone() else {
            #[cfg(all(windows, not(test)))]
            self.log.observation(None);
            return self.show(
                Phase::NoKey,
                "Deadlock läuft – bitte Verbindungsschlüssel speichern.",
            );
        };
        if let Some(fatal) = self.fatal.clone() {
            return self.show(Phase::Stopped, fatal);
        }
        if now < self.next {
            return &self.status;
        }
        let source = match &mut self.source {
            Some(source) => source,
            empty => match open() {
                Ok(source) => empty.insert(source),
                Err(error) => {
                    self.next = now + SOURCE_RETRY;
                    let status = source_status(error);
                    return self.show(Phase::of(&status), status.message());
                }
            },
        };
        let observed = read(source.as_mut(), &mut self.writer);
        #[cfg(all(windows, not(test)))]
        self.log.observation(observed.as_ref().err());
        if observed.is_ok() {
            self.announcer.confirm_attach();
        }
        let (status, hint) = match observed {
            Ok(_) if !self.leased => {
                if now < self.session_next {
                    self.next = self.session_next;
                    return self.show(
                        Phase::InMatch,
                        "Warte auf sichere Server-Sitzung; kein Upload.",
                    );
                }
                match acquire(&mut self.client, &token) {
                    Ok(SessionReply::Granted(grant)) => {
                        self.writer.id = grant.writer_id;
                        self.writer.sequence = grant.next_sequence - 1;
                        self.writer.epoch = grant.next_match_epoch;
                        self.leased = true;
                        self.pacing = RetryPacing::new();
                        self.next = now.max(Instant::now()) + PERIOD;
                        return self.show(
                            Phase::InMatch,
                            "Server-Sitzung bestätigt; warte auf frische Spielwerte.",
                        );
                    }
                    Ok(SessionReply::Wait(delay)) => {
                        self.session_next = now.max(Instant::now()) + delay;
                        self.next = self.session_next;
                        return self.show(
                            Phase::InMatch,
                            "Server-Sitzung noch nicht verfügbar; erneuter Versuch ohne Schlüsselwechsel.",
                        );
                    }
                    Err(SendError::Setup(reason)) => {
                        self.next = now + SETUP_RETRY;
                        return self.show(Phase::BackendError, reason);
                    }
                    Err(SendError::Fatal(error)) => {
                        self.stop_fatal(error);
                        return &self.status;
                    }
                }
            }
            Ok(observation) => match self.writer.packet(observation) {
                Ok(data) => match send(&mut self.client, &token, &data) {
                    Ok((Status::EpochExpired, hint)) => {
                        self.writer.expire_current();
                        (Status::EpochExpired, hint)
                    }
                    Ok(result) => result,
                    Err(SendError::Setup(reason)) => {
                        self.next = now + SETUP_RETRY;
                        return self.show(Phase::BackendError, reason);
                    }
                    Err(SendError::Fatal(error)) => {
                        self.stop_fatal(error);
                        return &self.status;
                    }
                },
                Err(status) => (status, None),
            },
            Err(status) => (status, None),
        };
        self.next = now + self.pacing.after(&status, hint);
        if status == Status::CounterExhausted {
            self.fatal = Some(status.message());
            self.source = None;
            return self.show(Phase::Stopped, status.message());
        }
        self.announce(status)
    }
    fn stop_fatal(&mut self, error: FatalUpload) {
        let message = match error {
            FatalUpload::KeyRejected => "Verbindungsschlüssel abgelehnt. Bitte neuen Schlüssel unter Tools → Live Collector erstellen und hier speichern.",
            FatalUpload::Conflict => "Server meldet einen Sitzungskonflikt. Bitte unter Tools → Live Collector einen neuen Schlüssel erstellen und hier speichern.",
            FatalUpload::ObsoleteApi => error.message(),
        };
        self.fatal = Some(message.into());
        self.show(Phase::Stopped, message);
        self.source = None;
        self.client = None;
    }

    #[cfg(test)]
    fn tick_with(
        &mut self,
        pid: Result<Option<u32>, ()>,
        now: Instant,
        open: impl FnOnce() -> Result<Box<dyn GameSource>, SourceError>,
        send: impl FnOnce(
            &mut Option<Client>,
            &str,
            &Payload,
        ) -> Result<(Status, Option<Duration>), SendError>,
    ) -> &str {
        self.tick_with_session(pid, now, open, |_, _| panic!("unexpected session"), send)
    }
}

#[derive(serde::Deserialize)]
struct SessionGrant {
    writer_id: uuid::Uuid,
    next_sequence: u64,
    next_match_epoch: u64,
}
impl SessionGrant {
    fn is_acceptable(&self) -> bool {
        self.writer_id.get_version() == Some(uuid::Version::Random)
            && self.writer_id.get_variant() == uuid::Variant::RFC4122
            && self.next_sequence == 2
            && self.next_match_epoch == 2
    }
}

enum SessionReply {
    Granted(SessionGrant),
    Wait(Duration),
}

fn live_client(client: &mut Option<Client>) -> Result<&Client, SendError> {
    match client {
        Some(client) => Ok(client),
        empty => Ok(empty.insert(desktop_client().map_err(SendError::Setup)?)),
    }
}

fn acquire_live(client: &mut Option<Client>, token: &str) -> Result<SessionReply, SendError> {
    request_session(live_client(client)?, ENDPOINT, token).map_err(SendError::Fatal)
}

fn request_session(
    client: &Client,
    endpoint: &str,
    token: &str,
) -> Result<SessionReply, FatalUpload> {
    use std::io::Read;
    let wait = || Ok(SessionReply::Wait(MAX_RETRY));
    let Ok(response) = client
        .post(format!("{endpoint}/session"))
        .bearer_auth(token)
        .body(Vec::new())
        .send()
    else {
        return wait();
    };
    match response.status().as_u16() {
        200 => {
            let mut bytes = Vec::new();
            if response.take(1025).read_to_end(&mut bytes).is_err() || bytes.len() > 1024 {
                return wait();
            }
            let Ok(grant) = serde_json::from_slice::<SessionGrant>(&bytes) else {
                return wait();
            };
            if !grant.is_acceptable() {
                return wait();
            }
            Ok(SessionReply::Granted(grant))
        }
        401 => Err(FatalUpload::KeyRejected),
        410 => Err(FatalUpload::ObsoleteApi),
        409 if response
            .headers()
            .get_all("live-match-conflict")
            .iter()
            .count()
            == 1
            && response
                .headers()
                .get("live-match-conflict")
                .is_some_and(|v| v.as_bytes() == b"writer-busy") =>
        {
            wait()
        }
        409 => Err(FatalUpload::Conflict),
        429 | 503 => {
            let hint = response
                .headers()
                .get(reqwest::header::RETRY_AFTER)
                .and_then(|v| v.to_str().ok())
                .and_then(|v| retry_after(v, SystemTime::now()))
                .unwrap_or(MAX_RETRY);
            Ok(SessionReply::Wait(hint.max(BASE_RETRY)))
        }
        _ => wait(),
    }
}

enum SendError {
    Setup(&'static str),
    Fatal(FatalUpload),
}
fn send_live(
    client: &mut Option<Client>,
    token: &str,
    data: &Payload,
) -> Result<(Status, Option<Duration>), SendError> {
    upload(live_client(client)?, ENDPOINT, token, data).map_err(SendError::Fatal)
}
#[cfg(windows)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Backend {
    NoKey,
    Checking,
    Connected,
    KeyRejected,
    Obsolete,
    Busy,
    Failed,
    Unreachable,
}
#[cfg(windows)]
impl Backend {
    pub(crate) fn label(self) -> &'static str {
        match self {
            Backend::NoKey => "Nicht eingerichtet",
            Backend::Checking => "Verbindung wird hergestellt …",
            Backend::Connected => "Verbunden · Schlüssel bestätigt",
            Backend::KeyRejected => "Ungültiger Schlüssel",
            Backend::Obsolete => "API nicht unterstützt",
            Backend::Busy => "Server vorübergehend nicht verfügbar",
            Backend::Failed => "Verbindung fehlgeschlagen",
            Backend::Unreachable => "Server nicht erreichbar",
        }
    }
}
#[cfg(windows)]
pub(crate) struct ConnectionProbe {
    client: Option<Client>,
    next: Instant,
    status: Backend,
}
#[cfg(windows)]
impl ConnectionProbe {
    pub(crate) fn new() -> Self {
        Self {
            client: None,
            next: Instant::now(),
            status: Backend::Checking,
        }
    }
    pub(crate) fn tick(&mut self, token: Option<&str>, state: &'static str) -> Backend {
        let Some(token) = token else {
            return Backend::NoKey;
        };
        let now = Instant::now();
        if now < self.next {
            return self.status;
        }
        self.next = now + PROBE_INTERVAL;
        let client = match &mut self.client {
            Some(client) => client,
            empty => match desktop_client() {
                Ok(client) => empty.insert(client),
                Err(_) => {
                    self.status = Backend::Failed;
                    return self.status;
                }
            },
        };
        self.status = match probe_status(client, ENDPOINT, token, state) {
            Ok(code) => match code {
                204 => Backend::Connected,
                401 => Backend::KeyRejected,
                410 => Backend::Obsolete,
                429 | 503 => {
                    self.next = now + MAX_RETRY;
                    Backend::Busy
                }
                _ => Backend::Failed,
            },
            Err(_) => Backend::Unreachable,
        };
        self.status
    }
}
#[cfg(any(windows, test))]
fn probe_status(
    client: &Client,
    endpoint: &str,
    token: &str,
    state: &str,
) -> Result<u16, reqwest::Error> {
    client
        .head(endpoint)
        .bearer_auth(token)
        .header("live-collector-state", state)
        .send()
        .map(|response| response.status().as_u16())
}
fn desktop_client() -> Result<Client, &'static str> {
    let builder = client_builder().https_only(true);
    #[cfg(feature = "internal-test")]
    let builder = {
        let certificate = std::env::current_exe()
            .ok()
            .and_then(|path| path.parent().map(|dir| dir.join("test-ca.pem")))
            .and_then(|path| std::fs::read(path).ok())
            .and_then(|bytes| reqwest::Certificate::from_pem(&bytes).ok())
            .ok_or("Interner Test: gültige test-ca.pem neben der EXE erforderlich.")?;
        builder
            .tls_built_in_root_certs(false)
            .add_root_certificate(certificate)
    };
    builder
        .build()
        .map_err(|_| "Die sichere Verbindung konnte nicht eingerichtet werden.")
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;
    use std::rc::Rc;
    struct Probe(Rc<Cell<u32>>, Rc<Cell<u32>>);
    impl GameSource for Probe {
        fn poll(&mut self) -> Result<Option<GameSnapshot>, SourceError> {
            self.0.set(self.0.get() + 1);
            Ok(None)
        }
    }
    impl Drop for Probe {
        fn drop(&mut self) {
            self.1.set(self.1.get() + 1);
        }
    }
    #[test]
    fn lifecycle_never_opens_in_idle_and_drops_on_exit_or_pid_change() {
        let now = Instant::now();
        let mut r = Runtime::new(Some(Zeroizing::new("test".into())));
        let polls = Rc::new(Cell::new(0));
        let drops = Rc::new(Cell::new(0));
        let open = || Ok(Box::new(Probe(polls.clone(), drops.clone())) as Box<dyn GameSource>);
        assert!(r.tick(Ok(None), now, || panic!()).contains("geschlossen"));
        r.tick(Ok(Some(10)), now, open);
        assert_eq!(polls.get(), 1);
        r.tick(Ok(Some(10)), now + PERIOD / 2, || panic!());
        assert_eq!(polls.get(), 1);
        r.tick(Ok(Some(11)), now + IDLE, open);
        assert_eq!(drops.get(), 1);
        r.tick(Ok(None), now + IDLE, || panic!());
        assert_eq!(drops.get(), 2);
        assert!(r.client.is_none());
    }
    #[test]
    fn unopenable_source_waits_without_network_and_retries() {
        let now = Instant::now();
        let mut r = Runtime::new(Some(Zeroizing::new("test".into())));
        let broken = || Err(SourceError::Incompatible);
        assert!(r.tick(Ok(Some(1)), now, broken).contains("verändert"));
        assert_eq!(r.phase, Phase::Outdated);
        assert!(r
            .tick(Ok(Some(1)), now + IDLE, || panic!())
            .contains("verändert"));
        assert!(r
            .tick(Ok(Some(1)), now + SOURCE_RETRY, broken)
            .contains("verändert"));
        assert!(r.client.is_none());
        r.set_token(None);
        assert!(r
            .tick(Ok(Some(1)), now + SOURCE_RETRY + IDLE, || panic!())
            .contains("Verbindungsschlüssel"));
        assert_eq!(r.phase, Phase::NoKey);
    }

    #[test]
    fn source_states_reach_the_phase_only_after_the_announcer_accepts_them() {
        let now = Instant::now();
        let mut r = Runtime::new(Some(Zeroizing::new("test".into())));
        let source = || {
            Ok(Box::new(game_source::SyntheticSource::new(vec![
                Err(SourceError::AttachFailed),
                Err(SourceError::AttachFailed),
                Err(SourceError::AttachFailed),
                Ok(None),
            ])) as Box<dyn GameSource>)
        };
        assert!(r.tick(Ok(Some(1)), now, source).contains("verbindet sich"));
        assert_eq!(r.phase, Phase::Attaching);
        r.tick(Ok(Some(1)), now + PERIOD, || panic!());
        assert_eq!(r.phase, Phase::Attaching);
        assert!(r
            .tick(Ok(Some(1)), now + PERIOD * 2, || panic!())
            .contains("nicht zum Lesen öffnen"));
        assert_eq!(r.phase, Phase::AttachFailed);
        r.tick(Ok(Some(1)), now + PERIOD * 3, || panic!());
        assert_eq!(r.phase, Phase::AttachFailed);
        r.tick(Ok(None), now + PERIOD * 4, || panic!());
        assert_eq!(r.phase, Phase::Closed);
    }
    #[test]
    fn detection_failure_drops_source_and_does_not_send() {
        let now = Instant::now();
        let mut r = Runtime::new(Some(Zeroizing::new("test".into())));
        let drops = Rc::new(Cell::new(0));
        r.tick(Ok(Some(1)), now, || {
            Ok(Box::new(Probe(Rc::new(Cell::new(0)), drops.clone())))
        });
        assert!(r.tick(Err(()), now, || panic!()).contains("fehlgeschlagen"));
        assert_eq!(drops.get(), 1);
        assert!(r.client.is_none());
    }
    #[test]
    fn connection_probe_sends_only_authenticated_head() {
        use std::io::{BufRead, BufReader, Write};
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let endpoint = format!(
            "http://{}/twitch/api/v3/live-match",
            listener.local_addr().unwrap()
        );
        let server = thread::spawn(move || {
            for response in [
                "204 No Content",
                "401 Unauthorized",
                "503 Service Unavailable",
            ] {
                let (mut stream, _) = listener.accept().unwrap();
                stream.set_read_timeout(Some(REQUEST_TIMEOUT)).unwrap();
                let mut reader = BufReader::new(&mut stream);
                let mut headers = String::new();
                loop {
                    let mut line = String::new();
                    assert_ne!(reader.read_line(&mut line).unwrap(), 0);
                    if line == "\r\n" {
                        break;
                    }
                    headers.push_str(&line.to_ascii_lowercase());
                }
                assert!(headers.starts_with("head /twitch/api/v3/live-match http/1.1\r\n"));
                assert!(headers.contains("authorization: bearer synthetic-test-only\r\n"));
                assert!(headers.contains("live-collector-state: waiting_for_game\r\n"));
                assert!(!headers.contains("content-type:"));
                assert!(!headers.contains("transfer-encoding:"));
                write!(
                    stream,
                    "HTTP/1.1 {response}\r\nConnection: close\r\nContent-Length: 0\r\n\r\n"
                )
                .unwrap();
            }
        });
        let client = client_builder().build().unwrap();
        for code in [204, 401, 503] {
            assert_eq!(
                probe_status(
                    &client,
                    &endpoint,
                    "synthetic-test-only",
                    "waiting_for_game"
                )
                .unwrap(),
                code
            );
        }
        server.join().unwrap();
    }

    #[test]
    fn documented_session_vectors_match_the_grant_check() {
        let vectors: serde_json::Value = serde_json::from_str(include_str!(
            "../docs/contract/live-match-api-v3-vectors.json"
        ))
        .unwrap();
        let session = &vectors["session"];
        assert_eq!(session["path"], "/twitch/api/v3/live-match/session");
        assert_eq!(session["busy_conflict"], "writer-busy");
        let grant =
            |v: &serde_json::Value| serde_json::from_value::<SessionGrant>(v.clone()).unwrap();
        assert!(grant(&session["granted"]).is_acceptable());
        for wait in session["waits"].as_array().unwrap() {
            assert!(!grant(wait).is_acceptable(), "{wait}");
        }
        assert_eq!(vectors["presence_header"]["name"], "live-collector-state");
    }

    #[test]
    fn session_http_contract_and_retries() {
        use std::io::{BufRead, BufReader, Write};
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let endpoint = format!(
            "http://{}/twitch/api/v3/live-match",
            listener.local_addr().unwrap()
        );
        let id = uuid::Uuid::new_v4();
        let server_retry = BASE_RETRY * 2;
        let server = thread::spawn(move || {
            let valid = format!(r#"{{"writer_id":"{id}","next_sequence":2,"next_match_epoch":2}}"#);
            let throttled = format!("Retry-After: {}\r\n", server_retry.as_secs());
            for (code, headers, body) in [
                (
                    "409 Conflict",
                    "Live-Match-Conflict: writer-busy\r\nRetry-After: 60\r\n",
                    "",
                ),
                ("429 Too Many Requests", throttled.as_str(), ""),
                ("503 Service Unavailable", "Retry-After: 1\r\n", ""),
                ("200 OK", "", "invalid"),
                ("200 OK", "", valid.as_str()),
                ("401 Unauthorized", "", ""),
                ("410 Gone", "", ""),
            ] {
                let (mut stream, _) = listener.accept().unwrap();
                stream.set_read_timeout(Some(REQUEST_TIMEOUT)).unwrap();
                let mut reader = BufReader::new(&mut stream);
                let mut request = String::new();
                loop {
                    let mut line = String::new();
                    assert_ne!(reader.read_line(&mut line).unwrap(), 0);
                    if line == "\r\n" {
                        break;
                    }
                    request.push_str(&line.to_ascii_lowercase());
                }
                assert!(request.starts_with("post /twitch/api/v3/live-match/session http/1.1\r\n"));
                assert!(request.contains("authorization: bearer synthetic-test-only\r\n"));
                assert!(request.contains("content-length: 0\r\n"));
                write!(stream, "HTTP/1.1 {code}\r\n{headers}Content-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len()).unwrap();
            }
        });
        let client = client_builder().build().unwrap();
        let ask = || request_session(&client, &endpoint, "synthetic-test-only");
        assert!(matches!(ask(), Ok(SessionReply::Wait(d)) if d == MAX_RETRY));
        assert!(matches!(ask(), Ok(SessionReply::Wait(d)) if d == server_retry));
        assert!(matches!(ask(), Ok(SessionReply::Wait(d)) if d == BASE_RETRY));
        assert!(matches!(ask(), Ok(SessionReply::Wait(d)) if d == MAX_RETRY));
        assert!(
            matches!(ask(), Ok(SessionReply::Granted(g)) if g.writer_id == id && g.next_sequence == 2 && g.next_match_epoch == 2)
        );
        assert!(matches!(ask(), Err(FatalUpload::KeyRejected)));
        assert!(matches!(ask(), Err(FatalUpload::ObsoleteApi)));
        server.join().unwrap();
        assert!(matches!(ask(), Ok(SessionReply::Wait(d)) if d == MAX_RETRY));
    }

    #[test]
    fn session_lease_waits_across_pid_changes_and_uses_fresh_sample() {
        let mut r = Runtime::new(Some(Zeroizing::new("test".into())));
        let now = Instant::now();
        let id = uuid::Uuid::new_v4();
        let open = || {
            let mut s = snapshot_for_session();
            s.playing_seconds = Some(20.0);
            let mut next = s.clone();
            next.playing_seconds = Some(23.0);
            Ok(Box::new(game_source::SyntheticSource::new(vec![
                Ok(Some(s)),
                Ok(Some(next)),
            ])) as Box<dyn GameSource>)
        };
        r.tick_with_session(
            Ok(Some(1)),
            now,
            open,
            |_, _| Ok(SessionReply::Wait(MAX_RETRY)),
            |_, _, _| panic!(),
        );
        let retry = r.session_next;
        r.tick_with_session(
            Ok(None),
            now + IDLE,
            || panic!(),
            |_, _| panic!(),
            |_, _, _| panic!(),
        );
        r.tick_with_session(
            Ok(Some(2)),
            now + IDLE * 2,
            open,
            |_, _| panic!(),
            |_, _, _| panic!(),
        );
        assert_eq!(r.poll_delay(now + IDLE * 2), IDLE);
        assert_eq!(r.poll_delay(retry - PERIOD), PERIOD);
        assert_eq!(r.next, retry);
        r.tick_with_session(
            Ok(None),
            retry,
            || panic!(),
            |_, _| panic!(),
            |_, _, _| panic!(),
        );
        r.tick_with_session(
            Ok(Some(3)),
            retry,
            open,
            |_, _| {
                Ok(SessionReply::Granted(SessionGrant {
                    writer_id: id,
                    next_sequence: 2,
                    next_match_epoch: 2,
                }))
            },
            |_, _, _| panic!(),
        );
        let next = r.next;
        r.tick_with_session(
            Ok(Some(3)),
            next,
            || panic!(),
            |_, _| panic!(),
            |_, _, payload| {
                let p = serde_json::to_value(payload).unwrap();
                assert_eq!(p["writer_id"], id.to_string());
                assert_eq!(p["sequence"], 2);
                assert_eq!(p["match_epoch"], 2);
                assert_eq!(p["game_seconds"], 23);
                Ok((Status::Sending, None))
            },
        );
        assert!(r.leased);
        r.tick(Ok(None), next + IDLE, || panic!());
        assert!(r.leased);
    }

    fn snapshot_for_session() -> GameSnapshot {
        use crate::game_model::{GameMode, PlayerSample, Team};
        GameSnapshot {
            match_token: Some(9),
            context: MatchContext::LivePlaying,
            eligibility: Eligibility::Eligible,
            provenance: Provenance::Synthetic,
            expected_player_count: Some(2),
            game_mode: Some(GameMode::Normal),
            playing_seconds: Some(20.0),
            local_hero_name: Some("Infernus".into()),
            players: vec![
                PlayerSample {
                    is_local: Some(true),
                    team: Some(Team::Own),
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
        }
    }

    #[test]
    fn network_retry_reads_fresh_observation_and_retains_writer() {
        use crate::game_model::{GameMode, PlayerSample, Team};
        let now = Instant::now();
        let mut r = Runtime::new(Some(Zeroizing::new("test".into())));
        let sample = |seconds| GameSnapshot {
            match_token: Some(9),
            context: MatchContext::LivePlaying,
            eligibility: Eligibility::Eligible,
            provenance: Provenance::Synthetic,
            expected_player_count: Some(2),
            game_mode: Some(GameMode::Normal),
            playing_seconds: Some(seconds),
            local_hero_name: Some("Infernus".into()),
            players: vec![
                PlayerSample {
                    is_local: Some(true),
                    team: Some(Team::Own),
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
        r.leased = true;
        let mut first = None;
        assert!(!r
            .tick_with(
                Ok(Some(1)),
                now,
                || Ok(Box::new(game_source::SyntheticSource::new(vec![
                    Ok(Some(sample(20.0))),
                    Ok(Some(sample(26.0))),
                    Ok(Some(sample(29.0)))
                ]))),
                |_, _, payload| {
                    first = Some(serde_json::to_value(payload).unwrap());
                    Ok((Status::Unreachable, None))
                }
            )
            .contains("nicht erreichbar"));
        assert_eq!(r.phase, Phase::Attached);
        r.tick_with(Ok(Some(1)), now + IDLE, || panic!(), |_, _, _| panic!());
        assert!(r
            .tick_with(
                Ok(Some(1)),
                now + BASE_RETRY * 2,
                || panic!(),
                |_, _, payload| {
                    let p = serde_json::to_value(payload).unwrap();
                    let f = first.as_ref().unwrap();
                    assert_eq!(p["writer_id"], f["writer_id"]);
                    assert_eq!(p["sequence"], 2);
                    assert_eq!(p["game_seconds"], 26);
                    Ok((Status::Sending, None))
                }
            )
            .contains("bestätigt"));
        assert_eq!(r.phase, Phase::Uploading);
        assert!(r
            .tick_with(
                Ok(Some(1)),
                now + BASE_RETRY * 2 + PERIOD,
                || panic!(),
                |_, _, _| Err(SendError::Fatal(FatalUpload::KeyRejected))
            )
            .contains("abgelehnt"));
        assert_eq!(r.phase, Phase::Stopped);
        r.tick_with(
            Ok(Some(1)),
            now + BASE_RETRY * 2 + PERIOD * 3,
            || panic!(),
            |_, _, _| panic!(),
        );
        r.set_token(Some(Zeroizing::new("new".into())));
        assert!(r.fatal.is_none());
        r.tick_with(
            Ok(None),
            now + BASE_RETRY * 2 + PERIOD * 3 + IDLE,
            || panic!(),
            |_, _, _| panic!(),
        );
    }
}
