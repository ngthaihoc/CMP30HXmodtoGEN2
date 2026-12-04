#!/usr/bin/env bash
set -euo pipefail

commit_sha="${GITHUB_SHA:-}"
repo="${GITHUB_REPOSITORY:-}"
sandbox_url="${SANDBOX_WORKER_URL:-}"
wrangler_version="${WRANGLER_VERSION:-4.166.0}"
worker_dir="${WORKER_DIR:-worker/vga-reports}"
smoke_retries="${SMOKE_RETRIES:-3}"
smoke_retry_delay="${SMOKE_RETRY_DELAY:-2}"

GH_BIN="${GH_BIN:-gh}"
CURL_BIN="${CURL_BIN:-curl}"
WRANGLER_BIN="${WRANGLER_BIN:-}"

write_summary() {
  local status_text="$1"
  local new_ver="$2"
  local prev_ver="$3"
  local detail="$4"
  if [[ -z "${GITHUB_STEP_SUMMARY:-}" ]]; then
    return 0
  fi
  {
    echo "### Sandbox Worker Deployment"
    echo "- **Status:** ${status_text}"
    echo "- **Commit:** \`${commit_sha}\`"
    echo "- **New Version ID:** \`${new_ver}\`"
    echo "- **Previous Version ID:** \`${prev_ver}\`"
    echo "- **Detail:** ${detail}"
    if [[ "$status_text" == "FAILED" && "$prev_ver" != "none" && -n "$prev_ver" ]]; then
      echo "- **Rollback command:** \`npx wrangler@${wrangler_version} rollback ${prev_ver} --env sandbox\` (run inside \`${worker_dir}\`)"
    fi
    echo ""
  } >> "$GITHUB_STEP_SUMMARY"
}

if [[ -z "$commit_sha" || -z "$repo" ]]; then
  echo "ERROR: GITHUB_SHA and GITHUB_REPOSITORY must be set." >&2
  exit 2
fi

main_head="$("$GH_BIN" api "repos/${repo}/commits/main" --jq .sha)"
if [[ "$main_head" != "$commit_sha" ]]; then
  echo "Skipping sandbox deploy: commit ${commit_sha} is not current main HEAD (${main_head})."
  write_summary "SKIPPED" "none" "none" "Commit \`${commit_sha}\` is superseded by main HEAD \`${main_head}\`."
  exit 0
fi

if [[ -z "${CLOUDFLARE_API_TOKEN:-}" || -z "${CLOUDFLARE_ACCOUNT_ID:-}" || -z "$sandbox_url" ]]; then
  echo "ERROR: CLOUDFLARE_API_TOKEN, CLOUDFLARE_ACCOUNT_ID, and SANDBOX_WORKER_URL must be configured in the sandbox environment." >&2
  write_summary "FAILED" "none" "none" "Missing required Cloudflare credentials or SANDBOX_WORKER_URL."
  exit 1
fi

if [[ ! "$sandbox_url" =~ ^https:// ]]; then
  echo "ERROR: SANDBOX_WORKER_URL must start with https:// (got '${sandbox_url}')." >&2
  write_summary "FAILED" "none" "none" "Invalid SANDBOX_WORKER_URL."
  exit 1
fi

wrangler_toml="${worker_dir}/wrangler.toml"
if [[ ! -s "$wrangler_toml" ]]; then
  echo "ERROR: Missing ${wrangler_toml}." >&2
  exit 1
fi
if ! grep -Fq '[env.sandbox]' "$wrangler_toml" || ! grep -Fq 'TARGET_REPO = "ngthaihoc/vga-report-sandbox"' "$wrangler_toml"; then
  echo "ERROR: ${wrangler_toml} does not configure [env.sandbox] targeting ngthaihoc/vga-report-sandbox." >&2
  write_summary "FAILED" "none" "none" "wrangler.toml sandbox configuration check failed."
  exit 1
fi
if grep -Fq 'REPLACE_WITH_PROD_REPORTS_KV_ID' <(awk '/^\[env\.sandbox\]/{flag=1} flag' "$wrangler_toml"); then
  echo "ERROR: [env.sandbox] in ${wrangler_toml} has an unconfigured KV placeholder." >&2
  write_summary "FAILED" "none" "none" "Sandbox KV namespace placeholder detected."
  exit 1
fi

run_wrangler() {
  if [[ -n "$WRANGLER_BIN" ]]; then
    (cd "$worker_dir" && "$WRANGLER_BIN" "$@")
  else
    (cd "$worker_dir" && npm exec --yes --package="wrangler@${wrangler_version}" -- wrangler "$@")
  fi
}

prev_version_id="none"
set +e
deployments_out="$(run_wrangler deployments list --env sandbox 2>&1)"
deployments_rc=$?
set -e
if [[ $deployments_rc -eq 0 ]]; then
  extracted_prev="$(printf '%s\n' "$deployments_out" | grep -Eo '[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}' | tail -n 1 || true)"
  if [[ -n "$extracted_prev" ]]; then
    prev_version_id="$extracted_prev"
  fi
fi

deploy_out="$(run_wrangler deploy --env sandbox 2>&1)"
printf '%s\n' "$deploy_out"
new_version_id="$(printf '%s\n' "$deploy_out" | grep -Eo 'Current Version ID:[[:space:]]*[0-9a-f-]+' | awk '{print $NF}' | tail -n 1 || true)"
if [[ -z "$new_version_id" ]]; then
  new_version_id="$(printf '%s\n' "$deploy_out" | grep -Eo '[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}' | tail -n 1 || true)"
fi
if [[ -z "$new_version_id" ]]; then
  new_version_id="unknown"
fi

base_url="${sandbox_url%/}"
tmp_dir="$(mktemp -d)"
cleanup() {
  rm -rf -- "$tmp_dir"
}
trap cleanup EXIT

check_endpoint() {
  local path="$1"
  local validator_js="$2"
  local body_file="${tmp_dir}/resp.json"
  local attempt=1
  while [[ $attempt -le $smoke_retries ]]; do
    local http_code="000"
    http_code="$("$CURL_BIN" -sS -o "$body_file" -w '%{http_code}' "${base_url}${path}" || true)"
    if [[ "$http_code" == "200" ]] && node -e "$validator_js" "$body_file" >/dev/null 2>&1; then
      return 0
    fi
    if [[ $attempt -lt $smoke_retries ]]; then
      sleep "$smoke_retry_delay"
    fi
    attempt=$((attempt + 1))
  done
  return 1
}

health_js='const fs=require("fs"); const d=JSON.parse(fs.readFileSync(process.argv[1],"utf8")); if (d.ok !== true) process.exit(1);'
caps_js='const fs=require("fs"); const d=JSON.parse(fs.readFileSync(process.argv[1],"utf8")); if (d.ok !== true || !Array.isArray(d.schema_versions) || !d.schema_versions.includes(1) || !d.schema_versions.includes(2)) process.exit(1);'

if ! check_endpoint "/healthz" "$health_js"; then
  echo "ERROR: Sandbox smoke test failed on GET ${base_url}/healthz" >&2
  if [[ "$prev_version_id" != "none" ]]; then
    echo "Rollback command: npx wrangler@${wrangler_version} rollback ${prev_version_id} --env sandbox" >&2
  fi
  write_summary "FAILED" "$new_version_id" "$prev_version_id" "Smoke test failed on \`/healthz\`."
  exit 1
fi

if ! check_endpoint "/v1/capabilities" "$caps_js"; then
  echo "ERROR: Sandbox smoke test failed on GET ${base_url}/v1/capabilities (expected schema_versions 1 and 2)" >&2
  if [[ "$prev_version_id" != "none" ]]; then
    echo "Rollback command: npx wrangler@${wrangler_version} rollback ${prev_version_id} --env sandbox" >&2
  fi
  write_summary "FAILED" "$new_version_id" "$prev_version_id" "Smoke test failed on \`/v1/capabilities\`."
  exit 1
fi

write_summary "PASS" "$new_version_id" "$prev_version_id" "Deployed and verified \`/healthz\` and \`/v1/capabilities\`."
echo "Sandbox deploy PASS: version ${new_version_id} (previous: ${prev_version_id})."
