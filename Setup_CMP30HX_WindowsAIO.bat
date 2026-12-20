@echo off
setlocal DisableDelayedExpansion
chcp 65001 <nul >nul 2>&1
title CMP 30HX Gen2 x16 Auto Setup

:: ================================================================
:: 1. PHAN TICH TOAN BO THAM SO DONG LENH (CLI ARGUMENTS)
:: ================================================================
set "IS_MOCK=0"
set "IS_MOCK_FAIL=0"
set "IS_MOCK_WINRING0=0"
set "IS_MOCK_NOGPU=0"
set "IS_MOCK_MISSING_STATUS=0"
set "NO_WAIT=0"
set "DO_UNINSTALL=0"
set "DO_CLEAN_TASKS=0"
set "NO_TASK=0"
set "DO_PREFLIGHT_ONLY=0"
set "DO_FIX_NVCPL=0"
set "IS_ADMIN=0"
set "DO_OPTIMIZE=0"
set "EXPLICIT_LANG="
set "IS_SILENT=0"
set "IS_ELEVATED=0"
set "_NEXT_LANG=0"
set "MENU_ARGS="
set "AIO_INSTALL_DIR=%ProgramFiles%\40HXUnlock"
set "FINAL_INSTALLER=%AIO_INSTALL_DIR%\UnlockAIO.exe"
set "FINAL_RUNNER=%AIO_INSTALL_DIR%\RunUnlock.bat"
set "TASK_SCRIPT=%~dp0scripts\Register-UnlockTask.ps1"
set "AIO_STATUS_DIR=%ProgramData%\40HXUnlock"
set "AIO_STATUS=%AIO_STATUS_DIR%\cmp30hx_batch_status.txt"
set "BATCH_STARTED_UTC="
for /f "usebackq delims=" %%T in (`powershell -NoProfile -Command "[DateTime]::UtcNow.ToString('o')"`) do set "BATCH_STARTED_UTC=%%T"
set "BATCH_LAST_STEP=aio_batch_pipeline"
set "BATCH_ERROR_CODE=AIO_FAILED"
set "BATCH_ERROR_DETAIL="
set "BATCH_STATUS_FRESH=0"
set "HAS_CLI_FLAG=0"
for %%a in (%*) do (
    call :ParseAioArg "%%~a"
    if errorlevel 2 (
        call :ResolveLangSilent
        call :load_lang "%ERR_LANG%"
        call :i18n_echo MSG_BAT_AIO_BAD_ARG
        exit /b 2
    )
)
if "%IS_MOCK_FAIL%"=="1" set "IS_MOCK=1"
if "%IS_MOCK_WINRING0%"=="1" set "IS_MOCK=1"
if "%IS_MOCK_NOGPU%"=="1" set "IS_MOCK=1"
if "%IS_MOCK_MISSING_STATUS%"=="1" set "IS_MOCK=1"
goto :after_aio_args

:ParseAioArg
set "_ARG=%~1"
if "%_NEXT_LANG%"=="1" (
    set "EXPLICIT_LANG=%_ARG%"
    set "_NEXT_LANG=0"
    set "HAS_CLI_FLAG=1"
    exit /b 0
)
if /i "%_ARG%"=="-lang" (set "_NEXT_LANG=1" & set "HAS_CLI_FLAG=1" & exit /b 0)
if /i "%_ARG%"=="/lang" (set "_NEXT_LANG=1" & set "HAS_CLI_FLAG=1" & exit /b 0)
if /i "%_ARG%"=="-lang=vi" (set "EXPLICIT_LANG=vi" & set "HAS_CLI_FLAG=1" & exit /b 0)
if /i "%_ARG%"=="-lang=en" (set "EXPLICIT_LANG=en" & set "HAS_CLI_FLAG=1" & exit /b 0)
if /i "%_ARG%"=="-lang=zh" (set "EXPLICIT_LANG=zh" & set "HAS_CLI_FLAG=1" & exit /b 0)
if /i "%_ARG%"=="-silent" (set "IS_SILENT=1" & set "HAS_CLI_FLAG=1" & exit /b 0)
if /i "%_ARG%"=="/silent" (set "IS_SILENT=1" & set "HAS_CLI_FLAG=1" & exit /b 0)
if /i "%_ARG%"=="-elevated" (set "IS_ELEVATED=1" & set "HAS_CLI_FLAG=1" & exit /b 0)
if /i "%_ARG%"=="/elevated" (set "IS_ELEVATED=1" & set "HAS_CLI_FLAG=1" & exit /b 0)
if /i "%_ARG%"=="-noadmin" (set "IS_ADMIN=1" & exit /b 0)
if /i "%_ARG%"=="/noadmin" (set "IS_ADMIN=1" & exit /b 0)
if /i "%_ARG%"=="-test" (set "IS_MOCK=1" & set "HAS_CLI_FLAG=1" & exit /b 0)
if /i "%_ARG%"=="/test" (set "IS_MOCK=1" & set "HAS_CLI_FLAG=1" & exit /b 0)
if /i "%_ARG%"=="-mock" (set "IS_MOCK=1" & set "HAS_CLI_FLAG=1" & exit /b 0)
if /i "%_ARG%"=="/mock" (set "IS_MOCK=1" & set "HAS_CLI_FLAG=1" & exit /b 0)
if /i "%_ARG%"=="-mock-fail" (set "IS_MOCK_FAIL=1" & set "HAS_CLI_FLAG=1" & exit /b 0)
if /i "%_ARG%"=="/mock-fail" (set "IS_MOCK_FAIL=1" & set "HAS_CLI_FLAG=1" & exit /b 0)
if /i "%_ARG%"=="-mock-winring0" (set "IS_MOCK_WINRING0=1" & set "HAS_CLI_FLAG=1" & exit /b 0)
if /i "%_ARG%"=="/mock-winring0" (set "IS_MOCK_WINRING0=1" & set "HAS_CLI_FLAG=1" & exit /b 0)
if /i "%_ARG%"=="-mock-nogpu" (set "IS_MOCK_NOGPU=1" & set "HAS_CLI_FLAG=1" & exit /b 0)
if /i "%_ARG%"=="/mock-nogpu" (set "IS_MOCK_NOGPU=1" & set "HAS_CLI_FLAG=1" & exit /b 0)
if /i "%_ARG%"=="-mock-missing-status" (set "IS_MOCK_MISSING_STATUS=1" & set "HAS_CLI_FLAG=1" & exit /b 0)
if /i "%_ARG%"=="/mock-missing-status" (set "IS_MOCK_MISSING_STATUS=1" & set "HAS_CLI_FLAG=1" & exit /b 0)
if /i "%_ARG%"=="-nowait" (set "NO_WAIT=1" & set "HAS_CLI_FLAG=1" & exit /b 0)
if /i "%_ARG%"=="/nowait" (set "NO_WAIT=1" & set "HAS_CLI_FLAG=1" & exit /b 0)
if /i "%_ARG%"=="-uninstall" (set "DO_UNINSTALL=1" & set "HAS_CLI_FLAG=1" & exit /b 0)
if /i "%_ARG%"=="/uninstall" (set "DO_UNINSTALL=1" & set "HAS_CLI_FLAG=1" & exit /b 0)
if /i "%_ARG%"=="-u" (set "DO_UNINSTALL=1" & set "HAS_CLI_FLAG=1" & exit /b 0)
if /i "%_ARG%"=="/u" (set "DO_UNINSTALL=1" & set "HAS_CLI_FLAG=1" & exit /b 0)
if /i "%_ARG%"=="-cleantasks" (set "DO_CLEAN_TASKS=1" & set "HAS_CLI_FLAG=1" & exit /b 0)
if /i "%_ARG%"=="/cleantasks" (set "DO_CLEAN_TASKS=1" & set "HAS_CLI_FLAG=1" & exit /b 0)
if /i "%_ARG%"=="-deltasks" (set "DO_CLEAN_TASKS=1" & set "HAS_CLI_FLAG=1" & exit /b 0)
if /i "%_ARG%"=="/deltasks" (set "DO_CLEAN_TASKS=1" & set "HAS_CLI_FLAG=1" & exit /b 0)
if /i "%_ARG%"=="-clean" (set "DO_CLEAN_TASKS=1" & set "HAS_CLI_FLAG=1" & exit /b 0)
if /i "%_ARG%"=="/clean" (set "DO_CLEAN_TASKS=1" & set "HAS_CLI_FLAG=1" & exit /b 0)
if /i "%_ARG%"=="-notask" (set "NO_TASK=1" & set "HAS_CLI_FLAG=1" & exit /b 0)
if /i "%_ARG%"=="/notask" (set "NO_TASK=1" & set "HAS_CLI_FLAG=1" & exit /b 0)
if /i "%_ARG%"=="-preflight" (set "DO_PREFLIGHT_ONLY=1" & set "HAS_CLI_FLAG=1" & exit /b 0)
if /i "%_ARG%"=="/preflight" (set "DO_PREFLIGHT_ONLY=1" & set "HAS_CLI_FLAG=1" & exit /b 0)
if /i "%_ARG%"=="-fix-nvcpl" (set "DO_FIX_NVCPL=1" & set "HAS_CLI_FLAG=1" & exit /b 0)
if /i "%_ARG%"=="/fix-nvcpl" (set "DO_FIX_NVCPL=1" & set "HAS_CLI_FLAG=1" & exit /b 0)
if /i "%_ARG%"=="-fixnvcpl" (set "DO_FIX_NVCPL=1" & set "HAS_CLI_FLAG=1" & exit /b 0)
if /i "%_ARG%"=="/fixnvcpl" (set "DO_FIX_NVCPL=1" & set "HAS_CLI_FLAG=1" & exit /b 0)
if /i "%_ARG%"=="-install" (set "HAS_CLI_FLAG=1" & exit /b 0)
if /i "%_ARG%"=="/install" (set "HAS_CLI_FLAG=1" & exit /b 0)
if /i "%_ARG%"=="-nocheck" (set "HAS_CLI_FLAG=1" & exit /b 0)
if /i "%_ARG%"=="/nocheck" (set "HAS_CLI_FLAG=1" & exit /b 0)
if /i "%_ARG%"=="-optimize" (set "DO_OPTIMIZE=1" & set "HAS_CLI_FLAG=1" & exit /b 0)
if /i "%_ARG%"=="/optimize" (set "DO_OPTIMIZE=1" & set "HAS_CLI_FLAG=1" & exit /b 0)
exit /b 2

:after_aio_args

:: ================================================================
:: 2. QUAN LY NGON NGU & KIEM TRA QUYEN ADMINISTRATOR (UAC)
:: ================================================================
set "WANT_LANG_PROMPT=0"
if "%HAS_CLI_FLAG%"=="0" if "%IS_MOCK%"=="0" if "%DO_PREFLIGHT_ONLY%"=="0" set "WANT_LANG_PROMPT=1"
if "%CMP_FORCE_INTERACTIVE%"=="1" if "%IS_ELEVATED%"=="0" if "%IS_SILENT%"=="0" set "WANT_LANG_PROMPT=1"
if "%WANT_LANG_PROMPT%"=="1" (
    call :ChooseLangInteractive
) else (
    call :ResolveLangSilent
)
set "CMP_UI_LANG=%CMP_LANG%"

if "%IS_MOCK%"=="1" goto :start_aio
if "%DO_PREFLIGHT_ONLY%"=="1" goto :preflight_only
if "%CMP_FORCE_INTERACTIVE%"=="1" if "%IS_ELEVATED%"=="0" goto :aio_menu
if "%HAS_CLI_FLAG%"=="0" goto :aio_menu
goto :require_admin

:require_admin
if "%IS_ADMIN%"=="0" fltmc <nul >nul 2>&1 && set "IS_ADMIN=1"

if "%IS_ADMIN%"=="0" (
    call :i18n_echo MSG_BAT_COMMON_UAC_REQ
    set "CURRENT_SCRIPT=%~f0"
    set "CURRENT_DIR=%~dp0"
    set "SCRIPT_ARGS=%* %MENU_ARGS% -elevated -lang %CMP_LANG%"
    powershell -NoProfile -ExecutionPolicy Bypass -Command "$q=[char]34; $p=Start-Process -FilePath $env:ComSpec -ArgumentList ('/d /c ' + $q + $q + $env:CURRENT_SCRIPT + $q + ' ' + $env:SCRIPT_ARGS + $q) -WorkingDirectory $env:CURRENT_DIR -Verb RunAs -PassThru -Wait -ErrorAction Stop; exit $p.ExitCode"
    exit /b
)

cd /d "%~dp0" || exit /b 1

if "%DO_CLEAN_TASKS%"=="1" goto :clean_tasks
if "%DO_UNINSTALL%"=="1" goto :uninstall
if "%DO_FIX_NVCPL%"=="1" goto :FixNvidiaControlPanel
if "%DO_OPTIMIZE%"=="1" goto :OptimizeRiotAndUnity
goto :start_aio

:: ================================================================
:: 3. MENU TUONG TAC TRUYEN THONG CHO NGUOI DUNG
:: ================================================================
:aio_menu
set "DO_OPTIMIZE=0"
set "DO_UNINSTALL=0"
set "DO_FIX_NVCPL=0"
set "MENU_ARGS="
echo ================================================================
call :i18n_echo MSG_BAT_AIO_MENU_TITLE
echo ================================================================
echo.
call :i18n_echo MSG_BAT_AIO_MENU_1
call :i18n_echo MSG_BAT_AIO_MENU_2
echo.
call :i18n_echo MSG_BAT_AIO_MENU_3
call :i18n_echo MSG_BAT_AIO_MENU_3a
call :i18n_echo MSG_BAT_AIO_MENU_3b
echo.
call :i18n_echo MSG_BAT_AIO_MENU_4
call :i18n_echo MSG_BAT_AIO_MENU_4a
echo.
call :i18n_echo MSG_BAT_AIO_MENU_5
echo.
echo ================================================================
echo(%MSG_BAT_AIO_MENU_PROMPT%
set "MENU_PICK="
ver >nul
set /p "MENU_PICK=> "
if errorlevel 1 exit /b 0
if "%MENU_PICK%"=="5" exit /b 0
if "%MENU_PICK%"=="4" (
    call :ConfirmSecurityAction MSG_BAT_AIO_SEC_RIOT_WARN
    if errorlevel 1 goto :aio_menu
    set "DO_OPTIMIZE=1"
    set "MENU_ARGS=-optimize -lang %CMP_LANG% -elevated"
    goto :require_admin
)
if "%MENU_PICK%"=="3" (
    call :ConfirmSecurityAction MSG_BAT_AIO_SEC_NVCPL_WARN
    if errorlevel 1 goto :aio_menu
    set "DO_FIX_NVCPL=1"
    set "MENU_ARGS=-fix-nvcpl -lang %CMP_LANG% -elevated"
    goto :require_admin
)
if "%MENU_PICK%"=="2" (
    call :ConfirmSecurityAction MSG_BAT_AIO_SEC_UNINSTALL_WARN
    if errorlevel 1 goto :aio_menu
    set "DO_UNINSTALL=1"
    set "MENU_ARGS=-uninstall -lang %CMP_LANG% -elevated"
    goto :require_admin
)
if "%MENU_PICK%"=="1" (
    call :ConfirmSecurityAction MSG_BAT_AIO_SEC_INSTALL_WARN
    if errorlevel 1 goto :aio_menu
    set "MENU_ARGS=-install -lang %CMP_LANG% -elevated"
    goto :require_admin
)
goto :aio_menu

:ConfirmSecurityAction
echo.
echo ----------------------------------------------------------------
call :i18n_echo MSG_BAT_AIO_LOG_BEFORE
"%SystemRoot%\System32\schtasks.exe" /query /tn "CMP30HX_Batch_Gen2_Unlock" <nul >nul 2>&1 && (echo    [Task] CMP30HX_Batch_Gen2_Unlock = Present) || (echo    [Task] CMP30HX_Batch_Gen2_Unlock = Not found)
echo.
call :i18n_echo %~1
echo ----------------------------------------------------------------
call :i18n_echo MSG_BAT_COMMON_CONFIRM_YN
set "YN_PICK="
ver >nul
set /p "YN_PICK=> "
if /i "%YN_PICK%"=="Y" exit /b 0
call :i18n_echo MSG_BAT_COMMON_CANCELLED
exit /b 1

:OptimizeRiotAndUnity
echo ================================================================
echo    RIOT GAMES [VALORANT, LMHT DX11] / UNITY D3D12
echo ================================================================
echo.
powershell -NoProfile -InputFormat None -ExecutionPolicy Bypass -File "%~dp0scripts\Set-GpuPreference.ps1"
echo.
powershell -NoProfile -InputFormat None -ExecutionPolicy Bypass -File "%~dp0scripts\Set-UnityD3D12.ps1" -Lang "%CMP_LANG%"
echo.
if exist "%~dp0windows-v3.0\release\UnlockRiotGame.exe" (
    start "" "%~dp0windows-v3.0\release\UnlockRiotGame.exe" -lang %CMP_LANG%
) else if exist "%ProgramFiles%\40HXUnlock\UnlockRiotGame.exe" (
    start "" "%ProgramFiles%\40HXUnlock\UnlockRiotGame.exe" -lang %CMP_LANG%
) else if exist "%~dp0release\UnlockRiotGame.exe" (
    start "" "%~dp0release\UnlockRiotGame.exe" -lang %CMP_LANG%
) else (
    echo [!] UnlockRiotGame.exe not found.
)
echo.
if not "%NO_WAIT%"=="1" pause >nul
goto :aio_menu

:: ================================================================
:: 4. DIEU PHOI TIEN TRINH CHINH (MAIN ORCHESTRATION PIPELINE)
:: ================================================================
:start_aio
echo CMP 30HX [TU116] PCIe Gen2
if "%IS_MOCK%"=="1" call :i18n_echo MSG_BAT_AIO_MOCK_MODE
set "TASK_OK=0"
set "FINAL_EXIT=1"
if "%IS_MOCK%"=="1" goto :run_mock
set "BATCH_LAST_STEP=preflight"
set "BATCH_ERROR_CODE=PREFLIGHT_FAILED"
call :PreflightDiagnostic
set "FINAL_EXIT=%ERRORLEVEL%"
if not "%FINAL_EXIT%"=="0" goto :finish_install
set "BATCH_LAST_STEP=deploy"
set "BATCH_ERROR_CODE=DEPLOY_MISSING"
call :FindInstallerFiles
set "FINAL_EXIT=%ERRORLEVEL%"
if not "%FINAL_EXIT%"=="0" goto :finish_install
set "BATCH_LAST_STEP=preflight"
set "BATCH_ERROR_CODE=SHARED_DRIVER_FOUND"
set "BATCH_ERROR_DETAIL="
call :CheckSharedDrivers
set "FINAL_EXIT=%ERRORLEVEL%"
if not "%FINAL_EXIT%"=="0" goto :finish_install
if "%NO_TASK%"=="1" goto :deploy_installer
set "BATCH_LAST_STEP=persistence"
set "BATCH_ERROR_CODE=PERSISTENCE_REMOVE_FAILED"
call :RemovePersistence
set "FINAL_EXIT=%ERRORLEVEL%"
if not "%FINAL_EXIT%"=="0" goto :finish_install

:deploy_installer
set "BATCH_LAST_STEP=deploy"
set "BATCH_ERROR_CODE=DEPLOY_FAILED"
call :DeployInstallerFiles
set "FINAL_EXIT=%ERRORLEVEL%"
if not "%FINAL_EXIT%"=="0" goto :finish_install
goto :run_unlock

:run_mock
set "AIO_STATUS_DIR=%TEMP%\CMP30HX-mock-%RANDOM%-%RANDOM%"
mkdir "%AIO_STATUS_DIR%" 2>nul || goto :finish_install
set "AIO_STATUS=%AIO_STATUS_DIR%\cmp30hx_batch_status.txt"

:run_unlock
set "BATCH_LAST_STEP=negotiate"
set "BATCH_ERROR_DETAIL="
call :PCIeLinkRetrain
set "FINAL_EXIT=%ERRORLEVEL%"
if not "%UNLOCK_OK%"=="1" goto :render_install_summary
if "%IS_MOCK%"=="1" goto :render_install_summary
if "%NO_TASK%"=="1" goto :render_install_summary
set "BATCH_LAST_STEP=persistence"
set "BATCH_ERROR_CODE=PERSISTENCE_CONFIGURE_FAILED"
call :ConfigurePersistence
set "FINAL_EXIT=%ERRORLEVEL%"
if "%FINAL_EXIT%"=="0" set "TASK_OK=1"

:render_install_summary
call :RenderDiagnosticsSummary
if "%IS_MOCK%"=="1" if exist "%AIO_STATUS%" del /q "%AIO_STATUS%" >nul 2>&1
if "%IS_MOCK%"=="1" rmdir "%AIO_STATUS_DIR%" >nul 2>&1

:finish_install
if not "%FINAL_EXIT%"=="0" (
    call :RecordBatchFailureSession
    if "%NO_WAIT%"=="0" (
        call :PromptErrorReportIfInteractive
    ) else if "%AIO_FORCE_ERROR_PROMPT%"=="1" (
        call :PromptErrorReportIfInteractive
    )
)
if not "%NO_WAIT%"=="1" pause
exit /b %FINAL_EXIT%

:RecordBatchFailureSession
set "BATCH_DIAG_DIR=%CMP_DIAG_ROOT%"
if not defined BATCH_DIAG_DIR if defined LOCALAPPDATA set "BATCH_DIAG_DIR=%LOCALAPPDATA%\40HXUnlock\diagnostics"
if not defined BATCH_DIAG_DIR set "BATCH_DIAG_DIR=%TEMP%\40HXUnlock\diagnostics"
set "BATCH_SESSION_JSON="
for /f "usebackq delims=" %%S in (`powershell -NoProfile -Command "$ErrorActionPreference='Stop'; $dir=$env:BATCH_DIAG_DIR; New-Item -ItemType Directory -Force -Path $dir | Out-Null; $id=[guid]::NewGuid().ToString(); $now=[DateTime]::UtcNow.ToString('o'); $logs=[ordered]@{}; $status='UNKNOWN'; $errorCode=$env:BATCH_ERROR_CODE; $raw='Setup_CMP30HX_WindowsAIO.bat: ' + $env:BATCH_LAST_STEP + ' (exit=' + $env:FINAL_EXIT + ')'; if($env:BATCH_ERROR_DETAIL){$raw+=': '+$env:BATCH_ERROR_DETAIL}; if($env:BATCH_STATUS_FRESH -eq '1' -and (Test-Path -LiteralPath $env:AIO_STATUS -PathType Leaf)){$logs['batch_status']=$env:AIO_STATUS; if($env:BATCH_LAST_STEP -eq 'negotiate'){try{$text=[IO.File]::ReadAllText($env:AIO_STATUS); $m=[regex]::Match($text,'(?im)^STATUS_CODE=(GEN2_SUCCESS|GEN2_SKIPPED|GEN1_STUCK|GEN2_HARDWARE_LIMIT|DRV_FAIL|NO_GPU)\r?$'); if($m.Success -and $m.Groups[1].Value -ine 'GEN2_SUCCESS'){$status=$m.Groups[1].Value.ToUpperInvariant(); $errorCode=$status; $e=[regex]::Match($text,'(?im)^ERROR_CODE=([A-Z0-9_]+)\r?$'); if($e.Success -and $e.Groups[1].Value -ine 'NONE'){$errorCode=$e.Groups[1].Value}}; $raw+=[Environment]::NewLine+$text}catch{$raw+=[Environment]::NewLine+$_.Exception.Message}}}; $obj=[ordered]@{session_id=$id;started_utc=$env:BATCH_STARTED_UTC;finished_utc=$now;tool_name='Setup_CMP30HX_WindowsAIO.bat';tool_version='v3.5.0-rc1';run_mode='batch';device_id='10DE:2189';last_step=$env:BATCH_LAST_STEP;exit_code=[int]($(if($env:FINAL_EXIT){$env:FINAL_EXIT}else{'1'}));status_code=$status;error_code=$errorCode;raw_error=$raw;log_paths=$logs}; $out=Join-Path $dir ($id+'.json'); [IO.File]::WriteAllText($out,($obj|ConvertTo-Json -Depth 5),[Text.UTF8Encoding]::new($false)); Write-Output $out"`) do set "BATCH_SESSION_JSON=%%S"
exit /b 0

:PromptErrorReportIfInteractive
call :ResolveAioErrorLang
call :load_lang "%ERR_LANG%"
setlocal EnableDelayedExpansion
set "_HDR=!MSG_BAT_AIO_ERR_HEADER:{exit_code}=%FINAL_EXIT%!"
echo.
echo(!_HDR!
echo(!MSG_BAT_AIO_ERR_OPT_SEND!
echo(!MSG_BAT_AIO_ERR_OPT_SAVE!
echo(!MSG_BAT_AIO_ERR_OPT_SKIP!
endlocal
set "ERR_CHOICE=%AIO_ERROR_CHOICE%"
if not defined ERR_CHOICE set /p "ERR_CHOICE=%MSG_BAT_AIO_ERR_PROMPT%"
set "COLLECTOR_ACT=skip"
if "%ERR_CHOICE%"=="1" set "COLLECTOR_ACT=send"
if "%ERR_CHOICE%"=="2" set "COLLECTOR_ACT=save"
if "%COLLECTOR_ACT%"=="skip" exit /b 0
set "COLLECTOR_BAT=%~dp0Collect_VGA_Report.bat"
if not exist "%COLLECTOR_BAT%" (
    setlocal EnableDelayedExpansion
    set "_MISS=!MSG_BAT_AIO_ERR_MISSING_COLLECTOR:{session_path}=%BATCH_SESSION_JSON%!"
    echo(!_MISS!
    endlocal
    exit /b 0
)
if defined BATCH_SESSION_JSON (
    call "%COLLECTOR_BAT%" -FailureSession "%BATCH_SESSION_JSON%" -ErrorActionChoice %COLLECTOR_ACT% -Lang %CMP_LANG%
) else (
    call "%COLLECTOR_BAT%" -Lang %CMP_LANG%
)
exit /b 0

:ResolveLangSilent
call :ResolveAioErrorLang
call :load_lang "%ERR_LANG%"
exit /b 0

:ChooseLangInteractive
call :ResolveAioErrorLang
call :load_lang "%ERR_LANG%"
echo ================================================================
call :i18n_echo MSG_BAT_COMMON_LANG_CHOOSE_HDR
call :i18n_echo MSG_BAT_COMMON_LANG_OPT_1
call :i18n_echo MSG_BAT_COMMON_LANG_OPT_2
call :i18n_echo MSG_BAT_COMMON_LANG_OPT_3
echo ================================================================
set "_LP_OUT=Language [1/2/3] / Enter (%ERR_LANG%): "
setlocal EnableDelayedExpansion
set "_LP=!MSG_BAT_COMMON_LANG_PROMPT:{cur}=%ERR_LANG%!"
for /f "delims=" %%P in ("!_LP!") do (
    endlocal
    set "_LP_OUT=%%~P"
)
echo(%_LP_OUT%
set "LANG_PICK="
ver >nul
set /p "LANG_PICK=> "
ver >nul
set "CHOSEN_LANG="
if "%LANG_PICK%"=="1" set "CHOSEN_LANG=vi"
if "%LANG_PICK%"=="2" set "CHOSEN_LANG=en"
if "%LANG_PICK%"=="3" set "CHOSEN_LANG=zh"
if defined CHOSEN_LANG (
    set "ERR_LANG=%CHOSEN_LANG%"
    set "AIO_LANG=%CHOSEN_LANG%"
    powershell -NoProfile -InputFormat None -Command "$base=if($env:LOCALAPPDATA){$env:LOCALAPPDATA}else{[IO.Path]::GetTempPath()}; $dir=Join-Path $base '40HXUnlock'; New-Item -ItemType Directory -Force -Path $dir | Out-Null; $dest=Join-Path $dir 'lang.txt'; $tmp=Join-Path $dir ('.lang.'+[guid]::NewGuid().ToString('N')+'.tmp'); [IO.File]::WriteAllText($tmp,($env:ERR_LANG+[char]10),[Text.UTF8Encoding]::new($false)); Move-Item -LiteralPath $tmp -Destination $dest -Force" <nul >nul 2>&1
    call :load_lang "%CHOSEN_LANG%"
)
ver >nul
exit /b 0

:ResolveAioErrorLang
set "ERR_LANG="
for /f "usebackq delims=" %%L in (`powershell -NoProfile -InputFormat None -Command "$norm={param($v) if([string]::IsNullOrWhiteSpace($v)){return $null}; $c=$v.Trim().TrimStart([char]0xFEFF).ToLowerInvariant(); if($c -match '[\r\n]'){return $null}; if($c -eq 'en' -or $c -eq 'english' -or $c.StartsWith('en-') -or $c.StartsWith('en_')){return 'en'}; if($c -eq 'zh' -or $c -in @('cn','chs','cht','chinese') -or $c.StartsWith('zh-') -or $c.StartsWith('zh_') -or $c.Contains('china')){return 'zh'}; if($c -eq 'vi' -or $c -eq 'vn' -or $c -eq 'vietnamese' -or $c.StartsWith('vi-') -or $c.StartsWith('vi_')){return 'vi'}; return $null }; $r=& $norm $env:EXPLICIT_LANG; if(-not $r){$r=& $norm $env:AIO_LANG}; if(-not $r){$r=& $norm $env:CMP_UI_LANG}; if(-not $r -and $env:LOCALAPPDATA){$p=Join-Path $env:LOCALAPPDATA '40HXUnlock\lang.txt'; if(Test-Path -LiteralPath $p -PathType Leaf){$raw=[IO.File]::ReadAllText($p,[Text.UTF8Encoding]::new($false)).TrimStart([char]0xFEFF).TrimEnd([char]13,[char]10,' ',[char]9).TrimStart(' ',[char]9); $r=& $norm $raw}}; if(-not $r){$adm=$false; try{$adm=([Security.Principal.WindowsPrincipal][Security.Principal.WindowsIdentity]::GetCurrent()).IsInRole([Security.Principal.WindowsBuiltInRole]::Administrator)}catch{}; if($adm){$pd=if($env:ProgramData){$env:ProgramData}else{'C:\ProgramData'}; $p=Join-Path $pd '40HXUnlock\lang.txt'; if(Test-Path -LiteralPath $p -PathType Leaf){$raw=[IO.File]::ReadAllText($p,[Text.UTF8Encoding]::new($false)).TrimStart([char]0xFEFF).TrimEnd([char]13,[char]10,' ',[char]9).TrimStart(' ',[char]9); $r=& $norm $raw}}}; if(-not $r){try{$r=& $norm ([Globalization.CultureInfo]::CurrentUICulture.TwoLetterISOLanguageName)}catch{}}; if(-not $r){$r='vi'}; Write-Output $r"`) do set "ERR_LANG=%%L"
if not defined ERR_LANG set "ERR_LANG=vi"
exit /b 0

:FindInstallerFiles
set "AIO_SOURCE=%~dp0windows-v3.0\release"
if not exist "%AIO_SOURCE%\UnlockAIO.exe" set "AIO_SOURCE=%~dp0release"
if not exist "%AIO_SOURCE%\UnlockAIO.exe" set "AIO_SOURCE=%~dp0."
if not exist "%AIO_SOURCE%\UnlockAIO.exe" goto :deploy_missing
if not exist "%AIO_SOURCE%\RunUnlock.bat" goto :deploy_missing
exit /b 0

:DeployInstallerFiles
if not exist "%AIO_INSTALL_DIR%\" mkdir "%AIO_INSTALL_DIR%" >nul 2>&1 || goto :deploy_failed
if exist "%FINAL_INSTALLER%\" goto :deploy_failed
if exist "%FINAL_RUNNER%\" goto :deploy_failed
copy /y "%AIO_SOURCE%\UnlockAIO.exe" "%FINAL_INSTALLER%" >nul 2>&1 || goto :deploy_failed
copy /y "%AIO_SOURCE%\RunUnlock.bat" "%FINAL_RUNNER%" >nul 2>&1 || goto :deploy_failed
call :i18n_echo MSG_BAT_AIO_DEPLOYED
exit /b 0

:deploy_missing
call :i18n_echo MSG_BAT_AIO_DEPLOY_MISSING
exit /b 1

:deploy_failed
call :i18n_echo MSG_BAT_AIO_DEPLOY_FAILED
exit /b 1


:: ================================================================
:: MODULE 2: PREFLIGHT DIAGNOSTICS AND STARTUP TASK
:: ================================================================
:preflight_only
set "BATCH_LAST_STEP=preflight"
set "BATCH_ERROR_CODE=PREFLIGHT_FAILED"
call :PreflightDiagnostic
set "FINAL_EXIT=%ERRORLEVEL%"
goto :finish_install

:PreflightDiagnostic
call :i18n_echo MSG_BAT_AIO_PREFLIGHT_SCAN
powershell -NoProfile -ExecutionPolicy Bypass -Command "$ErrorActionPreference='Stop'; $g = @(Get-PnpDevice -PresentOnly | Where-Object { $_.InstanceId -like 'PCI\VEN_10DE&DEV_2189&*' }); if ($g.Count -ne 1) { Write-Host $env:MSG_BAT_AIO_PREFLIGHT_NEED_ONE; exit 1 }; $g | Format-Table Status,FriendlyName,InstanceId -AutoSize"
exit /b %ERRORLEVEL%

:ConfigurePersistence
powershell -NoProfile -ExecutionPolicy Bypass -File "%TASK_SCRIPT%" -ExePath "%FINAL_RUNNER%" -WorkingDirectory "%AIO_INSTALL_DIR%" -Lang "%CMP_LANG%"
exit /b %ERRORLEVEL%

:RemovePersistence
powershell -NoProfile -ExecutionPolicy Bypass -File "%TASK_SCRIPT%" -ExePath "%FINAL_RUNNER%" -Remove -Lang "%CMP_LANG%"
exit /b %ERRORLEVEL%


:: ================================================================
:: MODULE 4: PCIE LINK RETRAIN
:: ================================================================
:PCIeLinkRetrain
set "UNLOCK_OK=0"
set "UNLOCK_EXIT=1"
set "BATCH_STATUS_FRESH=0"
set "BATCH_ERROR_CODE=STATUS_MISSING"
if "%IS_MOCK%"=="1" (
    set "BATCH_STATUS_FRESH=1"
    if "%IS_MOCK_MISSING_STATUS%"=="1" goto :evaluate_unlock
    if "%IS_MOCK_WINRING0%"=="1" (
        >"%AIO_STATUS%" echo STATUS_CODE=DRV_FAIL
    ) else if "%IS_MOCK_NOGPU%"=="1" (
        >"%AIO_STATUS%" echo STATUS_CODE=NO_GPU
    ) else if "%IS_MOCK_FAIL%"=="1" (
        >"%AIO_STATUS%" echo STATUS_CODE=GEN1_STUCK
    ) else (
        >"%AIO_STATUS%" echo STATUS_CODE=GEN2_SUCCESS
        set "UNLOCK_EXIT=0"
        set "UNLOCK_OK=1"
    )
    goto :evaluate_unlock
)

if defined MSG_BAT_AIO_UNLOCK_START (echo(%MSG_BAT_AIO_UNLOCK_START%) else (echo [*] Dang mo khoa PCIe Gen2...)
set "BATCH_ERROR_CODE=STATUS_CLEAR_FAILED"
if exist "%AIO_STATUS%\" (
    echo [X] Duong dan trang thai dang la thu muc.
    exit /b 1
)
del /f /q "%AIO_STATUS%" >nul 2>&1
if exist "%AIO_STATUS%" (
    echo [X] Khong the xoa file trang thai cu.
    exit /b 1
)
start "" /wait "%FINAL_INSTALLER%" -gen2-30hx -silent -batch
set "UNLOCK_EXIT=%ERRORLEVEL%"
set "BATCH_STATUS_FRESH=1"
if "%UNLOCK_EXIT%"=="0" set "UNLOCK_OK=1"

:evaluate_unlock
call :ShowStatusFileDetails
call :ParseStatusFile
if "%IS_STATUS_SUCCESS%"=="1" (
    set "BATCH_ERROR_CODE=CHILD_EXIT_FAILED"
) else (
    set "UNLOCK_OK=0"
    if "%UNLOCK_EXIT%"=="0" set "UNLOCK_EXIT=1"
    set "BATCH_ERROR_CODE=STATUS_INVALID"
    if not exist "%AIO_STATUS%" set "BATCH_ERROR_CODE=STATUS_MISSING"
)
exit /b %UNLOCK_EXIT%

:ParseStatusFile
set "IS_DRV_FAIL=0"
set "IS_NOGPU_FAIL=0"
set "IS_GEN1_STUCK=0"
set "IS_STATUS_SUCCESS=0"
if not exist "%AIO_STATUS%" exit /b 1
%SystemRoot%\System32\findstr.exe /i /x /c:"STATUS_CODE=GEN2_SUCCESS" "%AIO_STATUS%" >nul 2>&1 && set "IS_STATUS_SUCCESS=1"
%SystemRoot%\System32\findstr.exe /i /x /c:"STATUS_CODE=GEN1_STUCK" "%AIO_STATUS%" >nul 2>&1 && set "IS_GEN1_STUCK=1"
%SystemRoot%\System32\findstr.exe /i /x /c:"STATUS_CODE=DRV_FAIL" "%AIO_STATUS%" >nul 2>&1 && set "IS_DRV_FAIL=1"
%SystemRoot%\System32\findstr.exe /i /x /c:"STATUS_CODE=NO_GPU" "%AIO_STATUS%" >nul 2>&1 && set "IS_NOGPU_FAIL=1"
exit /b 0

:ShowStatusFileDetails
if exist "%AIO_STATUS%" type "%AIO_STATUS%"
echo.
exit /b 0

:CheckSharedDrivers
set "BATCH_ERROR_DETAIL="
set "_SHARED_FOUND="
sc query WinRing0_1_2_0 >nul 2>&1 && set "_SHARED_FOUND=%_SHARED_FOUND% service:WinRing0_1_2_0"
sc query ThrottleStop >nul 2>&1 && set "_SHARED_FOUND=%_SHARED_FOUND% service:ThrottleStop"
if exist "%SystemRoot%\System32\drivers\WinRing0x64.sys" set "_SHARED_FOUND=%_SHARED_FOUND% file:WinRing0x64.sys"
if exist "%SystemRoot%\System32\drivers\ThrottleStop.sys" set "_SHARED_FOUND=%_SHARED_FOUND% file:ThrottleStop.sys"
if not defined _SHARED_FOUND exit /b 0
set "BATCH_ERROR_DETAIL=%_SHARED_FOUND:~1%"
call :i18n_echo MSG_BAT_AIO_SHARED_DRV
echo     [Shared] %BATCH_ERROR_DETAIL%
exit /b 1

:: ================================================================
:: MODULE 5: INSTALL RESULT
:: ================================================================
:RenderDiagnosticsSummary
echo.
if "%UNLOCK_OK%"=="1" goto :dispatch_success
if not exist "%AIO_STATUS%" (
    call :SummaryFailMissingStatus
    exit /b 1
)
if "%IS_DRV_FAIL%"=="1" (
    call :SummaryFailDrv
    exit /b 1
)
if "%IS_NOGPU_FAIL%"=="1" (
    call :SummaryFailNoGpu
    exit /b 1
)
if "%IS_GEN1_STUCK%"=="1" (
    call :SummaryFailGen1
) else (
    call :i18n_echo MSG_BAT_AIO_FAIL_DRV
)
exit /b 1

:dispatch_success
if "%IS_MOCK%"=="1" (
    call :i18n_echo MSG_BAT_AIO_SUM_MOCK_OK
    exit /b 0
)
if "%NO_TASK%"=="1" (
    call :i18n_echo MSG_BAT_AIO_SUM_NOTASK_OK
    exit /b 0
)
if "%TASK_OK%"=="0" (
    call :i18n_echo MSG_BAT_AIO_SUM_TASK_FAIL
    exit /b 1
)
call :i18n_echo MSG_BAT_AIO_SUM_OK_1
call :i18n_echo MSG_BAT_AIO_SUM_OK_2
call :i18n_echo MSG_BAT_AIO_LOG_AFTER
schtasks /query /tn "CMP30HX_Batch_Gen2_Unlock" >nul 2>&1 && (echo    [Task] CMP30HX_Batch_Gen2_Unlock = Registered) || (echo    [Task] CMP30HX_Batch_Gen2_Unlock = Missing)
exit /b 0

:SummaryFailMissingStatus
call :i18n_echo MSG_BAT_AIO_FAIL_MISSING
exit /b 1

:SummaryFailDrv
call :i18n_echo MSG_BAT_AIO_FAIL_DRV
exit /b 1

:SummaryFailNoGpu
call :i18n_echo MSG_BAT_AIO_FAIL_NOGPU
exit /b 1

:SummaryFailGen1
call :i18n_echo MSG_BAT_AIO_FAIL_GEN1
exit /b 1


:: ================================================================
:: MODULE 7: UNINSTALL & SYSTEM CLEANUP
:: ================================================================
:clean_tasks
call :RemovePersistence
set "FINAL_EXIT=%ERRORLEVEL%"
if "%FINAL_EXIT%"=="0" call :i18n_echo MSG_BAT_AIO_CLEANED_TASKS
goto :finish_install

:uninstall
call :RemovePersistence
set "FINAL_EXIT=1"
if errorlevel 1 goto :finish_install
if exist "%AIO_STATUS%\" goto :uninstall_failed
if exist "%AIO_STATUS%" del /f /q "%AIO_STATUS%"
if exist "%AIO_STATUS%" goto :uninstall_failed
for %%f in (UnlockAIO.exe RunUnlock.bat 40HXInstaller.exe 40HXCheck.exe UnlockRiotGame.exe) do (
    if exist "%AIO_INSTALL_DIR%\%%f\" goto :uninstall_failed
    if exist "%AIO_INSTALL_DIR%\%%f" del /f /q "%AIO_INSTALL_DIR%\%%f"
    if exist "%AIO_INSTALL_DIR%\%%f" goto :uninstall_failed
)
for %%f in (drivers\WinRing0x64.sys drivers\ThrottleStop.sys scripts\Disable-ASPM.ps1 scripts\Disable-NvidiaASPM.ps1 scripts\Get-SysInfo.ps1 scripts\Register-ReBarTask.ps1 scripts\Register-UnlockTask.ps1 scripts\Set-GpuPreference.ps1 scripts\Set-UnityD3D12.ps1 scripts\Test-AIO-Integration.ps1 scripts\Test-AIO-Status.ps1) do (
    if exist "%AIO_INSTALL_DIR%\%%f\" goto :uninstall_failed
    if exist "%AIO_INSTALL_DIR%\%%f" del /f /q "%AIO_INSTALL_DIR%\%%f"
    if exist "%AIO_INSTALL_DIR%\%%f" goto :uninstall_failed
)
for %%d in (drivers scripts) do if exist "%AIO_INSTALL_DIR%\%%d\" rmdir "%AIO_INSTALL_DIR%\%%d" 2>nul
if exist "%AIO_INSTALL_DIR%\" rmdir "%AIO_INSTALL_DIR%" 2>nul
call :i18n_echo MSG_BAT_AIO_UNINSTALLED
set "FINAL_EXIT=0"
goto :finish_install

:uninstall_failed
call :i18n_echo MSG_BAT_AIO_UNINSTALL_FAIL
goto :finish_install


:: ================================================================
:: MODULE 8: ENSURE & FIX NVIDIA CONTROL PANEL HEALTH
:: ================================================================
:FixNvidiaControlPanel
echo ================================================================
echo    KHOI PHUC VA SUA LOI MAT NVIDIA CONTROL PANEL [DCH ^& SHELL]
echo ================================================================
echo.
echo [*] Dang kiem tra va khoi phuc service NVDisplay.ContainerLocalSystem...
sc config NVDisplay.ContainerLocalSystem start= auto >nul 2>&1 || goto :nvcpl_failed
sc query NVDisplay.ContainerLocalSystem 2>nul | %SystemRoot%\System32\findstr.exe /i "RUNNING" >nul 2>&1
if errorlevel 1 (
    net start NVDisplay.ContainerLocalSystem >nul 2>&1 || goto :nvcpl_failed
)
echo       [OK] Service NVDisplay.ContainerLocalSystem dang chay.
echo.
echo [*] Dang dang ky lai Desktop Context Menu Handler cho NVIDIA Control Panel...
reg add "HKCR\Directory\Background\shellex\ContextMenuHandlers\NvCplDesktopContext" /ve /t REG_SZ /d "{3D1975AF-48C6-4f8e-A182-BE0E08FA86A9}" /f >nul 2>&1 || goto :nvcpl_failed
echo       [OK] Da khoi phuc khoa Registry Context Menu [NvCplDesktopContext].
echo.
echo ================================================================
echo  [V] HOAN TAT KHOI PHUC NVIDIA CONTROL PANEL!
echo  - Ban co the nhap chuot phai tren Desktop de kiem tra lai menu NVIDIA Control Panel.
echo ================================================================
echo.
if not "%NO_WAIT%"=="1" pause
exit /b 0

:nvcpl_failed
echo [X] Khong the khoi phuc NVIDIA Control Panel. Kiem tra driver NVIDIA va quyen Admin.
set "FINAL_EXIT=1"
goto :finish_install

:: I18N_MODE: disable
:: I18N_KEYS: bat.common.lang_choose_hdr, bat.common.lang_opt_1, bat.common.lang_opt_2, bat.common.lang_opt_3, bat.common.lang_prompt, bat.common.confirm_yn, bat.common.cancelled, bat.common.uac_req, bat.aio_err.header, bat.aio_err.opt_send, bat.aio_err.opt_save, bat.aio_err.opt_skip, bat.aio_err.prompt, bat.aio_err.missing_collector, bat.aio.bad_arg, bat.aio.menu_title, bat.aio.menu_1, bat.aio.menu_2, bat.aio.menu_3, bat.aio.menu_3a, bat.aio.menu_3b, bat.aio.menu_4, bat.aio.menu_4a, bat.aio.menu_5, bat.aio.menu_prompt, bat.aio.sec_install_warn, bat.aio.sec_uninstall_warn, bat.aio.sec_nvcpl_warn, bat.aio.sec_riot_warn, bat.aio.log_before, bat.aio.log_after, bat.aio.mock_mode, bat.aio.preflight_scan, bat.aio.preflight_need_one, bat.aio.deployed, bat.aio.deploy_missing, bat.aio.deploy_failed, bat.aio.shared_drv, bat.aio.unlock_start, bat.aio.sum_mock_ok, bat.aio.sum_notask_ok, bat.aio.sum_task_fail, bat.aio.sum_ok_1, bat.aio.sum_ok_2, bat.aio.fail_missing, bat.aio.fail_drv, bat.aio.fail_nogpu, bat.aio.fail_gen1, bat.aio.cleaned_tasks, bat.aio.uninstalled, bat.aio.uninstall_fail
:: === BEGIN_LOAD_LANG ===
:load_lang
set "_I18N_RAW=%~1"
set "CMP_LANG=vi"
if /i "%_I18N_RAW%"=="en" set "CMP_LANG=en"
if /i "%_I18N_RAW:~0,3%"=="en-" set "CMP_LANG=en"
if /i "%_I18N_RAW:~0,3%"=="en_" set "CMP_LANG=en"
if /i "%_I18N_RAW%"=="english" set "CMP_LANG=en"
if /i "%_I18N_RAW%"=="zh" set "CMP_LANG=zh"
if /i "%_I18N_RAW:~0,3%"=="zh-" set "CMP_LANG=zh"
if /i "%_I18N_RAW:~0,3%"=="zh_" set "CMP_LANG=zh"
if /i "%_I18N_RAW%"=="cn" set "CMP_LANG=zh"
if /i "%_I18N_RAW%"=="chs" set "CMP_LANG=zh"
if /i "%_I18N_RAW%"=="cht" set "CMP_LANG=zh"
if /i "%_I18N_RAW%"=="chinese" set "CMP_LANG=zh"
if /i "%CMP_LANG%"=="en" goto :_i18n_load_en
if /i "%CMP_LANG%"=="zh" goto :_i18n_load_zh
:_i18n_load_vi
set "MSG_BAT_COMMON_LANG_CHOOSE_HDR=  Chon ngon ngu / Select language / 选择语言"
set "MSG_BAT_COMMON_LANG_OPT_1=  [1] Tieng Viet (Vietnamese)"
set "MSG_BAT_COMMON_LANG_OPT_2=  [2] English"
set "MSG_BAT_COMMON_LANG_OPT_3=  [3] 简体中文 (Simplified Chinese)"
set "MSG_BAT_COMMON_LANG_PROMPT=Nhan [1/2/3] hoac Enter ({cur}) / Enter={cur} / 按 Enter 保留 ({cur}): "
set "MSG_BAT_COMMON_CONFIRM_YN=Xac nhan tiep tuc? [Y/N]: "
set "MSG_BAT_COMMON_CANCELLED=[!] Da huy thao tac — khong co thay doi he thong nao duoc thuc hien."
set "MSG_BAT_COMMON_UAC_REQ=[!] Dang yeu cau quyen Administrator [UAC]..."
set "MSG_BAT_AIO_ERR_HEADER=[LOI] Setup_CMP30HX_WindowsAIO.bat gap su co (exit={exit_code})."
set "MSG_BAT_AIO_ERR_OPT_SEND=  [1] Gui bao cao loi (GitHub Issue qua Collect_VGA_Report.bat)"
set "MSG_BAT_AIO_ERR_OPT_SAVE=  [2] Chi luu tren may (ZIP offline)"
set "MSG_BAT_AIO_ERR_OPT_SKIP=  [3] Bo qua"
set "MSG_BAT_AIO_ERR_PROMPT=Chon [1-3]: "
set "MSG_BAT_AIO_ERR_MISSING_COLLECTOR=[!] Khong tim thay Collect_VGA_Report.bat. Log/session cuc bo: {session_path}"
set "MSG_BAT_AIO_BAD_ARG=[X] Tham so khong hop le. Dung -install, -preflight, -uninstall hoac -cleantasks."
set "MSG_BAT_AIO_MENU_TITLE=   CMP 30HX [TU116] - CONG CU MO KHOA PCIE GEN2"
set "MSG_BAT_AIO_MENU_1=  [1] Cai dat, mo khoa Gen2 va dang ky tu dong khoi dong"
set "MSG_BAT_AIO_MENU_2=  [2] Go bo bo cai Gen2 AIO"
set "MSG_BAT_AIO_MENU_3=  [3] Khoi phuc va Sua loi mat NVIDIA Control Panel"
set "MSG_BAT_AIO_MENU_3A=      - Dat lai service NVDisplay.ContainerLocalSystem ve [Auto] va khoi dong"
set "MSG_BAT_AIO_MENU_3B=      - Phuc hoi dang ky Desktop Context Menu handler"
set "MSG_BAT_AIO_MENU_4=  [4] Toi uu Riot Games & Game Unity (LoL DX11 Borderless, Valorant, Unity D3D12)"
set "MSG_BAT_AIO_MENU_4A=      - Chay cong cu UnlockRiotGame va cau hinh D3D12 cho Unity engine"
set "MSG_BAT_AIO_MENU_5=  [5] Thoat"
set "MSG_BAT_AIO_MENU_PROMPT=Nhap lua chon cua ban [1-5]: "
set "MSG_BAT_AIO_SEC_INSTALL_WARN=[!] CANH BAO BAO MAT/PERSISTENCE: Thao tac se cai file vao Program Files, khoa PCIe Gen2 va dang ky tac vu SYSTEM CMP30HX_Batch_Gen2_Unlock. Hoan tac bang muc [2] hoac -uninstall."
set "MSG_BAT_AIO_SEC_UNINSTALL_WARN=[!] XAC NHAN GO BO: Se xoa tac vu SYSTEM CMP30HX_Batch_Gen2_Unlock va cac tep da trien khai."
set "MSG_BAT_AIO_SEC_NVCPL_WARN=[!] CANH BAO HE THONG: Se chinh service NVDisplay.ContainerLocalSystem va ghi HKCR NvCplDesktopContext Registry."
set "MSG_BAT_AIO_SEC_RIOT_WARN=[!] CANH BAO BAO MAT/REGISTRY: Co the thay doi Test Signing, Driver Class MSHybrid/CASO va UserGpuPreferences Registry."
set "MSG_BAT_AIO_LOG_BEFORE=[LOG TRUOC] Trang thai truoc khi thuc thi:"
set "MSG_BAT_AIO_LOG_AFTER=[LOG SAU] Trang thai sau khi thuc thi (hoan tac bang -uninstall hoac muc [2]):"
set "MSG_BAT_AIO_MOCK_MODE=[*] Che do mo phong"
set "MSG_BAT_AIO_PREFLIGHT_SCAN=[*] Dang kiem tra GPU CMP 30HX [10DE:2189] dang ket noi..."
set "MSG_BAT_AIO_PREFLIGHT_NEED_ONE=[X] Can dung mot card CMP 30HX [10DE:2189] dang ket noi."
set "MSG_BAT_AIO_DEPLOYED=[V] Bo cai da duoc sao chep vao thu muc 40HXUnlock."
set "MSG_BAT_AIO_DEPLOY_MISSING=[X] Thieu UnlockAIO.exe hoac RunUnlock.bat. Hay giai nen day du goi phat hanh."
set "MSG_BAT_AIO_DEPLOY_FAILED=[X] Khong the cap nhat tep trong thu muc cai dat."
set "MSG_BAT_AIO_SHARED_DRV=[X] Driver WinRing0/ThrottleStop da ton tai; dung de tranh anh huong phan mem khac."
set "MSG_BAT_AIO_UNLOCK_START=[*] Dang mo khoa PCIe Gen2..."
set "MSG_BAT_AIO_SUM_MOCK_OK=[V] Kiem thu mo phong thanh cong."
set "MSG_BAT_AIO_SUM_NOTASK_OK=[V] Mo khoa thanh cong cho phien hien tai. Khong dang ky tac vu moi."
set "MSG_BAT_AIO_SUM_TASK_FAIL=[X] Mo khoa phien hien tai thanh cong, nhung khong dang ky duoc tac vu khoi dong."
set "MSG_BAT_AIO_SUM_OK_1=[V] Mo khoa thanh cong. Tac vu SYSTEM se chay sau khoi dong 45 giay hoac dang nhap 10 giay."
set "MSG_BAT_AIO_SUM_OK_2=    De go bo, chay lai script nay va chon muc [2]."
set "MSG_BAT_AIO_FAIL_MISSING=[X] Khong co tep trang thai tu UnlockAIO.exe. Kiem tra quyen Admin va Windows Security."
set "MSG_BAT_AIO_FAIL_DRV=[X] Driver phan cung hoac thao tac PCIe gap loi. Xem chi tiet trang thai ben tren."
set "MSG_BAT_AIO_FAIL_NOGPU=[X] Khong tim thay CMP 30HX [10DE:2189] tren bus PCIe."
set "MSG_BAT_AIO_FAIL_GEN1=[X] Chua dat muc tieu Gen2. Kiem tra toc do PCIe duoi tai, khe cam va cap riser."
set "MSG_BAT_AIO_CLEANED_TASKS=[V] Da don dep tac vu khoi dong cua bo cai batch."
set "MSG_BAT_AIO_UNINSTALLED=[V] Da go bo bo cai batch. Khoi dong lai Windows de xoa trang thai mo khoa hien tai."
set "MSG_BAT_AIO_UNINSTALL_FAIL=[X] Chua the go bo het tep. Dong cong cu Unlock va chay lai lenh -uninstall."
exit /b 0
:_i18n_load_en
set "MSG_BAT_COMMON_LANG_CHOOSE_HDR=  Chon ngon ngu / Select language / 选择语言"
set "MSG_BAT_COMMON_LANG_OPT_1=  [1] Tieng Viet (Vietnamese)"
set "MSG_BAT_COMMON_LANG_OPT_2=  [2] English"
set "MSG_BAT_COMMON_LANG_OPT_3=  [3] 简体中文 (Simplified Chinese)"
set "MSG_BAT_COMMON_LANG_PROMPT=Press [1/2/3] or Enter to keep ({cur}) / Enter={cur} / 按 Enter 保留 ({cur}): "
set "MSG_BAT_COMMON_CONFIRM_YN=Confirm to continue? [Y/N]: "
set "MSG_BAT_COMMON_CANCELLED=[!] Cancelled — no system changes made."
set "MSG_BAT_COMMON_UAC_REQ=[!] Requesting Administrator privileges [UAC]..."
set "MSG_BAT_AIO_ERR_HEADER=[ERROR] Setup_CMP30HX_WindowsAIO.bat encountered an error (exit={exit_code})."
set "MSG_BAT_AIO_ERR_OPT_SEND=  [1] Send error report (GitHub Issue via Collect_VGA_Report.bat)"
set "MSG_BAT_AIO_ERR_OPT_SAVE=  [2] Save locally (ZIP offline)"
set "MSG_BAT_AIO_ERR_OPT_SKIP=  [3] Skip"
set "MSG_BAT_AIO_ERR_PROMPT=Choice [1-3]: "
set "MSG_BAT_AIO_ERR_MISSING_COLLECTOR=[!] Collect_VGA_Report.bat not found. Local log/session: {session_path}"
set "MSG_BAT_AIO_BAD_ARG=[X] Invalid argument. Use -install, -preflight, -uninstall, or -cleantasks."
set "MSG_BAT_AIO_MENU_TITLE=   CMP 30HX [TU116] - PCIE GEN2 UNLOCK TOOL"
set "MSG_BAT_AIO_MENU_1=  [1] Install, unlock Gen2, and register startup persistence"
set "MSG_BAT_AIO_MENU_2=  [2] Uninstall Gen2 AIO"
set "MSG_BAT_AIO_MENU_3=  [3] Restore & Fix missing NVIDIA Control Panel"
set "MSG_BAT_AIO_MENU_3A=      - Set NVDisplay.ContainerLocalSystem service to [Auto] and start it"
set "MSG_BAT_AIO_MENU_3B=      - Restore Desktop Context Menu handler registration"
set "MSG_BAT_AIO_MENU_4=  [4] Optimize Riot Games & Unity (LoL DX11 Borderless, Valorant, Unity D3D12)"
set "MSG_BAT_AIO_MENU_4A=      - Run UnlockRiotGame and configure D3D12 for Unity engine games"
set "MSG_BAT_AIO_MENU_5=  [5] Exit"
set "MSG_BAT_AIO_MENU_PROMPT=Enter your choice [1-5]: "
set "MSG_BAT_AIO_SEC_INSTALL_WARN=[!] SECURITY/PERSISTENCE WARNING: Copies files to Program Files, enforces PCIe Gen2, and registers SYSTEM Scheduled Task CMP30HX_Batch_Gen2_Unlock. Rollback: menu [2] or -uninstall. [Ban goc VI: Cai file vao Program Files, khoa PCIe Gen2 va dang ky tac vu SYSTEM CMP30HX_Batch_Gen2_Unlock; hoan tac bang muc 2 hoac -uninstall.]"
set "MSG_BAT_AIO_SEC_UNINSTALL_WARN=[!] UNINSTALL CONFIRMATION: Removes SYSTEM Scheduled Task CMP30HX_Batch_Gen2_Unlock and deployed files. [Ban goc VI: Se xoa tac vu SYSTEM CMP30HX_Batch_Gen2_Unlock va cac tep da trien khai.]"
set "MSG_BAT_AIO_SEC_NVCPL_WARN=[!] SYSTEM WARNING: Modifies NVDisplay.ContainerLocalSystem service and HKCR NvCplDesktopContext Registry. [Ban goc VI: Se chinh service NVDisplay.ContainerLocalSystem va ghi HKCR NvCplDesktopContext Registry.]"
set "MSG_BAT_AIO_SEC_RIOT_WARN=[!] SECURITY/REGISTRY WARNING: May change Test Signing, Driver Class MSHybrid/CASO, and UserGpuPreferences Registry. [Ban goc VI: Co the thay doi Test Signing, Driver Class MSHybrid/CASO va UserGpuPreferences Registry.]"
set "MSG_BAT_AIO_LOG_BEFORE=[BEFORE LOG] Pre-change state:"
set "MSG_BAT_AIO_LOG_AFTER=[AFTER LOG] Post-change state (rollback via -uninstall or menu [2]):"
set "MSG_BAT_AIO_MOCK_MODE=[*] Simulation (mock) mode"
set "MSG_BAT_AIO_PREFLIGHT_SCAN=[*] Checking connected CMP 30HX [10DE:2189] GPU..."
set "MSG_BAT_AIO_PREFLIGHT_NEED_ONE=[X] Exactly one connected CMP 30HX [10DE:2189] card is required."
set "MSG_BAT_AIO_DEPLOYED=[V] Installer files copied into 40HXUnlock install folder."
set "MSG_BAT_AIO_DEPLOY_MISSING=[X] Missing UnlockAIO.exe or RunUnlock.bat. Extract the complete release archive."
set "MSG_BAT_AIO_DEPLOY_FAILED=[X] Unable to update files in the install directory."
set "MSG_BAT_AIO_SHARED_DRV=[X] WinRing0/ThrottleStop driver already loaded; stopping to avoid affecting other software."
set "MSG_BAT_AIO_UNLOCK_START=[*] Unlocking PCIe Gen2..."
set "MSG_BAT_AIO_SUM_MOCK_OK=[V] Mock simulation succeeded."
set "MSG_BAT_AIO_SUM_NOTASK_OK=[V] Unlocked for the current session. No scheduled task registered."
set "MSG_BAT_AIO_SUM_TASK_FAIL=[X] Session unlock succeeded, but failed to register startup Scheduled Task."
set "MSG_BAT_AIO_SUM_OK_1=[V] Unlock succeeded. SYSTEM task triggers 45s after boot or 10s after logon."
set "MSG_BAT_AIO_SUM_OK_2=    To uninstall, re-run this script and select option [2]."
set "MSG_BAT_AIO_FAIL_MISSING=[X] No status file from UnlockAIO.exe. Check Admin privileges and Windows Security."
set "MSG_BAT_AIO_FAIL_DRV=[X] Hardware driver or PCIe operation failed. See status details above."
set "MSG_BAT_AIO_FAIL_NOGPU=[X] CMP 30HX [10DE:2189] not found on PCIe bus."
set "MSG_BAT_AIO_FAIL_GEN1=[X] Did not reach PCIe Gen2 target. Check link speed under load, slot, and riser cable."
set "MSG_BAT_AIO_CLEANED_TASKS=[V] Cleaned up batch installer startup tasks."
set "MSG_BAT_AIO_UNINSTALLED=[V] Batch installer removed. Reboot Windows to clear active unlock state."
set "MSG_BAT_AIO_UNINSTALL_FAIL=[X] Could not remove all files. Close any running Unlock tool and retry -uninstall."
exit /b 0
:_i18n_load_zh
set "MSG_BAT_COMMON_LANG_CHOOSE_HDR=  Chon ngon ngu / Select language / 选择语言"
set "MSG_BAT_COMMON_LANG_OPT_1=  [1] Tieng Viet (Vietnamese)"
set "MSG_BAT_COMMON_LANG_OPT_2=  [2] English"
set "MSG_BAT_COMMON_LANG_OPT_3=  [3] 简体中文 (Simplified Chinese)"
set "MSG_BAT_COMMON_LANG_PROMPT=按 [1/2/3] 或 Enter 保留 ({cur}) / Enter={cur}: "
set "MSG_BAT_COMMON_CONFIRM_YN=确认继续？[Y/N]: "
set "MSG_BAT_COMMON_CANCELLED=[!] 已取消——未对系统做任何更改。"
set "MSG_BAT_COMMON_UAC_REQ=[!] 正在请求管理员权限 [UAC]..."
set "MSG_BAT_AIO_ERR_HEADER=[错误] Setup_CMP30HX_WindowsAIO.bat 执行失败 (exit={exit_code})。"
set "MSG_BAT_AIO_ERR_OPT_SEND=  [1] 发送错误报告 (通过 Collect_VGA_Report.bat 提交 GitHub Issue)"
set "MSG_BAT_AIO_ERR_OPT_SAVE=  [2] 仅本地保存 (离线 ZIP)"
set "MSG_BAT_AIO_ERR_OPT_SKIP=  [3] 跳过"
set "MSG_BAT_AIO_ERR_PROMPT=选择 [1-3]: "
set "MSG_BAT_AIO_ERR_MISSING_COLLECTOR=[!] 未找到 Collect_VGA_Report.bat。本地日志/会话：{session_path}"
set "MSG_BAT_AIO_BAD_ARG=[X] 参数无效。请使用 -install、-preflight、-uninstall 或 -cleantasks。"
set "MSG_BAT_AIO_MENU_TITLE=   CMP 30HX [TU116] - PCIE GEN2 解锁工具"
set "MSG_BAT_AIO_MENU_1=  [1] 安装、解锁 PCIe Gen2 并注册开机自动恢复"
set "MSG_BAT_AIO_MENU_2=  [2] 卸载 Gen2 AIO"
set "MSG_BAT_AIO_MENU_3=  [3] 修复并恢复丢失的 NVIDIA 控制面板"
set "MSG_BAT_AIO_MENU_3A=      - 将 NVDisplay.ContainerLocalSystem 服务设为自动并启动"
set "MSG_BAT_AIO_MENU_3B=      - 恢复桌面右键菜单处理器注册表项"
set "MSG_BAT_AIO_MENU_4=  [4] 优化 Riot Games 与 Unity 游戏 (LoL DX11 无边框、Valorant、Unity D3D12)"
set "MSG_BAT_AIO_MENU_4A=      - 运行 UnlockRiotGame 并为 Unity 引擎配置 D3D12"
set "MSG_BAT_AIO_MENU_5=  [5] 退出"
set "MSG_BAT_AIO_MENU_PROMPT=请输入您的选项 [1-5]: "
set "MSG_BAT_AIO_SEC_INSTALL_WARN=[!] 安全/持久化警告：此操作将文件复制到 Program Files、解锁 PCIe Gen2 并注册 SYSTEM 计划任务 CMP30HX_Batch_Gen2_Unlock。回滚方式：菜单 [2] 或 -uninstall。[Ban goc VI: Cai file vao Program Files, khoa PCIe Gen2 va dang ky tac vu SYSTEM CMP30HX_Batch_Gen2_Unlock; hoan tac bang muc 2 hoac -uninstall.]"
set "MSG_BAT_AIO_SEC_UNINSTALL_WARN=[!] 卸载确认：将删除 SYSTEM 计划任务 CMP30HX_Batch_Gen2_Unlock 及已部署文件。[Ban goc VI: Se xoa tac vu SYSTEM CMP30HX_Batch_Gen2_Unlock va cac tep da trien khai.]"
set "MSG_BAT_AIO_SEC_NVCPL_WARN=[!] 系统警告：将修改 NVDisplay.ContainerLocalSystem 服务并写入 HKCR NvCplDesktopContext 注册表。[Ban goc VI: Se chinh service NVDisplay.ContainerLocalSystem va ghi HKCR NvCplDesktopContext Registry.]"
set "MSG_BAT_AIO_SEC_RIOT_WARN=[!] 安全/注册表警告：可能会调整 Test Signing、Driver Class MSHybrid/CASO 及 UserGpuPreferences 注册表。[Ban goc VI: Co the thay doi Test Signing, Driver Class MSHybrid/CASO va UserGpuPreferences Registry.]"
set "MSG_BAT_AIO_LOG_BEFORE=[变更前日志] 当前状态："
set "MSG_BAT_AIO_LOG_AFTER=[变更后日志] 操作后状态（可通过 -uninstall 或菜单 [2] 回滚）："
set "MSG_BAT_AIO_MOCK_MODE=[*] 模拟 (Mock) 模式"
set "MSG_BAT_AIO_PREFLIGHT_SCAN=[*] 正在检查已连接的 CMP 30HX [10DE:2189] GPU..."
set "MSG_BAT_AIO_PREFLIGHT_NEED_ONE=[X] 需要连接恰好一张 CMP 30HX [10DE:2189] 显卡。"
set "MSG_BAT_AIO_DEPLOYED=[V] 安装文件已复制到 40HXUnlock 安装目录。"
set "MSG_BAT_AIO_DEPLOY_MISSING=[X] 缺少 UnlockAIO.exe 或 RunUnlock.bat，请完整解压发行包。"
set "MSG_BAT_AIO_DEPLOY_FAILED=[X] 无法更新安装目录中的文件。"
set "MSG_BAT_AIO_SHARED_DRV=[X] 已检测到 WinRing0/ThrottleStop 驱动正在运行；已停止以避免影响其他软件。"
set "MSG_BAT_AIO_UNLOCK_START=[*] 正在解锁 PCIe Gen2..."
set "MSG_BAT_AIO_SUM_MOCK_OK=[V] 模拟测试成功。"
set "MSG_BAT_AIO_SUM_NOTASK_OK=[V] 当前会话解锁成功，未注册新计划任务。"
set "MSG_BAT_AIO_SUM_TASK_FAIL=[X] 当前会话解锁成功，但开机计划任务注册失败。"
set "MSG_BAT_AIO_SUM_OK_1=[V] 解锁成功。SYSTEM 任务将在开机 45 秒或登录 10 秒后运行。"
set "MSG_BAT_AIO_SUM_OK_2=    如需卸载，请重新运行本脚本并选择 [2]。"
set "MSG_BAT_AIO_FAIL_MISSING=[X] 未找到 UnlockAIO.exe 状态文件。请检查管理员权限和 Windows 安全中心。"
set "MSG_BAT_AIO_FAIL_DRV=[X] 硬件驱动或 PCIe 操作失败，请查看上方状态详情。"
set "MSG_BAT_AIO_FAIL_NOGPU=[X] 在 PCIe 总线上未找到 CMP 30HX [10DE:2189]。"
set "MSG_BAT_AIO_FAIL_GEN1=[X] 未达到 Gen2 目标。请检查负载下 PCIe 速率、插槽和延长线。"
set "MSG_BAT_AIO_CLEANED_TASKS=[V] 已清理批处理安装器的开机任务。"
set "MSG_BAT_AIO_UNINSTALLED=[V] 已卸载批处理安装器。请重启 Windows 以清除当前解锁状态。"
set "MSG_BAT_AIO_UNINSTALL_FAIL=[X] 无法删除全部文件。请关闭解锁工具后重试 -uninstall。"
exit /b 0
:i18n_echo
setlocal EnableDelayedExpansion
echo(!%~1!
endlocal
exit /b 0
:: === END_LOAD_LANG ===
