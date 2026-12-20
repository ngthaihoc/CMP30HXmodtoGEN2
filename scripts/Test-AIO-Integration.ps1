$ErrorActionPreference = 'Stop'
$root = Split-Path $PSScriptRoot -Parent
$tempRoot = Join-Path ([IO.Path]::GetTempPath()) ("aio integration " + [guid]::NewGuid())
$previous = @{}
foreach ($name in 'AIO_TEST_PROGRAMFILES', 'ProgramData', 'LOCALAPPDATA', 'FAKE_MODE', 'TASK_MODE', 'PREFLIGHT_MODE', 'REMOVE_MODE', 'CMP_DIAG_ROOT', 'CMP_LOGS_ROOT', 'CMP_UI_LANG', 'AIO_FORCE_ERROR_PROMPT', 'AIO_ERROR_CHOICE', 'AIO_LANG', 'AIO_MOCK_SYSDRV') {
    $previous[$name] = [Environment]::GetEnvironmentVariable($name, 'Process')
}
New-Item -ItemType Directory -Path $tempRoot | Out-Null
try {
    $source = [IO.File]::ReadAllText((Join-Path $root 'Setup_CMP30HX_WindowsAIO.bat'), [Text.UTF8Encoding]::new($false))
    $env:LOCALAPPDATA = Join-Path $tempRoot 'localappdata'
    $env:CMP_DIAG_ROOT = Join-Path $tempRoot 'diagnostics'
    $env:CMP_LOGS_ROOT = Join-Path $tempRoot 'logs'
    $env:AIO_FORCE_ERROR_PROMPT = ''
    $env:AIO_ERROR_CHOICE = '3'
    $source = $source.Replace('%ProgramFiles%', '%AIO_TEST_PROGRAMFILES%')
    $source = $source.Replace('"%SystemRoot%\System32\schtasks.exe"', 'call :TestSchtasks').Replace('schtasks /query', 'call :TestSchtasks /query')
    foreach ($name in 'PreflightDiagnostic', 'ConfigurePersistence', 'RemovePersistence', 'CheckSharedDrivers') {
        $source = $source.Replace("call :$name", "call :Test$name")
    }
    $source += @'

:TestPreflightDiagnostic
if "%PREFLIGHT_MODE%"=="no-gpu" exit /b 1
if "%PREFLIGHT_MODE%"=="error" exit /b 23
exit /b 0
:TestConfigurePersistence
if not exist "%ProgramData%\40HXUnlock\count" exit /b 91
if "%TASK_MODE%"=="fail" exit /b 1
if "%TASK_MODE%"=="error" exit /b 37
echo registered>"%ProgramData%\40HXUnlock\registered"
exit /b 0
:TestRemovePersistence
if "%REMOVE_MODE%"=="fail" exit /b 1
if exist "%ProgramData%\40HXUnlock\registered" del /q "%ProgramData%\40HXUnlock\registered"
exit /b 0
:TestCheckSharedDrivers
exit /b 0
:TestSchtasks
exit /b 0
'@
    $batch = Join-Path $tempRoot 'setup.bat'
    [IO.File]::WriteAllText($batch, $source, [Text.UTF8Encoding]::new($false))
    Copy-Item -LiteralPath (Join-Path $root 'windows-v3.0/release/RunUnlock.bat') -Destination $tempRoot
    Add-Type -TypeDefinition @'
using System;
using System.IO;
class FakeInstaller {
    static int Main(string[] args) {
        if (String.Join(" ", args) != "-gen2-30hx -silent -batch") return 91;
        string dir = Path.Combine(Environment.GetEnvironmentVariable("ProgramData"), "40HXUnlock");
        Directory.CreateDirectory(dir);
        string countPath = Path.Combine(dir, "count");
        int count = File.Exists(countPath) ? int.Parse(File.ReadAllText(countPath)) : 0;
        File.WriteAllText(countPath, (++count).ToString());
        string mode = Environment.GetEnvironmentVariable("FAKE_MODE");
        DateTime started = DateTime.UtcNow;
        File.WriteAllText(Path.Combine(dir, "child_started_utc"), started.ToString("o"));
        if (mode != "missing" && mode != "missing_error") {
            string code = mode == "nogpu" ? "NO_GPU" : mode == "gen1" || mode == "gen1_zero" ? "GEN1_STUCK" : mode == "driver_error" ? "DRV_FAIL" : mode == "badtoken" ? "GEN2_SUCCESS_EXTRA" : "GEN2_SUCCESS";
            string error = mode == "gen1" || mode == "gen1_zero" ? "GEN1_STUCK" : mode == "driver_error" ? "MMIO_UNAVAILABLE" : mode == "nogpu" ? "GPU_NOT_FOUND" : "NONE";
            File.WriteAllText(Path.Combine(dir, "cmp30hx_batch_status.txt"), "STATUS_CODE=" + code + "\r\nERROR_CODE=" + error + "\r\nGPU TLS=Gen1 | diagnostic detail\r\n");
        }
        return mode == "driver_error" ? 41 : mode == "missing_error" ? 29 : mode == "gen1" ? 17 : mode == "error" ? 1 : 0;
    }
}
'@ -OutputAssembly (Join-Path $tempRoot 'UnlockAIO.exe') -OutputType ConsoleApplication
    $failures = New-Object 'Collections.Generic.List[string]'
    foreach ($case in @(
        @{Mode='preflight'; Expected=0; Count=0; Flags='-preflight'},
        @{Mode='preflight_fail'; Expected=1; Count=0; Flags='-preflight'; Preflight='no-gpu'; Step='preflight'; Status='UNKNOWN'; Error='PREFLIGHT_FAILED'},
        @{Mode='wrong_hardware'; Expected=1; Count=0; Flags=''; Preflight='no-gpu'; Step='preflight'; Status='UNKNOWN'; Error='PREFLIGHT_FAILED'},
        @{Mode='preflight_error'; Expected=23; Count=0; Flags=''; Preflight='error'; Step='preflight'; Status='UNKNOWN'; Error='PREFLIGHT_FAILED'},
        @{Mode='remove_failure'; Expected=1; Count=0; Flags=''; Task='success'; Remove='fail'; Step='persistence'; Status='UNKNOWN'; Error='PERSISTENCE_REMOVE_FAILED'},
        @{Mode='unknown_flag'; Expected=2; Count=0; Flags='-typo'},
        @{Mode='success'; Expected=0; Count=1; Flags=''},
        @{Mode='missing'; Expected=1; Count=1; Flags=''; Step='negotiate'; Status='UNKNOWN'; Error='STATUS_MISSING'},
        @{Mode='missing_error'; Expected=29; Count=1; Flags=''; Step='negotiate'; Status='UNKNOWN'; Error='STATUS_MISSING'},
        @{Mode='nogpu'; Expected=1; Count=1; Flags=''; Step='negotiate'; Status='NO_GPU'; Error='GPU_NOT_FOUND'},
        @{Mode='gen1'; Expected=17; Count=1; Flags=''; Step='negotiate'; Status='GEN1_STUCK'; Error='GEN1_STUCK'},
        @{Mode='gen1_zero'; Expected=1; Count=1; Flags=''; Step='negotiate'; Status='GEN1_STUCK'; Error='GEN1_STUCK'},
        @{Mode='driver_error'; Expected=41; Count=1; Flags=''; Step='negotiate'; Status='DRV_FAIL'; Error='MMIO_UNAVAILABLE'},
        @{Mode='badtoken'; Expected=1; Count=1; Flags=''; Step='negotiate'; Status='UNKNOWN'; Error='STATUS_INVALID'},
        @{Mode='error'; Expected=1; Count=1; Flags=''; Step='negotiate'; Status='UNKNOWN'; Error='CHILD_EXIT_FAILED'},
        @{Mode='task_success'; Expected=0; Count=1; Flags=''; Task='success'},
        @{Mode='task_failure'; Expected=1; Count=1; Flags=''; Task='fail'; Step='persistence'; Status='UNKNOWN'; Error='PERSISTENCE_CONFIGURE_FAILED'},
        @{Mode='task_error'; Expected=37; Count=1; Flags=''; Task='error'; Step='persistence'; Status='UNKNOWN'; Error='PERSISTENCE_CONFIGURE_FAILED'},
        @{Mode='task_nogpu'; Expected=1; Count=1; Flags=''; Task='success'; InstallerMode='nogpu'},
        @{Mode='mock'; Expected=0; Count=0; Flags='-mock'},
        @{Mode='mockfail'; Expected=1; Count=0; Flags='-mock-fail'},
        @{Mode='mockdriver'; Expected=1; Count=0; Flags='-mock-winring0'},
        @{Mode='mocknogpu'; Expected=1; Count=0; Flags='-mock-nogpu'},
        @{Mode='mockmissing'; Expected=1; Count=0; Flags='-mock-missing-status'}
    )) {
        $env:AIO_TEST_PROGRAMFILES = Join-Path $tempRoot ("Program Files " + $case.Mode)
        $env:ProgramData = Join-Path $tempRoot ("Program Data " + $case.Mode)
        $env:FAKE_MODE = if ($case.InstallerMode) { $case.InstallerMode } else { $case.Mode }
        $env:TASK_MODE = $case.Task
        $env:PREFLIGHT_MODE = $case.Preflight
        $env:REMOVE_MODE = $case.Remove
        $env:CMP_DIAG_ROOT = Join-Path $tempRoot ('diagnostics ' + $case.Mode)
        New-Item -ItemType Directory -Path $env:CMP_DIAG_ROOT | Out-Null
        $staleSession = Join-Path $env:CMP_DIAG_ROOT 'latest_session.json'
        $staleJSON = '{"session_id":"old-session","status_code":"DRV_FAIL","error_code":"STALE_DRIVER_ERROR","last_step":"old-step"}'
        [IO.File]::WriteAllText($staleSession, $staleJSON)
        $stateDir = New-Item -ItemType Directory -Path (Join-Path $env:ProgramData '40HXUnlock') -Force
        $sharedStatus = Join-Path $stateDir.FullName 'gen2_status.txt'
        Set-Content -LiteralPath $sharedStatus -Value 'Keep shared status'
        Set-Content -LiteralPath (Join-Path $stateDir.FullName 'cmp30hx_batch_status.txt') -Value "STATUS_CODE=GEN2_SUCCESS`r`nERROR_CODE=STALE_STATUS_ERROR"
        $taskFlag = if ($case.Task) { '' } else { '-notask' }
        $before = [DateTimeOffset]::UtcNow
        $output = & $env:ComSpec /d /c "call `"$batch`" -noadmin -nocheck $taskFlag -nowait $($case.Flags)" 2>&1
        $actualExit = $LASTEXITCODE
        $after = [DateTimeOffset]::UtcNow
        if ($actualExit -ne $case.Expected) { $failures.Add("$($case.Mode): exit $actualExit instead of $($case.Expected)`n$($output -join "`n")") }
        if ($case.Step) {
            $sessions = @(Get-ChildItem -LiteralPath $env:CMP_DIAG_ROOT -Filter '*.json' -File | Where-Object { $_.Name -ne 'latest_session.json' })
            if ($sessions.Count -ne 1) {
                $failures.Add("$($case.Mode): expected one fresh batch session, got $($sessions.Count)")
            } else {
                $session = Get-Content -LiteralPath $sessions[0].FullName -Raw | ConvertFrom-Json
                foreach ($field in @('last_step', 'status_code', 'error_code', 'exit_code')) {
                    $expected = switch ($field) { 'last_step' { $case.Step }; 'status_code' { $case.Status }; 'error_code' { $case.Error }; 'exit_code' { $case.Expected } }
                    if ($session.$field -ne $expected) { $failures.Add("$($case.Mode): $field='$($session.$field)', expected '$expected'") }
                }
                if (-not $session.started_utc -or -not $session.finished_utc) {
                    $failures.Add("$($case.Mode): missing started_utc/finished_utc")
                } else {
                    $started = [DateTimeOffset]::Parse($session.started_utc)
                    $finished = [DateTimeOffset]::Parse($session.finished_utc)
                    if ($started -lt $before -or $started -gt $finished -or $finished -gt $after) { $failures.Add("$($case.Mode): timestamps are outside this run") }
                    if ($case.Count -gt 0) {
                        $childStarted = [DateTimeOffset]::Parse([IO.File]::ReadAllText((Join-Path $stateDir.FullName 'child_started_utc')))
                        if ($started -gt $childStarted) { $failures.Add("$($case.Mode): started_utc was recorded after child start") }
                    }
                }
                if ($case.Count -eq 0 -and $session.log_paths.batch_status) { $failures.Add("$($case.Mode): early failure attributed stale status to this run") }
                if ($session.raw_error -match 'STALE_' -or [IO.File]::ReadAllText($staleSession) -ne $staleJSON) { $failures.Add("$($case.Mode): reused or overwrote the previous session") }
            }
        }
        $countPath = Join-Path $env:ProgramData '40HXUnlock\count'
        $count = if (Test-Path $countPath) { [int](Get-Content $countPath -Raw) } else { 0 }
        if ($count -ne $case.Count) { throw "$($case.Mode): expected $($case.Count) invocations, got $count" }
        $installDir = Join-Path $env:AIO_TEST_PROGRAMFILES '40HXUnlock'
        $runnerExists = Test-Path (Join-Path $installDir 'RunUnlock.bat')
        if ($runnerExists -ne ($case.Count -gt 0)) { throw "$($case.Mode): unexpected deployment result" }
        if ((Get-Content -LiteralPath $sharedStatus -Raw).Trim() -ne 'Keep shared status') { throw "$($case.Mode): shared status was overwritten" }
        $registered = Test-Path (Join-Path $env:ProgramData '40HXUnlock\registered')
        if ($registered -ne ($case.Mode -eq 'task_success')) { throw "$($case.Mode): unexpected persistence result" }
        Write-Host "PASS integration $($case.Mode)"
    }
    $env:AIO_TEST_PROGRAMFILES = Join-Path $tempRoot 'Program Files copy failure'
    $env:ProgramData = Join-Path $tempRoot 'Program Data copy failure'
    $env:CMP_DIAG_ROOT = Join-Path $tempRoot 'diagnostics copy failure'
    New-Item -ItemType Directory -Path $env:AIO_TEST_PROGRAMFILES | Out-Null
    [IO.File]::WriteAllText((Join-Path $env:AIO_TEST_PROGRAMFILES '40HXUnlock'), 'block directory creation')
    $output = & $env:ComSpec /d /c "`"$batch`" -noadmin -nocheck -notask -nowait" 2>&1
    if ($LASTEXITCODE -ne 1) { throw "copy failure: expected exit 1, got $LASTEXITCODE" }
    if (Test-Path (Join-Path $env:ProgramData '40HXUnlock\count')) { throw 'Installer ran after copy failure' }
    $copySession = Get-ChildItem -LiteralPath $env:CMP_DIAG_ROOT -Filter '*.json' -File | Select-Object -First 1 | Get-Content -Raw | ConvertFrom-Json
    if ($copySession.last_step -ne 'deploy' -or $copySession.status_code -ne 'UNKNOWN' -or $copySession.error_code -ne 'DEPLOY_FAILED') { $failures.Add('copy failure: wrong deployment diagnostic') }
    Write-Host 'PASS integration copy failure'
    if ($failures.Count -gt 0) { throw ($failures -join "`n") }
    Write-Host 'PASS diagnostics: fresh status, child exit codes, pipeline steps, and run timestamps'

    $env:AIO_TEST_PROGRAMFILES = Join-Path $tempRoot 'Program Files task_success'
    $env:ProgramData = Join-Path $tempRoot 'Program Data task_success'
    $installDir = Join-Path $env:AIO_TEST_PROGRAMFILES '40HXUnlock'
    $stateDir = Join-Path $env:ProgramData '40HXUnlock'
    $registration = Join-Path $stateDir 'registered'
    $batchStatus = Join-Path $stateDir 'cmp30hx_batch_status.txt'
    $sharedStatus = Join-Path $stateDir 'gen2_status.txt'
    $keepFile = Join-Path $installDir 'user-note.txt'
    Set-Content -LiteralPath $keepFile -Value 'Keep'
    $env:REMOVE_MODE = 'fail'
    $output = & $env:ComSpec /d /c "`"$batch`" -uninstall -noadmin -nowait" 2>&1
    if ($LASTEXITCODE -ne 1 -or -not (Test-Path $registration) -or -not (Test-Path (Join-Path $installDir 'UnlockAIO.exe'))) {
        throw "Uninstall proceeded after task removal failed`n$($output -join "`n")"
    }
    Write-Host 'PASS uninstall task removal failure'
    $env:REMOVE_MODE = ''
    $output = & $env:ComSpec /d /c "`"$batch`" -cleantasks -noadmin -nowait" 2>&1
    if ($LASTEXITCODE -ne 0 -or (Test-Path $registration) -or -not (Test-Path $batchStatus) -or -not (Test-Path (Join-Path $installDir 'UnlockAIO.exe'))) {
        throw "Unexpected task-only cleanup result`n$($output -join "`n")"
    }
    Write-Host 'PASS task-only cleanup'
    foreach ($pass in 1, 2) {
        $output = & $env:ComSpec /d /c "`"$batch`" -uninstall -noadmin -nowait" 2>&1
        if ($LASTEXITCODE -ne 0 -or (Test-Path $batchStatus) -or -not (Test-Path $sharedStatus)) { throw "Unexpected uninstall result on pass $pass" }
        if ((Test-Path (Join-Path $installDir 'UnlockAIO.exe')) -or (Test-Path (Join-Path $installDir 'RunUnlock.bat')) -or -not (Test-Path $keepFile)) {
            throw "Uninstall did not remove only the deployed files"
        }
        Write-Host "PASS uninstall pass $pass"
    }

    $launcher = Join-Path $tempRoot 'Launch_WebUI.bat'
    Copy-Item -LiteralPath (Join-Path $root 'Launch_WebUI.bat') -Destination $launcher
    $launcherArgs = '"' + $launcher + '" -noadmin'
    $output = & $env:ComSpec /d /c $launcherArgs 2>&1
    if ($LASTEXITCODE -ne 1) { throw "Launcher accepted missing release directory: $output" }
    Write-Host 'PASS launcher rejects missing release directory'

    $releaseDir = Join-Path $tempRoot 'windows-v3.0/release'
    New-Item -ItemType Directory -Force -Path $releaseDir | Out-Null
    Copy-Item -LiteralPath (Join-Path $tempRoot 'UnlockAIO.exe') -Destination $releaseDir
    $output = & $env:ComSpec /d /c $launcherArgs 2>&1
    if ($LASTEXITCODE -ne 0) { throw "Launcher failed from a path with spaces: $output" }
    Write-Host 'PASS launcher starts the packaged executable from a path with spaces'

    $env:CMP_DIAG_ROOT = Join-Path $tempRoot 'diag-root'
    $env:CMP_LOGS_ROOT = Join-Path $tempRoot 'logs-root'
    $env:PREFLIGHT_MODE = 'no-gpu'
    $env:AIO_FORCE_ERROR_PROMPT = '1'
    $env:AIO_ERROR_CHOICE = '2'
    $env:AIO_LANG = 'en'
    $promptOut = (& $env:ComSpec /d /c "`"$batch`" -noadmin -nocheck -notask -nowait" 2>&1) -join "`n"
    if ($LASTEXITCODE -ne 1) { throw "forced error prompt: expected exit 1, got $LASTEXITCODE" }
    $sessFiles = @(Get-ChildItem -LiteralPath $env:CMP_DIAG_ROOT -Filter '*.json' -File -ErrorAction SilentlyContinue | Where-Object { $_.Name -ne 'pending_prompt.json' })
    if ($sessFiles.Count -lt 1) { throw "Expected DiagSession JSON in $($env:CMP_DIAG_ROOT)`n$promptOut" }
    $sessObj = Get-Content -LiteralPath $sessFiles[0].FullName -Raw | ConvertFrom-Json
    if ($sessObj.tool_name -ne 'Setup_CMP30HX_WindowsAIO.bat') { throw "Unexpected tool_name: $($sessObj.tool_name)" }
    if ($promptOut -notmatch 'Send error report' -or $promptOut -notmatch 'Save locally') {
        throw "Expected English 3-choice prompt in output:`n$promptOut"
    }
    if ($promptOut -notmatch 'Collect_VGA_Report\.bat') {
        throw "Expected missing collector fallback notice in output:`n$promptOut"
    }
    Write-Host 'PASS Setup_CMP30HX_WindowsAIO.bat records DiagSession and handles forced error prompt with missing collector fallback'

    # T5: AIO_LANG -> CMP_UI_LANG -> lang.txt precedence + -Lang propagation + lang.txt non-mutation
    $env:LOCALAPPDATA = Join-Path $tempRoot 'localappdata-t5'
    $langFile = Join-Path $env:LOCALAPPDATA '40HXUnlock\lang.txt'
    New-Item -ItemType Directory -Force -Path (Split-Path $langFile) | Out-Null
    [IO.File]::WriteAllText($langFile, "vi`n", [Text.UTF8Encoding]::new($false))
    $mockCollectorArgs = Join-Path $tempRoot 'mock-collector-args.txt'
    $mockCollector = Join-Path $tempRoot 'Collect_VGA_Report.bat'
    [IO.File]::WriteAllText($mockCollector, "@echo off`r`n>`"$mockCollectorArgs`" echo %*`r`nexit /b 0`r`n", [Text.UTF8Encoding]::new($false))
    $env:AIO_ERROR_CHOICE = '2'
    $env:AIO_LANG = 'zh-Hans'
    $env:CMP_UI_LANG = 'en'
    $runBatUtf8 = {
        param([string]$CmdLine)
        $psi = New-Object Diagnostics.ProcessStartInfo
        $psi.FileName = $env:ComSpec
        $psi.Arguments = '/d /c ' + $CmdLine
        $psi.UseShellExecute = $false
        $psi.RedirectStandardOutput = $true
        $psi.RedirectStandardError = $true
        $psi.StandardOutputEncoding = [Text.UTF8Encoding]::new($false)
        $psi.StandardErrorEncoding = [Text.UTF8Encoding]::new($false)
        $p = [Diagnostics.Process]::Start($psi)
        $out = $p.StandardOutput.ReadToEnd() + "`n" + $p.StandardError.ReadToEnd()
        $p.WaitForExit()
        return [pscustomobject]@{ ExitCode = $p.ExitCode; Output = $out }
    }
    $zhRes = & $runBatUtf8 "`"$batch`" -noadmin -nocheck -notask -nowait"
    if ($zhRes.ExitCode -ne 1 -or $zhRes.Output -notmatch '仅本地保存') {
        throw "Expected zh prompt when AIO_LANG=zh-Hans overrides CMP_UI_LANG=en:`n$($zhRes.Output)"
    }
    $passedArgs = Get-Content -LiteralPath $mockCollectorArgs -Raw
    if ($passedArgs -notmatch '-Lang zh\b' -or $passedArgs -notmatch '-ErrorActionChoice save') {
        throw "Expected Setup AIO to pass -Lang zh to collector, got: $passedArgs"
    }
    if ((Get-Content -LiteralPath $langFile -Raw) -ne "vi`n") {
        throw "Setup AIO error prompt must not modify lang.txt"
    }
    # Invalid AIO_LANG must fall through to CMP_UI_LANG=en
    $env:AIO_LANG = 'invalid-lang'
    $enRes = & $runBatUtf8 "`"$batch`" -noadmin -nocheck -notask -nowait"
    if ($enRes.ExitCode -ne 1 -or $enRes.Output -notmatch 'Save locally') {
        throw "Expected invalid AIO_LANG to fall through to CMP_UI_LANG=en:`n$($enRes.Output)"
    }
    $passedArgs2 = Get-Content -LiteralPath $mockCollectorArgs -Raw
    if ($passedArgs2 -notmatch '-Lang en\b') {
        throw "Expected fallback -Lang en passed to collector, got: $passedArgs2"
    }
    Write-Host 'PASS Setup_CMP30HX_WindowsAIO.bat error prompt honors AIO_LANG -> CMP_UI_LANG -> lang.txt and passes -Lang without mutating lang.txt'

    # T12: Interactive 3-lang chooser, Enter keeps lang.txt, security warning + VI original + cancel abort, space/diacritic path, Fix CSM + PS helpers
    $spaceDir = Join-Path $tempRoot 'Thư mục kiểm thử T12'
    New-Item -ItemType Directory -Force -Path $spaceDir | Out-Null
    $aioSpaceBat = Join-Path $spaceDir 'Setup_CMP30HX_WindowsAIO.bat'
    Copy-Item -LiteralPath $batch -Destination $aioSpaceBat
    $fixSource = [IO.File]::ReadAllText((Join-Path $root 'Fix_CMP30HX_CSM_Error43.bat'), [Text.UTF8Encoding]::new($false))
    $fixSpaceBat = Join-Path $spaceDir 'Fix_CMP30HX_CSM_Error43.bat'
    [IO.File]::WriteAllText($fixSpaceBat, $fixSource, [Text.UTF8Encoding]::new($false))

    $runInteractiveBat = {
        param([string]$BatPath, [string]$ArgsStr, [string]$StdinText, [hashtable]$EnvOverrides)
        $inFile = Join-Path $tempRoot ('stdin-' + [guid]::NewGuid().ToString('N') + '.txt')
        [IO.File]::WriteAllText($inFile, $StdinText, [Text.Encoding]::ASCII)
        try {
            $psi = New-Object Diagnostics.ProcessStartInfo
            $psi.FileName = $env:ComSpec
            $psi.Arguments = '/d /c call "' + $BatPath + '" ' + $ArgsStr + ' < "' + $inFile + '"'
            $psi.WorkingDirectory = (Split-Path -Parent $BatPath)
            $psi.UseShellExecute = $false
            $psi.RedirectStandardOutput = $true
            $psi.RedirectStandardError = $true
            $psi.StandardOutputEncoding = [Text.UTF8Encoding]::new($false)
            $psi.StandardErrorEncoding = [Text.UTF8Encoding]::new($false)
            foreach ($k in $EnvOverrides.Keys) {
                $psi.EnvironmentVariables[$k] = $EnvOverrides[$k]
            }
            $p = [Diagnostics.Process]::Start($psi)
            $outTask = $p.StandardOutput.ReadToEndAsync()
            $errTask = $p.StandardError.ReadToEndAsync()
            if (-not $p.WaitForExit(15000)) {
                try { $p.Kill() } catch {}
                throw "Interactive BAT timed out: $BatPath $ArgsStr"
            }
            $out = $outTask.GetAwaiter().GetResult() + "`n" + $errTask.GetAwaiter().GetResult()
            return [pscustomobject]@{ ExitCode = $p.ExitCode; Output = $out }
        } finally {
            Remove-Item -LiteralPath $inFile -Force -ErrorAction SilentlyContinue
        }
    }

    # 1) Pressing Enter keeps existing lang.txt ('zh') and renders zh menu, then cancel [1] with N keeps system untouched
    $env:LOCALAPPDATA = Join-Path $tempRoot 'localappdata-t12'
    $langT12 = Join-Path $env:LOCALAPPDATA '40HXUnlock\lang.txt'
    New-Item -ItemType Directory -Force -Path (Split-Path $langT12) | Out-Null
    [IO.File]::WriteAllText($langT12, "zh`n", [Text.UTF8Encoding]::new($false))
    $t12Env = @{
        LOCALAPPDATA         = $env:LOCALAPPDATA
        CMP_UI_LANG          = ''
        AIO_LANG             = ''
        CMP_FORCE_INTERACTIVE = '1'
        AIO_TEST_PROGRAMFILES = (Join-Path $tempRoot 'PF_T12_ZH')
        ProgramData          = (Join-Path $tempRoot 'PD_T12_ZH')
    }
    New-Item -ItemType Directory -Force -Path $t12Env.ProgramData | Out-Null
    $resZh = & $runInteractiveBat $aioSpaceBat '-noadmin' "`r`n1`r`nN`r`n5`r`n" $t12Env
    if ($resZh.ExitCode -ne 0) { throw "AIO interactive zh cancel exit $($resZh.ExitCode):`n$($resZh.Output)" }
    if ($resZh.Output -notmatch 'Chon ngon ngu|选择语言' -or $resZh.Output -notmatch 'Ban goc VI:' -or $resZh.Output -notmatch '已取消') {
        throw "AIO zh interactive output missing chooser / VI original / cancel notice:`n$($resZh.Output)"
    }
    if ((Get-Content -LiteralPath $langT12 -Raw).Trim() -ne 'zh') {
        throw 'Pressing Enter overwrote saved lang.txt instead of keeping zh'
    }
    if (Test-Path (Join-Path $t12Env.ProgramData '40HXUnlock\count')) {
        throw 'Declined AIO confirmation modified system/installer count'
    }

    # 2) Selecting [2] English persists 'en' to lang.txt and cancels cleanly
    $t12Env.AIO_TEST_PROGRAMFILES = Join-Path $tempRoot 'PF_T12_EN'
    $t12Env.ProgramData = Join-Path $tempRoot 'PD_T12_EN'
    New-Item -ItemType Directory -Force -Path $t12Env.ProgramData | Out-Null
    $resEn = & $runInteractiveBat $aioSpaceBat '-noadmin' "2`r`n1`r`nN`r`n5`r`n" $t12Env
    if ($resEn.ExitCode -ne 0 -or $resEn.Output -notmatch 'Ban goc VI:' -or $resEn.Output -notmatch 'Cancel') {
        throw "AIO en interactive output invalid:`n$($resEn.Output)"
    }
    if ((Get-Content -LiteralPath $langT12 -Raw).Trim() -ne 'en') {
        throw "Selecting [2] did not persist 'en' to lang.txt"
    }

    # 3) Fix_CMP30HX_CSM_Error43.bat interactive 3-lang chooser + VI/EN/ZH security cancel + space/diacritic path
    [IO.File]::WriteAllText($langT12, "en`n", [Text.UTF8Encoding]::new($false))
    $fixRes = & $runInteractiveBat $fixSpaceBat '-noadmin' "`r`n1`r`nN`r`n0`r`n" $t12Env
    if ($fixRes.ExitCode -ne 0 -or $fixRes.Output -notmatch 'Chon ngon ngu|Select language' -or $fixRes.Output -notmatch 'Ban goc VI:' -or $fixRes.Output -notmatch 'Cancel') {
        throw "Fix_CMP30HX_CSM_Error43.bat interactive en output invalid:`n$($fixRes.Output)"
    }

    # Chỉ kiểm tra bản Unity helper trong sandbox, không tạo khóa registry thật.
    $unityMock = Join-Path $tempRoot 'Set-UnityD3D12.ps1'
    $unitySource = [IO.File]::ReadAllText((Join-Path $root 'scripts\Set-UnityD3D12.ps1'))
    $unitySource = $unitySource.Replace('HKCU:\Software\Microsoft\DirectX\UserGpuPreferences', (Join-Path $tempRoot 'UserGpuPreferences'))
    [IO.File]::WriteAllText($unityMock, $unitySource, [Text.UTF8Encoding]::new($true))
    # 4) Localized PS helpers: Register-UnlockTask.ps1 & Set-UnityD3D12.ps1 across vi/en/zh
    foreach ($pair in @(
        @{ Lang = 'vi'; RegPat = 'khong hop le|không hợp lệ'; UnityPat = 'Hoan tat|Hoàn tất' },
        @{ Lang = 'en'; RegPat = 'Invalid runner path'; UnityPat = 'Finished scanning|DirectX 12' },
        @{ Lang = 'zh'; RegPat = '无效|路径'; UnityPat = '完成|DirectX 12' }
    )) {
        $psi = New-Object Diagnostics.ProcessStartInfo
        $psi.FileName = 'powershell.exe'
        $psi.Arguments = "-NoProfile -ExecutionPolicy Bypass -File `"$(Join-Path $root 'scripts\Register-UnlockTask.ps1')`" -ExePath relative\RunUnlock.bat -Lang $($pair.Lang)"
        $psi.UseShellExecute = $false
        $psi.RedirectStandardOutput = $true
        $psi.RedirectStandardError = $true
        $psi.StandardOutputEncoding = [Text.UTF8Encoding]::new($false)
        $psi.StandardErrorEncoding = [Text.UTF8Encoding]::new($false)
        $rp = [Diagnostics.Process]::Start($psi)
        $regOut = $rp.StandardOutput.ReadToEnd() + "`n" + $rp.StandardError.ReadToEnd()
        $rp.WaitForExit()
        if ($rp.ExitCode -eq 0 -or $regOut -notmatch $pair.RegPat) {
            throw "Register-UnlockTask.ps1 [$($pair.Lang)] did not emit localized error matching '$($pair.RegPat)':`n$regOut"
        }
        $psiU = New-Object Diagnostics.ProcessStartInfo
        $psiU.FileName = 'powershell.exe'
        $psiU.Arguments = "-NoProfile -ExecutionPolicy Bypass -Command `"[Console]::OutputEncoding=[Text.UTF8Encoding]::new(`$false); & '$unityMock' -ScanDesktop:`$false -Lang $($pair.Lang)`""
        $psiU.UseShellExecute = $false
        $psiU.RedirectStandardOutput = $true
        $psiU.RedirectStandardError = $true
        $psiU.StandardOutputEncoding = [Text.UTF8Encoding]::new($false)
        $psiU.StandardErrorEncoding = [Text.UTF8Encoding]::new($false)
        $up = [Diagnostics.Process]::Start($psiU)
        $unityOut = $up.StandardOutput.ReadToEnd() + "`n" + $up.StandardError.ReadToEnd()
        $up.WaitForExit()
        if ($up.ExitCode -ne 0 -or $unityOut -notmatch $pair.UnityPat) {
            throw "Set-UnityD3D12.ps1 [$($pair.Lang)] output mismatch:`n$unityOut"
        }
    }
    Write-Host 'PASS T12 interactive 3-lang chooser, cancellation, diacritic path, and PS helper localization'

    # T13: Real :CheckSharedDrivers records exact conflicting services/files in BATCH_ERROR_DETAIL & session raw_error (Issue #47)
    $sharedSrc = [IO.File]::ReadAllText((Join-Path $root 'Setup_CMP30HX_WindowsAIO.bat'), [Text.UTF8Encoding]::new($false))
    $sharedSrc = $sharedSrc.Replace('%ProgramFiles%', '%AIO_TEST_PROGRAMFILES%')
    $sharedSrc = $sharedSrc.Replace('call :PreflightDiagnostic', 'call :TestPreflightOk')
    $sharedSrc = $sharedSrc.Replace('sc query ', 'call :MockScQuery ')
    $sharedSrc = $sharedSrc.Replace('"%SystemRoot%\System32\drivers\', '"%AIO_MOCK_SYSDRV%\')
    $sharedSrc = $sharedSrc.Replace('call :FindInstallerFiles', 'call :TestFindOk')
    $sharedSrc += @'

:TestPreflightOk
exit /b 0
:TestFindOk
exit /b 0
:MockScQuery
if /i "%~1"=="ThrottleStop" exit /b 0
exit /b 1060
'@
    $sharedBat = Join-Path $tempRoot 'setup-shared-drv.bat'
    [IO.File]::WriteAllText($sharedBat, $sharedSrc, [Text.UTF8Encoding]::new($false))
    $mockSysDrv = Join-Path $tempRoot 'mock-sysdrv'
    New-Item -ItemType Directory -Force -Path $mockSysDrv | Out-Null
    [IO.File]::WriteAllText((Join-Path $mockSysDrv 'WinRing0x64.sys'), 'mock', [Text.UTF8Encoding]::new($false))
    $env:AIO_MOCK_SYSDRV = $mockSysDrv
    $env:CMP_DIAG_ROOT = Join-Path $tempRoot 'diag-shared-drv'
    New-Item -ItemType Directory -Force -Path $env:CMP_DIAG_ROOT | Out-Null
    $sharedOut = (& $env:ComSpec /d /c "call `"$sharedBat`" -noadmin -notask -nowait" 2>&1) -join "`n"
    if ($LASTEXITCODE -ne 1) { throw "shared driver test: expected exit 1, got $LASTEXITCODE`n$sharedOut" }
    $sharedSess = Get-ChildItem -LiteralPath $env:CMP_DIAG_ROOT -Filter '*.json' -File | Where-Object { $_.Name -ne 'latest_session.json' } | Select-Object -First 1 | Get-Content -Raw | ConvertFrom-Json
    if ($sharedSess.error_code -ne 'SHARED_DRIVER_FOUND') { throw "shared driver test: wrong error_code $($sharedSess.error_code)" }
    if ($sharedSess.raw_error -notmatch 'ThrottleStop' -or $sharedSess.raw_error -notmatch 'WinRing0x64\.sys') {
        throw "shared driver test: raw_error missing conflicting driver details: $($sharedSess.raw_error)"
    }
    Write-Host 'PASS T13 CheckSharedDrivers records exact conflicting services/files in raw_error'
} finally {
    foreach ($name in $previous.Keys) { [Environment]::SetEnvironmentVariable($name, $previous[$name], 'Process') }
    Remove-Item -LiteralPath $tempRoot -Recurse -Force -ErrorAction SilentlyContinue
}
