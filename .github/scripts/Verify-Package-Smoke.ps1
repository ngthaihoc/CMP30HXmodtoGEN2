param(
    [Parameter(Mandatory = $true)]
    [string]$PackageDir,
    [switch]$SkipAioTests
)

$ErrorActionPreference = 'Stop'

$commitSha = if ($env:GITHUB_SHA) { $env:GITHUB_SHA } else { 'local' }
$zipName = 'unknown'
$zipHash = 'unknown'
$failedStep = ''

function Write-SmokeSummary {
    param([string]$StatusText)
    if (-not $env:GITHUB_STEP_SUMMARY) { return }
    $lines = @(
        '### Package Smoke Test (Windows)'
        "- **Status:** $StatusText"
        "- **Commit:** ``$commitSha``"
        "- **Archive:** ``$zipName``"
        "- **SHA-256:** ``$zipHash``"
    )
    if ($failedStep) {
        $lines += "- **Failure detail:** $failedStep"
    }
    $lines += ''
    Add-Content -LiteralPath $env:GITHUB_STEP_SUMMARY -Value ($lines -join "`n") -Encoding UTF8
}

function Assert-NonEmptyFile {
    param([string]$RootDir, [string]$RelPath)
    $fullPath = Join-Path $RootDir $RelPath
    if (-not (Test-Path -LiteralPath $fullPath -PathType Leaf)) {
        throw "Missing required package file: $RelPath"
    }
    $item = Get-Item -LiteralPath $fullPath
    if ($item.Length -le 0) {
        throw "Empty required package file: $RelPath"
    }
}

function Assert-PeHeader {
    param([string]$RootDir, [string]$RelPath)
    Assert-NonEmptyFile -RootDir $RootDir -RelPath $RelPath
    $fullPath = Join-Path $RootDir $RelPath
    $stream = [IO.File]::OpenRead($fullPath)
    try {
        $buf = New-Object byte[] 2
        $read = $stream.Read($buf, 0, 2)
        if ($read -lt 2 -or $buf[0] -ne 0x4D -or $buf[1] -ne 0x5A) {
            throw "Invalid PE MZ header in $RelPath"
        }
    } finally {
        $stream.Dispose()
    }
}

$extractDir = Join-Path ([IO.Path]::GetTempPath()) ('cmp-pkg-smoke-win-' + [guid]::NewGuid().ToString('N'))

try {
    $failedStep = 'Locate package artifacts'
    if (-not (Test-Path -LiteralPath $PackageDir -PathType Container)) {
        throw "Package directory not found: $PackageDir"
    }
    $sumsPath = Join-Path $PackageDir 'SHA256SUMS.txt'
    if (-not (Test-Path -LiteralPath $sumsPath -PathType Leaf)) {
        throw "Missing SHA256SUMS.txt in $PackageDir"
    }
    $exe = Join-Path $PackageDir 'CMPUnlock.exe'
    $linux = @(Get-ChildItem -LiteralPath $PackageDir -Filter 'CMP-Unlock-Linux-*.tar.gz' -File)
    if ((Test-Path -LiteralPath $exe) -or $linux.Count) {
        $failedStep = 'Verify v4 package manifest'
        if ($linux.Count -ne 1) { throw 'Expected one Linux tarball' }
        Assert-PeHeader $PackageDir 'CMPUnlock.exe'
        Assert-NonEmptyFile $PackageDir $linux[0].Name
        $zipName = 'CMPUnlock.exe'
        $zipHash = (Get-FileHash -LiteralPath $exe -Algorithm SHA256).Hash.ToLowerInvariant()
        $linuxHash = (Get-FileHash -LiteralPath $linux[0].FullName -Algorithm SHA256).Hash.ToLowerInvariant()
        $manifest = @(Get-Content -LiteralPath $sumsPath)
        if ($manifest.Count -ne 2 -or $manifest[0] -cne "$zipHash  CMPUnlock.exe" -or
            $manifest[1] -cne "$linuxHash  $($linux[0].Name)") {
            throw 'SHA256SUMS.txt does not match the v4 release files'
        }
        $failedStep = 'Run offline single-EXE checks'
        & (Join-Path $PSScriptRoot '..\..\scripts\Test-Rust-SingleExe.ps1') -ExePath $exe
        if ($LASTEXITCODE -ne 0) {
            throw "Test-Rust-SingleExe.ps1 exited with code $LASTEXITCODE"
        }
        $failedStep = ''
        Write-SmokeSummary -StatusText 'PASS'
        Write-Host "PASS Windows package-smoke: $zipName ($zipHash)"
        return
    }
    $zips = @(Get-ChildItem -LiteralPath $PackageDir -Filter 'CMP-Unlock-*.zip' -File)
    if ($zips.Count -ne 1) {
        throw "Expected exactly 1 CMP-Unlock-*.zip in $PackageDir, found $($zips.Count)"
    }
    $zipFile = $zips[0]
    $zipName = $zipFile.Name

    $failedStep = 'Verify SHA-256 checksum'
    $sumsLine = (Get-Content -LiteralPath $sumsPath -TotalCount 1).Trim()
    if ($sumsLine -notmatch '^([0-9a-fA-F]{64})\s+\*?(.+)$') {
        throw "Invalid SHA256SUMS.txt format: $sumsLine"
    }
    $expectedHash = $matches[1].ToLowerInvariant()
    $listedName = [IO.Path]::GetFileName($matches[2].Trim())
    if ($listedName -ne $zipName) {
        throw "SHA256SUMS.txt lists '$listedName' instead of '$zipName'"
    }
    $actualHash = (Get-FileHash -LiteralPath $zipFile.FullName -Algorithm SHA256).Hash.ToLowerInvariant()
    $zipHash = $actualHash
    if ($actualHash -ne $expectedHash) {
        throw "SHA-256 mismatch for ${zipName}: expected $expectedHash, got $actualHash"
    }

    $failedStep = 'Extract ZIP archive'
    New-Item -ItemType Directory -Path $extractDir -Force | Out-Null
    Add-Type -AssemblyName System.IO.Compression.FileSystem
    [System.IO.Compression.ZipFile]::ExtractToDirectory($zipFile.FullName, $extractDir)

    $failedStep = 'Verify PE binaries and EFI image'
    foreach ($pe in @(
        'windows-v3.0\release\40HXInstaller.exe',
        'windows-v3.0\release\40HXCheck.exe',
        'windows-v3.0\release\40HXUninstaller.exe',
        'windows-v3.0\release\UnlockRiotGame.exe',
        'windows-v3.0\release\FixCMP30HX_CSM.exe',
        'windows-v3.0\release\UnlockAIO.exe',
        'windows-v3.0\release\vgabench.exe',
        'windows-v3.0\release\files\40HXUNLK.EFI'
    )) {
        $failedStep = "Verify PE header: $pe"
        Assert-PeHeader -RootDir $extractDir -RelPath $pe
    }

    foreach ($req in @(
        'README.md',
        'README_EN.md',
        'README_ZH.md',
        'LICENSE',
        'windows-v3.0\release\README.md',
        ('windows-v3.0\release\EFI' + [char]0x5E94 + [char]0x6025 + [char]0x4FEE + [char]0x590D + [char]0x6307 + [char]0x5357 + '.md'),
        'Setup_CMP30HX_WindowsAIO.bat',
        'Setup_CMP30HX_LinuxAIO.sh',
        'Setup_ReBar_CMP30HX.bat',
        'Fix_CMP30HX_CSM_Error43.bat',
        'Launch_WebUI.bat',
        'Collect_VGA_Report.bat',
        'windows-v3.0\release\RunUnlock.bat',
        'windows-v3.0\release\make_usb_efi.bat',
        'windows-v3.0\release\files\WinRing0x64.sys',
        'windows-v3.0\release\gen2\drivers\WinRing0x64.sys',
        'windows-v3.0\release\gen2\drivers\ThrottleStop.sys',
        'windows-v3.0\release\web\index.html',
        'windows-v3.0\release\web\app.js',
        'windows-v3.0\release\web\web-i18n.js',
        'windows-v3.0\release\web\style.css',
        'windows-v3.0\release\web\base.css',
        'windows-v3.0\release\web\components.css',
        'windows-v3.0\release\web\hud.css',
        'windows-v3.0\release\web\panels.css',
        'select_default_GPU\select_default_GPU.bat',
        'select_default_GPU\LICENSE',
        'select_default_GPU\README.md',
        'windows-v3.0\tools\rebar30hx\NvStrapsReBar.exe',
        'windows-v3.0\tools\rebar30hx\NvStrapsReBar.ffs',
        'windows-v3.0\tools\rebar30hx\nvidiaProfileInspector.exe',
        'windows-v3.0\tools\rebar30hx\Enable_ReBAR_Turing.nip',
        'scripts\Register-UnlockTask.ps1',
        'scripts\Register-ReBarTask.ps1',
        'scripts\Get-SysInfo.ps1',
        'scripts\Disable-ASPM.ps1',
        'scripts\Disable-NvidiaASPM.ps1',
        'scripts\Set-GpuPreference.ps1',
        'scripts\Set-UnityD3D12.ps1',
        'linux-mmio\mmio_injector'
    )) {
        $failedStep = "Verify required asset: $req"
        Assert-NonEmptyFile -RootDir $extractDir -RelPath $req
    }

    $aioBatch = Join-Path $extractDir 'Setup_CMP30HX_WindowsAIO.bat'

    $failedStep = 'Run Setup_CMP30HX_WindowsAIO.bat -mock -nowait'
    $mockPassOut = & $env:ComSpec /d /c "call `"$aioBatch`" -mock -nowait" 2>&1
    if ($LASTEXITCODE -ne 0) {
        throw "Setup_CMP30HX_WindowsAIO.bat -mock -nowait exited ${LASTEXITCODE}:`n$($mockPassOut -join "`n")"
    }

    $failedStep = 'Run Setup_CMP30HX_WindowsAIO.bat -mock-fail -nowait'
    $mockFailOut = & $env:ComSpec /d /c "call `"$aioBatch`" -mock-fail -nowait" 2>&1
    if ($LASTEXITCODE -ne 1) {
        throw "Setup_CMP30HX_WindowsAIO.bat -mock-fail -nowait exited ${LASTEXITCODE} (expected 1):`n$($mockFailOut -join "`n")"
    }

    if (-not $SkipAioTests) {
        $failedStep = 'Run extracted scripts/Test-AIO-Status.ps1'
        $statusTestOut = & powershell.exe -NoProfile -ExecutionPolicy Bypass -File (Join-Path $extractDir 'scripts\Test-AIO-Status.ps1') 2>&1
        if ($LASTEXITCODE -ne 0) {
            throw "Extracted Test-AIO-Status.ps1 failed (${LASTEXITCODE}):`n$($statusTestOut -join "`n")"
        }

        $failedStep = 'Run extracted scripts/Test-AIO-Integration.ps1'
        $intTestOut = & powershell.exe -NoProfile -ExecutionPolicy Bypass -File (Join-Path $extractDir 'scripts\Test-AIO-Integration.ps1') 2>&1
        if ($LASTEXITCODE -ne 0) {
            throw "Extracted Test-AIO-Integration.ps1 failed (${LASTEXITCODE}):`n$($intTestOut -join "`n")"
        }
    }

    $failedStep = ''
    Write-SmokeSummary -StatusText 'PASS'
    Write-Host "PASS Windows package-smoke: $zipName ($zipHash)"
} catch {
    Write-SmokeSummary -StatusText 'FAILED'
    Write-Error $_.Exception.Message
    exit 1
} finally {
    Remove-Item -LiteralPath $extractDir -Recurse -Force -ErrorAction SilentlyContinue
}
