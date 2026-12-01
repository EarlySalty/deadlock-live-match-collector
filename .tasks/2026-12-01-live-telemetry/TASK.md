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

## Gate round 2

A PID change reset the poll deadline while retaining the writer lease retry
deadline. The early session-wait return did not update the poll deadline and
the worker adopted zero delay. The existing PID-change test checked session
requests and sample freshness. It did not check the worker's computed sleep.
The session retry and normal upload paths already assign their deadlines.

Both edge-based timers stamped the first sample after an observed change.
Upload backoff can separate samples by up to 60 seconds. The tests used
monotonic samples without a maximum edge gap, and both Urn and Rejuvenator
shared that assumption. Require observations within three game seconds before
starting either estimate. A running estimate keeps its original deadline.

The original privacy rule excluded ability cooldowns. The extension adds
remaining local ultimate cooldown seconds at a specific path. The old guard
tested only the old field name. Document the exception and reject timer
objects in other sections and raw timestamps inside the local timer.

## Local package version

The installer launches the existing EXE when its version is equal to the
incoming file. Use 0.4.4 for the local package so users with 0.4.3 installed
actually run this build. The release environment remains disabled.

## Package recheck

The wire test constructed extension values directly. That covered shape but
skipped production reader rules for own and enemy scores, cooldowns, rank
rounding, and visible carriers. Feed real reader types through mapping and
the schema oracle, and test the friendly and revealed-carrier predicate
directly.

The release notes reflected the backend implementation, but the collector
contract still listed an older public projection. The packaged guide also
described schema 3 as unchanged. Align all those documents with the strict
schema extension, public field allowlist, and session retry floor.

## Smoke check

The HTTP smoke check used the old top-level allowlist in both its assertion
and its mock. The mock therefore passed while a current backend would fail
the check. The backend router tests did not call this separate client probe.
Match the public response contract in the probe, including nested objective
and player boundaries, and verify rejection of leaks at both levels.
