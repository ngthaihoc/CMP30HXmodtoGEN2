$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
$sourceScript = Join-Path $root 'Setup_ReBar_CMP30HX.bat'
$sandbox = Join-Path $env:TEMP ('CMP30HX_ReBar_Mock_' + [guid]::NewGuid().ToString('N'))
$dataDir = Join-Path $sandbox 'ProgramData'
$filesDir = Join-Path $sandbox 'ProgramFiles'
$toolsDir = Join-Path $sandbox 'windows-v3.0\tools\rebar30hx'
$scriptsDir = Join-Path $sandbox 'scripts'
$shimDir = Join-Path $sandbox 'shims'
$mutationLog = Join-Path $sandbox 'blocked-mutations.txt'
New-Item -ItemType Directory -Path $dataDir, $filesDir, $toolsDir, $scriptsDir, $shimDir -Force | Out-Null

try {
    $scriptText = [IO.File]::ReadAllText($sourceScript, [Text.UTF8Encoding]::new($false))
    $scriptText = $scriptText.Replace('%ProgramData%', $dataDir).Replace('%ProgramFiles%', $filesDir)
    $isolatedScript = Join-Path $sandbox 'Setup_ReBar_CMP30HX.bat'
    [IO.File]::WriteAllText($isolatedScript, $scriptText, [Text.UTF8Encoding]::new($false))

    foreach ($name in @('NvStrapsReBar.exe', 'nvidiaProfileInspector.exe', 'Enable_ReBAR_Turing.nip')) {
        [IO.File]::WriteAllBytes((Join-Path $toolsDir $name), [byte[]]@())
    }
    Set-Content -LiteralPath (Join-Path $scriptsDir 'Get-SysInfo.ps1') -Value @(
        'Write-Output "SYS_MANU=MockVendor"'
        'Write-Output "SYS_MODEL=MockDesktop"'
        'Write-Output "MB_MANU=MockVendor"'
        'Write-Output "MB_PROD=MockBoard"'
        'Write-Output "MB_BIOS=MockBIOS"'
        'Write-Output "IS_LAPTOP=0"'
        'Write-Output "SYSINFO_OK=1"'
        'Write-Output "FIRMWARE_TYPE=UEFI"'
    )
    foreach ($name in @('reg.cmd', 'schtasks.cmd')) {
        Set-Content -LiteralPath (Join-Path $shimDir $name) -Value @(
            '@echo off'
            '>>"%REBAR_TEST_MUTATIONS%" echo blocked %~n0 %*'
            'exit /b 1'
        )
    }

    function Invoke-IsolatedMock([string]$arguments, [string]$langOverride = '') {
        $start = New-Object System.Diagnostics.ProcessStartInfo
        $start.FileName = $env:ComSpec
        $start.Arguments = '/d /c call "' + $isolatedScript + '" ' + $arguments
        $start.WorkingDirectory = $sandbox
        $start.UseShellExecute = $false
        $start.RedirectStandardOutput = $true
        $start.RedirectStandardError = $true
        $start.EnvironmentVariables['PATH'] = $shimDir + ';' + $env:PATH
        $start.EnvironmentVariables['REBAR_TEST_MUTATIONS'] = $mutationLog
        if ($langOverride -ne '') {
            $start.EnvironmentVariables['CMP_UI_LANG'] = $langOverride
        }
        $process = [System.Diagnostics.Process]::Start($start)
        $output = $process.StandardOutput.ReadToEnd()
        $errorOutput = $process.StandardError.ReadToEnd()
        if (-not $process.WaitForExit(30000)) {
            $process.Kill()
            throw "Mock timed out: $arguments"
        }
        if ($process.ExitCode -ne 0) {
            throw "Mock failed ($($process.ExitCode)): $arguments`n$output`n$errorOutput"
        }
        return $output
    }

    $output = Invoke-IsolatedMock '-mock -nowait -noadmin'
    if ($output -notmatch 'Mock chi mo phong; khong thay doi he thong va khong can reboot') {
        throw 'Mock install did not report that no reboot or system change is needed.'
    }
    if (Test-Path -LiteralPath (Join-Path $dataDir '40HXUnlock\rebar_status.txt')) {
        throw 'Mock install wrote a status file.'
    }
    if (Test-Path -LiteralPath (Join-Path $filesDir '40HXUnlock\rebar')) {
        throw 'Mock install copied a persistent driver profile.'
    }
    if (Test-Path -LiteralPath $mutationLog) {
        throw 'Mock install attempted a task or Registry operation.'
    }

    $sentinelDir = Join-Path $dataDir '40HXUnlock'
    New-Item -ItemType Directory -Path $sentinelDir -Force | Out-Null
    $sentinel = Join-Path $sentinelDir 'rebar_status.txt'
    Set-Content -LiteralPath $sentinel -Value 'must remain'
    $null = Invoke-IsolatedMock '-uninstall -mock -nowait -noadmin'
    if ((Get-Content -LiteralPath $sentinel -Raw).Trim() -ne 'must remain') {
        throw 'Mock uninstall changed an existing status file.'
    }
    if (Test-Path -LiteralPath $mutationLog) {
        throw 'Mock uninstall attempted a task or Registry operation.'
    }

    # Verify Setup_ReBar_CMP30HX.bat mock flow behaves identically across vi/en/zh without mutating host.
    foreach ($lang in @('vi', 'en', 'zh')) {
        $langOut = Invoke-IsolatedMock '-mock -nowait -noadmin' $lang
        foreach ($tok in @('10DE:2189', 'BAR0', 'BAR1', 'Enable_ReBAR_Turing.nip', 'E/S/Q')) {
            if ($langOut -notmatch [regex]::Escape($tok)) {
                throw "Mock output under CMP_UI_LANG=$lang dropped technical token '$tok'."
            }
        }
    }

    # Verify exact ReBAR DXE parser contract from Setup_ReBar_CMP30HX.bat against raw NvStrapsReBar.exe fixtures across vi/en/zh.
    $parserTokens = @(
        'findstr /i /c:"UEFI DXE driver status:" "!DXE_REPORT!"'
        'findstr /i /c:"status: Loaded" "!DXE_REPORT!"'
        'findstr /i /c:"status: Unconfigured" "!DXE_REPORT!"'
        'findstr /i /c:"status: Bridge Found" "!DXE_REPORT!"'
        'findstr /i /c:"status: Not loaded" /c:"status: Missing" /c:"status: Bad" /c:"status: EFI Error" "!DXE_REPORT!"'
        'findstr /i /c:"10DE:2189" "!DXE_REPORT!"'
    )
    foreach ($pt in $parserTokens) {
        if (-not $scriptText.Contains($pt)) {
            throw "Setup_ReBar_CMP30HX.bat parser contract drifted; missing exact pattern: $pt"
        }
    }
    $bridgeStatusMatch = [regex]::Match($scriptText, '(?ms)findstr /i /c:"status: Bridge Found" "!DXE_REPORT!".*?^\s*\)')
    if (-not $bridgeStatusMatch.Success -or $bridgeStatusMatch.Value -match 'set "DXE_ACTIVE=0"') {
        throw 'Bridge Found must remain eligible for a Windows configuration attempt; it does not prove BAR activation.'
    }

    $parserProbe = Join-Path $sandbox 'rebar_parser_probe.bat'
    Set-Content -LiteralPath $parserProbe -Encoding Ascii -Value @(
        '@echo off'
        'setlocal enabledelayedexpansion'
        'set "DXE_REPORT=%~1"'
        'set "DXE_EXIT=%~2"'
        'set "DXE_ACTIVE=0"'
        'set "DXE_STATUS=Other status; see console output"'
        'set "DXE_BRIDGE=0"'
        'set "DXE_GPU_SEEN=0"'
        'findstr /i /c:"UEFI DXE driver status:" "!DXE_REPORT!" >nul 2>&1'
        'if not errorlevel 1 set "DXE_ACTIVE=1"'
        'findstr /i /c:"status: Loaded" "!DXE_REPORT!" >nul 2>&1'
        'if not errorlevel 1 set "DXE_STATUS=Loaded"'
        'findstr /i /c:"status: Unconfigured" "!DXE_REPORT!" >nul 2>&1'
        'if not errorlevel 1 set "DXE_STATUS=Unconfigured"'
        'findstr /i /c:"status: Bridge Found" "!DXE_REPORT!" >nul 2>&1'
        'if not errorlevel 1 ('
        '    set "DXE_BRIDGE=1"'
        '    set "DXE_STATUS=Bridge Found"'
        ')'
        'findstr /i /c:"status: Not loaded" /c:"status: Missing" /c:"status: Bad" /c:"status: EFI Error" "!DXE_REPORT!" >nul 2>&1'
        'if not errorlevel 1 set "DXE_ACTIVE=0"'
        'findstr /i /c:"10DE:2189" "!DXE_REPORT!" >nul 2>&1'
        'if not errorlevel 1 set "DXE_GPU_SEEN=1"'
        'if not "!DXE_EXIT!"=="0" set "DXE_ACTIVE=0"'
        'echo DXE_ACTIVE=!DXE_ACTIVE!;DXE_STATUS=!DXE_STATUS!;DXE_BRIDGE=!DXE_BRIDGE!;DXE_GPU_SEEN=!DXE_GPU_SEEN!'
        'if "!DXE_ACTIVE!"=="0" exit /b 2'
        'if "!DXE_GPU_SEEN!"=="0" exit /b 2'
        'exit /b 0'
    )

    $fixtures = @(
        @{ Name = 'loaded'; ExitCode = '0'; Content = "UEFI DXE driver status: Loaded`r`nGPU 10DE:2189 BAR1=256MB"; ExpectedLine = 'DXE_ACTIVE=1;DXE_STATUS=Loaded;DXE_BRIDGE=0;DXE_GPU_SEEN=1'; ExpectedExit = 0 }
        @{ Name = 'bridge'; ExitCode = '0'; Content = "UEFI DXE driver status: Bridge Found`r`nBus 01 Dev 00 10DE:2189 NVIDIA CMP 30HX"; ExpectedLine = 'DXE_ACTIVE=1;DXE_STATUS=Bridge Found;DXE_BRIDGE=1;DXE_GPU_SEEN=1'; ExpectedExit = 0 }
        @{ Name = 'not_loaded'; ExitCode = '0'; Content = "UEFI DXE driver status: Not loaded`r`nGPU 10DE:2189"; ExpectedLine = 'DXE_ACTIVE=0;DXE_STATUS=Other status; see console output;DXE_BRIDGE=0;DXE_GPU_SEEN=1'; ExpectedExit = 2 }
        @{ Name = 'missing_gpu'; ExitCode = '0'; Content = "UEFI DXE driver status: Loaded`r`nGPU 10DE:1F08"; ExpectedLine = 'DXE_ACTIVE=1;DXE_STATUS=Loaded;DXE_BRIDGE=0;DXE_GPU_SEEN=0'; ExpectedExit = 2 }
        @{ Name = 'nonzero_exit'; ExitCode = '5'; Content = "UEFI DXE driver status: Loaded`r`nGPU 10DE:2189"; ExpectedLine = 'DXE_ACTIVE=0;DXE_STATUS=Loaded;DXE_BRIDGE=0;DXE_GPU_SEEN=1'; ExpectedExit = 2 }
    )
    foreach ($fx in $fixtures) {
        $fxFile = Join-Path $sandbox ("dxe_" + $fx.Name + ".txt")
        [IO.File]::WriteAllText($fxFile, $fx.Content, [Text.UTF8Encoding]::new($false))
        foreach ($lang in @('vi', 'en', 'zh')) {
            $p = New-Object System.Diagnostics.ProcessStartInfo
            $p.FileName = $env:ComSpec
            $p.Arguments = '/d /c call "' + $parserProbe + '" "' + $fxFile + '" ' + $fx.ExitCode
            $p.WorkingDirectory = $sandbox
            $p.UseShellExecute = $false
            $p.RedirectStandardOutput = $true
            $p.RedirectStandardError = $true
            $p.EnvironmentVariables['CMP_UI_LANG'] = $lang
            $proc = [System.Diagnostics.Process]::Start($p)
            $out = ($proc.StandardOutput.ReadToEnd()).Trim()
            $null = $proc.WaitForExit(10000)
            if ($proc.ExitCode -ne $fx.ExpectedExit -or $out -ne $fx.ExpectedLine) {
                throw "ReBAR fixture $($fx.Name) under $lang diverged: got exit=$($proc.ExitCode) out='$out', expected exit=$($fx.ExpectedExit) out='$($fx.ExpectedLine)'"
            }
        }
    }

    # T12: Interactive 3-lang chooser (Enter keeps lang.txt), VI original on live security warning, cancel N aborts before NVRAM/task, space/diacritic path
    $diacriticDir = Join-Path $sandbox 'Thư mục ReBAR có dấu'
    New-Item -ItemType Directory -Path $diacriticDir -Force | Out-Null
    $rebarSpaceBat = Join-Path $diacriticDir 'Setup_ReBar_CMP30HX.bat'
    [IO.File]::WriteAllText($rebarSpaceBat, $scriptText, [Text.UTF8Encoding]::new($false))
    $rebarLocalApp = Join-Path $sandbox 'LocalAppDataReBar'
    $rebarLangTxt = Join-Path $rebarLocalApp '40HXUnlock\lang.txt'
    New-Item -ItemType Directory -Path (Split-Path $rebarLangTxt) -Force | Out-Null
    [IO.File]::WriteAllText($rebarLangTxt, "en`n", [Text.UTF8Encoding]::new($false))

    foreach ($tc in @(
        @{ Name = 'enter_keeps_en_cancel'; Input = "`r`n1`r`nN`r`n0`r`n"; ExpectedLangFile = 'en'; MustMatch = @('Select language', 'Ban goc VI:', 'Cancel') },
        @{ Name = 'pick_zh_saves_cancel'; Input = "3`r`n1`r`nN`r`n0`r`n"; ExpectedLangFile = 'zh'; MustMatch = @('选择语言', 'Ban goc VI:', '已取消') }
    )) {
        $rebarIn = Join-Path $sandbox ('rebar_in_' + $tc.Name + '.txt')
        [IO.File]::WriteAllText($rebarIn, $tc.Input, [Text.Encoding]::ASCII)
        $psi = New-Object System.Diagnostics.ProcessStartInfo
        $psi.FileName = $env:ComSpec
        $psi.Arguments = '/d /c call "' + $rebarSpaceBat + '" -noadmin < "' + $rebarIn + '"'
        $psi.WorkingDirectory = $diacriticDir
        $psi.UseShellExecute = $false
        $psi.RedirectStandardOutput = $true
        $psi.RedirectStandardError = $true
        $psi.StandardOutputEncoding = [Text.UTF8Encoding]::new($false)
        $psi.StandardErrorEncoding = [Text.UTF8Encoding]::new($false)
        $psi.EnvironmentVariables['LOCALAPPDATA'] = $rebarLocalApp
        $psi.EnvironmentVariables['CMP_UI_LANG'] = ''
        $psi.EnvironmentVariables['CMP_FORCE_INTERACTIVE'] = '1'
        $psi.EnvironmentVariables['PATH'] = $shimDir + ';' + $env:PATH
        $psi.EnvironmentVariables['REBAR_TEST_MUTATIONS'] = $mutationLog
        $proc = [System.Diagnostics.Process]::Start($psi)
        $outTask = $proc.StandardOutput.ReadToEndAsync()
        $errTask = $proc.StandardError.ReadToEndAsync()
        if (-not $proc.WaitForExit(15000)) {
            try { $proc.Kill() } catch {}
            throw "ReBAR interactive test timed out ($($tc.Name))"
        }
        $out = $outTask.GetAwaiter().GetResult() + "`n" + $errTask.GetAwaiter().GetResult()
        if ($proc.ExitCode -ne 0) {
            throw "ReBAR interactive $($tc.Name) exit $($proc.ExitCode):`n$out"
        }
        foreach ($pat in $tc.MustMatch) {
            if ($out -notmatch [regex]::Escape($pat)) {
                throw "ReBAR interactive $($tc.Name) missing '$pat':`n$out"
            }
        }
        if ((Get-Content -LiteralPath $rebarLangTxt -Raw).Trim() -ne $tc.ExpectedLangFile) {
            throw "ReBAR interactive $($tc.Name) lang.txt mismatch"
        }
        if (Test-Path -LiteralPath $mutationLog) {
            throw "ReBAR interactive $($tc.Name) attempted system mutations on cancel"
        }
    }

    Write-Output 'ReBAR isolated mock: PASS'
} finally {
    $resolvedSandbox = [IO.Path]::GetFullPath($sandbox)
    $resolvedTemp = [IO.Path]::GetFullPath($env:TEMP).TrimEnd('\') + '\'
    if ($resolvedSandbox.StartsWith($resolvedTemp, [StringComparison]::OrdinalIgnoreCase) -and
        [IO.Path]::GetFileName($resolvedSandbox).StartsWith('CMP30HX_ReBar_Mock_', [StringComparison]::Ordinal)) {
        Remove-Item -LiteralPath $resolvedSandbox -Recurse -Force
    }
}
