#!/usr/bin/env bash
set -euo pipefail

if [[ $# -ne 1 || -z "${1:-}" ]]; then
  echo "Usage: Verify-Package-Smoke.sh <package-dir>" >&2
  exit 2
fi

pkg_dir="$1"
commit_sha="${GITHUB_SHA:-local}"
zip_name="unknown"
zip_sha256="unknown"
failed_step=""

write_summary() {
  local status_text="$1"
  if [[ -z "${GITHUB_STEP_SUMMARY:-}" ]]; then
    return 0
  fi
  {
    echo "### Package Smoke Test (Linux)"
    echo "- **Status:** ${status_text}"
    echo "- **Commit:** \`${commit_sha}\`"
    echo "- **Archive:** \`${zip_name}\`"
    echo "- **SHA-256:** \`${zip_sha256}\`"
    if [[ -n "$failed_step" ]]; then
      echo "- **Failure detail:** ${failed_step}"
    fi
    echo ""
  } >> "$GITHUB_STEP_SUMMARY"
}

extract_dir="$(mktemp -d)"
cleanup() {
  rm -rf -- "$extract_dir"
}
on_error() {
  local exit_code=$?
  if [[ -z "$failed_step" ]]; then
    failed_step="Unexpected error at line $1 (exit $exit_code)"
  fi
  write_summary "FAILED"
  exit "$exit_code"
}
trap cleanup EXIT
trap 'on_error $LINENO' ERR

read_magic_hex() {
  local file_path="$1"
  local byte_count="$2"
  dd if="$file_path" bs=1 count="$byte_count" 2>/dev/null | od -An -tx1 | tr -d ' \n'
}

sha256_manifest() {
  sha256sum -- "$@" | awk '{sub(/^\*/, "", $2); print $1 "  " $2}'
}

failed_step="Locate package artifacts"
if [[ ! -d "$pkg_dir" ]]; then
  echo "ERROR: Package directory not found: $pkg_dir" >&2
  exit 1
fi
if [[ ! -s "${pkg_dir}/SHA256SUMS.txt" ]]; then
  echo "ERROR: Missing SHA256SUMS.txt in $pkg_dir" >&2
  exit 1
fi

verify_legacy_zip() {
shopt -s nullglob
zips=("${pkg_dir}"/CMP-Unlock-*.zip)
shopt -u nullglob
if [[ ${#zips[@]} -ne 1 ]]; then
  echo "ERROR: Expected exactly 1 CMP-Unlock-*.zip in $pkg_dir, found ${#zips[@]}" >&2
  exit 1
fi
zip_path="${zips[0]}"
zip_name="$(basename "$zip_path")"

failed_step="Verify SHA-256 checksum"
(cd "$pkg_dir" && sha256sum -c SHA256SUMS.txt)
zip_sha256="$(awk '{print $1}' "${pkg_dir}/SHA256SUMS.txt")"

find_python() {
  for candidate in python3 python; do
    if command -v "$candidate" >/dev/null 2>&1 && "$candidate" -c "import zipfile" >/dev/null 2>&1; then
      echo "$candidate"
      return 0
    fi
  done
  return 1
}

failed_step="Extract ZIP archive"
if [[ "$(uname -s)" == MINGW* || "$(uname -s)" == MSYS* || "$(uname -s)" == CYGWIN* ]] && command -v powershell.exe >/dev/null 2>&1; then
  win_zip="$zip_path"
  win_dest="$extract_dir"
  if command -v cygpath >/dev/null 2>&1; then
    win_zip="$(cygpath -w "$zip_path")"
    win_dest="$(cygpath -w "$extract_dir")"
  fi
  powershell.exe -NoProfile -Command "Add-Type -AssemblyName System.IO.Compression.FileSystem; [System.IO.Compression.ZipFile]::ExtractToDirectory('$win_zip', '$win_dest')"
  chmod +x "${extract_dir}/linux-mmio/mmio_injector" "${extract_dir}/Setup_CMP30HX_LinuxAIO.sh" 2>/dev/null || true
elif command -v unzip >/dev/null 2>&1; then
  unzip -q "$zip_path" -d "$extract_dir"
elif py_bin="$(find_python)"; then
  "$py_bin" - "$zip_path" "$extract_dir" <<'PY'
import os
import sys
import zipfile

zip_path, dest = sys.argv[1], sys.argv[2]
with zipfile.ZipFile(zip_path, 'r') as zf:
    for info in zf.infolist():
        out_path = zf.extract(info, dest)
        perm = (info.external_attr >> 16) & 0o777
        if perm and not info.is_dir():
            os.chmod(out_path, perm)
PY
elif command -v powershell.exe >/dev/null 2>&1; then
  win_zip="$zip_path"
  win_dest="$extract_dir"
  if command -v cygpath >/dev/null 2>&1; then
    win_zip="$(cygpath -w "$zip_path")"
    win_dest="$(cygpath -w "$extract_dir")"
  fi
  powershell.exe -NoProfile -Command "Add-Type -AssemblyName System.IO.Compression.FileSystem; [System.IO.Compression.ZipFile]::ExtractToDirectory('$win_zip', '$win_dest')"
  chmod +x "${extract_dir}/linux-mmio/mmio_injector" "${extract_dir}/Setup_CMP30HX_LinuxAIO.sh" 2>/dev/null || true
else
  echo "ERROR: No 'unzip', working 'python', or 'powershell.exe' available" >&2
  exit 1
fi

for pe in \
  windows-v3.0/release/40HXInstaller.exe \
  windows-v3.0/release/40HXCheck.exe \
  windows-v3.0/release/40HXUninstaller.exe \
  windows-v3.0/release/UnlockRiotGame.exe \
  windows-v3.0/release/FixCMP30HX_CSM.exe \
  windows-v3.0/release/UnlockAIO.exe \
  windows-v3.0/release/vgabench.exe \
  windows-v3.0/release/files/40HXUNLK.EFI; do
  failed_step="Verify PE header: $pe"
  full="${extract_dir}/${pe}"
  if [[ ! -s "$full" ]]; then
    echo "ERROR: Missing or empty $pe" >&2
    exit 1
  fi
  magic="$(read_magic_hex "$full" 2)"
  if [[ "$magic" != "4d5a" ]]; then
    echo "ERROR: Invalid PE MZ header in $pe (got '$magic')" >&2
    exit 1
  fi
done

for req in \
  README.md \
  README_EN.md \
  README_ZH.md \
  LICENSE \
  windows-v3.0/release/README.md \
  windows-v3.0/release/EFI应急修复指南.md \
  Setup_CMP30HX_WindowsAIO.bat \
  Setup_CMP30HX_LinuxAIO.sh \
  Setup_ReBar_CMP30HX.bat \
  Fix_CMP30HX_CSM_Error43.bat \
  Launch_WebUI.bat \
  Collect_VGA_Report.bat \
  windows-v3.0/release/RunUnlock.bat \
  windows-v3.0/release/make_usb_efi.bat \
  windows-v3.0/release/files/WinRing0x64.sys \
  windows-v3.0/release/gen2/drivers/WinRing0x64.sys \
  windows-v3.0/release/gen2/drivers/ThrottleStop.sys \
  windows-v3.0/release/web/index.html \
  windows-v3.0/release/web/app.js \
  windows-v3.0/release/web/web-i18n.js \
  windows-v3.0/release/web/style.css \
  windows-v3.0/release/web/base.css \
  windows-v3.0/release/web/components.css \
  windows-v3.0/release/web/hud.css \
  windows-v3.0/release/web/panels.css \
  select_default_GPU/select_default_GPU.bat \
  select_default_GPU/LICENSE \
  select_default_GPU/README.md \
  windows-v3.0/tools/rebar30hx/NvStrapsReBar.exe \
  windows-v3.0/tools/rebar30hx/NvStrapsReBar.ffs \
  windows-v3.0/tools/rebar30hx/nvidiaProfileInspector.exe \
  windows-v3.0/tools/rebar30hx/Enable_ReBAR_Turing.nip \
  scripts/Register-UnlockTask.ps1 \
  scripts/Register-ReBarTask.ps1 \
  scripts/Get-SysInfo.ps1 \
  scripts/Disable-ASPM.ps1 \
  scripts/Disable-NvidiaASPM.ps1 \
  scripts/Set-GpuPreference.ps1 \
  scripts/Set-UnityD3D12.ps1; do
  failed_step="Verify required asset: $req"
  if [[ ! -s "${extract_dir}/${req}" ]]; then
    echo "ERROR: Missing or empty required file: $req" >&2
    exit 1
  fi
done
}
shopt -s nullglob
archives=("$pkg_dir"/CMP-Unlock-Linux-*.tar.gz)
shopt -u nullglob
if [[ -e "$pkg_dir/CMPUnlock.exe" || ${#archives[@]} -ne 0 ]]; then
  failed_step="Verify v4 package manifest"
  [[ ${#archives[@]} -eq 1 ]]
  zip_name="$(basename "${archives[0]}")"
  [[ "$zip_name" =~ ^CMP-Unlock-Linux-[A-Za-z0-9._-]+\.tar\.gz$ ]]
  (cd "$pkg_dir" && sha256_manifest CMPUnlock.exe "$zip_name" | cmp - SHA256SUMS.txt)
  zip_sha256="$(awk 'NR == 2 {print $1}' "$pkg_dir/SHA256SUMS.txt")"
  [[ "$(read_magic_hex "$pkg_dir/CMPUnlock.exe" 2)" == 4d5a ]]
  failed_step="Check Linux archive contents"
  linux_files=(Setup_CMP30HX_LinuxAIO.sh LICENSE README.md README_EN.md README_ZH.md linux-mmio/mmio_injector)
  tar -tzf "${archives[0]}" | cmp - <(printf '%s\n' "${linux_files[@]}")
  tar -xzf "${archives[0]}" -C "$extract_dir" --no-same-owner
  for item in "${linux_files[@]}"; do
    [[ -f "$extract_dir/$item" && ! -L "$extract_dir/$item" && -s "$extract_dir/$item" ]]
  done
else
  verify_legacy_zip
fi
failed_step="Verify linux-mmio/mmio_injector executable and ELF header"
injector="${extract_dir}/linux-mmio/mmio_injector"
if [[ ! -s "$injector" ]]; then
  echo "ERROR: linux-mmio/mmio_injector is missing or empty" >&2
  exit 1
fi
if [[ "$(uname -s)" == "Linux" && ! -x "$injector" ]]; then
  echo "ERROR: linux-mmio/mmio_injector is not executable" >&2
  exit 1
fi
elf_magic="$(read_magic_hex "$injector" 4)"
if [[ "$elf_magic" != "7f454c46" ]]; then
  echo "ERROR: linux-mmio/mmio_injector is not a valid ELF binary (got '$elf_magic')" >&2
  exit 1
fi

if [[ "$(uname -s)" == "Linux" && "${SKIP_INJECTOR_EXEC:-0}" != "1" ]]; then
  failed_step="Run extracted linux-mmio/mmio_injector against mock BAR0 resource"
  bar0_file="${extract_dir}/.smoke-bar0.bin"
  truncate -s 1048576 "$bar0_file"
  printf '\001\000\000\026' | dd of="$bar0_file" conv=notrunc status=none
  if ! injector_out="$("$injector" "$bar0_file" 2>&1)"; then
    echo "ERROR: mmio_injector failed to execute: $injector_out" >&2
    exit 1
  fi
  if ! grep -Fq '[OK] Da inject MMIO' <<< "$injector_out"; then
    echo "ERROR: mmio_injector smoke failed: $injector_out" >&2
    exit 1
  fi
  rm -f -- "$bar0_file"
fi

failed_step="Run extracted Setup_CMP30HX_LinuxAIO.sh mock install and uninstall"
linux_aio="${extract_dir}/Setup_CMP30HX_LinuxAIO.sh"
status_file="${extract_dir}/.smoke-status.txt"
bash -n "$linux_aio"
bash "$linux_aio" -test --no-root --status-file="$status_file" >/dev/null
grep -Fx 'STATUS_CODE=GEN2_SUCCESS' "$status_file"
bash "$linux_aio" -test --no-root --status-file="$status_file" --uninstall >/dev/null
grep -Fx 'STATUS_CODE=UNINSTALLED' "$status_file"

failed_step=""
write_summary "PASS"
echo "PASS Linux package-smoke: ${zip_name} (${zip_sha256})"
