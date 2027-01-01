#!/usr/bin/env bash
set -euo pipefail

usage() {
  cat >&2 <<'EOF'
Usage: package-release.sh --label <label> --windows-dir <dir> --linux-dir <dir> --out-dir <dir> [--ref <git-ref>] [--format v3|v4]
EOF
}

label=""
windows_dir=""
linux_dir=""
out_dir=""
git_ref="HEAD"
format=""
while [[ $# -gt 0 ]]; do
  case "$1" in
    --label)
      label="${2:-}"
      shift 2
      ;;
    --windows-dir)
      windows_dir="${2:-}"
      shift 2
      ;;
    --linux-dir)
      linux_dir="${2:-}"
      shift 2
      ;;
    --out-dir)
      out_dir="${2:-}"
      shift 2
      ;;
    --ref)
      git_ref="${2:-}"
      shift 2
      ;;
    --format)
      format="${2:-}"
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

if [[ -z "$label" || -z "$windows_dir" || -z "$linux_dir" || -z "$out_dir" ]]; then
  echo "Missing required arguments." >&2
  usage
  exit 2
fi

if [[ "$label" == *"/"* || "$label" == *".."* || ! "$label" =~ ^[A-Za-z0-9._-]+$ ]]; then
  echo "Invalid package label '$label': must match ^[A-Za-z0-9._-]+$ and not contain '/' or '..'." >&2
  exit 1
fi

case "$label" in
  v4.*) [[ "${format:-v4}" == v4 ]] || exit 2; format=v4 ;;
  v3.*) [[ "${format:-v3}" == v3 ]] || exit 2; format=v3 ;;
esac
[[ "${format:-v3}" == v3 || "$format" == v4 ]] || exit 2
commit_sha="$(git rev-parse --verify "${git_ref}^{commit}" 2>/dev/null || echo "${GITHUB_SHA:-unknown}")"
zip_name="CMP-Unlock-${label}.zip"
zip_sha256="not-generated"
failed_item=""

write_summary() {
  local status_text="$1"
  if [[ -z "${GITHUB_STEP_SUMMARY:-}" ]]; then
    return 0
  fi
  {
    echo "### Package Build (${label})"
    echo "- **Status:** ${status_text}"
    echo "- **Commit:** \`${commit_sha}\`"
    echo "- **Archive:** \`${zip_name}\`"
    echo "- **SHA-256:** \`${zip_sha256}\`"
    if [[ -n "$failed_item" ]]; then
      echo "- **Failure detail:** ${failed_item}"
    fi
    echo ""
  } >> "$GITHUB_STEP_SUMMARY"
}

stage_dir="$(mktemp -d)"
cleanup() {
  rm -rf -- "$stage_dir"
}
on_error() {
  local exit_code=$?
  if [[ -z "$failed_item" ]]; then
    failed_item="Unexpected error at line $1 (exit $exit_code)"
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

normalize_manifest_file() {
  awk '{sub(/^\*/, "", $2); print $1 "  " $2}' "$1"
}

require_nonempty_file() {
  local rel_path="$1"
  local full_path="${stage_dir}/${rel_path}"
  if [[ ! -s "$full_path" ]]; then
    failed_item="Missing or empty required package file: ${rel_path}"
    echo "ERROR: $failed_item" >&2
    return 1
  fi
}

mkdir -p "$out_dir"
abs_out_dir="$(cd "$out_dir" && pwd)"
if [[ "$format" == v4 ]]; then
  if [[ "$label" == v4.* ]]; then
    version="$(awk -F '"' '/^version[[:space:]]*=/ {print $2; exit}' windows-rust/Cargo.toml)"
    if [[ "$label" != "v$version" ]]; then
      echo "ERROR: Tag $label does not match Cargo package v$version" >&2
      exit 1
    fi
  fi
  rm -f -- "$abs_out_dir/CMPUnlock.exe" "$abs_out_dir"/CMP-Unlock-Linux-*.tar.gz "$abs_out_dir/SHA256SUMS.txt"
  failed_item="Missing, invalid or mismatched Rust build"
  [[ "$(read_magic_hex "$windows_dir/CMPUnlock.exe" 2)" == 4d5a ]]
  (cd "$windows_dir" && sha256_manifest CMPUnlock.exe | cmp - <(normalize_manifest_file SHA256SUMS-rust.txt))
  failed_item="Missing or invalid Linux build"
  [[ "$(read_magic_hex "$linux_dir/mmio_injector" 4)" == 7f454c46 ]]

  failed_item="Building Linux archive"
  zip_name="CMP-Unlock-Linux-$label.tar.gz"
  linux_files=(Setup_CMP30HX_LinuxAIO.sh LICENSE README.md README_EN.md README_ZH.md)
  git archive "$git_ref" -- "${linux_files[@]}" | tar -x -C "$stage_dir"
  install -Dm755 "$linux_dir/mmio_injector" "$stage_dir/linux-mmio/mmio_injector"
  chmod +x "$stage_dir/Setup_CMP30HX_LinuxAIO.sh"
  tar -C "$stage_dir" --mtime=@0 --owner=0 --group=0 --numeric-owner \
    -czf "$abs_out_dir/$zip_name" "${linux_files[@]}" linux-mmio/mmio_injector
  failed_item="Copying and verifying Rust build"
  cp "$windows_dir/CMPUnlock.exe" "$abs_out_dir/CMPUnlock.exe"
  (cd "$abs_out_dir" && sha256_manifest CMPUnlock.exe "$zip_name" > SHA256SUMS.txt)
  head -n1 "$abs_out_dir/SHA256SUMS.txt" | cmp - <(normalize_manifest_file "$windows_dir/SHA256SUMS-rust.txt")
  zip_sha256="$(awk 'NR == 2 {print $1}' "$abs_out_dir/SHA256SUMS.txt")"
  failed_item=""
  write_summary "PASS"
  cat "$abs_out_dir/SHA256SUMS.txt"
  exit 0
fi

abs_zip="${abs_out_dir}/${zip_name}"
rm -f -- "$abs_zip" "${abs_out_dir}/SHA256SUMS.txt"

git archive "$git_ref" -- . ':(exclude)windows-rust' | tar -x -C "$stage_dir"

windows_exes=(
  40HXInstaller.exe
  40HXCheck.exe
  40HXUninstaller.exe
  UnlockRiotGame.exe
  FixCMP30HX_CSM.exe
  UnlockAIO.exe
  vgabench.exe
)

mkdir -p "${stage_dir}/windows-v3.0/release"
for exe in "${windows_exes[@]}"; do
  src_exe="${windows_dir}/${exe}"
  if [[ ! -s "$src_exe" ]]; then
    failed_item="Missing or empty rebuilt Windows binary: ${exe}"
    echo "ERROR: $failed_item" >&2
    exit 1
  fi
  magic="$(read_magic_hex "$src_exe" 2)"
  if [[ "$magic" != "4d5a" ]]; then
    failed_item="Invalid PE MZ header in ${exe} (got '${magic}')"
    echo "ERROR: $failed_item" >&2
    exit 1
  fi
  cp -f -- "$src_exe" "${stage_dir}/windows-v3.0/release/${exe}"
done

src_mmio="${linux_dir}/mmio_injector"
if [[ ! -s "$src_mmio" ]]; then
  failed_item="Missing or empty rebuilt Linux binary: mmio_injector"
  echo "ERROR: $failed_item" >&2
  exit 1
fi
elf_magic="$(read_magic_hex "$src_mmio" 4)"
if [[ "$elf_magic" != "7f454c46" ]]; then
  failed_item="Invalid ELF header in mmio_injector (got '${elf_magic}')"
  echo "ERROR: $failed_item" >&2
  exit 1
fi
mkdir -p "${stage_dir}/linux-mmio"
install -m 0755 "$src_mmio" "${stage_dir}/linux-mmio/mmio_injector"

required_files=(
  README.md
  README_EN.md
  README_ZH.md
  LICENSE
  windows-v3.0/release/README.md
  windows-v3.0/release/EFI应急修复指南.md
  Setup_CMP30HX_WindowsAIO.bat
  Setup_CMP30HX_LinuxAIO.sh
  Setup_ReBar_CMP30HX.bat
  Fix_CMP30HX_CSM_Error43.bat
  Launch_WebUI.bat
  Collect_VGA_Report.bat
  windows-v3.0/release/RunUnlock.bat
  windows-v3.0/release/make_usb_efi.bat
  windows-v3.0/release/files/40HXUNLK.EFI
  windows-v3.0/release/files/WinRing0x64.sys
  windows-v3.0/release/gen2/drivers/WinRing0x64.sys
  windows-v3.0/release/gen2/drivers/ThrottleStop.sys
  windows-v3.0/release/web/index.html
  windows-v3.0/release/web/app.js
  windows-v3.0/release/web/web-i18n.js
  windows-v3.0/release/web/style.css
  windows-v3.0/release/web/base.css
  windows-v3.0/release/web/components.css
  windows-v3.0/release/web/hud.css
  windows-v3.0/release/web/panels.css
  select_default_GPU/select_default_GPU.bat
  select_default_GPU/LICENSE
  select_default_GPU/README.md
  windows-v3.0/tools/rebar30hx/NvStrapsReBar.exe
  windows-v3.0/tools/rebar30hx/NvStrapsReBar.ffs
  windows-v3.0/tools/rebar30hx/nvidiaProfileInspector.exe
  windows-v3.0/tools/rebar30hx/Enable_ReBAR_Turing.nip
  scripts/Register-UnlockTask.ps1
  scripts/Register-ReBarTask.ps1
  scripts/Get-SysInfo.ps1
  scripts/Disable-ASPM.ps1
  scripts/Disable-NvidiaASPM.ps1
  scripts/Set-GpuPreference.ps1
  scripts/Set-UnityD3D12.ps1
)

for rel in "${required_files[@]}"; do
  require_nonempty_file "$rel"
done

efi_magic="$(read_magic_hex "${stage_dir}/windows-v3.0/release/files/40HXUNLK.EFI" 2)"
if [[ "$efi_magic" != "4d5a" ]]; then
  failed_item="Invalid PE MZ header in windows-v3.0/release/files/40HXUNLK.EFI (got '${efi_magic}')"
  echo "ERROR: $failed_item" >&2
  exit 1
fi

find_python() {
  for candidate in python3 python; do
    if command -v "$candidate" >/dev/null 2>&1 && "$candidate" -c "import zipfile" >/dev/null 2>&1; then
      echo "$candidate"
      return 0
    fi
  done
  return 1
}

if command -v zip >/dev/null 2>&1; then
  (cd "$stage_dir" && zip -qr "$abs_zip" .)
elif py_bin="$(find_python)"; then
  "$py_bin" - "$stage_dir" "$abs_zip" <<'PY'
import os
import stat
import sys
import zipfile

stage_dir, out_zip = sys.argv[1], sys.argv[2]
with zipfile.ZipFile(out_zip, 'w', compression=zipfile.ZIP_DEFLATED) as zf:
    for root, dirs, files in os.walk(stage_dir):
        dirs.sort()
        files.sort()
        for name in files:
            full = os.path.join(root, name)
            rel = os.path.relpath(full, stage_dir).replace(os.sep, '/')
            st = os.stat(full)
            zi = zipfile.ZipInfo(rel)
            mode = st.st_mode
            if rel == 'linux-mmio/mmio_injector' or rel.endswith('.sh'):
                mode |= stat.S_IXUSR | stat.S_IXGRP | stat.S_IXOTH
            zi.external_attr = (mode & 0xFFFF) << 16
            with open(full, 'rb') as fp:
                zf.writestr(zi, fp.read())
PY
elif command -v powershell.exe >/dev/null 2>&1; then
  win_stage="$stage_dir"
  win_zip="$abs_zip"
  if command -v cygpath >/dev/null 2>&1; then
    win_stage="$(cygpath -w "$stage_dir")"
    win_zip="$(cygpath -w "$abs_zip")"
  fi
  powershell.exe -NoProfile -Command "
    Add-Type -AssemblyName System.IO.Compression, System.IO.Compression.FileSystem
    \$root = (Resolve-Path -LiteralPath '$win_stage').Path.TrimEnd('\')
    \$zip = [System.IO.Compression.ZipFile]::Open('$win_zip', [System.IO.Compression.ZipArchiveMode]::Create)
    try {
      foreach (\$f in Get-ChildItem -LiteralPath \$root -Recurse -File) {
        \$rel = \$f.FullName.Substring(\$root.Length + 1).Replace('\', '/')
        [System.IO.Compression.ZipFileExtensions]::CreateEntryFromFile(\$zip, \$f.FullName, \$rel) | Out-Null
      }
    } finally { \$zip.Dispose() }
  "
else
  failed_item="No 'zip', working 'python', or 'powershell.exe' available to create ZIP"
  echo "ERROR: $failed_item" >&2
  exit 1
fi

if [[ ! -s "$abs_zip" ]]; then
  failed_item="Generated ZIP is missing or empty: ${zip_name}"
  echo "ERROR: $failed_item" >&2
  exit 1
fi

(cd "$abs_out_dir" && sha256_manifest "$zip_name" > SHA256SUMS.txt)
zip_sha256="$(awk '{print $1}' "${abs_out_dir}/SHA256SUMS.txt")"

write_summary "PASS"
echo "Packaged ${zip_name} (SHA-256: ${zip_sha256})"
