# Live match API v3 / upload schema 3

Internal function-test contract. This version restores the original live scoreboard, summary and detailed game values. It is not a deployed or published release. The [JSON Schema](live-match-api-v3.schema.json) and [synthetic vectors](live-match-api-v3-vectors.json) are the canonical wire artifacts.

## Transport and envelope

HTTPS POST /twitch/api/v3/live-match, Content-Type application/json, Authorization Bearer channel key (dlm_ followed by exactly 64 ASCII hexadecimal characters, case preserved). No credentials in URLs, no redirects, no v2 fallback. At most 32768 bytes of the complete encoded UTF-8 JSON, including escaping and whitespace. Root and nested objects reject additional fields. Upload schema 2 is incompatible and rejected (400); the old v2 upload path returns 410.

| Property | Contract |
| --- | --- |
| schema_version | Required integer, exactly 3 |
| writer_id | Required canonical lowercase hyphenated random UUIDv4 per process |
| sequence | Required integer 1–9007199254740991; increases per attempted upload |
| match_epoch | Required integer in the same range; increases only for a genuinely new, previously unseen match |
| hero | Required trimmed local hero, 1–80 UTF-8 bytes, no Unicode control characters |
| game_seconds | Required integer 0–86400; observed playing time |
| kills, deaths, assists | Optional nullable integer 0–1000 |
| team_souls, enemy_souls | Optional nullable integer 0–1000000000 |
| game_mode | Optional nullable normal or street_brawl |
| paused | Optional nullable boolean |
| midboss | Optional nullable game-observed normal-mode state; present boolean, source game, optional nullable countdown 0–7200; no countdown while present |
| details | Optional nullable full details object, schema_version=1 |
| local_player | Optional local respawn, ultimate, Rejuvenator, Rebirth, bonus counters and held Bridge Buffs |
| lobby_avg_rank | Optional packed rank average for a complete ranked roster |
| street_brawl | Optional round, side-relative scores, and buy countdown for Street Brawl |

Keep real match IDs volatile and local. Unavailable statistics are omitted or null, never invented zeros. Skip ineligible, spectator, drifted or uncertain local-player/clock samples. Do not send names, Steam/account IDs, raw match IDs, addresses, raw memory, positions, hidden enemy statistics, enemy ability cooldowns, or raw ability cooldown timestamps. Only the local ultimate can include a remaining cooldown, which is expressed in seconds. A successful read, local sequence or wall clock is not a game heartbeat.

## Detail sections

Details schema 1 requires all five structural sections and the six distinct capability labels (scoreboard, teams, own_loadout, structures, objectives, timer_provenance). See the machine schema for exact field keys, types and bounds. Nullable members may be omitted. Only the listed game-visible values are in scope.

| Section | Content |
| --- | --- |
| scoreboard | 1–12 rows; own/enemy side, exactly one local own-side row, optional slot 1–12, hero ID, level, souls, K/D/A, alive; last hits, denies, damage and healing only for local row |
| teams | 0–2 distinct own/enemy rows; souls, K/D/A, rejuvenators, structures alive, completeness flag; ability points, last hits, denies, damage and healing only for own team |
| own_loadout | Local level, health/max health, souls/ability points, creep/secured/denied/neutral souls, farm baseline, kill streak; up to 64 item IDs and 16 ability upgrades (item_id, unlocked, points 0–5) |
| structures | Up to 48 visible structure rows, own/enemy/unknown side, guardian/walker/base_guardian/patron/shrine/midboss, optional lane 0–8, standing/destroyed/unknown |
| objectives | Nullable midboss, urn, rift, bridge_buffs; source game/schedule/unknown, optional presence, count 0–128, direct or estimated countdown 0–7200 |

Direct timers use `source: "game"`. Bridge and Urn estimates use `source: "schedule"` while no pickup is known to be present. The Urn estimate starts at 10:00 and restarts at five minutes after an observed disappearance when the observations are at most three game seconds apart. Disappearance is a delivery proxy. An unseen pickup or lost carrier visibility can produce the same transition. Carry value is sent for a friendly carrier or a revealed enemy carrier, without a carrier ID. Rift contest details use the observed give-up window and known enable states. Top-level Mid-Boss and objective rows require normal mode. An active Mid-Boss can include paired current and maximum health and the match kill count.

The optional `local_player` section holds respawn and ultimate timers, Rejuvenator and Rebirth flags, bonus counters, and active Bridge Buffs read from the local pawn. The Rejuvenator countdown is a `source: "derived"` object. It starts on an observed false-to-true edge with at most three game seconds between samples and follows the game clock for up to 180 seconds. When the collector attaches during an already active buff, only the flag is available. The optional `lobby_avg_rank` is the rounded average of the lobby's visible rank badges, repacked as tier × 10 + subrank. It requires a complete ranked roster. `street_brawl` is present only in Street Brawl mode.

JSON Schema does not cover transport, HTTP status classification, encoded byte size, Unicode byte-length/trim/control rules, or authenticated ordering. The local Rust test oracle checks closed structure, semantic constraints and these byte/text rules. It is not server implementation or game-source proof.

## Ordering, freshness and transient storage

A key is bound to the first accepted writer. Reject nonincreasing sequence, falling epoch/time or a competing writer. A new genuine epoch starts a match. In the same epoch, only strictly advancing observed unpaused clock refreshes. Pause-only toggles and identical samples do not extend freshness; advancing values while paused do not advance the clock. A long unchanged pause/frozen reader becomes stale.

The latest payload lives only in RAM. Display stale after 12 seconds; delete expired snapshot after 60 seconds, on rotation/revocation, and lose it on process restart. No telemetry payload in DB, files, backups, analytics or logs. Persist only minimal key/ordering/rate metadata, not game values; a separate minimal volatile clock watermark permits legitimate resume at a higher observed unpaused clock with the same writer and higher sequence. If that watermark is unavailable after expiry/restart, the server returns 409 with Live-Match-Conflict: epoch-expired only for the valid writer/sequence/current epoch. The client stops sending that epoch and waits for a genuinely new match without rotating the key. Other conflicts remain fatal. Do not fake a match transition, take over another writer or replay buffered observations. Unknown delayed packets with progress cannot be distinguished from fresh observations solely by ordering.

## HTTP

| Status | Meaning |
| --- | --- |
| 204 | Accepted or unchanged sample acknowledged; not proof of display or source freshness |
| 400 | Malformed JSON or invalid semantic values, including old upload schema |
| 401 | Missing/malformed/unknown/revoked/inactive key |
| 408 | Body read timeout |
| 409 | Writer/sequence/epoch/clock conflict; epoch-expired header as above |
| 413 | Encoded body exceeds 32768 bytes |
| 415 | Unsupported/missing content type after authentication |
| 422 | Invalid structure, types or unknown fields |
| 429 | Rate limit; Retry-After: 1 |
| 503 | Unavailable |

Authenticate before parsing; retain global ingress and per-key rate protection. HEAD on upload path validates the active key (204/401/429/503), not writer binding or freshness. It may carry `live-collector-state` with exactly one of `waiting_for_game`, `waiting_for_source` or `running`; a recognised value records collector presence for the key, any other value is ignored, and no snapshot is stored. POST/HEAD empty responses, no-store. On temporary failures use bounded backoff and a newly read observation; do not resend an unacknowledged packet.

## Writer session

HTTPS POST {endpoint}/session (`/twitch/api/v3/live-match/session`), same Bearer key, empty body, no redirects. A desktop process calls it once, when it has an eligible source and no writer, and reuses the granted writer for its whole lifetime across game, process and network interruptions.

| Response | Client behaviour |
| --- | --- |
| 200 | JSON [`session_reply`](live-match-api-v3.schema.json): `writer_id` (random UUIDv4), `next_sequence` and `next_match_epoch`. The client accepts it only when `writer_id` is a v4 RFC 4122 UUID and both counters are exactly 2; anything else, including unparsable JSON, is treated as a wait. Counters 1/1 are reserved for the lease, the first real observation uses the returned writer and counters. |
| 409 with exactly one `Live-Match-Conflict: writer-busy` | Another writer is active; wait (`Retry-After: 60`) and ask again without rotating the key. Any other 409 is a fatal session conflict. |
| 401 | Key rejected; fatal |
| 410 | Obsolete API; fatal |
| 429, 503 | Wait for `Retry-After`, at least 3 seconds |
| other | Wait and ask again |

## Consumer and privacy boundary

Public GET /twitch/api/v2/public/live-match?streamer=... returns match status, hero, game time, pause state, snapshot timestamp, Mid-Boss, team Soul totals and the objective rows. The new objective values are Mid-Boss health and kills, Rift contest, and visible Urn carry or an estimated spawn. Bridge pickup timing remains an estimate. The public local player group includes respawn, ultimate readiness, and Rejuvenator status and timing. Anyone with the channel name can read those values.

Authenticated own-channel GET /twitch/api/v3/streamer/live-match-details and the authorized channel-scoped bot consumer can read the full extension, including remaining ultimate cooldown, Rebirth, bonus counters, active Bridge Buffs, lobby average rank, and Street Brawl. Private status and key management keep their existing routes. Verify router scope, no-store, rotation, expiry, restart, and RAM-only payloads in an isolated backend test.

## Test evidence required

All shared cases are synthetic, independently tested with empty writer state. The compact minimal body is 136 bytes, full original-field fixture 4412 bytes and maximal-shape fixture 10084 bytes (not a theoretical maximum or actual match capture). Pad valid JSON to 32767/32768/32769 encoded bytes to test the exact cap. Compare schema and vector fingerprints between client and backend; exercise actual client serialization, router and bot consumer together, plus Windows x64 test executable and checksum. This local contract is not evidence that the backend is already deployed, or that use in a real game is authorized.
