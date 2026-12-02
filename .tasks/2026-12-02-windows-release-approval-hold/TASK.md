# Report a held Windows release without a failed build

1. The Windows build succeeded at `34a489e581`. Its automatic release
   workflow failed in the authorization step with
   `RELEASE_SECURITY_APPROVED=false`.
2. The release step used the same assertion for a deliberately held
   automatic release and an unauthorized manual release.
3. Packaging checks exercised build evidence. The first automatic release
   after the configuration change exposed the held-state display.
4. Only the release workflow runs that authorization step. Its build,
   evidence, tag, draft, and publication steps require the existing scope
   output. An automatic hold must leave that output unset. Explicit true
   still goes through every existing release check.
