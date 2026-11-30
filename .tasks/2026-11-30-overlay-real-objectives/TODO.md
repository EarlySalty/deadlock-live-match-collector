# Overlay real objectives: collector part (2026-11-30)

Goal: overlay modules Objective-Timer and Soul-Vergleich fill from real collector data.

## Field sources

| Field | Source | Collector |
|---|---|---|
| Midboss | game, `m_tNextMidBossSpawnTime` | unchanged since 0.4.2 |
| Bridge buffs | schedule estimate, 300 s period | unchanged since 0.4.2 |
| Urn | game, pickup entity presence, no timer | 0.4.3 reports source game instead of unknown |
| Rift | game, contest state (`RiftState::contested`) | 0.4.3; 0.4.2 sent only the cash-in entity count, which is not a running rift |
| Items | item IDs; names resolved in the backend from the Deadlock API | unchanged |

## State

- Branch `feat/real-objectives-20261130`, version 0.4.3.
- Supersedes `feat/collector-objective-health-043` (af448c2): no overlay consumer reads structure health, it changes the same schema, vectors and version number, and it would widen the gate surface without a user-visible effect. Not merged.
- Release artifact may be built, but must NOT be published: the published 0.4.2 pre-release is blocked by a Defender false positive (Microsoft submission e72343f6). Publishing waits on the Defender or code-signing decision.

## Next

- Real-match proof of urn presence and rift contest once 0.4.3 runs on a player PC.
