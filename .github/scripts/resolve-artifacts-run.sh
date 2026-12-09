#!/usr/bin/env bash
# Resolve the run whose artifacts a manager/publish job should download.
#
#   resolve-artifacts-run.sh <input> <artifact-name>
#
# <input> may be a run id, a run URL (.../actions/runs/<id>[/...]) or empty.
# Empty means this run when the workflow was called by another workflow, and
# the newest run on the current branch that still holds <artifact-name> when it
# was dispatched by hand. Prints the id on stdout.
set -euo pipefail

raw="${1:-}"
artifact="${2:?artifact name required}"
raw="$(printf '%s' "$raw" | tr -d '[:space:]')"

if [[ "$raw" =~ /runs/([0-9]+) ]]; then
	echo "${BASH_REMATCH[1]}"
	exit 0
fi
if [[ "$raw" =~ ^[0-9]+$ ]]; then
	echo "$raw"
	exit 0
fi
if [ -n "$raw" ]; then
	echo "::error::artifacts_run must be a run id or a run URL, got: ${raw}" >&2
	exit 1
fi
if [ "${GITHUB_EVENT_NAME:-}" != "workflow_dispatch" ]; then
	echo "${GITHUB_RUN_ID:?}"
	exit 0
fi

id="$(gh api "repos/${GITHUB_REPOSITORY}/actions/artifacts?name=${artifact}&per_page=100" \
	--jq ".artifacts[] | select(.expired | not)
	      | select(.workflow_run.head_branch == \"${GITHUB_REF_NAME}\")
	      | .workflow_run.id" | head -n 1)"
if [ -z "$id" ]; then
	echo "::error::no run on ${GITHUB_REF_NAME} holds the artifact ${artifact}; pass artifacts_run" >&2
	exit 1
fi
echo "using artifacts of run ${id}" >&2
echo "$id"
