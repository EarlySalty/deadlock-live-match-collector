#!/usr/bin/env bash
set -euo pipefail

approval_script="$(dirname -- "${BASH_SOURCE[0]}")/release-approval.sh"
test_dir=$(mktemp -d)
trap 'rm -rf -- "$test_dir"' EXIT

check_approval() {
    local event=$1 flag=$2 expected_status=$3 expected_output=$4 expected_summary=$5
    local status=0
    : > "$test_dir/output"
    : > "$test_dir/summary"
    RELEASE_SECURITY_APPROVED="$flag" GITHUB_EVENT_NAME="$event" \
        GITHUB_OUTPUT="$test_dir/output" GITHUB_STEP_SUMMARY="$test_dir/summary" \
        bash "$approval_script" > "$test_dir/log" 2>&1 || status=$?
    if [[ "$status" != "$expected_status" || $(<"$test_dir/output") != "$expected_output" \
        || $(<"$test_dir/summary") != "$expected_summary" ]]; then
        printf 'Unexpected approval result for %s with flag %q (exit %s)\n' "$event" "$flag" "$status" >&2
        return 1
    fi
}

check_approval workflow_run false 0 '' 'Windows release skipped because security approval is on hold.'
check_approval workflow_dispatch false 1 '' ''
check_approval workflow_run '' 1 '' ''
check_approval workflow_run True 1 '' ''
check_approval workflow_run true 0 approved=true ''
check_approval workflow_dispatch true 0 approved=true ''
