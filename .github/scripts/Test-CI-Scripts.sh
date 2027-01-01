#!/usr/bin/env bash
set -euo pipefail

repo_root="$(cd "$(dirname "$0")/../.." && pwd)"
cd "$repo_root"

scratch="$(mktemp -d)"
cleanup() {
  rm -rf -- "$scratch"
}
trap cleanup EXIT

win_dir="${scratch}/win-build"
linux_dir="${scratch}/linux-build"
mkdir -p "$win_dir" "$linux_dir"

for exe in 40HXInstaller.exe 40HXCheck.exe 40HXUninstaller.exe UnlockRiotGame.exe FixCMP30HX_CSM.exe UnlockAIO.exe vgabench.exe; do
  cp -f "windows-v3.0/release/${exe}" "${win_dir}/${exe}"
done
skip_injector_exec=0
if [[ "$(uname -s)" == "Linux" ]] && command -v gcc >/dev/null 2>&1; then
  mock_c="${scratch}/mock_mmio.c"
  cat > "$mock_c" <<'C'
#include <stdio.h>
int main(void) {
  puts("[OK] Da inject MMIO (mock)");
  return 0;
}
C
  gcc -std=c11 -O2 "$mock_c" -o "${linux_dir}/mmio_injector"
else
  printf '\177ELFmock-linux-injector' > "${linux_dir}/mmio_injector"
  chmod +x "${linux_dir}/mmio_injector"
  if [[ "$(uname -s)" == "Linux" ]]; then
    skip_injector_exec=1
  fi
fi

# 1. package-release.sh rejects PR merge ref labels containing '/'
if bash .github/scripts/package-release.sh \
  --label "123/merge" \
  --windows-dir "$win_dir" \
  --linux-dir "$linux_dir" \
  --out-dir "${scratch}/out-bad-label" >/dev/null 2>&1; then
  echo "FAIL package-release.sh accepted label containing '/'" >&2
  exit 1
fi
echo "PASS package-release.sh rejects label containing '/'"

# 2. package-release.sh fails when a freshly built Windows EXE is missing even though repo has tracked EXEs
win_missing="${scratch}/win-missing"
cp -r "$win_dir" "$win_missing"
rm -f "${win_missing}/UnlockAIO.exe"
if bash .github/scripts/package-release.sh \
  --label "pr-1-missing" \
  --windows-dir "$win_missing" \
  --linux-dir "$linux_dir" \
  --out-dir "${scratch}/out-missing-exe" >/dev/null 2>&1; then
  echo "FAIL package-release.sh succeeded despite missing UnlockAIO.exe in windows-dir" >&2
  exit 1
fi
echo "PASS package-release.sh catches missing freshly built Windows EXE"

# 3. package-release.sh fails when mmio_injector is not ELF
linux_bad="${scratch}/linux-bad"
mkdir -p "$linux_bad"
printf 'not-an-elf' > "${linux_bad}/mmio_injector"
if bash .github/scripts/package-release.sh \
  --label "pr-1-bad-elf" \
  --windows-dir "$win_dir" \
  --linux-dir "$linux_bad" \
  --out-dir "${scratch}/out-bad-elf" >/dev/null 2>&1; then
  echo "FAIL package-release.sh accepted non-ELF mmio_injector" >&2
  exit 1
fi
echo "PASS package-release.sh rejects non-ELF mmio_injector"

# 4. package-release.sh succeeds on valid inputs and Verify-Package-Smoke.sh passes
pkg_out="${scratch}/pkg-ok"
summary_file="${scratch}/summary.md"
GITHUB_STEP_SUMMARY="$summary_file" bash .github/scripts/package-release.sh \
  --label "v3.5.0-rc2" \
  --windows-dir "$win_dir" \
  --linux-dir "$linux_dir" \
  --out-dir "$pkg_out"
test -s "${pkg_out}/CMP-Unlock-v3.5.0-rc2.zip"
test -s "${pkg_out}/SHA256SUMS.txt"
grep -Fq "CMP-Unlock-v3.5.0-rc2.zip" "$summary_file"

SKIP_INJECTOR_EXEC="$skip_injector_exec" GITHUB_STEP_SUMMARY="$summary_file" bash .github/scripts/Verify-Package-Smoke.sh "$pkg_out"
echo "PASS package-release.sh and Verify-Package-Smoke.sh on valid package"

# 5. Verify-Package-Smoke.sh rejects tampered checksum
pkg_bad_sum="${scratch}/pkg-bad-sum"
cp -r "$pkg_out" "$pkg_bad_sum"
sed -i 's/^[0-9a-f]\{4\}/0000/' "${pkg_bad_sum}/SHA256SUMS.txt"
if bash .github/scripts/Verify-Package-Smoke.sh "$pkg_bad_sum" >/dev/null 2>&1; then
  echo "FAIL Verify-Package-Smoke.sh accepted tampered SHA256SUMS.txt" >&2
  exit 1
fi
echo "PASS Verify-Package-Smoke.sh rejects checksum mismatch"

# 6. Verify-Package-Smoke.sh rejects ZIP missing Web UI / EFI / driver asset
pkg_missing_asset="${scratch}/pkg-missing-asset"
stage_missing="${scratch}/stage-missing"
mkdir -p "$pkg_missing_asset" "$stage_missing"
if command -v unzip >/dev/null 2>&1 && command -v zip >/dev/null 2>&1; then
  unzip -q "${pkg_out}/CMP-Unlock-v3.5.0-rc2.zip" -d "$stage_missing"
  rm -f "${stage_missing}/windows-v3.0/release/web/index.html"
  (cd "$stage_missing" && zip -qr "${pkg_missing_asset}/CMP-Unlock-v3.5.0-rc2.zip" .)
elif command -v powershell.exe >/dev/null 2>&1; then
  win_src="$(cygpath -w "${pkg_out}/CMP-Unlock-v3.5.0-rc2.zip")"
  win_stage="$(cygpath -w "$stage_missing")"
  win_dst="$(cygpath -w "${pkg_missing_asset}/CMP-Unlock-v3.5.0-rc2.zip")"
  powershell.exe -NoProfile -Command "
    Add-Type -AssemblyName System.IO.Compression.FileSystem
    [System.IO.Compression.ZipFile]::ExtractToDirectory('$win_src', '$win_stage')
  "
  rm -f "${stage_missing}/windows-v3.0/release/web/index.html"
  powershell.exe -NoProfile -Command "
    Add-Type -AssemblyName System.IO.Compression, System.IO.Compression.FileSystem
    \$root = (Resolve-Path -LiteralPath '$win_stage').Path.TrimEnd('\')
    \$zip = [System.IO.Compression.ZipFile]::Open('$win_dst', [System.IO.Compression.ZipArchiveMode]::Create)
    try {
      foreach (\$f in Get-ChildItem -LiteralPath \$root -Recurse -File) {
        \$rel = \$f.FullName.Substring(\$root.Length + 1).Replace('\', '/')
        [System.IO.Compression.ZipFileExtensions]::CreateEntryFromFile(\$zip, \$f.FullName, \$rel) | Out-Null
      }
    } finally { \$zip.Dispose() }
  "
else
  echo "ERROR: Need zip/unzip or powershell.exe for missing-asset test" >&2
  exit 1
fi
(cd "$pkg_missing_asset" && sha256sum "CMP-Unlock-v3.5.0-rc2.zip" > SHA256SUMS.txt)
if bash .github/scripts/Verify-Package-Smoke.sh "$pkg_missing_asset" >/dev/null 2>&1; then
  echo "FAIL Verify-Package-Smoke.sh accepted ZIP missing Web UI index.html" >&2
  exit 1
fi
echo "PASS Verify-Package-Smoke.sh rejects ZIP missing required Web UI asset"

# 7. publish-draft-release.sh idempotency & conflict tests with stub gh
gh_state="${scratch}/gh-state"
mkdir -p "${gh_state}/assets"
stub_gh="${scratch}/stub-gh.sh"
cat > "$stub_gh" <<'EOF'
#!/usr/bin/env bash
set -euo pipefail
state_dir="${STUB_GH_STATE}"
echo "$*" >> "${state_dir}/calls.log"
cmd="${1:-}"
sub="${2:-}"

if [[ "$cmd" == "api" ]]; then
  cat "${state_dir}/releases.json"
  exit 0
fi

if [[ "$cmd" == "release" && "$sub" == "create" ]]; then
  shift 2
  tag="$1"
  shift
  names=""
  while [[ $# -gt 0 && "$1" != --* ]]; do
    name="$(basename "$1")"
    cp -f "$1" "${state_dir}/assets/$name"
    names+="${names:+,}{\"name\":\"$name\"}"
    shift
  done
  [[ " $* " == *" --draft "* && " $* " == *" --verify-tag "* ]] || exit 98
  printf '[{"tag_name":"%s","draft":true,"assets":[%s]}]\n' "$tag" "$names" > "${state_dir}/releases.json"
  exit 0
fi

if [[ "$cmd" == "release" && "$sub" == "download" ]]; then
  shift 2
  tag="$1"; shift
  pattern=""; dir=""
  while [[ $# -gt 0 ]]; do
    case "$1" in
      --pattern) pattern="$2"; shift 2 ;;
      --dir) dir="$2"; shift 2 ;;
      --repo) shift 2 ;;
      --clobber) shift ;;
      *) shift ;;
    esac
  done
  cp -f "${state_dir}/assets/${pattern}" "${dir}/${pattern}"
  exit 0
fi

if [[ "$cmd" == "release" && "$sub" == "upload" ]]; then
  shift 2
  tag="$1"; shift
  for arg in "$@"; do
    if [[ "$arg" == "--clobber" ]]; then
      echo "ERROR: --clobber must not be used in publish-draft-release.sh" >&2
      exit 99
    fi
    if [[ "$arg" == "--repo" ]]; then
      break
    fi
    if [[ -f "$arg" ]]; then
      cp -f "$arg" "${state_dir}/assets/$(basename "$arg")"
    fi
  done
  exit 0
fi

echo "Unexpected stub gh invocation: $*" >&2
exit 1
EOF
chmod +x "$stub_gh"

echo '[]' > "${gh_state}/releases.json"
STUB_GH_STATE="$gh_state" GH_BIN="$stub_gh" GITHUB_REPOSITORY="ngthaihoc/CMP30HXmodtoGEN2" \
  bash .github/scripts/publish-draft-release.sh --tag "v3.5.0-rc2" --package-dir "$pkg_out"
test -s "${gh_state}/assets/CMP-Unlock-v3.5.0-rc2.zip"
test -s "${gh_state}/assets/SHA256SUMS.txt"

# Re-run on existing draft with both matching assets -> idempotent success
STUB_GH_STATE="$gh_state" GH_BIN="$stub_gh" GITHUB_REPOSITORY="ngthaihoc/CMP30HXmodtoGEN2" \
  bash .github/scripts/publish-draft-release.sh --tag "v3.5.0-rc2" --package-dir "$pkg_out"

# Simulate interrupted draft missing SHA256SUMS.txt -> uploads only missing file without --clobber
rm -f "${gh_state}/assets/SHA256SUMS.txt"
echo '[{"tag_name":"v3.5.0-rc2","draft":true,"assets":[{"name":"CMP-Unlock-v3.5.0-rc2.zip"}]}]' > "${gh_state}/releases.json"
STUB_GH_STATE="$gh_state" GH_BIN="$stub_gh" GITHUB_REPOSITORY="ngthaihoc/CMP30HXmodtoGEN2" \
  bash .github/scripts/publish-draft-release.sh --tag "v3.5.0-rc2" --package-dir "$pkg_out"
test -s "${gh_state}/assets/SHA256SUMS.txt"

# Checksum conflict -> must fail
printf 'tampered' > "${gh_state}/assets/SHA256SUMS.txt"
echo '[{"tag_name":"v3.5.0-rc2","draft":true,"assets":[{"name":"CMP-Unlock-v3.5.0-rc2.zip"},{"name":"SHA256SUMS.txt"}]}]' > "${gh_state}/releases.json"
if STUB_GH_STATE="$gh_state" GH_BIN="$stub_gh" GITHUB_REPOSITORY="ngthaihoc/CMP30HXmodtoGEN2" \
  bash .github/scripts/publish-draft-release.sh --tag "v3.5.0-rc2" --package-dir "$pkg_out" >/dev/null 2>&1; then
  echo "FAIL publish-draft-release.sh did not fail on checksum conflict" >&2
  exit 1
fi

# Published release with matching assets -> verifies without uploading
cp -f "${pkg_out}/SHA256SUMS.txt" "${gh_state}/assets/SHA256SUMS.txt"
echo '[{"tag_name":"v3.5.0-rc2","draft":false,"assets":[{"name":"CMP-Unlock-v3.5.0-rc2.zip"},{"name":"SHA256SUMS.txt"}]}]' > "${gh_state}/releases.json"
STUB_GH_STATE="$gh_state" GH_BIN="$stub_gh" GITHUB_REPOSITORY="ngthaihoc/CMP30HXmodtoGEN2" \
  bash .github/scripts/publish-draft-release.sh --tag "v3.5.0-rc2" --package-dir "$pkg_out"
echo "PASS publish-draft-release.sh create, idempotent rerun, interrupted upload, conflict, and published verify"

# 7b. A v4 package contains exactly one Windows binary, the Linux tarball and a manifest.
rust_dir="$scratch/rust"
v4_out="$scratch/v4"
mkdir -p "$rust_dir"
v4_build() {
  bash .github/scripts/package-release.sh --format v4 --label "$1" \
    --windows-dir "$rust_dir" --linux-dir "$2" --out-dir "$v4_out"
}
must_fail() {
  if "$@" >/dev/null 2>&1; then
    echo "FAIL unexpectedly succeeded: $*" >&2
    exit 1
  fi
}
must_fail v4_build ci-test "$linux_dir"
printf 'MZmock' > "$rust_dir/CMPUnlock.exe"
(cd "$rust_dir" && sha256sum -- CMPUnlock.exe | awk '{sub(/^\*/, "", $2); print $1 "  " $2}' > SHA256SUMS-rust.txt)
must_fail v4_build ci-test "$scratch/missing"
must_fail v4_build v4.999999.0 "$linux_dir"
v4_build ci-test "$linux_dir"
SKIP_INJECTOR_EXEC="$skip_injector_exec" bash .github/scripts/Verify-Package-Smoke.sh "$v4_out"
printf 'tampered' >> "$rust_dir/CMPUnlock.exe"
v4_out="$scratch/v4-invalid" must_fail v4_build ci-test "$linux_dir"
printf 'tampered' >> "$v4_out/CMPUnlock.exe"
must_fail bash .github/scripts/Verify-Package-Smoke.sh "$v4_out"

# Check prerelease flags, exact asset sets, reruns, conflicts, and published overwrite refusal.
for tag in v4.0.0-alpha.1 v4.0.0-rc1 v4.0.0-rc.1 v4.0.0; do
  dir="$scratch/$tag"
  mkdir -p "$dir"
  printf 'MZmock' > "$dir/CMPUnlock.exe"
  archive="CMP-Unlock-Linux-$tag.tar.gz"
  cp "$v4_out/CMP-Unlock-Linux-ci-test.tar.gz" "$dir/$archive"
  (cd "$dir" && sha256sum -- CMPUnlock.exe "$archive" | awk '{sub(/^\*/, "", $2); print $1 "  " $2}' > SHA256SUMS.txt)
  echo '[]' > "$gh_state/releases.json"
  : > "$gh_state/calls.log"
  publish_v4() {
    STUB_GH_STATE="$gh_state" GH_BIN="$stub_gh" \
      bash .github/scripts/publish-draft-release.sh --tag "$tag" --package-dir "$dir" --repo example/test
  }
  publish_v4
  publish_v4
  [[ "$(grep -c '^release create ' "$gh_state/calls.log")" == 1 ]]
  if [[ "$tag" == *-* ]]; then
    grep -q -- ' --prerelease ' "$gh_state/calls.log"
  else
    ! grep -q -- ' --prerelease ' "$gh_state/calls.log" || exit 1
  fi
  for asset in CMPUnlock.exe "$archive" SHA256SUMS.txt; do
    cmp "$dir/$asset" "$gh_state/assets/$asset"
  done
  printf 'bad' >> "$gh_state/assets/CMPUnlock.exe"
  must_fail publish_v4
  # Published release with missing asset or checksum mismatch must be refused.
  printf '[{"tag_name":"%s","draft":false,"assets":[{"name":"CMPUnlock.exe"},{"name":"%s"}]}]\n' "$tag" "$archive" > "$gh_state/releases.json"
  cp "$dir/CMPUnlock.exe" "$gh_state/assets/"
  must_fail publish_v4
  printf '[{"tag_name":"%s","draft":false,"assets":[{"name":"CMPUnlock.exe"},{"name":"%s"},{"name":"SHA256SUMS.txt"}]}]\n' "$tag" "$archive" > "$gh_state/releases.json"
  printf 'bad' >> "$gh_state/assets/CMPUnlock.exe"
  must_fail publish_v4
  cp "$dir/CMPUnlock.exe" "$gh_state/assets/"
  (cd "$dir" && sha256sum -- "$archive" | awk '{sub(/^\*/, "", $2); print $1 "  " $2}' > SHA256SUMS.txt)
  must_fail publish_v4
done
echo 'PASS v4 package, manifest, draft prerelease and conflict checks'
# 8. deploy-worker-sandbox.sh tests with stub gh, wrangler, curl and mock wrangler.toml
worker_mock="${scratch}/worker-mock"
mkdir -p "$worker_mock"
cat > "${worker_mock}/wrangler.toml" <<'TOML'
name = "cmp-vga-reports"
[env.sandbox]
name = "cmp-vga-reports-sandbox"
[env.sandbox.vars]
TARGET_REPO = "ngthaihoc/vga-report-sandbox"
[[env.sandbox.kv_namespaces]]
binding = "REPORTS"
id = "sandbox-dedicated-kv-id"
TOML

stub_gh_deploy="${scratch}/stub-gh-deploy.sh"
cat > "$stub_gh_deploy" <<'EOF'
#!/usr/bin/env bash
echo "${STUB_MAIN_HEAD}"
EOF
chmod +x "$stub_gh_deploy"

stub_wrangler="${scratch}/stub-wrangler.sh"
cat > "$stub_wrangler" <<'EOF'
#!/usr/bin/env bash
if [[ "${1:-}" == "deployments" ]]; then
  echo "Version(s): (100%) 11111111-1111-1111-1111-111111111111"
  exit 0
fi
if [[ "${1:-}" == "deploy" ]]; then
  echo "Uploaded cmp-vga-reports-sandbox"
  echo "Current Version ID: 22222222-2222-2222-2222-222222222222"
  exit 0
fi
exit 1
EOF
chmod +x "$stub_wrangler"

stub_curl="${scratch}/stub-curl.sh"
cat > "$stub_curl" <<'EOF'
#!/usr/bin/env bash
out_file=""
url=""
while [[ $# -gt 0 ]]; do
  case "$1" in
    -o) out_file="$2"; shift 2 ;;
    -w|-sS) shift; [[ "$1" == "%{http_code}" ]] && shift || true ;;
    http*) url="$1"; shift ;;
    *) shift ;;
  esac
done
if [[ "$url" == *"/healthz" ]]; then
  printf '%s' "${STUB_HEALTH_BODY:-{\"ok\":true}}" > "$out_file"
  printf '%s' "${STUB_HEALTH_CODE:-200}"
elif [[ "$url" == *"/v1/capabilities" ]]; then
  printf '%s' "${STUB_CAPS_BODY:-{\"ok\":true,\"schema_versions\":[1,2]}}" > "$out_file"
  printf '%s' "${STUB_CAPS_CODE:-200}"
else
  printf '404'
fi
EOF
chmod +x "$stub_curl"

deploy_summary="${scratch}/deploy-summary.md"

# 8a. Stale commit skips cleanly without deploying
STUB_MAIN_HEAD="bbbbbbb" GITHUB_SHA="aaaaaaa" GITHUB_REPOSITORY="ngthaihoc/CMP30HXmodtoGEN2" \
  GH_BIN="$stub_gh_deploy" WRANGLER_BIN="$stub_wrangler" CURL_BIN="$stub_curl" \
  WORKER_DIR="$worker_mock" GITHUB_STEP_SUMMARY="$deploy_summary" \
  bash .github/scripts/deploy-worker-sandbox.sh
grep -Fq "SKIPPED" "$deploy_summary"

# 8b. Head commit deploys and passes smoke checks
: > "$deploy_summary"
STUB_MAIN_HEAD="aaaaaaa" GITHUB_SHA="aaaaaaa" GITHUB_REPOSITORY="ngthaihoc/CMP30HXmodtoGEN2" \
  CLOUDFLARE_API_TOKEN="tok" CLOUDFLARE_ACCOUNT_ID="acc" SANDBOX_WORKER_URL="https://sandbox.example.workers.dev" \
  GH_BIN="$stub_gh_deploy" WRANGLER_BIN="$stub_wrangler" CURL_BIN="$stub_curl" \
  WORKER_DIR="$worker_mock" SMOKE_RETRIES=1 GITHUB_STEP_SUMMARY="$deploy_summary" \
  bash .github/scripts/deploy-worker-sandbox.sh
grep -Fq "22222222-2222-2222-2222-222222222222" "$deploy_summary"
grep -Fq "11111111-1111-1111-1111-111111111111" "$deploy_summary"

# 8c. Capabilities smoke failure exits non-zero and prints rollback command
: > "$deploy_summary"
if STUB_MAIN_HEAD="aaaaaaa" GITHUB_SHA="aaaaaaa" GITHUB_REPOSITORY="ngthaihoc/CMP30HXmodtoGEN2" \
  CLOUDFLARE_API_TOKEN="tok" CLOUDFLARE_ACCOUNT_ID="acc" SANDBOX_WORKER_URL="https://sandbox.example.workers.dev" \
  STUB_CAPS_BODY='{"ok":true,"schema_versions":[1]}' \
  GH_BIN="$stub_gh_deploy" WRANGLER_BIN="$stub_wrangler" CURL_BIN="$stub_curl" \
  WORKER_DIR="$worker_mock" SMOKE_RETRIES=1 GITHUB_STEP_SUMMARY="$deploy_summary" \
  bash .github/scripts/deploy-worker-sandbox.sh >/dev/null 2>&1; then
  echo "FAIL deploy-worker-sandbox.sh passed despite missing schema version 2" >&2
  exit 1
fi
grep -Fq "rollback 11111111-1111-1111-1111-111111111111 --env sandbox" "$deploy_summary"
echo "PASS deploy-worker-sandbox.sh stale skip, healthy deploy, and rollback guidance"
