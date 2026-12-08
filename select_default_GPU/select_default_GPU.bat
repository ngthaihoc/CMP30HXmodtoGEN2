@echo off
chcp 65001 <nul >nul 2>&1
setlocal EnableDelayedExpansion
title select_default_GPU (AGPL-3.0)

REM Upstream: https://github.com/nethe-GitHub/select_default_GPU
REM License: GNU Affero General Public License v3.0 (see select_default_GPU\LICENSE)
REM Modified by CMP30HXmodtoGEN2 (2026): Merged EN (select_default_GPU.bat) and ZH (选择默认GPU.bat),
REM added Vietnamese UI and inline :load_lang i18n, interactive 3-language chooser, UTF-8/redirected stdin safety,
REM quoted file outputs, and fixed GLSelect label in generated OpenGL scripts.

set "DisplayAdaptersClass="HKEY_LOCAL_MACHINE\SYSTEM\CurrentControlSet\Control\Class\{4d36e968-e325-11ce-bfc1-08002be10318}""
set "EnumPCILoaction="HKEY_LOCAL_MACHINE\SYSTEM\CurrentControlSet\Enum\PCI""
set "DXLocation="HKEY_CURRENT_USER\Software\Microsoft\DirectX""
set "GLCompatibleLocation="HKLM\SOFTWARE\Microsoft\Windows NT\CurrentVersion\OpenGLDrivers\MSOGL""
set "GLOn12Location="HKEY_CLASSES_ROOT\Local Settings\Software\Microsoft\Windows\CurrentVersion\AppModel\Repository\Packages\Microsoft.D3DMappingLayers_1.2302.1.0_x64__8wekyb3d8bbwe""

set "IS_SILENT=0"
set "IS_ELEVATED=0"
set "HAS_ARGS=0"
set "EXPLICIT_LANG="
set "_NEXT_LANG=0"
for %%a in (%*) do call :ParseSelArg "%%~a"
goto :after_sel_args

:ParseSelArg
set "_ARG=%~1"
set "HAS_ARGS=1"
if "!_NEXT_LANG!"=="1" (
    set "EXPLICIT_LANG=%~1"
    set "_NEXT_LANG=0"
    exit /b 0
)
if /i "%~1"=="-silent" (set "IS_SILENT=1" & exit /b 0)
if /i "%~1"=="/silent" (set "IS_SILENT=1" & exit /b 0)
if /i "%~1"=="-elevated" (set "IS_ELEVATED=1" & exit /b 0)
if /i "%~1"=="/elevated" (set "IS_ELEVATED=1" & exit /b 0)
if /i "%~1"=="-noadmin" (exit /b 0)
if /i "%~1"=="/noadmin" (exit /b 0)
if /i "%~1"=="-lang" (set "_NEXT_LANG=1" & exit /b 0)
if /i "%~1"=="/lang" (set "_NEXT_LANG=1" & exit /b 0)
if /i "%~1"=="-lang=vi" (set "EXPLICIT_LANG=vi" & exit /b 0)
if /i "%~1"=="-lang=en" (set "EXPLICIT_LANG=en" & exit /b 0)
if /i "%~1"=="-lang=zh" (set "EXPLICIT_LANG=zh" & exit /b 0)
exit /b 0

:after_sel_args
set "WANT_LANG_PROMPT=0"
if "!HAS_ARGS!"=="0" if "!IS_SILENT!"=="0" set "WANT_LANG_PROMPT=1"
if "!CMP_FORCE_INTERACTIVE!"=="1" if "!IS_ELEVATED!"=="0" if "!IS_SILENT!"=="0" set "WANT_LANG_PROMPT=1"
if "!WANT_LANG_PROMPT!"=="1" (
    call :ChooseSelLangInteractive
) else (
    call :ResolveSelLangSilent
)

:Begin
echo.
echo ================================================================
echo(!MSG_BAT_SELGPU_BANNER_1!
echo(!MSG_BAT_SELGPU_BANNER_2!
echo ================================================================
echo(!MSG_BAT_SELGPU_MENU_1!
echo(!MSG_BAT_SELGPU_MENU_2!
echo(!MSG_BAT_SELGPU_MENU_3!
echo(!MSG_BAT_SELGPU_MENU_0!
echo(!MSG_BAT_SELGPU_MENU_PROMPT!
set "FunctionSelect="
ver >nul
set /p "FunctionSelect=> "
if errorlevel 1 goto :End
if not defined FunctionSelect goto :Begin
set "FunctionSelect=!FunctionSelect:~0,1!"
if "!FunctionSelect!"=="1" goto :Function1
if "!FunctionSelect!"=="2" goto :Function2
if "!FunctionSelect!"=="3" goto :Function3
if "!FunctionSelect!"=="0" goto :End
goto :Begin

:Function1
REM Allows choosing default high-performance or per-app GPU in Windows Graphics Settings
reg add !DXLocation!\GraphicsSettings /f /v DefaultHighPerfGPUApplicable /t REG_DWORD /d 1 <nul >nul
reg add !DXLocation!\GraphicsSettings /f /v SpecificGPUOptionApplicable /t REG_DWORD /d 1 <nul >nul
start "" "ms-settings:display-advancedgraphics"
goto :Begin

:Function2
set /a DA.max=1
set "DA.did[0]="
set "DA.reg[0]="
set "DA.desc[0]="
(for /f "usebackq" %%i in (`reg query !DisplayAdaptersClass! /f "00" /k`) do (
    set "driver=%%i"
    set "driver=!driver:~-43!"
    (for /f "usebackq tokens=3" %%j in (`reg query "%%i" /v MatchingDeviceId`) do (
        set "vendev=%%j"
        set "vendev=!vendev:~0,21!"
        set "pciloc=_"
        (for /f "usebackq" %%k in (`reg query !EnumPCILoaction! /s /f !driver!`) do (
            set "t=%%k"
            echo !t:^&=^^^&! | findstr /i !vendev! >nul && set "pciloc=%%k"
        ))
        set "did=_"
        (for /f "usebackq tokens=4,6,8 delims=_&" %%k in ('!pciloc!') do (
            set "did=%%k&%%l&%%m"
        ))
        echo !did! | findstr /i /b _ >nul || set "DA.did[!DA.max!]=!did!"
    ))
    if defined DA.did[!DA.max!] (
        set "DA.reg[!DA.max!]=%%i"
        (for /f "usebackq skip=2 delims=" %%j in (`reg query "%%i" /v DriverDesc`) do (
            set "t=%%j"
            set "t=!t:REG_SZ    =,!"
            (for /f "usebackq tokens=2 delims=," %%k in ('!t!') do (
                set "DA.desc[!DA.max!]=%%k"
            ))
        ))
        set /a DA.max=!DA.max!+1
    )
)) 2>nul
set /a DA.max=!DA.max!-1

if !DA.max! LEQ 0 (
    echo(!MSG_BAT_SELGPU_DX_NONE!
    goto :Begin
)

echo(!MSG_BAT_SELGPU_DX_FOUND!
for /l %%i in (1,1,!DA.max!) do (
    echo %%i. !DA.did[%%i]!	!DA.desc[%%i]!	!DA.reg[%%i]!
    echo.
)
set "_MSG=!MSG_BAT_SELGPU_DX_PROMPT:{max}=%DA.max%!"
echo(!_MSG!
set "DXSelect="
ver >nul
set /p "DXSelect=> "
if errorlevel 1 goto :End
if not defined DXSelect goto :Function1
set "DXSelect=!DXSelect:~0,1!"
if "!DXSelect!"=="0" goto :Begin
set /a _DX_NUM=0 + !DXSelect! 2>nul
if !_DX_NUM! LEQ 0 goto :Function1
if !_DX_NUM! GTR !DA.max! goto :Function1

for %%x in (!_DX_NUM!) do (
    set "SEL_DESC=!DA.desc[%%x]!"
    set "SEL_DID=!DA.did[%%x]!"
)
set "SEL_LTR=!SEL_DESC:~0,1!"
if "!SEL_LTR!"==" " set "SEL_LTR=G"
if not defined SEL_LTR set "SEL_LTR=G"
set "Output=select_DX_!SEL_LTR!.bat"

(
    echo @ECHO off
    echo REM Generated by select_default_GPU to set !SEL_DESC! as default high-perf DirectX GPU
    echo REG QUERY !DXLocation!\UserGpuPreferences /v DirectXUserGlobalSettings ^| FINDSTR "SwapEffectUpgradeEnable=1" ^>NUL ^&^& SET DXSettings=SwapEffectUpgradeEnable=1; ^|^| SET DXSettings=SwapEffectUpgradeEnable=0;
    echo SET DXSettings=HighPerfAdapter=!SEL_DID:^&=^^^^^^^&!;%%DXSettings%%
    echo REG ADD !DXLocation!\UserGpuPreferences /f /v DirectXUserGlobalSettings /d %%DXSettings%%
) > "!Output!"

set "_OUT_FULL=%CD%\!Output!"
set "_MSG=!MSG_BAT_SELGPU_DX_GENERATED:{path}=%_OUT_FULL%!"
echo(!_MSG!

set "_MSG=!MSG_BAT_SELGPU_DX_RUN_WARN:{out}=%Output%!"
echo(!_MSG!
set "ApplySelect="
ver >nul
set /p "ApplySelect=> "
if /i "!ApplySelect:~0,1!"=="Y" (
    call "!Output!" <nul
    if errorlevel 1 (
        echo(!MSG_BAT_SELGPU_APPLY_FAIL!
    ) else (
        echo(!MSG_BAT_SELGPU_APPLY_OK!
    )
)
goto :Begin

:Function3
(for /f "usebackq skip=2" %%i in (`reg query !GLOn12Location! /v SupportedUsers`) do (
    echo(!MSG_BAT_SELGPU_GL_ON12_WARN!
)) 2>nul

set /a DA.max=1
set "DA.reg[0]="
set "DA.desc[0]="
set "DA.path[0]="
set "DA.path32[0]="
(for /f "usebackq" %%i in (`reg query !DisplayAdaptersClass! /f "00" /k`) do (
    (for /f "usebackq tokens=3" %%j in (`reg query "%%i" /v OpenGLDriverName`) do (
        set "DA.path[!DA.max!]=%%j"
    ))
    (for /f "usebackq tokens=3" %%j in (`reg query "%%i" /v OpenGLDriverNameWow`) do (
        set "DA.path32[!DA.max!]=%%j"
    ))
    if not defined DA.path[!DA.max!] (
        (for /f "usebackq tokens=3" %%j in (`reg query "%%i" /v _OpenGLDriverName`) do (
            set "DA.path[!DA.max!]=%%j"
        ))
        (for /f "usebackq tokens=3" %%j in (`reg query "%%i" /v _OpenGLDriverNameWow`) do (
            set "DA.path32[!DA.max!]=%%j"
        ))
    )
    if defined DA.path[!DA.max!] (
        set "DA.reg[!DA.max!]=%%i"
        (for /f "usebackq skip=2 delims=" %%j in (`reg query "%%i" /v DriverDesc`) do (
            set "t=%%j"
            set "t=!t:REG_SZ    =,!"
            (for /f "usebackq tokens=2 delims=," %%k in ('!t!') do (
                set "DA.desc[!DA.max!]=%%k"
            ))
        ))
        set /a DA.max=!DA.max!+1
    )
)) 2>nul
set /a DA.max=!DA.max!-1

if !DA.max! LEQ 0 (
    echo(!MSG_BAT_SELGPU_GL_NONE!
    goto :Begin
)

echo(!MSG_BAT_SELGPU_GL_FOUND!
for /l %%i in (1,1,!DA.max!) do (
    echo %%i. !DA.desc[%%i]!	!DA.reg[%%i]!	!DA.path[%%i]!	!DA.path32[%%i]!
    echo.
)
set "_MSG=!MSG_BAT_SELGPU_DX_PROMPT:{max}=%DA.max%!"
echo(!_MSG!
set "GLSelect="
ver >nul
set /p "GLSelect=> "
if errorlevel 1 goto :End
if not defined GLSelect goto :Function3
set "GLSelect=!GLSelect:~0,1!"
if "!GLSelect!"=="0" goto :Begin
set /a _GL_NUM=0 + !GLSelect! 2>nul
if !_GL_NUM! LEQ 0 goto :Function3
if !_GL_NUM! GTR !DA.max! goto :Function3

for %%x in (!_GL_NUM!) do (
    set "SEL_DESC=!DA.desc[%%x]!"
    set "SEL_PATH=!DA.path[%%x]!"
    set "SEL_PATH32=!DA.path32[%%x]!"
)
set "SEL_LTR=!SEL_DESC:~0,1!"
if "!SEL_LTR!"==" " set "SEL_LTR=G"
if not defined SEL_LTR set "SEL_LTR=G"
set "Output=select_GL_!SEL_LTR!.bat"

(
    echo @ECHO off
    echo REM Generated by select_default_GPU to use OpenGL ICD of !SEL_DESC!
    echo REG ADD "!GLCompatibleLocation!" /f /reg:64 ^|^| ^(ECHO Failed, must run "%%~dp0!Output!" as admin. ^&^& Pause ^&^& EXIT /b -1^)
    echo ^(REG ADD "!GLCompatibleLocation!" /f /reg:32
    echo REG ADD "!GLCompatibleLocation!" /f /reg:64 /v DLL /d "!SEL_PATH!"
    echo REG ADD "!GLCompatibleLocation!" /f /reg:32 /v DLL /d "!SEL_PATH32!"
    echo REG ADD "!GLCompatibleLocation!" /f /reg:64 /v DriverVersion /t REG_DWORD /d 1
    echo REG ADD "!GLCompatibleLocation!" /f /reg:32 /v DriverVersion /t REG_DWORD /d 1
    echo REG ADD "!GLCompatibleLocation!" /f /reg:64 /v Version /t REG_DWORD /d 2
    echo REG ADD "!GLCompatibleLocation!" /f /reg:32 /v Version /t REG_DWORD /d 2
    echo REG ADD "!GLCompatibleLocation!" /f /reg:64 /v Flags /t REG_DWORD /d 3
    echo REG ADD "!GLCompatibleLocation!" /f /reg:32 /v Flags /t REG_DWORD /d 3
    for /l %%i in (1,1,!DA.max!) do (
        echo REG ADD "!DA.reg[%%i]!" /f /v _OpenGLDriverName /d "!DA.path[%%i]!"
        echo REG ADD "!DA.reg[%%i]!" /f /v _OpenGLDriverNameWow /d "!DA.path32[%%i]!"
        echo REG DELETE "!DA.reg[%%i]!" /f /v OpenGLDriverName
        echo REG DELETE "!DA.reg[%%i]!" /f /v OpenGLDriverNameWow
    )
    echo ^) 2^>NUL
) > "!Output!"

set "_OUT_FULL=%CD%\!Output!"
set "_MSG=!MSG_BAT_SELGPU_DX_GENERATED:{path}=%_OUT_FULL%!"
echo(!_MSG!
echo(!MSG_BAT_SELGPU_GL_REBOOT!

set "_MSG=!MSG_BAT_SELGPU_GL_RUN_WARN:{out}=%Output%!"
echo(!_MSG!
set "ApplySelect="
ver >nul
set /p "ApplySelect=> "
if /i "!ApplySelect:~0,1!"=="Y" (
    call "!Output!" <nul
    if errorlevel 1 (
        echo(!MSG_BAT_SELGPU_APPLY_FAIL!
    ) else (
        echo(!MSG_BAT_SELGPU_APPLY_OK!
    )
)
goto :Begin

:End
endlocal
exit /b 0

:ResolveSelLangSilent
call :ResolveSelLangCode
call :load_lang "!SEL_LANG!"
exit /b 0

:ChooseSelLangInteractive
call :ResolveSelLangCode
call :load_lang "!SEL_LANG!"
echo ================================================================
echo(!MSG_BAT_COMMON_LANG_CHOOSE_HDR!
echo(!MSG_BAT_COMMON_LANG_OPT_1!
echo(!MSG_BAT_COMMON_LANG_OPT_2!
echo(!MSG_BAT_COMMON_LANG_OPT_3!
echo ================================================================
set "_LP=!MSG_BAT_COMMON_LANG_PROMPT:{cur}=%SEL_LANG%!"
echo(!_LP!
set "LANG_PICK="
ver >nul
set /p "LANG_PICK=> "
ver >nul
set "CHOSEN_LANG="
if "!LANG_PICK!"=="1" set "CHOSEN_LANG=vi"
if "!LANG_PICK!"=="2" set "CHOSEN_LANG=en"
if "!LANG_PICK!"=="3" set "CHOSEN_LANG=zh"
if defined CHOSEN_LANG (
    set "SEL_LANG=!CHOSEN_LANG!"
    powershell -NoProfile -InputFormat None -Command "$base=if($env:LOCALAPPDATA){$env:LOCALAPPDATA}else{[IO.Path]::GetTempPath()}; $dir=Join-Path $base '40HXUnlock'; New-Item -ItemType Directory -Force -Path $dir | Out-Null; $dest=Join-Path $dir 'lang.txt'; $tmp=Join-Path $dir ('.lang.'+[guid]::NewGuid().ToString('N')+'.tmp'); [IO.File]::WriteAllText($tmp,($env:SEL_LANG+[char]10),[Text.UTF8Encoding]::new($false)); Move-Item -LiteralPath $tmp -Destination $dest -Force" <nul >nul 2>&1
    call :load_lang "!CHOSEN_LANG!"
)
ver >nul
exit /b 0

:ResolveSelLangCode
set "SEL_LANG="
for /f "usebackq delims=" %%L in (`powershell -NoProfile -InputFormat None -Command "$norm={param($v) if([string]::IsNullOrWhiteSpace($v)){return $null}; $c=$v.Trim().TrimStart([char]0xFEFF).ToLowerInvariant(); if($c -match '[\r\n]'){return $null}; if($c -eq 'en' -or $c -eq 'english' -or $c.StartsWith('en-') -or $c.StartsWith('en_')){return 'en'}; if($c -eq 'zh' -or $c -in @('cn','chs','cht','chinese') -or $c.StartsWith('zh-') -or $c.StartsWith('zh_') -or $c.Contains('china')){return 'zh'}; if($c -eq 'vi' -or $c -eq 'vn' -or $c -eq 'vietnamese' -or $c.StartsWith('vi-') -or $c.StartsWith('vi_')){return 'vi'}; return $null }; $r=& $norm $env:EXPLICIT_LANG; if(-not $r){$r=& $norm $env:AIO_LANG}; if(-not $r){$r=& $norm $env:CMP_UI_LANG}; if(-not $r -and $env:LOCALAPPDATA){$p=Join-Path $env:LOCALAPPDATA '40HXUnlock\lang.txt'; if(Test-Path -LiteralPath $p -PathType Leaf){$raw=[IO.File]::ReadAllText($p,[Text.UTF8Encoding]::new($false)).TrimStart([char]0xFEFF).TrimEnd([char]13,[char]10,' ',[char]9).TrimStart(' ',[char]9); $r=& $norm $raw}}; if(-not $r){$adm=($env:MOCK_ELEVATED_FLAG -eq '1'); if(-not $adm){try{$adm=([Security.Principal.WindowsPrincipal][Security.Principal.WindowsIdentity]::GetCurrent()).IsInRole([Security.Principal.WindowsBuiltInRole]::Administrator)}catch{}}; if($adm){$pd=if($env:ProgramData){$env:ProgramData}else{'C:\ProgramData'}; $p=Join-Path $pd '40HXUnlock\lang.txt'; if(Test-Path -LiteralPath $p -PathType Leaf){$raw=[IO.File]::ReadAllText($p,[Text.UTF8Encoding]::new($false)).TrimStart([char]0xFEFF).TrimEnd([char]13,[char]10,' ',[char]9).TrimStart(' ',[char]9); $r=& $norm $raw}}}; if(-not $r){try{$r=& $norm ([Globalization.CultureInfo]::CurrentUICulture.TwoLetterISOLanguageName)}catch{}}; if(-not $r){$r='vi'}; Write-Output $r"`) do set "SEL_LANG=%%L"
if not defined SEL_LANG set "SEL_LANG=vi"
exit /b 0

:: I18N_MODE: enable
:: I18N_KEYS: bat.common.lang_choose_hdr, bat.common.lang_opt_1, bat.common.lang_opt_2, bat.common.lang_opt_3, bat.common.lang_prompt, bat.selgpu.banner_1, bat.selgpu.banner_2, bat.selgpu.menu_1, bat.selgpu.menu_2, bat.selgpu.menu_3, bat.selgpu.menu_0, bat.selgpu.menu_prompt, bat.selgpu.dx_found, bat.selgpu.dx_none, bat.selgpu.dx_prompt, bat.selgpu.dx_generated, bat.selgpu.dx_run_warn, bat.selgpu.gl_on12_warn, bat.selgpu.gl_found, bat.selgpu.gl_none, bat.selgpu.gl_reboot, bat.selgpu.gl_run_warn, bat.selgpu.apply_ok, bat.selgpu.apply_fail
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
set "MSG_BAT_SELGPU_BANNER_1=  [select_default_GPU] Chon GPU mac dinh cho DirectX / OpenGL (AGPL-3.0)"
set "MSG_BAT_SELGPU_BANNER_2=  Ma nguon mo AGPL-3.0 (khong bao hanh). Chi tiet giay phep: xem tep LICENSE."
set "MSG_BAT_SELGPU_MENU_1= [1] Mo Cai dat Do hoa Windows de chon GPU thu cong"
set "MSG_BAT_SELGPU_MENU_2= [2] Chon GPU hieu nang cao mac dinh cho DirectX (tao file .bat)"
set "MSG_BAT_SELGPU_MENU_3= [3] Chon ICD cho OpenGL (tao file .bat, can quyen Admin)"
set "MSG_BAT_SELGPU_MENU_0= [0] Thoat"
set "MSG_BAT_SELGPU_MENU_PROMPT=Chon chuc nang [1-3, 0]: "
set "MSG_BAT_SELGPU_DX_FOUND=Tim thay cac GPU DirectX sau:"
set "MSG_BAT_SELGPU_DX_NONE=[^!] Khong tim thay card man hinh nao trong Registry."
set "MSG_BAT_SELGPU_DX_PROMPT=Nhap 1~{max} de chon, 0 de huy: "
set "MSG_BAT_SELGPU_DX_GENERATED=Da tao tep batch: {path}"
set "MSG_BAT_SELGPU_DX_RUN_WARN=[^!] CANH BAO REGISTRY: Chay {out} se sua UserGpuPreferences trong HKCU. Chay ngay? [Y/N]: "
set "MSG_BAT_SELGPU_GL_ON12_WARN=Canh bao: May dang cai OpenCL and OpenGL Compatibility Pack (GLOn12). Can go bo de tuy chon OpenGL hoat dong."
set "MSG_BAT_SELGPU_GL_FOUND=Tim thay cac OpenGL ICD sau:"
set "MSG_BAT_SELGPU_GL_NONE=[^!] Khong tim thay OpenGL ICD nao trong Registry."
set "MSG_BAT_SELGPU_GL_REBOOT=Lan dau su dung can khoi dong lai may de he thong ap dung ICD OpenGL."
set "MSG_BAT_SELGPU_GL_RUN_WARN=[^!] CANH BAO BAO MAT/REGISTRY: Chay {out} se ghi khoa MSOGL va Driver Class OpenGL trong HKLM (can quyen Admin). Chay ngay? [Y/N]: "
set "MSG_BAT_SELGPU_APPLY_OK=[V] Thuc thi thanh cong."
set "MSG_BAT_SELGPU_APPLY_FAIL=[X] Thuc thi that bai. Hay kiem tra quyen Admin hoac chay lai tep vua tao."
exit /b 0
:_i18n_load_en
set "MSG_BAT_COMMON_LANG_CHOOSE_HDR=  Chon ngon ngu / Select language / 选择语言"
set "MSG_BAT_COMMON_LANG_OPT_1=  [1] Tieng Viet (Vietnamese)"
set "MSG_BAT_COMMON_LANG_OPT_2=  [2] English"
set "MSG_BAT_COMMON_LANG_OPT_3=  [3] 简体中文 (Simplified Chinese)"
set "MSG_BAT_COMMON_LANG_PROMPT=Press [1/2/3] or Enter to keep ({cur}) / Enter={cur} / 按 Enter 保留 ({cur}): "
set "MSG_BAT_SELGPU_BANNER_1=  [select_default_GPU] Select Default GPU for DirectX / OpenGL (AGPL-3.0)"
set "MSG_BAT_SELGPU_BANNER_2=  AGPL-3.0 open source (no warranty). License details: see LICENSE file."
set "MSG_BAT_SELGPU_MENU_1= [1] Open system graphics settings to specify GPU"
set "MSG_BAT_SELGPU_MENU_2= [2] Select default high-perf GPU for DirectX (generate .bat)"
set "MSG_BAT_SELGPU_MENU_3= [3] Select the ICD loaded by OpenGL (generate .bat, Admin needed)"
set "MSG_BAT_SELGPU_MENU_0= [0] Exit"
set "MSG_BAT_SELGPU_MENU_PROMPT=Choose a function [1-3, 0]: "
set "MSG_BAT_SELGPU_DX_FOUND=Found the following GPUs:"
set "MSG_BAT_SELGPU_DX_NONE=[^!] No display adapters found in Registry."
set "MSG_BAT_SELGPU_DX_PROMPT=Input 1~{max} to choose, 0 to cancel: "
set "MSG_BAT_SELGPU_DX_GENERATED=Batch file generated: {path}"
set "MSG_BAT_SELGPU_DX_RUN_WARN=[^!] REGISTRY WARNING: Running {out} edits HKCU DirectX UserGpuPreferences. Run now? [Y/N] [Ban goc VI: Sua UserGpuPreferences trong HKCU]: "
set "MSG_BAT_SELGPU_GL_ON12_WARN=Warning: OpenCL and OpenGL Compatibility Pack is installed. It must be removed for this tweak to take effect."
set "MSG_BAT_SELGPU_GL_FOUND=Found the following OpenGL ICDs:"
set "MSG_BAT_SELGPU_GL_NONE=[^!] No OpenGL ICD found in Registry."
set "MSG_BAT_SELGPU_GL_REBOOT=Reboot is required at first use for OpenGL ICD changes to take effect."
set "MSG_BAT_SELGPU_GL_RUN_WARN=[^!] SECURITY/REGISTRY WARNING: Running {out} modifies HKLM MSOGL and OpenGLDriverName keys (Admin needed). Run now? [Y/N] [Ban goc VI: Ghi khoa MSOGL va OpenGL trong HKLM]: "
set "MSG_BAT_SELGPU_APPLY_OK=[V] Success."
set "MSG_BAT_SELGPU_APPLY_FAIL=[X] Failed. Check Administrator privileges and re-run the generated batch file."
exit /b 0
:_i18n_load_zh
set "MSG_BAT_COMMON_LANG_CHOOSE_HDR=  Chon ngon ngu / Select language / 选择语言"
set "MSG_BAT_COMMON_LANG_OPT_1=  [1] Tieng Viet (Vietnamese)"
set "MSG_BAT_COMMON_LANG_OPT_2=  [2] English"
set "MSG_BAT_COMMON_LANG_OPT_3=  [3] 简体中文 (Simplified Chinese)"
set "MSG_BAT_COMMON_LANG_PROMPT=按 [1/2/3] 或 Enter 保留 ({cur}) / Enter={cur}: "
set "MSG_BAT_SELGPU_BANNER_1=  [select_default_GPU] 选择 DirectX / OpenGL 默认 GPU (AGPL-3.0)"
set "MSG_BAT_SELGPU_BANNER_2=  AGPL-3.0 开源软件（无担保）。许可详情请见 LICENSE 文件。"
set "MSG_BAT_SELGPU_MENU_1= [1] 打开系统显示设置以指定显卡"
set "MSG_BAT_SELGPU_MENU_2= [2] 选择 DirectX 默认高性能 GPU（生成 .bat 脚本）"
set "MSG_BAT_SELGPU_MENU_3= [3] 选择 OpenGL 加载的 ICD（生成 .bat，需管理员权限）"
set "MSG_BAT_SELGPU_MENU_0= [0] 退出"
set "MSG_BAT_SELGPU_MENU_PROMPT=功能选择 [1-3, 0]: "
set "MSG_BAT_SELGPU_DX_FOUND=找到了以下 GPU："
set "MSG_BAT_SELGPU_DX_NONE=[^!] 未在注册表中找到显示适配器。"
set "MSG_BAT_SELGPU_DX_PROMPT=输入 1~{max} 选择，输入 0 取消: "
set "MSG_BAT_SELGPU_DX_GENERATED=已生成批处理文件：{path}"
set "MSG_BAT_SELGPU_DX_RUN_WARN=[^!] 注册表警告：运行 {out} 将修改 HKCU DirectX UserGpuPreferences。是否立即运行？[Y/N] [Ban goc VI: Sua UserGpuPreferences trong HKCU]: "
set "MSG_BAT_SELGPU_GL_ON12_WARN=警告：检测到系统中安装了 OpenCL 与 OpenGL 兼容包 (GLOn12)，需卸载后才能生效。"
set "MSG_BAT_SELGPU_GL_FOUND=找到了以下 OpenGL ICD："
set "MSG_BAT_SELGPU_GL_NONE=[^!] 未在注册表中找到 OpenGL ICD。"
set "MSG_BAT_SELGPU_GL_REBOOT=如果是首次使用，需重启电脑后才能生效。"
set "MSG_BAT_SELGPU_GL_RUN_WARN=[^!] 安全/注册表警告：运行 {out} 将修改 HKLM MSOGL 与 OpenGL 注册表项（需管理员权限）。是否立即运行？[Y/N] [Ban goc VI: Ghi khoa MSOGL va OpenGL trong HKLM]: "
set "MSG_BAT_SELGPU_APPLY_OK=[V] 修改成功。"
set "MSG_BAT_SELGPU_APPLY_FAIL=[X] 执行失败，请检查管理员权限后重试。"
exit /b 0
:: === END_LOAD_LANG ===
