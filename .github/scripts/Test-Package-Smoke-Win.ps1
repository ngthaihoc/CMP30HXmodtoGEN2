$ErrorActionPreference = 'Stop'

$repoRoot = Split-Path (Split-Path $PSScriptRoot -Parent) -Parent
$tempRoot = Join-Path ([IO.Path]::GetTempPath()) ('cmp-win-smoke-test-' + [guid]::NewGuid().ToString('N'))
New-Item -ItemType Directory -Path $tempRoot -Force | Out-Null

try {
    $pkgDir = Join-Path $tempRoot 'pkg-ok'
    $stageDir = Join-Path $tempRoot 'stage'
    New-Item -ItemType Directory -Path $pkgDir, $stageDir -Force | Out-Null

    # Export HEAD into stageDir via git archive --format=zip + ZipFile (preserves UTF-8 filenames on Windows)
    Add-Type -AssemblyName System.IO.Compression, System.IO.Compression.FileSystem
    $archiveZip = Join-Path $tempRoot 'head.zip'
    & git -C $repoRoot archive --format=zip -o $archiveZip HEAD
    if ($LASTEXITCODE -ne 0) { throw "git archive failed ($LASTEXITCODE)" }
    [System.IO.Compression.ZipFile]::ExtractToDirectory($archiveZip, $stageDir)

    # Stage tracked binaries as stand-in for freshly built artifacts
    $linuxDir = Join-Path $stageDir 'linux-mmio'
    New-Item -ItemType Directory -Path $linuxDir -Force | Out-Null
    [IO.File]::WriteAllBytes((Join-Path $linuxDir 'mmio_injector'), [byte[]](0x7F, 0x45, 0x4C, 0x46, 0x02))

    $zipPath = Join-Path $pkgDir 'CMP-Unlock-v0.0.0-wintest.zip'
    [System.IO.Compression.ZipFile]::CreateFromDirectory($stageDir, $zipPath)

    $hash = (Get-FileHash -LiteralPath $zipPath -Algorithm SHA256).Hash.ToLowerInvariant()
    $sumsPath = Join-Path $pkgDir 'SHA256SUMS.txt'
    [IO.File]::WriteAllText($sumsPath, "$hash  CMP-Unlock-v0.0.0-wintest.zip`n", [Text.UTF8Encoding]::new($false))

    # 1. Valid package passes Windows smoke verifier (including real Setup_CMP30HX_WindowsAIO.bat -mock and AIO tests)
    $summaryFile = Join-Path $tempRoot 'summary.md'
    $prevSummary = $env:GITHUB_STEP_SUMMARY
    $env:GITHUB_STEP_SUMMARY = $summaryFile
    try {
        & powershell.exe -NoProfile -ExecutionPolicy Bypass -File (Join-Path $PSScriptRoot 'Verify-Package-Smoke.ps1') -PackageDir $pkgDir
        if ($LASTEXITCODE -ne 0) { throw "Verify-Package-Smoke.ps1 failed on valid package ($LASTEXITCODE)" }
    } finally {
        $env:GITHUB_STEP_SUMMARY = $prevSummary
    }
    $summaryText = Get-Content -LiteralPath $summaryFile -Raw
    if ($summaryText -notmatch 'PASS' -or $summaryText -notmatch [regex]::Escape($hash)) {
        throw "Summary missing expected PASS or hash"
    }
    Write-Host 'PASS Verify-Package-Smoke.ps1 accepts valid package and runs extracted AIO mocks/tests'

    # 2. Tampered checksum must fail
    $pkgBadSum = Join-Path $tempRoot 'pkg-bad-sum'
    Copy-Item -LiteralPath $pkgDir -Destination $pkgBadSum -Recurse
    [IO.File]::WriteAllText((Join-Path $pkgBadSum 'SHA256SUMS.txt'), ('0' * 64) + "  CMP-Unlock-v0.0.0-wintest.zip`n", [Text.UTF8Encoding]::new($false))
    $prevEap = $ErrorActionPreference
    $ErrorActionPreference = 'Continue'
    & powershell.exe -NoProfile -ExecutionPolicy Bypass -File (Join-Path $PSScriptRoot 'Verify-Package-Smoke.ps1') -PackageDir $pkgBadSum -SkipAioTests *> $null
    $badSumExit = $LASTEXITCODE
    $ErrorActionPreference = $prevEap
    if ($badSumExit -eq 0) { throw 'Verify-Package-Smoke.ps1 accepted tampered SHA256SUMS.txt' }
    Write-Host 'PASS Verify-Package-Smoke.ps1 rejects checksum mismatch'

    # 3. Missing required EFI file must fail
    $pkgNoEfi = Join-Path $tempRoot 'pkg-no-efi'
    $stageNoEfi = Join-Path $tempRoot 'stage-no-efi'
    New-Item -ItemType Directory -Path $pkgNoEfi -Force | Out-Null
    Copy-Item -LiteralPath $stageDir -Destination $stageNoEfi -Recurse
    Remove-Item -LiteralPath (Join-Path $stageNoEfi 'windows-v3.0\release\files\40HXUNLK.EFI') -Force
    $zipNoEfi = Join-Path $pkgNoEfi 'CMP-Unlock-v0.0.0-wintest.zip'
    [System.IO.Compression.ZipFile]::CreateFromDirectory($stageNoEfi, $zipNoEfi)
    $hashNoEfi = (Get-FileHash -LiteralPath $zipNoEfi -Algorithm SHA256).Hash.ToLowerInvariant()
    [IO.File]::WriteAllText((Join-Path $pkgNoEfi 'SHA256SUMS.txt'), "$hashNoEfi  CMP-Unlock-v0.0.0-wintest.zip`n", [Text.UTF8Encoding]::new($false))
    $prevEap = $ErrorActionPreference
    $ErrorActionPreference = 'Continue'
    & powershell.exe -NoProfile -ExecutionPolicy Bypass -File (Join-Path $PSScriptRoot 'Verify-Package-Smoke.ps1') -PackageDir $pkgNoEfi -SkipAioTests *> $null
    $noEfiExit = $LASTEXITCODE
    $ErrorActionPreference = $prevEap
    if ($noEfiExit -eq 0) { throw 'Verify-Package-Smoke.ps1 accepted package missing 40HXUNLK.EFI' }
    Write-Host 'PASS Verify-Package-Smoke.ps1 rejects package missing 40HXUNLK.EFI'

    # 4. Tampered v4 manifest must fail
    $pkgV4Bad = Join-Path $tempRoot 'pkg-v4-bad'
    New-Item -ItemType Directory -Path $pkgV4Bad -Force | Out-Null
    [IO.File]::WriteAllBytes((Join-Path $pkgV4Bad 'CMPUnlock.exe'), [byte[]](0x4D, 0x5A, 0x90, 0x00))
    [IO.File]::WriteAllBytes((Join-Path $pkgV4Bad 'CMP-Unlock-Linux-v4.0.0-alpha.1.tar.gz'), [byte[]](0x1F, 0x8B, 0x08, 0x00))
    [IO.File]::WriteAllText((Join-Path $pkgV4Bad 'SHA256SUMS.txt'), (('0' * 64) + "  CMPUnlock.exe`n" + ('1' * 64) + "  CMP-Unlock-Linux-v4.0.0-alpha.1.tar.gz`n"), [Text.UTF8Encoding]::new($false))
    $prevEap = $ErrorActionPreference
    $ErrorActionPreference = 'Continue'
    & powershell.exe -NoProfile -ExecutionPolicy Bypass -File (Join-Path $PSScriptRoot 'Verify-Package-Smoke.ps1') -PackageDir $pkgV4Bad *> $null
    $v4BadExit = $LASTEXITCODE
    $ErrorActionPreference = $prevEap
    if ($v4BadExit -eq 0) { throw 'Verify-Package-Smoke.ps1 accepted tampered v4 SHA256SUMS.txt' }
    Write-Host 'PASS Verify-Package-Smoke.ps1 rejects tampered v4 manifest'
} finally {
    Remove-Item -LiteralPath $tempRoot -Recurse -Force -ErrorAction SilentlyContinue
}
