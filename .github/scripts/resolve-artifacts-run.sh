#!/usr/bin/env bash
# Resolve the run whose artifacts a manager/publish job should download.
#
#   resolve-artifacts-run.sh <input> <artifact-name>
#
# <input> may be a run id, a run URL (.../actions/runs/<id>[/...]), a branch
# name or empty. A branch name means the newest run on that branch that still
# holds <artifact-name>. Empty means this run when the workflow was called by
# another workflow, and the dispatching branch when it was run by hand.
# Prints the id on stdout.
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
if [ -z "$raw" ] && [ "${GITHUB_EVENT_NAME:-}" != "workflow_dispatch" ]; then
	echo "${GITHUB_RUN_ID:?}"
	exit 0
fi
branch="${raw:-${GITHUB_REF_NAME:?}}"
if ! [[ "$branch" =~ ^[A-Za-z0-9._/-]+$ ]]; then
	echo "::error::artifacts_run must be a run id, a run URL or a branch name, got: ${raw}" >&2
	exit 1
fi

id="$(gh api "repos/${GITHUB_REPOSITORY}/actions/artifacts?name=${artifact}&per_page=100" \
	--jq ".artifacts[] | select(.expired | not)
	      | select(.workflow_run.head_branch == \"${branch}\")
	      | .workflow_run.id" | head -n 1)"
if [ -z "$id" ]; then
	echo "::error::no run on ${branch} holds the artifact ${artifact}; pass artifacts_run" >&2
	exit 1
fi
echo "using artifacts of run ${id}" >&2
echo "$id"
