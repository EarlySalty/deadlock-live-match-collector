# Live match wire contract: API v3, upload schema 2

This specification is for the unreleased v3 candidate. It does not describe a verified production deployment. The machine-readable [upload schema](live-match-api-v3.schema.json) and [synthetic vectors](live-match-api-v3-vectors.json) are part of the versioned contract. The vectors are independent requests with an active synthetic key and initially empty writer state.

## Transport and fields

Send HTTPS POST to `/twitch/api/v3/live-match` with `Content-Type: application/json` and an Authorization Bearer channel key (literal `dlm_` followed by 64 ASCII hexadecimal characters, case preserved). Never use a query credential or follow redirects. The entire encoded UTF-8 request body, including escaping and whitespace, must be at most 2048 bytes. The root and optional Mid-Boss object are closed to additional properties.

| Property | Contract |
| --- | --- |
| schema_version | Required integer, 2 |
| writer_id | Required canonical lowercase hyphenated random UUIDv4, newly generated per process |
| sequence | Required integer, 1 through 9007199254740991; strictly increases across attempted uploads and match changes |
| match_epoch | Required integer in the same range; increases only for a genuinely new, previously unseen match |
| hero | Required nonempty trimmed name of the local hero; 1–80 UTF-8 bytes; no Unicode control characters |
| game_seconds | Required integer, 0–86400, observed game time |
| paused | Optional boolean or null for unknown |
| midboss | Optional object or null; only directly game-observed normal-mode state |
| midboss.present | Required boolean when object is present |
| midboss.source | Required literal `game` |
| midboss.next_spawn_in_seconds | Optional integer 0–7200 or null; must be absent/null if present is true |

JSON Schema length counts Unicode characters, not UTF-8 bytes; enforce the byte and trimming/control rules separately. Use integer JSON tokens rather than fractional or exponent notation. The schema is a structural/field description, not an HTTP parser, auth validator, state machine or source-attestation mechanism. The vectors specify the expected HTTP distinction for the listed syntactic, structural and semantic errors.

Keep actual match identifiers only in volatile local state for match transitions. Never transmit the actual match identifier, player rows, slots, third-party heroes, scores, K/D/A, souls, teams, loadouts, structures, other objectives, raw memory or game mode. Skip ineligible or uncertain samples, including spectator and unsupported source states. A locally observed previous match must not become a new epoch. Do not replay buffered or unacknowledged observations; use a new observation and sequence. Counters may have gaps, must never wrap and do not prove game-source freshness.

## State and freshness

A key is bound to the first accepted writer until rotation or revocation. Run one writer only; after process restart rotate the key instead of taking over the previous binding. A competing writer, non-increasing sequence, decreasing epoch, decreasing game time within the same epoch or a closed epoch is a conflict. A higher genuinely new epoch starts a match. Within an epoch, only strictly advancing observed clock values when not paused can refresh the projection. A boolean pause/resume transition may change the flag without extending freshness; while paused=true, advancing clock values do not update the clock or freshness. Unknown pause is not a transition. Identical observations with higher sequences can be acknowledged without updating freshness. An unchanged real pause or frozen reader becomes stale after the 12-second display window. Neither a counter nor a wall clock is a game heartbeat. Delayed previously unseen observations with actual progress and fabricated data from a malicious authorized writer cannot be ruled out by ordering alone. At 60 seconds since the last fresh observation the epoch closes, even before physical removal. It cannot be reopened by another packet in that epoch; a genuinely new epoch or key rotation is required.

## HTTP responses

| Status | Meaning |
| --- | --- |
| 204 | Accepted or unchanged observation acknowledged; not proof of display or source freshness |
| 400 | Malformed JSON or invalid semantic values |
| 401 | Missing, malformed, unknown, revoked or inactive key |
| 408 | Request body read timeout |
| 409 | Writer/sequence/epoch/clock conflict |
| 413 | Encoded body exceeds 2048 bytes |
| 415 | Missing/unsupported content type after authentication |
| 422 | Invalid structure, types or unknown fields |
| 429 | Rate limit; Retry-After: 1 |
| 503 | Unavailable |

Authentication precedes JSON parsing. A well-shaped key can hit the global ingress limit before lookup (120 attempts/s, 64 in-flight per service instance). Accepted requests are limited to one per key per second, including unchanged observations; conflicts do not consume sequence. POST and HEAD return empty bodies and no-store. HEAD on the upload path checks an active key without mutation (204/401/429/503); it does not check writer binding or freshness. Do not retry a rejected key or conflict automatically; use fresh observations and bounded backoff for temporary failures. The old v2 upload POST/HEAD and private details GET return 410; no fallback.

## Read and privacy boundary

Public GET `/twitch/api/v2/public/live-match?streamer=<Twitch login>` requires no key. Login is trimmed and lowercased, 3–25 ASCII letters/digits/underscore. For a fresh authorized source it returns only status=live, hero, game_seconds, paused, midboss and server UTC received_at. Otherwise the successful response is `{"status":"waiting_for_source"}`; unavailable is 503. The channel name is sufficient to query, and public values may correlate with other public game/stream information. This is not anonymous data.

Private GET `/twitch/api/v3/streamer/live-match-status` is scoped to the authenticated dashboard session's own qualifying partner channel (no query fields); only live/waiting_for_source status, 403 when not qualified and 503 when unavailable. Existing own-channel key management GET/POST/DELETE at `/twitch/api/v2/streamer/live-match-key` reports configured status, rotates (new key returned once), or revokes. Browser mutations require same origin. Responses are no-store.

The intended storage is latest-only. A 12-second visibility window is not a deletion deadline. The local technical target is deletion eligibility 60 seconds after the last fresh observation, startup sweep and periodic 30-second sweep in a healthy service (outer target 120 seconds, not an outage guarantee). Rotation/revocation clears the snapshot; inactive enrollment is hidden on reads and removed by the sweep. A crash, network drop or unobserved game exit is not a reliably detectable disconnect. Writer identifier, sequence, epoch and accepted-upload time remain bound to the key for replay defense until rotation/revocation. Purge must preserve replay protection. The implementation and tests, actual deletion deadlines, key lifecycle, outage/restore, logs, backup lifetimes, operator access and deployment behavior require verification before publication; this is not an approved privacy policy. No game-use, anti-cheat or fair-play approval is implied.

## Verification

Compare exact SHA-256 of both JSON artifacts between client and server before integration and again against the deployed revision before release. Run independent positive/negative body tests, including 2047/2048/2049 bytes, Unicode and escaping, and actual authenticated HTTP/auth, rate-limit, replay, race, deletion and read-projection tests on an isolated service. The local Rust body oracle does not implement the server state machine or prove deployment behavior.
