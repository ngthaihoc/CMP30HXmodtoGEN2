@echo off
setlocal
cd /d "%~dp0" || (call :log_runner "cd_failed" & exit /b 1)

:: The installer can remove shared driver services. Do not touch existing ones.
"%SystemRoot%\System32\sc.exe" query WinRing0_1_2_0 >nul 2>&1 && (call :log_runner "shared_service_WinRing0_1_2_0" & exit /b 1)
"%SystemRoot%\System32\sc.exe" query ThrottleStop >nul 2>&1 && (call :log_runner "shared_service_ThrottleStop" & exit /b 1)
if exist "%SystemRoot%\System32\drivers\WinRing0x64.sys" (call :log_runner "shared_driver_WinRing0x64.sys" & exit /b 1)
if exist "%SystemRoot%\System32\drivers\ThrottleStop.sys" (call :log_runner "shared_driver_ThrottleStop.sys" & exit /b 1)

if not exist "%ProgramData%\40HXUnlock" mkdir "%ProgramData%\40HXUnlock" >nul 2>&1
if not exist "%ProgramData%\40HXUnlock\" (call :log_runner "status_dir_missing" & exit /b 1)
if exist "%ProgramData%\40HXUnlock\cmp30hx_batch_status.txt\" (call :log_runner "status_file_is_dir" & exit /b 1)
del /f /q "%ProgramData%\40HXUnlock\cmp30hx_batch_status.txt" >nul 2>&1
if exist "%ProgramData%\40HXUnlock\cmp30hx_batch_status.txt" (call :log_runner "status_cleanup_failed" & exit /b 1)

if not exist "%~dp0UnlockAIO.exe" (call :log_runner "missing_UnlockAIO.exe" & exit /b 1)
start "" /wait "%~dp0UnlockAIO.exe" -gen2-30hx -silent -batch
set "INSTALLER_EXIT=%ERRORLEVEL%"
if not "%INSTALLER_EXIT%"=="0" (call :log_runner "installer_exit_%INSTALLER_EXIT%" & exit /b %INSTALLER_EXIT%)
if not exist "%ProgramData%\40HXUnlock\cmp30hx_batch_status.txt" (call :log_runner "missing_status_file" & exit /b 1)

"%SystemRoot%\System32\findstr.exe" /i /x /c:"STATUS_CODE=GEN2_SUCCESS" "%ProgramData%\40HXUnlock\cmp30hx_batch_status.txt" >nul 2>&1
if errorlevel 1 (call :log_runner "status_not_GEN2_SUCCESS" & exit /b 1)
exit /b 0

:log_runner
set "RUNNER_LOG_DIR=%CMP_LOGS_ROOT%"
if not defined RUNNER_LOG_DIR if defined LOCALAPPDATA set "RUNNER_LOG_DIR=%LOCALAPPDATA%\40HXUnlock\logs"
if not defined RUNNER_LOG_DIR set "RUNNER_LOG_DIR=%ProgramData%\40HXUnlock\logs"
if not exist "%RUNNER_LOG_DIR%" mkdir "%RUNNER_LOG_DIR%" >nul 2>&1
if exist "%RUNNER_LOG_DIR%\" (
    >>"%RUNNER_LOG_DIR%\runner.log" echo [%date% %time%] RunUnlock.bat early exit: %~1
)
exit /b 0
