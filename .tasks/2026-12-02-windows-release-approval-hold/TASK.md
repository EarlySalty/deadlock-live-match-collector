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

## Release hold gate review

1. The Bash fixture ran locally for six input combinations. Packaging CI
   ran no equivalent test, so it could miss a changed approval condition.
2. The approval policy was inline workflow code. Tests had no reusable
   entry point for the decisions.
3. Packaging CI ran actionlint and Bash syntax checks, which validate the
   workflow shape and script syntax without running the approval logic.
4. The release step and the packaging approval matrix now invoke the same
   script. The existing prepublication approval assertion remains a
   separate guard.
