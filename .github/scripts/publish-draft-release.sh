#!/usr/bin/env bash
set -euo pipefail

usage() {
  cat >&2 <<'EOF'
Usage: publish-draft-release.sh --tag <tag> --package-dir <dir> [--commit <sha>] [--run-id <id>] [--repo <owner/repo>]
EOF
}

tag=""
pkg_dir=""
commit_sha="${GITHUB_SHA:-unknown}"
run_id="${GITHUB_RUN_ID:-unknown}"
repo="${GITHUB_REPOSITORY:-}"
GH_BIN="${GH_BIN:-gh}"

while [[ $# -gt 0 ]]; do
  case "$1" in
    --tag)
      tag="${2:-}"
      shift 2
      ;;
    --package-dir)
      pkg_dir="${2:-}"
      shift 2
      ;;
    --commit)
      commit_sha="${2:-}"
      shift 2
      ;;
    --run-id)
      run_id="${2:-}"
      shift 2
      ;;
    --repo)
      repo="${2:-}"
      shift 2
      ;;
    -h|--help)
      usage
      exit 0
      ;;
    *)
      echo "Unknown argument: $1" >&2
      usage
      exit 2
      ;;
  esac
done

if [[ -z "$tag" || -z "$pkg_dir" || -z "$repo" ]]; then
  echo "Missing required arguments (--tag, --package-dir, and --repo or GITHUB_REPOSITORY)." >&2
  usage
  exit 2
fi

if [[ "$tag" =~ ^v4\.[0-9]+\.[0-9]+(-(alpha\.|rc\.?)[1-9][0-9]*)?$ ]]; then
  archive_name="CMP-Unlock-Linux-$tag.tar.gz"
  payloads=(CMPUnlock.exe "$archive_name")
elif [[ "$tag" =~ ^v3\.[0-9]+\.[0-9]+([.-][a-zA-Z0-9.-]+)?$ ]]; then
  archive_name="CMP-Unlock-$tag.zip"
  payloads=("$archive_name")
else
  echo "Invalid release tag '$tag'." >&2
  exit 1
fi

# Check the actual allowlisted files. Never accept a manifest with missing or additional entries.
assets=("${payloads[@]}" SHA256SUMS.txt)
asset_paths=()
for asset in "${assets[@]}"; do
  [[ -s "$pkg_dir/$asset" && -f "$pkg_dir/$asset" ]] || { echo "Missing $asset" >&2; exit 1; }
  asset_paths+=("$pkg_dir/$asset")
done
(cd "$pkg_dir" && sha256sum -- "${payloads[@]}" | awk '{sub(/^\*/, "", $2); print $1 "  " $2}' | cmp - SHA256SUMS.txt)
manifest="$(cat "$pkg_dir/SHA256SUMS.txt")"
draft_flags=(--draft --verify-tag)
if [[ "$tag" == *-* ]]; then
  draft_flags+=(--prerelease)
fi

write_summary() {
  local status_text="$1"
  local detail="$2"
  if [[ -z "${GITHUB_STEP_SUMMARY:-}" ]]; then
    return 0
  fi
  {
    echo "### Draft Release (${tag})"
    echo "- **Status:** ${status_text}"
    echo "- **Commit:** \`${commit_sha}\`"
    echo "- **Run ID:** \`${run_id}\`"
    echo '    SHA-256'
    printf '%s\n' "$manifest" | sed 's/^/    /'
    echo "- **Detail:** ${detail}"
    echo ""
  } >> "$GITHUB_STEP_SUMMARY"
}

tmp_dir="$(mktemp -d)"
cleanup() {
  rm -rf -- "$tmp_dir"
}
trap cleanup EXIT

releases_json="${tmp_dir}/releases.json"
"$GH_BIN" api "repos/${repo}/releases?per_page=100" --paginate > "$releases_json"

release_info="$(node - "$releases_json" "$tag" <<'NODE'
const fs = require('fs');
const raw = fs.readFileSync(process.argv[2], 'utf8').trim();
const tag = process.argv[3];
let items = [];
if (raw) {
  try {
    const parsed = JSON.parse(raw);
    items = Array.isArray(parsed) ? parsed : [parsed];
  } catch {
    // gh api --paginate may concatenate JSON arrays as `[...][...]`
    const normalized = `[${raw.replace(/\]\s*\[/g, ',')}]`;
    const pages = JSON.parse(normalized);
    items = pages.flat();
  }
}
const match = items.find((r) => r && r.tag_name === tag);
if (!match) {
  process.stdout.write('FOUND=0\n');
  process.exit(0);
}
const names = Array.isArray(match.assets) ? match.assets.map((a) => a.name).join(',') : '';
process.stdout.write(`FOUND=1\nDRAFT=${Boolean(match.draft)}\nASSETS=${names}\n`);
NODE
)"

found=0
is_draft="true"
existing_assets=""
while IFS='=' read -r k v; do
  case "$k" in
    FOUND) found="$v" ;;
    DRAFT) is_draft="$v" ;;
    ASSETS) existing_assets="$v" ;;
  esac
done <<< "$release_info"

if [[ "$found" == "0" ]]; then
  notes=$(cat <<EOF
- **Commit:** \`${commit_sha}\`
- **Workflow Run ID:** \`${run_id}\`
- **Hardware Acceptance:** Pending CMP 30HX/40HX, reboot, sleep/wake, and rollback verification for the following SHA-256 checksums (see \`docs/specs/cmp-release-acceptance-2026-11-20.md\`).

$(printf '%s\n' "$manifest" | sed 's/^/    /')
EOF
)
  "$GH_BIN" release create "$tag" "${asset_paths[@]}" \
    --repo "$repo" "${draft_flags[@]}" \
    --generate-notes \
    --notes "$notes"
  write_summary "CREATED_DRAFT" "Created new draft release with verified assets."
  echo "Created draft release $tag with ${#assets[@]} verified assets."
  exit 0
fi

dl_dir="${tmp_dir}/downloaded"
mkdir -p "$dl_dir"

has_asset() {
  local target="$1"
  IFS=',' read -ra arr <<< "$existing_assets"
  for item in "${arr[@]}"; do
    if [[ "$item" == "$target" ]]; then
      return 0
    fi
  done
  return 1
}

missing_files=()
for asset_name in "${assets[@]}"; do
  local_path="$pkg_dir/$asset_name"
  expected_sha="$(sha256sum "$local_path" | awk '{print $1}')"
  if has_asset "$asset_name"; then
    "$GH_BIN" release download "$tag" --repo "$repo" --pattern "$asset_name" --dir "$dl_dir" --clobber
    if [[ ! -s "${dl_dir}/${asset_name}" ]]; then
      echo "ERROR: Downloaded asset ${asset_name} is missing or empty." >&2
      write_summary "FAILED" "Downloaded asset \`${asset_name}\` is missing or empty."
      exit 1
    fi
    actual_sha="$(sha256sum "${dl_dir}/${asset_name}" | awk '{print $1}')"
    if [[ "$actual_sha" != "$expected_sha" ]]; then
      echo "ERROR: Checksum conflict for existing asset '${asset_name}' on release '${tag}':" >&2
      echo "  Expected (verified artifact): ${expected_sha}" >&2
      echo "  Existing (GitHub release):    ${actual_sha}" >&2
      write_summary "FAILED" "Checksum conflict for \`${asset_name}\`: expected \`${expected_sha}\`, release has \`${actual_sha}\`."
      exit 1
    fi
  else
    missing_files+=("$local_path")
  fi
done

if [[ "$is_draft" == "false" ]]; then
  if [[ ${#missing_files[@]} -gt 0 ]]; then
    echo "ERROR: Published release '${tag}' is missing expected asset(s); refusing to modify a published release." >&2
    write_summary "FAILED" "Published release is missing expected asset(s)."
    exit 1
  fi
  write_summary "VERIFIED_PUBLISHED" "Published release already exists and all assets match verified checksums."
  echo "Verified published release ${tag}; all assets match SHA-256."
  exit 0
fi

if [[ ${#missing_files[@]} -eq 0 ]]; then
  write_summary "VERIFIED_DRAFT" "Draft release already exists with all verified assets."
  echo "Idempotent check passed: draft release ${tag} already has matching assets."
  exit 0
fi

"$GH_BIN" release upload "$tag" "${missing_files[@]}" --repo "$repo"
write_summary "COMPLETED_DRAFT" "Uploaded missing asset(s) to existing draft release without overwriting existing matching assets."
echo "Completed draft release ${tag} by uploading missing asset(s)."
