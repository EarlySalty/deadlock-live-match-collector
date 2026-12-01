# Live match telemetry at 1 Hz

Deliver optional schema v3 fields for viewer-visible objective and local player state. The collector keeps its existing API endpoint and transport backoff. The backend accepts legacy clients and keeps gameplay payloads in RAM. The overlay displays the new timers and objective states when available.

Acceptance requires matching schemas, a tested 1 Hz upload path, overlay verification, and reproducible local Windows artifacts. Windows release approval remains false.

## Bridge pickup diagnostic

The reader's previous live observation found seven entities of class
`C_Citadel_Pickup_Modifier` at once, with no designer names. That class alone
cannot identify the two bridge pickups. The diagnostic example records only
that class's subclass ID and world origin. Run
`cargo run --example bridge_pickups` on Windows in a live normal match, at
both bridges before and after a pickup. There was no reachable Windows game
client for this run, so subclass and position discrimination remains unverified.
The wire still offers the schedule estimate, and local active buffs use the
four specific, timed power-up modifier classes.

## Gate round 1

The mechanical gate flagged a literal on the request timeout declaration.
The 3-second value had moved from the upload period to that declaration when
cadence changed. Runtime tests verified timing behavior and missed the source
rule. The client builder consumes the same timeout for CLI, desktop uploads,
and probes. Keep all those paths on the shared transport timing value.
