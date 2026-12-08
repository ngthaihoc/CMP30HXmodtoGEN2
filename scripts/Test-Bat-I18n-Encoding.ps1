$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
$utf8NoBom = New-Object Text.UTF8Encoding($false)
$sandbox = Join-Path $env:TEMP ('CMP40HX_T13_' + [guid]::NewGuid().ToString('N'))
New-Item -ItemType Directory -Path $sandbox -Force | Out-Null

function Assert-Cond([bool]$Cond, [string]$Msg) {
    if (-not $Cond) { throw $Msg }
}

function Invoke-CmdFile {
    param(
        [string]$BatPath,
        [string]$ArgsStr,
        [string]$StdinText = $null,
        [string]$WorkDir = $env:TEMP,
        [int]$CodePage = 65001,
        [hashtable]$EnvVars = @{}
    )
    $inFile = $null
    $cmdInner = "chcp $CodePage <nul >nul 2>&1 & call `"$BatPath`""
    if ($ArgsStr) { $cmdInner += " $ArgsStr" }
    if ($null -ne $StdinText) {
        $inFile = Join-Path $sandbox ('in_' + [guid]::NewGuid().ToString('N') + '.txt')
        [IO.File]::WriteAllText($inFile, $StdinText, [Text.Encoding]::ASCII)
        $cmdInner += " < `"$inFile`""
    }
    try {
        $psi = New-Object Diagnostics.ProcessStartInfo
        $psi.FileName = $env:ComSpec
        $psi.Arguments = '/d /c ' + $cmdInner
        $psi.WorkingDirectory = $WorkDir
        $psi.UseShellExecute = $false
        $psi.RedirectStandardOutput = $true
        $psi.RedirectStandardError = $true
        $psi.StandardOutputEncoding = $utf8NoBom
        $psi.StandardErrorEncoding = $utf8NoBom
        foreach ($k in $EnvVars.Keys) {
            $psi.EnvironmentVariables[$k] = $EnvVars[$k]
        }
        $p = [Diagnostics.Process]::Start($psi)
        $outTask = $p.StandardOutput.ReadToEndAsync()
        $errTask = $p.StandardError.ReadToEndAsync()
        if (-not $p.WaitForExit(15000)) {
            try { $p.Kill() } catch {}
            throw "Timed out: $cmdInner"
        }
        $out = $outTask.GetAwaiter().GetResult() + "`n" + $errTask.GetAwaiter().GetResult()
        return [pscustomobject]@{ ExitCode = $p.ExitCode; Output = $out }
    } finally {
        if ($inFile) { Remove-Item -LiteralPath $inFile -Force -ErrorAction SilentlyContinue }
    }
}

try {
    # 1. Mock sandbox for Launch_WebUI.bat (tests interactive 3-lang chooser, -elevated single-prompt, ProgramData fallback, foreign CWD)
    $webRoot = Join-Path $sandbox 'web_app'
    $webRel = Join-Path $webRoot 'windows-v3.0\release'
    New-Item -ItemType Directory -Path $webRel -Force | Out-Null
    Copy-Item -LiteralPath (Join-Path $root 'Launch_WebUI.bat') -Destination (Join-Path $webRoot 'Launch_WebUI.bat')
    $mockLog = Join-Path $sandbox 'launch_probe.txt'
    Add-Type -TypeDefinition @'
using System;
using System.IO;
class MockWebLaunchExe {
    static int Main(string[] args) {
        string logPath = Environment.GetEnvironmentVariable("MOCK_LAUNCH_LOG");
        string langEnv = Environment.GetEnvironmentVariable("CMP_UI_LANG") ?? "";
        File.WriteAllText(logPath, "ARGS=" + string.Join(" ", args) + "|ENV=" + langEnv);
        return 0;
    }
}
'@ -OutputAssembly (Join-Path $webRel 'UnlockAIO.exe') -OutputType ConsoleApplication

    $localApp = Join-Path $sandbox 'LocalApp'
    $progData = Join-Path $sandbox 'ProgData'
    New-Item -ItemType Directory -Path (Join-Path $localApp '40HXUnlock'), (Join-Path $progData '40HXUnlock') -Force | Out-Null
    [IO.File]::WriteAllText((Join-Path $localApp '40HXUnlock\lang.txt'), "en`n", $utf8NoBom)
    [IO.File]::WriteAllText((Join-Path $progData '40HXUnlock\lang.txt'), "zh`n", $utf8NoBom)

    # 1a) Interactive chooser: Enter keeps lang.txt ('en'), menu/chooser shown once, runs from foreign CWD
    $r1 = Invoke-CmdFile -BatPath (Join-Path $webRoot 'Launch_WebUI.bat') -ArgsStr '-noadmin' -StdinText "`r`n" -WorkDir $env:TEMP -CodePage 65001 -EnvVars @{
        LOCALAPPDATA = $localApp; ProgramData = $progData; CMP_UI_LANG = ''; AIO_LANG = ''
        CMP_FORCE_INTERACTIVE = '1'; MOCK_LAUNCH_LOG = $mockLog
    }
    Assert-Cond ($r1.ExitCode -eq 0) "Launch_WebUI interactive failed ($($r1.ExitCode)):`n$($r1.Output)"
    $chooserHits = ([regex]::Matches($r1.Output, 'Chon ngon ngu')).Count
    Assert-Cond ($chooserHits -eq 1) "Expected chooser once, got $chooserHits`n$($r1.Output)"
    Assert-Cond ((Get-Content -LiteralPath (Join-Path $localApp '40HXUnlock\lang.txt') -Raw).Trim() -eq 'en') 'Enter modified lang.txt'
    $probe = Get-Content -LiteralPath $mockLog -Raw
    Assert-Cond ($probe -match 'ENV=en' -and $probe -match '-lang en') "Mock UnlockAIO did not receive en: $probe"
    Write-Host 'PASS launch_webui_interactive_enter_foreign_cwd'

    # 1b) Mock -elevated with different Admin ProgramData lang vs user explicit -lang, and NO duplicate prompt
    Remove-Item -LiteralPath $mockLog -Force -ErrorAction SilentlyContinue
    $r2 = Invoke-CmdFile -BatPath (Join-Path $webRoot 'Launch_WebUI.bat') -ArgsStr '-noadmin -elevated -lang en' -StdinText '' -WorkDir $env:TEMP -CodePage 437 -EnvVars @{
        LOCALAPPDATA = (Join-Path $sandbox 'EmptyAdminLocalApp'); ProgramData = $progData; CMP_UI_LANG = ''
        MOCK_LAUNCH_LOG = $mockLog
    }
    Assert-Cond ($r2.ExitCode -eq 0) "Launch_WebUI elevated explicit failed:`n$($r2.Output)"
    Assert-Cond (-not $r2.Output.Contains('Chon ngon ngu')) "Elevated run prompted chooser again:`n$($r2.Output)"
    $probe2 = Get-Content -LiteralPath $mockLog -Raw
    Assert-Cond ($probe2 -match 'ENV=en' -and $probe2 -match '-lang en') "Elevated explicit -lang en overridden by Admin profile: $probe2"
    Write-Host 'PASS launch_webui_elevated_explicit_overrides_admin_no_reprompt'

    # 1c) Mock -elevated without explicit -lang (empty user LOCALAPPDATA) falls back to ProgramData\lang.txt ('zh')
    Remove-Item -LiteralPath $mockLog -Force -ErrorAction SilentlyContinue
    $r3 = Invoke-CmdFile -BatPath (Join-Path $webRoot 'Launch_WebUI.bat') -ArgsStr '-noadmin -elevated' -StdinText '' -WorkDir $env:TEMP -CodePage 65001 -EnvVars @{
        LOCALAPPDATA = (Join-Path $sandbox 'EmptyAdminLocalApp'); ProgramData = $progData; CMP_UI_LANG = ''
        MOCK_ELEVATED_FLAG = '1'; MOCK_LAUNCH_LOG = $mockLog
    }
    Assert-Cond ($r3.ExitCode -eq 0) "Launch_WebUI elevated fallback failed:`n$($r3.Output)"
    Assert-Cond (-not $r3.Output.Contains('Chon ngon ngu')) "Elevated fallback re-prompted chooser"
    $probe3 = Get-Content -LiteralPath $mockLog -Raw
    Assert-Cond ($probe3 -match 'ENV=zh' -and $probe3 -match '-lang zh') "Elevated fallback did not use ProgramData zh: $probe3"
    Write-Host 'PASS launch_webui_elevated_programdata_fallback'

    # 2. make_usb_efi.bat: vi/en/zh across chcp 65001 and 437, foreign CWD, interactive chooser + technical abort checks
    $usbDir = Join-Path $sandbox 'usb_tools'
    New-Item -ItemType Directory -Path (Join-Path $usbDir 'files') -Force | Out-Null
    Copy-Item -LiteralPath (Join-Path $root 'windows-v3.0\release\make_usb_efi.bat') -Destination (Join-Path $usbDir 'make_usb_efi.bat')
    [IO.File]::WriteAllBytes((Join-Path $usbDir 'files\40HXUNLK.EFI'), (New-Object byte[] 70000))

    # 2a) Missing C:\ rejection via CLI drive C under zh + chcp 437 + foreign CWD
    $uZh = Invoke-CmdFile -BatPath (Join-Path $usbDir 'make_usb_efi.bat') -ArgsStr 'C -lang zh -silent' -StdinText "`r`n" -WorkDir $env:TEMP -CodePage 437 -EnvVars @{
        LOCALAPPDATA = $localApp; CMP_UI_LANG = ''
    }
    Assert-Cond ($uZh.ExitCode -eq 1) "Expected C: block exit 1, got $($uZh.ExitCode):`n$($uZh.Output)"
    Assert-Cond ($uZh.Output -match '禁止|系统盘|C:') "Expected zh C: block message:`n$($uZh.Output)"
    Write-Host 'PASS make_usb_efi_zh_chcp437_foreign_cwd'

    # 2b) Interactive chooser under en + chcp 65001 (Enter keeps 'en', cancel at drive prompt)
    $uEn = Invoke-CmdFile -BatPath (Join-Path $usbDir 'make_usb_efi.bat') -ArgsStr 'C' -StdinText "`r`n" -WorkDir $env:TEMP -CodePage 65001 -EnvVars @{
        LOCALAPPDATA = $localApp; CMP_UI_LANG = ''; CMP_FORCE_INTERACTIVE = '1'
    }
    Assert-Cond ($uEn.ExitCode -eq 1) "Expected en C: block exit 1, got $($uEn.ExitCode)"
    Assert-Cond ($uEn.Output.Contains('Chon ngon ngu') -and ($uEn.Output -match 'Not allowed|system drive')) "Expected interactive chooser and en error:`n$($uEn.Output)"
    Write-Host 'PASS make_usb_efi_interactive_en_chcp65001'

    # 3. RunUnlock.bat boundary: runner.log stays technical/untranslated across vi/en/zh
    $runDir = Join-Path $sandbox 'runner_boundary'
    New-Item -ItemType Directory -Path $runDir -Force | Out-Null
    Copy-Item -LiteralPath (Join-Path $root 'windows-v3.0\release\RunUnlock.bat') -Destination (Join-Path $runDir 'RunUnlock.bat')
    foreach ($lang in @('vi', 'en', 'zh')) {
        $logsDir = Join-Path $sandbox ("runner_logs_" + $lang)
        $resRun = Invoke-CmdFile -BatPath (Join-Path $runDir 'RunUnlock.bat') -ArgsStr '' -CodePage 65001 -EnvVars @{
            CMP_UI_LANG = $lang; CMP_LOGS_ROOT = $logsDir; ProgramData = $progData
        }
        Assert-Cond ($resRun.ExitCode -ne 0) "RunUnlock without EXE should fail"
        $rlog = Get-Content -LiteralPath (Join-Path $logsDir 'runner.log') -Raw
        Assert-Cond ($rlog -match 'RunUnlock\.bat early exit: missing_UnlockAIO\.exe') "runner.log translated or corrupted under ${lang}: $rlog"
    }
    Write-Host 'PASS rununlock_technical_log_boundary_across_langs'

    # 4. Control flow test under chcp 437 AND chcp 65001 for AIO BATs + FixCSM BAT
    foreach ($cp in @(437, 65001)) {
        $fixTest = Invoke-CmdFile -BatPath (Join-Path $root 'Fix_CMP30HX_CSM_Error43.bat') -ArgsStr '-noadmin' -StdinText "3`r`n1`r`nN`r`n0`r`n" -WorkDir $env:TEMP -CodePage $cp -EnvVars @{
            LOCALAPPDATA = (Join-Path $sandbox ('fix_cp_' + $cp)); CMP_UI_LANG = ''; CMP_FORCE_INTERACTIVE = '1'
        }
        Assert-Cond ($fixTest.ExitCode -eq 0 -and $fixTest.Output -match '已取消' -and $fixTest.Output -match 'Ban goc VI:') "Fix_CMP30HX_CSM_Error43 control flow failed under CP ${cp}:`n$($fixTest.Output)"
    }
    Write-Host 'PASS bat_control_flow_chcp_437_and_65001'

    # 5. T14: select_default_GPU.bat DirectX & OpenGL mock generation across vi/en/zh
    $selSandbox = Join-Path $sandbox 'sel_gpu_mock'
    $selShim = Join-Path $sandbox 'sel_shim'
    New-Item -ItemType Directory -Path $selSandbox, $selShim -Force | Out-Null
    Copy-Item -LiteralPath (Join-Path $root 'select_default_GPU\select_default_GPU.bat') -Destination (Join-Path $selSandbox 'select_default_GPU.bat')
    $regCmd = @'
@echo off
set "ALL=%*"
echo %ALL% | findstr /i /c:"4d36e968" | findstr /i /c:"/k" >nul && (
    echo HKEY_LOCAL_MACHINE\SYSTEM\CurrentControlSet\Control\Class\{4d36e968-e325-11ce-bfc1-08002be10318}\0001
    exit /b 0
)
echo %ALL% | findstr /i /c:"MatchingDeviceId" >nul && (
    echo.
    echo HKEY_LOCAL_MACHINE\SYSTEM\CurrentControlSet\Control\Class\{4d36e968-e325-11ce-bfc1-08002be10318}\0001
    echo     MatchingDeviceId    REG_SZ    PCI\VEN_10DE^&DEV_1F0B^&SUBSYS_123410DE
    exit /b 0
)
echo %ALL% | findstr /i /c:"Enum\PCI" >nul && (
    echo HKEY_LOCAL_MACHINE\SYSTEM\CurrentControlSet\Enum\PCI\VEN_10DE^&DEV_1F0B^&SUBSYS_123410DE^&REV_A1\4^&1234^&0^&0008
    exit /b 0
)
echo %ALL% | findstr /i /c:"DriverDesc" >nul && (
    echo.
    echo HKEY_LOCAL_MACHINE\SYSTEM\CurrentControlSet\Control\Class\{4d36e968-e325-11ce-bfc1-08002be10318}\0001
    echo     DriverDesc    REG_SZ    NVIDIA CMP 40HX
    exit /b 0
)
echo %ALL% | findstr /i /c:"OpenGLDriverNameWow" >nul && (
    echo     OpenGLDriverNameWow    REG_SZ    C:\Windows\System32\nvoglv32.dll
    exit /b 0
)
echo %ALL% | findstr /i /c:"OpenGLDriverName" >nul && (
    echo     OpenGLDriverName    REG_SZ    C:\Windows\System32\nvoglv64.dll
    exit /b 0
)
exit /b 1
'@
    [IO.File]::WriteAllText((Join-Path $selShim 'reg.cmd'), ($regCmd -replace "`r?`n", "`r`n"), [Text.Encoding]::ASCII)

    $selCases = @(
        @{ Pick = '1'; Code = 'vi'; MenuRe = 'Chon chuc nang'; WarnRe = 'CANH BAO BAO MAT' },
        @{ Pick = '2'; Code = 'en'; MenuRe = 'Choose a function'; WarnRe = 'Ban goc VI:' },
        @{ Pick = '3'; Code = 'zh'; MenuRe = '功能选择'; WarnRe = 'Ban goc VI:' }
    )
    foreach ($sc in $selCases) {
        $dxOut = Join-Path $selSandbox 'select_DX_N.bat'
        $glOut = Join-Path $selSandbox 'select_GL_N.bat'
        Remove-Item -LiteralPath $dxOut, $glOut -Force -ErrorAction SilentlyContinue
        $selLocal = Join-Path $sandbox ('sel_local_' + $sc.Code)
        $resSel = Invoke-CmdFile -BatPath (Join-Path $selSandbox 'select_default_GPU.bat') -ArgsStr '' -StdinText "$($sc.Pick)`r`n2`r`n1`r`nN`r`n3`r`n1`r`nN`r`n0`r`n" -WorkDir $selSandbox -CodePage 65001 -EnvVars @{
            PATH = "$selShim;$env:PATH"; LOCALAPPDATA = $selLocal; CMP_UI_LANG = ''; AIO_LANG = ''
        }
        Assert-Cond ($resSel.ExitCode -eq 0) "select_default_GPU $($sc.Code) failed ($($resSel.ExitCode)):`n$($resSel.Output)"
        Assert-Cond ($resSel.Output.Contains('Chon ngon ngu')) "Chooser missing in $($sc.Code)"
        Assert-Cond ($resSel.Output -match $sc.MenuRe) "Missing localized menu ($($sc.Code)):`n$($resSel.Output)"
        Assert-Cond ($resSel.Output -match $sc.WarnRe) "Missing registry/VI warning ($($sc.Code)):`n$($resSel.Output)"
        Assert-Cond ((Get-Content -LiteralPath (Join-Path $selLocal '40HXUnlock\lang.txt') -Raw).Trim() -eq $sc.Code) "lang.txt not persisted for $($sc.Code)"
        Assert-Cond ((Test-Path -LiteralPath $dxOut) -and (Test-Path -LiteralPath $glOut)) "Generated BATs missing for $($sc.Code)"
        $dxTxt = Get-Content -LiteralPath $dxOut -Raw
        $glTxt = Get-Content -LiteralPath $glOut -Raw
        Assert-Cond ($dxTxt -match 'HighPerfAdapter=10DE\^\^\^&1F0B\^\^\^&123410DE') "Unexpected DX script:`n$dxTxt"
        Assert-Cond ($glTxt -match 'NVIDIA CMP 40HX' -and $glTxt -match 'nvoglv64\.dll' -and $glTxt -match 'nvoglv32\.dll') "Unexpected GL script:`n$glTxt"
    }
    # Verify Enter preserves lang.txt in select_default_GPU
    $selKeep = Join-Path $sandbox 'sel_local_keep'
    New-Item -ItemType Directory -Path (Join-Path $selKeep '40HXUnlock') -Force | Out-Null
    [IO.File]::WriteAllText((Join-Path $selKeep '40HXUnlock\lang.txt'), "en`n", $utf8NoBom)
    $resKeep = Invoke-CmdFile -BatPath (Join-Path $selSandbox 'select_default_GPU.bat') -ArgsStr '' -StdinText "`r`n0`r`n" -WorkDir $selSandbox -CodePage 65001 -EnvVars @{
        PATH = "$selShim;$env:PATH"; LOCALAPPDATA = $selKeep; CMP_UI_LANG = ''
    }
    Assert-Cond ($resKeep.ExitCode -eq 0 -and $resKeep.Output -match 'Choose a function' -and ((Get-Content -LiteralPath (Join-Path $selKeep '40HXUnlock\lang.txt') -Raw).Trim() -eq 'en')) "Enter did not preserve lang.txt in select_default_GPU"
    Write-Host 'PASS select_default_gpu_directx_opengl_vi_en_zh'

    Write-Host 'T13 + T14 BAT I18N & ENCODING TESTS: PASS'
} finally {
    Remove-Item -LiteralPath $sandbox -Recurse -Force -ErrorAction SilentlyContinue
}
