#!/usr/bin/env bash
set -euo pipefail

if [[ "$RELEASE_SECURITY_APPROVED" == false && "$GITHUB_EVENT_NAME" == workflow_run ]]; then
    printf 'Windows release skipped because security approval is on hold.\n' >> "$GITHUB_STEP_SUMMARY"
    exit 0
fi
if [[ "$RELEASE_SECURITY_APPROVED" != true ]]; then
    printf '::error::Windows release requires RELEASE_SECURITY_APPROVED=true.\n'
    exit 1
fi
printf 'approved=true\n' >> "$GITHUB_OUTPUT"
