@echo off
setlocal DisableDelayedExpansion
chcp 65001 <nul >nul 2>&1
title CMP 40HX and 30HX Web Control Center

set "SKIP_ADMIN=0"
set "IS_ELEVATED=0"
set "IS_SILENT=0"
set "HAS_ARGS=0"
set "EXPLICIT_LANG="
set "_NEXT_LANG=0"
for %%a in (%*) do call :ParseWebArg "%%~a"
goto :after_web_args

:ParseWebArg
set "_ARG=%~1"
set "HAS_ARGS=1"
if "%_NEXT_LANG%"=="1" (
    set "EXPLICIT_LANG=%_ARG%"
    set "_NEXT_LANG=0"
    exit /b 0
)
if /i "%_ARG%"=="-noadmin" (set "SKIP_ADMIN=1" & exit /b 0)
if /i "%_ARG%"=="/noadmin" (set "SKIP_ADMIN=1" & exit /b 0)
if /i "%_ARG%"=="-elevated" (set "IS_ELEVATED=1" & exit /b 0)
if /i "%_ARG%"=="/elevated" (set "IS_ELEVATED=1" & exit /b 0)
if /i "%_ARG%"=="-silent" (set "IS_SILENT=1" & exit /b 0)
if /i "%_ARG%"=="/silent" (set "IS_SILENT=1" & exit /b 0)
if /i "%_ARG%"=="-lang" (set "_NEXT_LANG=1" & exit /b 0)
if /i "%_ARG%"=="/lang" (set "_NEXT_LANG=1" & exit /b 0)
if /i "%_ARG%"=="-lang=vi" (set "EXPLICIT_LANG=vi" & exit /b 0)
if /i "%_ARG%"=="-lang=en" (set "EXPLICIT_LANG=en" & exit /b 0)
if /i "%_ARG%"=="-lang=zh" (set "EXPLICIT_LANG=zh" & exit /b 0)
exit /b 0

:after_web_args
set "WANT_LANG_PROMPT=0"
if "%HAS_ARGS%"=="0" if "%IS_SILENT%"=="0" set "WANT_LANG_PROMPT=1"
if "%CMP_FORCE_INTERACTIVE%"=="1" if "%IS_ELEVATED%"=="0" if "%IS_SILENT%"=="0" set "WANT_LANG_PROMPT=1"
if "%WANT_LANG_PROMPT%"=="1" (
    call :ChooseWebLangInteractive
) else (
    call :ResolveWebLangSilent
)
set "CMP_UI_LANG=%CMP_LANG%"

REM 1. Check -noadmin bypass
if "%SKIP_ADMIN%"=="1" goto :run_app

REM 2. Guard against infinite UAC elevation loop
if "%__ELEVATING__%"=="1" goto :elevation_failed

:check_elevated
REM 3. Check Administrator privileges via fltmc, fsutil or WindowsPrincipal
set "IS_ADMIN=0"
fltmc <nul >nul 2>&1 && set "IS_ADMIN=1"
if "%IS_ADMIN%"=="0" (
    fsutil dirty query %systemdrive% <nul >nul 2>&1 && set "IS_ADMIN=1"
)
if "%IS_ADMIN%"=="0" (
    powershell -NoProfile -InputFormat None -Command "if (([Security.Principal.WindowsPrincipal] [Security.Principal.WindowsIdentity]::GetCurrent()).IsInRole([Security.Principal.WindowsBuiltInRole]::Administrator)) { exit 0 }; exit 1" <nul >nul 2>&1 && set "IS_ADMIN=1"
)

if "%IS_ADMIN%"=="1" goto :run_app

REM If already launched with -elevated yet still not Admin, stop to avoid loop
if "%IS_ELEVATED%"=="1" goto :elevation_failed

call :i18n_echo MSG_BAT_WEBUI_UAC_REQ
set "CURRENT_SCRIPT=%~f0"
set "CURRENT_DIR=%~dp0"
set "ELEV_ARGS=-elevated -lang %CMP_LANG%"
powershell -NoProfile -InputFormat None -ExecutionPolicy Bypass -Command "$script=$env:CURRENT_SCRIPT; $dir=$env:CURRENT_DIR; $argsStr=$env:ELEV_ARGS; $q=[char]34; Start-Process -FilePath $env:ComSpec -ArgumentList ('/d /c ' + $q + $q + $script + $q + ' ' + $argsStr + $q) -WorkingDirectory $dir -Verb RunAs -ErrorAction Stop" <nul >nul 2>&1
if errorlevel 1 goto :elevation_failed
exit /b

:elevation_failed
echo.
echo ================================================================
call :i18n_echo MSG_BAT_WEBUI_UAC_ERR_HDR
call :i18n_echo MSG_BAT_WEBUI_UAC_ERR_HINT
echo ================================================================
echo.
if not "%IS_SILENT%"=="1" pause
exit /b 1

:run_app
cd /d "%~dp0windows-v3.0\release" 2>nul || (
    call :i18n_echo MSG_BAT_WEBUI_NO_REL
    exit /b 1
)
set "CMP_UI_LANG=%CMP_LANG%"
if exist "UnlockAIO.exe" (
    call :i18n_echo MSG_BAT_WEBUI_START_AIO
    if defined MOCK_LAUNCH_LOG (
        start "" /wait "UnlockAIO.exe" -lang %CMP_LANG%
    ) else (
        start "" "UnlockAIO.exe" -lang %CMP_LANG%
    )
    if errorlevel 1 exit /b 1
    exit /b 0
)

if not exist "40HXInstaller.exe" (
    call :i18n_echo MSG_BAT_WEBUI_NO_EXE
    if not "%IS_SILENT%"=="1" pause
    exit /b 1
)

call :i18n_echo MSG_BAT_WEBUI_START_WEB
start "" "40HXInstaller.exe" -web -lang %CMP_LANG% || exit /b 1

echo.
echo ================================================================
call :i18n_echo MSG_BAT_WEBUI_WEB_OK_1
call :i18n_echo MSG_BAT_WEBUI_WEB_OK_2
echo.
call :i18n_echo MSG_BAT_WEBUI_WEB_KEEP_1
call :i18n_echo MSG_BAT_WEBUI_WEB_KEEP_2
echo ================================================================
echo.
if not "%IS_SILENT%"=="1" pause >nul
taskkill /f /im 40HXInstaller.exe <nul >nul 2>&1
exit /b 0

:ResolveWebLangSilent
call :ResolveWebLangCode
call :load_lang "%WEB_LANG%"
exit /b 0

:ChooseWebLangInteractive
call :ResolveWebLangCode
call :load_lang "%WEB_LANG%"
echo ================================================================
call :i18n_echo MSG_BAT_COMMON_LANG_CHOOSE_HDR
call :i18n_echo MSG_BAT_COMMON_LANG_OPT_1
call :i18n_echo MSG_BAT_COMMON_LANG_OPT_2
call :i18n_echo MSG_BAT_COMMON_LANG_OPT_3
echo ================================================================
set "_LP_OUT=Language [1/2/3] / Enter (%WEB_LANG%): "
setlocal EnableDelayedExpansion
set "_LP=!MSG_BAT_COMMON_LANG_PROMPT:{cur}=%WEB_LANG%!"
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
    set "WEB_LANG=%CHOSEN_LANG%"
    set "AIO_LANG=%CHOSEN_LANG%"
    powershell -NoProfile -InputFormat None -Command "$base=if($env:LOCALAPPDATA){$env:LOCALAPPDATA}else{[IO.Path]::GetTempPath()}; $dir=Join-Path $base '40HXUnlock'; New-Item -ItemType Directory -Force -Path $dir | Out-Null; $dest=Join-Path $dir 'lang.txt'; $tmp=Join-Path $dir ('.lang.'+[guid]::NewGuid().ToString('N')+'.tmp'); [IO.File]::WriteAllText($tmp,($env:WEB_LANG+[char]10),[Text.UTF8Encoding]::new($false)); Move-Item -LiteralPath $tmp -Destination $dest -Force" <nul >nul 2>&1
    call :load_lang "%CHOSEN_LANG%"
)
ver >nul
exit /b 0

:ResolveWebLangCode
set "WEB_LANG="
for /f "usebackq delims=" %%L in (`powershell -NoProfile -InputFormat None -Command "$norm={param($v) if([string]::IsNullOrWhiteSpace($v)){return $null}; $c=$v.Trim().TrimStart([char]0xFEFF).ToLowerInvariant(); if($c -match '[\r\n]'){return $null}; if($c -eq 'en' -or $c -eq 'english' -or $c.StartsWith('en-') -or $c.StartsWith('en_')){return 'en'}; if($c -eq 'zh' -or $c -in @('cn','chs','cht','chinese') -or $c.StartsWith('zh-') -or $c.StartsWith('zh_') -or $c.Contains('china')){return 'zh'}; if($c -eq 'vi' -or $c -eq 'vn' -or $c -eq 'vietnamese' -or $c.StartsWith('vi-') -or $c.StartsWith('vi_')){return 'vi'}; return $null }; $r=& $norm $env:EXPLICIT_LANG; if(-not $r){$r=& $norm $env:AIO_LANG}; if(-not $r){$r=& $norm $env:CMP_UI_LANG}; if(-not $r -and $env:LOCALAPPDATA){$p=Join-Path $env:LOCALAPPDATA '40HXUnlock\lang.txt'; if(Test-Path -LiteralPath $p -PathType Leaf){$raw=[IO.File]::ReadAllText($p,[Text.UTF8Encoding]::new($false)).TrimStart([char]0xFEFF).TrimEnd([char]13,[char]10,' ',[char]9).TrimStart(' ',[char]9); $r=& $norm $raw}}; if(-not $r){$adm=($env:MOCK_ELEVATED_FLAG -eq '1'); if(-not $adm){try{$adm=([Security.Principal.WindowsPrincipal][Security.Principal.WindowsIdentity]::GetCurrent()).IsInRole([Security.Principal.WindowsBuiltInRole]::Administrator)}catch{}}; if($adm){$pd=if($env:ProgramData){$env:ProgramData}else{'C:\ProgramData'}; $p=Join-Path $pd '40HXUnlock\lang.txt'; if(Test-Path -LiteralPath $p -PathType Leaf){$raw=[IO.File]::ReadAllText($p,[Text.UTF8Encoding]::new($false)).TrimStart([char]0xFEFF).TrimEnd([char]13,[char]10,' ',[char]9).TrimStart(' ',[char]9); $r=& $norm $raw}}}; if(-not $r){try{$r=& $norm ([Globalization.CultureInfo]::CurrentUICulture.TwoLetterISOLanguageName)}catch{}}; if(-not $r){$r='vi'}; Write-Output $r"`) do set "WEB_LANG=%%L"
if not defined WEB_LANG set "WEB_LANG=vi"
exit /b 0

:: I18N_MODE: disable
:: I18N_KEYS: bat.common.lang_choose_hdr, bat.common.lang_opt_1, bat.common.lang_opt_2, bat.common.lang_opt_3, bat.common.lang_prompt, bat.webui.uac_req, bat.webui.uac_err_hdr, bat.webui.uac_err_hint, bat.webui.no_rel, bat.webui.start_aio, bat.webui.no_exe, bat.webui.start_web, bat.webui.web_ok_1, bat.webui.web_ok_2, bat.webui.web_keep_1, bat.webui.web_keep_2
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
set "MSG_BAT_WEBUI_UAC_REQ=[!] Yeu cau quyen Administrator. Dang tu dong kich hoat UAC..."
set "MSG_BAT_WEBUI_UAC_ERR_HDR=[X] LOI: Khong the tu dong kich hoat quyen Administrator qua UAC."
set "MSG_BAT_WEBUI_UAC_ERR_HINT=[!] Vui long nhap chuot phai vao file Launch_WebUI.bat va chon 'Run as administrator'."
set "MSG_BAT_WEBUI_NO_REL=[X] Khong tim thay thu muc windows-v3.0\release."
set "MSG_BAT_WEBUI_START_AIO=[*] Dang khoi chay CMP Control Center AIO - Wails v2..."
set "MSG_BAT_WEBUI_NO_EXE=[!] Khong tim thay file windows-v3.0\release\UnlockAIO.exe hoac 40HXInstaller.exe"
set "MSG_BAT_WEBUI_START_WEB=[*] Dang khoi chay CMP Control Center Web UI..."
set "MSG_BAT_WEBUI_WEB_OK_1= [V] CMP Control Center Web UI da duoc khoi chay!"
set "MSG_BAT_WEBUI_WEB_OK_2= [V] Trinh duyet web se tu dong mo trang dieu khien."
set "MSG_BAT_WEBUI_WEB_KEEP_1= [!] GIU CUA SO NAY MO DE DUY TRI TRANG THAI."
set "MSG_BAT_WEBUI_WEB_KEEP_2=     Nhan phim bat ky de dong ung dung va thoat..."
exit /b 0
:_i18n_load_en
set "MSG_BAT_COMMON_LANG_CHOOSE_HDR=  Chon ngon ngu / Select language / 选择语言"
set "MSG_BAT_COMMON_LANG_OPT_1=  [1] Tieng Viet (Vietnamese)"
set "MSG_BAT_COMMON_LANG_OPT_2=  [2] English"
set "MSG_BAT_COMMON_LANG_OPT_3=  [3] 简体中文 (Simplified Chinese)"
set "MSG_BAT_COMMON_LANG_PROMPT=Press [1/2/3] or Enter to keep ({cur}) / Enter={cur} / 按 Enter 保留 ({cur}): "
set "MSG_BAT_WEBUI_UAC_REQ=[!] Administrator privileges required. Triggering UAC elevation..."
set "MSG_BAT_WEBUI_UAC_ERR_HDR=[X] ERROR: Could not automatically elevate via UAC."
set "MSG_BAT_WEBUI_UAC_ERR_HINT=[!] Please right-click Launch_WebUI.bat and select 'Run as administrator'."
set "MSG_BAT_WEBUI_NO_REL=[X] Directory windows-v3.0\release not found."
set "MSG_BAT_WEBUI_START_AIO=[*] Starting CMP Control Center AIO - Wails v2..."
set "MSG_BAT_WEBUI_NO_EXE=[!] Could not find windows-v3.0\release\UnlockAIO.exe or 40HXInstaller.exe"
set "MSG_BAT_WEBUI_START_WEB=[*] Starting CMP Control Center Web UI..."
set "MSG_BAT_WEBUI_WEB_OK_1= [V] CMP Control Center Web UI has been started!"
set "MSG_BAT_WEBUI_WEB_OK_2= [V] Your web browser will open the control panel automatically."
set "MSG_BAT_WEBUI_WEB_KEEP_1= [!] KEEP THIS WINDOW OPEN WHILE USING THE WEB UI."
set "MSG_BAT_WEBUI_WEB_KEEP_2=     Press any key to close the app and exit..."
exit /b 0
:_i18n_load_zh
set "MSG_BAT_COMMON_LANG_CHOOSE_HDR=  Chon ngon ngu / Select language / 选择语言"
set "MSG_BAT_COMMON_LANG_OPT_1=  [1] Tieng Viet (Vietnamese)"
set "MSG_BAT_COMMON_LANG_OPT_2=  [2] English"
set "MSG_BAT_COMMON_LANG_OPT_3=  [3] 简体中文 (Simplified Chinese)"
set "MSG_BAT_COMMON_LANG_PROMPT=按 [1/2/3] 或 Enter 保留 ({cur}) / Enter={cur}: "
set "MSG_BAT_WEBUI_UAC_REQ=[!] 需要管理员权限，正在自动请求 UAC 提权..."
set "MSG_BAT_WEBUI_UAC_ERR_HDR=[X] 错误：无法通过 UAC 自动获取管理员权限。"
set "MSG_BAT_WEBUI_UAC_ERR_HINT=[!] 请右键点击 Launch_WebUI.bat 并选择 '以管理员身份运行'。"
set "MSG_BAT_WEBUI_NO_REL=[X] 未找到 windows-v3.0\release 目录。"
set "MSG_BAT_WEBUI_START_AIO=[*] 正在启动 CMP Control Center AIO - Wails v2..."
set "MSG_BAT_WEBUI_NO_EXE=[!] 未找到 windows-v3.0\release\UnlockAIO.exe 或 40HXInstaller.exe"
set "MSG_BAT_WEBUI_START_WEB=[*] 正在启动 CMP Control Center Web UI..."
set "MSG_BAT_WEBUI_WEB_OK_1= [V] CMP Control Center Web UI 已启动！"
set "MSG_BAT_WEBUI_WEB_OK_2= [V] 网页浏览器将自动打开控制面板。"
set "MSG_BAT_WEBUI_WEB_KEEP_1= [!] 请保持此窗口开启以维持运行状态。"
set "MSG_BAT_WEBUI_WEB_KEEP_2=     按任意键关闭应用并退出..."
exit /b 0
:i18n_echo
setlocal EnableDelayedExpansion
echo(!%~1!
endlocal
exit /b 0
:: === END_LOAD_LANG ===
