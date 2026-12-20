@echo off
chcp 65001 <nul >nul 2>&1
title 40HX Unlock - Bootable USB EFI Tool v3.0.0
setlocal EnableDelayedExpansion

rem ============================================================
rem  CMP 40HX Windows Unlock - Manual Bootable USB EFI Tool v3.0.0
rem ============================================================

set "DO_RESTORE=0"
set "IS_SILENT=0"
set "IS_ELEVATED=0"
set "HAS_ANY_ARGS=0"
set "EXPLICIT_LANG="
set "CLI_DRV="
set "_NEXT_LANG=0"
for %%a in (%*) do call :ParseUsbArg "%%~a"
goto :after_usb_args

:ParseUsbArg
set "_ARG=%~1"
set "HAS_ANY_ARGS=1"
if "!_NEXT_LANG!"=="1" (
    set "EXPLICIT_LANG=%~1"
    set "_NEXT_LANG=0"
    exit /b 0
)
if /i "%~1"=="/restore" (set "DO_RESTORE=1" & exit /b 0)
if /i "%~1"=="restore" (set "DO_RESTORE=1" & exit /b 0)
if /i "%~1"=="/r" (set "DO_RESTORE=1" & exit /b 0)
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
if not defined CLI_DRV set "CLI_DRV=%~1"
exit /b 0

:after_usb_args
set "WANT_LANG_PROMPT=0"
if "!HAS_ANY_ARGS!"=="0" if "!IS_SILENT!"=="0" set "WANT_LANG_PROMPT=1"
if "!CMP_FORCE_INTERACTIVE!"=="1" if "!IS_ELEVATED!"=="0" if "!IS_SILENT!"=="0" set "WANT_LANG_PROMPT=1"
if "!WANT_LANG_PROMPT!"=="1" (
    call :ChooseUsbLangInteractive
) else (
    call :ResolveUsbLangSilent
)
set "CMP_UI_LANG=!CMP_LANG!"

rem ---- 0. Locate unlock EFI file ----
set "SRC=%~dp0files\40HXUNLK.EFI"
if not exist "!SRC!" set "SRC=%~dp0gen2\40HXUNLK.EFI"
if not exist "!SRC!" set "SRC=%~dp040HXUNLK.EFI"

if "!DO_RESTORE!"=="1" goto RESTORE

echo ============================================================
echo(!MSG_BAT_USB_BANNER_1!
echo(!MSG_BAT_USB_BANNER_2!
echo(!MSG_BAT_USB_BANNER_3!
echo ============================================================
echo.

rem ---- 1. Check unlock EFI file ----
if not exist "!SRC!" (
    echo(!MSG_BAT_USB_ERR_NO_EFI!
    echo(!MSG_BAT_USB_ERR_SAME_DIR!
    echo.
    if not "!IS_SILENT!"=="1" pause
    exit /b 1
)
set "SRC_SIZE=0"
for %%F in ("!SRC!") do set "SRC_SIZE=%%~zF"
if !SRC_SIZE! LSS 65536 (
    set "_MSG=!MSG_BAT_USB_ERR_SIZE:{size}=%SRC_SIZE%!"
    echo(!_MSG!
    echo.
    if not "!IS_SILENT!"=="1" pause
    exit /b 1
)
set "_MSG=!MSG_BAT_USB_EFI_PATH:{src}=%SRC%!"
set "_MSG=!_MSG:{size}=%SRC_SIZE%!"
echo(!_MSG!
echo.

rem ---- 2. Auto-scan removable USB volumes ----
set "TMPL=%TEMP%\40hx_usb_list_%RANDOM%.tmp"
if exist "!TMPL!" del /f /q "!TMPL!" >nul 2>&1
powershell -NoProfile -InputFormat None -Command "Get-Volume | Where-Object { $_.DriveType -eq 'Removable' -and $_.DriveLetter -and $_.FileSystem } | ForEach-Object { Write-Output ($_.DriveLetter.ToString() + ';' + $_.FileSystem + ';' + $_.DriveType + ';' + [string][math]::Round($_.SizeRemaining/1GB,1)) }" <nul > "!TMPL!" 2>nul

set "CNT=0"
set "PICK="
set "PICK_FS="
set "PICK_FREE="
if exist "!TMPL!" (
    for /f "usebackq tokens=1-4 delims=;" %%a in ("!TMPL!") do (
        set /a CNT+=1
        set "_MSG=!MSG_BAT_USB_DRV_ITEM:{idx}=!CNT!!"
        set "_MSG=!_MSG:{ltr}=%%a!"
        set "_MSG=!_MSG:{fs}=%%b!"
        set "_MSG=!_MSG:{free}=%%d!"
        echo(!_MSG!
        if "!CNT!"=="1" (
            set "PICK=%%a"
            set "PICK_FS=%%b"
            set "PICK_FREE=%%d"
        )
    )
    del /f /q "!TMPL!" >nul 2>&1
)

echo.
if "!CNT!"=="0" (
    echo(!MSG_BAT_USB_NO_USB_1!
    echo(!MSG_BAT_USB_NO_USB_2!
    echo(!MSG_BAT_USB_NO_USB_3!
    echo.
) else (
    set "_MSG=!MSG_BAT_USB_USB_FOUND:{cnt}=%CNT%!"
    echo(!_MSG!
    echo.
)

rem ---- 3. Determine drive letter ----
set "DRV=!CLI_DRV!"
if defined PICK if not defined DRV set "DRV=!PICK!"
if not defined DRV (
    echo(!MSG_BAT_USB_PROMPT_DRV!
    ver >nul
    set /p "DRV=> "
) else (
    if defined CLI_DRV (
        rem Provided via command line
    ) else (
        if defined PICK (
            set "_MSG=!MSG_BAT_USB_PROMPT_DRV_DEF:{pick}=%PICK%!"
            echo(!_MSG!
            ver >nul
            set /p "DRV=> "
        ) else (
            echo(!MSG_BAT_USB_PROMPT_DRV!
            ver >nul
            set /p "DRV=> "
        )
    )
)
if not defined DRV (
    echo.
    echo(!MSG_BAT_USB_ERR_NO_DRV!
    if not "!IS_SILENT!"=="1" pause
    exit /b 1
)
set "DRV=!DRV::=!"
set "DRV=!DRV:\=!"
set "DRV=!DRV:/=!"
set "DRV=!DRV:.=!"
set "DRV=!DRV: =!"
set "DRV=!DRV:"=!"
if not defined DRV (
    echo.
    echo(!MSG_BAT_USB_ERR_NO_DRV!
    if not "!IS_SILENT!"=="1" pause
    exit /b 1
)
set "DRV=!DRV:~0,1!"
for %%L in (A B C D E F G H I J K L M N O P Q R S T U V W X Y Z) do if /i "!DRV!"=="%%L" set "DRV=%%L"
set "USR=!DRV!:"

if /i "!DRV!"=="C" (
    echo.
    echo(!MSG_BAT_USB_ERR_BLOCK_C!
    if not "!IS_SILENT!"=="1" pause
    exit /b 1
)
if /i "!USR!"=="%SystemDrive%" (
    echo.
    set "_MSG=!MSG_BAT_USB_ERR_BLOCK_SYS:{usr}=%USR%!"
    echo(!_MSG!
    if not "!IS_SILENT!"=="1" pause
    exit /b 1
)
if not exist "!USR!\" (
    echo.
    set "_MSG=!MSG_BAT_USB_ERR_NOT_EXIST:{usr}=%USR%!"
    echo(!_MSG!
    if not "!IS_SILENT!"=="1" pause
    exit /b 1
)

rem ---- 4. Check filesystem and drive type ----
set "TMPF=%TEMP%\40hx_usb_vol_%RANDOM%.tmp"
set "VINFO="
powershell -NoProfile -InputFormat None -Command "$v=Get-Volume -DriveLetter '%DRV%' -ErrorAction SilentlyContinue; if($v){ Write-Output ($v.FileSystem + ';' + $v.DriveType) }" <nul > "!TMPF!" 2>nul
if exist "!TMPF!" (
    ver >nul
    set /p VINFO=<"!TMPF!"
)
del /f /q "!TMPF!" >nul 2>&1
set "V_FS=UNKNOWN"
set "V_TYPE=UNKNOWN"
if defined VINFO for /f "tokens=1,2 delims=;" %%a in ("!VINFO!") do (
    set "V_FS=%%a"
    set "V_TYPE=%%b"
)
if not defined V_FS set "V_FS=UNKNOWN"
if not defined V_TYPE set "V_TYPE=UNKNOWN"

echo.
set "_MSG=!MSG_BAT_USB_TARGET_INFO:{usr}=%USR%!"
set "_MSG=!_MSG:{fs}=%V_FS%!"
set "_MSG=!_MSG:{type}=%V_TYPE%!"
echo(!_MSG!
echo.

set "WARN=0"
if /i not "!V_FS!"=="FAT32" (
    set "WARN=1"
    set "_MSG=!MSG_BAT_USB_WARN_NOT_FAT32:{fs}=%V_FS%!"
    echo(!_MSG!
)
if /i not "!V_TYPE!"=="Removable" (
    set "WARN=1"
    set "_MSG=!MSG_BAT_USB_WARN_NOT_REM:{type}=%V_TYPE%!"
    echo(!_MSG!
)
if /i "!V_TYPE!"=="CD-ROM" (
    set "WARN=1"
    echo(!MSG_BAT_USB_WARN_CDROM!
)

if "!WARN!"=="1" (
    echo.
    set "_MSG=!MSG_BAT_USB_CONFIRM_WARN:{usr}=%USR%!"
    echo(!_MSG!
) else (
    set "_MSG=!MSG_BAT_USB_CONFIRM_OK:{usr}=%USR%!"
    echo(!_MSG!
)
set "GO="
ver >nul
set /p "GO=> "
if /i not "!GO!"=="Y" (
    echo(!MSG_BAT_USB_CANCELLED!
    echo.
    if not "!IS_SILENT!"=="1" pause
    exit /b 0
)

rem ---- 5. Write files ----
echo.
mkdir "!USR!\EFI" >nul 2>&1
mkdir "!USR!\EFI\40HX" >nul 2>&1
mkdir "!USR!\EFI\Boot" >nul 2>&1
if not exist "!USR!\EFI\Boot\" (
    set "_MSG=!MSG_BAT_USB_ERR_MKDIR_1:{usr}=%USR%!"
    echo(!_MSG!
    echo(!MSG_BAT_USB_ERR_MKDIR_2!
    echo.
    if not "!IS_SILENT!"=="1" pause
    exit /b 1
)

set "BAK=!USR!\EFI\Boot\bootx64.efi.40hx.bak"
if exist "!USR!\EFI\Boot\bootx64.efi" (
    fc /b "!SRC!" "!USR!\EFI\Boot\bootx64.efi" <nul >nul 2>&1
    if errorlevel 1 (
        if not exist "!BAK!" (
            copy /y "!USR!\EFI\Boot\bootx64.efi" "!BAK!" >nul
            echo(!MSG_BAT_USB_BAK_CREATED!
        ) else (
            echo(!MSG_BAT_USB_BAK_EXISTS!
        )
    ) else (
        echo(!MSG_BAT_USB_BAK_SAME!
    )
)

copy /y "!SRC!" "!USR!\EFI\40HX\40HXUNLK.EFI" >nul
if errorlevel 1 goto COPYFAIL
copy /y "!SRC!" "!USR!\EFI\Boot\bootx64.efi" >nul
if errorlevel 1 goto COPYFAIL

rem ---- 6. Verify after write ----
set "FAIL=0"
echo.
echo(!MSG_BAT_USB_CHK_1!
fc /b "!SRC!" "!USR!\EFI\40HX\40HXUNLK.EFI" <nul >nul 2>&1
if not errorlevel 1 (
    echo(!MSG_BAT_USB_CHK_OK!
) else (
    echo(!MSG_BAT_USB_CHK_FAIL!
    set "FAIL=1"
)
echo(!MSG_BAT_USB_CHK_2!
fc /b "!SRC!" "!USR!\EFI\Boot\bootx64.efi" <nul >nul 2>&1
if not errorlevel 1 (
    echo(!MSG_BAT_USB_CHK_OK!
) else (
    echo(!MSG_BAT_USB_CHK_FAIL!
    set "FAIL=1"
)

if "!FAIL!"=="1" (
    echo.
    echo(!MSG_BAT_USB_VERIFY_FAIL_1!
    echo(!MSG_BAT_USB_VERIFY_FAIL_2!
    echo.
    if not "!IS_SILENT!"=="1" pause
    exit /b 1
)

echo.
echo ============================================================
echo(!MSG_BAT_USB_OK_HDR!
echo(!MSG_BAT_USB_OK_1!
echo(!MSG_BAT_USB_OK_2!
echo(!MSG_BAT_USB_OK_3!
echo(!MSG_BAT_USB_OK_4!
echo.
echo(!MSG_BAT_USB_OK_SB!
echo.
echo(!MSG_BAT_USB_OK_REST!
echo ============================================================
echo.
if not "!IS_SILENT!"=="1" pause
exit /b 0

:COPYFAIL
echo.
set "_MSG=!MSG_BAT_USB_COPY_FAIL:{usr}=%USR%!"
echo(!_MSG!
echo.
if not "!IS_SILENT!"=="1" pause
exit /b 1

:RESTORE
echo ============================================================
echo(!MSG_BAT_USB_REST_HDR_1!
echo(!MSG_BAT_USB_REST_HDR_2!
echo ============================================================
echo.

set "DRV=!CLI_DRV!"
if not defined DRV (
    echo(!MSG_BAT_USB_PROMPT_DRV!
    ver >nul
    set /p "DRV=> "
)
if not defined DRV (
    echo(!MSG_BAT_USB_ERR_NO_DRV!
    if not "!IS_SILENT!"=="1" pause
    exit /b 1
)
set "DRV=!DRV::=!"
set "DRV=!DRV:\=!"
set "DRV=!DRV:/=!"
set "DRV=!DRV: =!"
set "DRV=!DRV:"=!"
if not defined DRV (
    echo(!MSG_BAT_USB_ERR_NO_DRV!
    if not "!IS_SILENT!"=="1" pause
    exit /b 1
)
set "DRV=!DRV:~0,1!"
for %%L in (A B C D E F G H I J K L M N O P Q R S T U V W X Y Z) do if /i "!DRV!"=="%%L" set "DRV=%%L"
set "USR=!DRV!:"

if /i "!DRV!"=="C" (
    echo(!MSG_BAT_USB_ERR_BLOCK_C!
    if not "!IS_SILENT!"=="1" pause
    exit /b 1
)
if /i "!USR!"=="%SystemDrive%" (
    set "_MSG=!MSG_BAT_USB_ERR_BLOCK_SYS:{usr}=%USR%!"
    echo(!_MSG!
    if not "!IS_SILENT!"=="1" pause
    exit /b 1
)
if not exist "!USR!\" (
    set "_MSG=!MSG_BAT_USB_ERR_NOT_EXIST:{usr}=%USR%!"
    echo(!_MSG!
    if not "!IS_SILENT!"=="1" pause
    exit /b 1
)

set "BAK=!USR!\EFI\Boot\bootx64.efi.40hx.bak"
if exist "!BAK!" (
    copy /y "!BAK!" "!USR!\EFI\Boot\bootx64.efi" >nul
    if errorlevel 1 (
        set "_MSG=!MSG_BAT_USB_REST_FAIL:{bak}=%BAK%!"
        echo(!_MSG!
    ) else (
        del /f /q "!BAK!" >nul 2>&1
        echo(!MSG_BAT_USB_REST_OK_BAK!
    )
) else (
    if exist "!USR!\EFI\Boot\bootx64.efi" (
        if exist "!SRC!" (
            fc /b "!SRC!" "!USR!\EFI\Boot\bootx64.efi" <nul >nul 2>&1
            if errorlevel 1 (
                echo(!MSG_BAT_USB_REST_KEEP!
            ) else (
                del /f /q "!USR!\EFI\Boot\bootx64.efi" >nul 2>&1
                echo(!MSG_BAT_USB_REST_DEL_BOOT!
            )
        ) else (
            echo(!MSG_BAT_USB_REST_NO_SRC!
        )
    ) else (
        echo(!MSG_BAT_USB_REST_NO_BOOT!
    )
)

if exist "!USR!\EFI\40HX\40HXUNLK.EFI" (
    del /f /q "!USR!\EFI\40HX\40HXUNLK.EFI" >nul 2>&1
    echo(!MSG_BAT_USB_REST_DEL_UNLK!
)
rmdir "!USR!\EFI\40HX" >nul 2>&1
rmdir "!USR!\EFI\Boot" >nul 2>&1
rmdir "!USR!\EFI" >nul 2>&1

echo.
echo(!MSG_BAT_USB_REST_DONE!
echo.
if not "!IS_SILENT!"=="1" pause
exit /b 0

:ResolveUsbLangSilent
call :ResolveUsbLangCode
call :load_lang "!USB_LANG!"
exit /b 0

:ChooseUsbLangInteractive
call :ResolveUsbLangCode
call :load_lang "!USB_LANG!"
echo ================================================================
echo(!MSG_BAT_COMMON_LANG_CHOOSE_HDR!
echo(!MSG_BAT_COMMON_LANG_OPT_1!
echo(!MSG_BAT_COMMON_LANG_OPT_2!
echo(!MSG_BAT_COMMON_LANG_OPT_3!
echo ================================================================
set "_LP=!MSG_BAT_COMMON_LANG_PROMPT:{cur}=%USB_LANG%!"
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
    set "USB_LANG=!CHOSEN_LANG!"
    powershell -NoProfile -InputFormat None -Command "$base=if($env:LOCALAPPDATA){$env:LOCALAPPDATA}else{[IO.Path]::GetTempPath()}; $dir=Join-Path $base '40HXUnlock'; New-Item -ItemType Directory -Force -Path $dir | Out-Null; $dest=Join-Path $dir 'lang.txt'; $tmp=Join-Path $dir ('.lang.'+[guid]::NewGuid().ToString('N')+'.tmp'); [IO.File]::WriteAllText($tmp,($env:USB_LANG+[char]10),[Text.UTF8Encoding]::new($false)); Move-Item -LiteralPath $tmp -Destination $dest -Force" <nul >nul 2>&1
    call :load_lang "!CHOSEN_LANG!"
)
ver >nul
exit /b 0

:ResolveUsbLangCode
set "USB_LANG="
for /f "usebackq delims=" %%L in (`powershell -NoProfile -InputFormat None -Command "$norm={param($v) if([string]::IsNullOrWhiteSpace($v)){return $null}; $c=$v.Trim().TrimStart([char]0xFEFF).ToLowerInvariant(); if($c -match '[\r\n]'){return $null}; if($c -eq 'en' -or $c -eq 'english' -or $c.StartsWith('en-') -or $c.StartsWith('en_')){return 'en'}; if($c -eq 'zh' -or $c -in @('cn','chs','cht','chinese') -or $c.StartsWith('zh-') -or $c.StartsWith('zh_') -or $c.Contains('china')){return 'zh'}; if($c -eq 'vi' -or $c -eq 'vn' -or $c -eq 'vietnamese' -or $c.StartsWith('vi-') -or $c.StartsWith('vi_')){return 'vi'}; return $null }; $r=& $norm $env:EXPLICIT_LANG; if(-not $r){$r=& $norm $env:AIO_LANG}; if(-not $r){$r=& $norm $env:CMP_UI_LANG}; if(-not $r -and $env:LOCALAPPDATA){$p=Join-Path $env:LOCALAPPDATA '40HXUnlock\lang.txt'; if(Test-Path -LiteralPath $p -PathType Leaf){$raw=[IO.File]::ReadAllText($p,[Text.UTF8Encoding]::new($false)).TrimStart([char]0xFEFF).TrimEnd([char]13,[char]10,' ',[char]9).TrimStart(' ',[char]9); $r=& $norm $raw}}; if(-not $r){$adm=($env:MOCK_ELEVATED_FLAG -eq '1'); if(-not $adm){try{$adm=([Security.Principal.WindowsPrincipal][Security.Principal.WindowsIdentity]::GetCurrent()).IsInRole([Security.Principal.WindowsBuiltInRole]::Administrator)}catch{}}; if($adm){$pd=if($env:ProgramData){$env:ProgramData}else{'C:\ProgramData'}; $p=Join-Path $pd '40HXUnlock\lang.txt'; if(Test-Path -LiteralPath $p -PathType Leaf){$raw=[IO.File]::ReadAllText($p,[Text.UTF8Encoding]::new($false)).TrimStart([char]0xFEFF).TrimEnd([char]13,[char]10,' ',[char]9).TrimStart(' ',[char]9); $r=& $norm $raw}}}; if(-not $r){try{$r=& $norm ([Globalization.CultureInfo]::CurrentUICulture.TwoLetterISOLanguageName)}catch{}}; if(-not $r){$r='vi'}; Write-Output $r"`) do set "USB_LANG=%%L"
if not defined USB_LANG set "USB_LANG=vi"
exit /b 0

:: I18N_MODE: enable
:: I18N_KEYS: bat.common.lang_choose_hdr, bat.common.lang_opt_1, bat.common.lang_opt_2, bat.common.lang_opt_3, bat.common.lang_prompt, bat.usb.banner_1, bat.usb.banner_2, bat.usb.banner_3, bat.usb.err_no_efi, bat.usb.err_same_dir, bat.usb.err_size, bat.usb.efi_path, bat.usb.drv_item, bat.usb.no_usb_1, bat.usb.no_usb_2, bat.usb.no_usb_3, bat.usb.usb_found, bat.usb.prompt_drv, bat.usb.prompt_drv_def, bat.usb.err_no_drv, bat.usb.err_not_exist, bat.usb.err_block_c, bat.usb.err_block_sys, bat.usb.target_info, bat.usb.warn_not_fat32, bat.usb.warn_not_rem, bat.usb.warn_cdrom, bat.usb.confirm_warn, bat.usb.confirm_ok, bat.usb.cancelled, bat.usb.err_mkdir_1, bat.usb.err_mkdir_2, bat.usb.bak_created, bat.usb.bak_exists, bat.usb.bak_same, bat.usb.chk_1, bat.usb.chk_2, bat.usb.chk_ok, bat.usb.chk_fail, bat.usb.verify_fail_1, bat.usb.verify_fail_2, bat.usb.ok_hdr, bat.usb.ok_1, bat.usb.ok_2, bat.usb.ok_3, bat.usb.ok_4, bat.usb.ok_sb, bat.usb.ok_rest, bat.usb.copy_fail, bat.usb.rest_hdr_1, bat.usb.rest_hdr_2, bat.usb.rest_fail, bat.usb.rest_ok_bak, bat.usb.rest_keep, bat.usb.rest_del_boot, bat.usb.rest_no_src, bat.usb.rest_no_boot, bat.usb.rest_del_unlk, bat.usb.rest_done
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
set "MSG_BAT_USB_BANNER_1=  40HX - Cong cu tao USB boot mo khoa thu cong v3.5.0-rc1"
set "MSG_BAT_USB_BANNER_2=  Muc dich: Khi BIOS khong nhan muc boot 40HX Unlock hoac loi boot, sao chep EFI vao USB."
set "MSG_BAT_USB_BANNER_3=  Luu y: Script chi ghi len USB, khong sua o cung may tinh."
set "MSG_BAT_USB_ERR_NO_EFI=[^!^!] Khong tim thay 40HXUNLK.EFI (trong thu muc files\ hoac gen2\)."
set "MSG_BAT_USB_ERR_SAME_DIR=     Vui long dam bao script nay nam cung thu muc voi bo phat hanh."
set "MSG_BAT_USB_ERR_SIZE=[^!^!] File EFI mo khoa chi co {size} bytes, nghi ngo bi loi, da dung lai."
set "MSG_BAT_USB_EFI_PATH=EFI mo khoa: {src} ({size} bytes)"
set "MSG_BAT_USB_DRV_ITEM=  O dia {idx}: {ltr}:   Dinh dang={fs}   Trong={free} GB"
set "MSG_BAT_USB_NO_USB_1=[i] Khong tu dong phat hien o dia di dong nao."
set "MSG_BAT_USB_NO_USB_2=   Nguyen nhan: Chua cam USB / chua format / bi nhan dien la o cung local."
set "MSG_BAT_USB_NO_USB_3=   Ban co the nhap truc tiep ky tu o dia o ben duoi."
set "MSG_BAT_USB_USB_FOUND=[i] Da tu dong quet duoc {cnt} o dia di dong (danh sach o tren)."
set "MSG_BAT_USB_PROMPT_DRV=Vui long nhap ky tu o USB (chi nhap 1 chu cai, vi du: E) roi Enter: "
set "MSG_BAT_USB_PROMPT_DRV_DEF=Ky tu o USB (nhan Enter de dung {pick}:, hoac nhap chu cai khac): "
set "MSG_BAT_USB_ERR_NO_DRV=[^!^!] Chua nhap ky tu o dia, thoat."
set "MSG_BAT_USB_ERR_NOT_EXIST=[^!^!] O dia {usr} khong ton tai, vui long kiem tra va thu lai."
set "MSG_BAT_USB_ERR_BLOCK_C=[^!^!] Khong duoc phep ghi vao o he thong C:, vui long chon o USB."
set "MSG_BAT_USB_ERR_BLOCK_SYS=[^!^!] {usr} la o chua he dieu hanh, da huy thao tac."
set "MSG_BAT_USB_TARGET_INFO=O muc tieu: {usr}\   Dinh dang: {fs}   Loai: {type}"
set "MSG_BAT_USB_WARN_NOT_FAT32=[^!^!] O dia nay khong phai FAT32 (hien tai: {fs}). Firmware UEFI thuong chi boot tu FAT32; hay sao luu va format FAT32."
set "MSG_BAT_USB_WARN_NOT_REM=[^!]  O dia khong phai la Removable (hien tai: {type}), hay dam bao day KHONG phai o cung trong may."
set "MSG_BAT_USB_WARN_CDROM=[^!]  Day la o CD-ROM, khong the ghi du lieu."
set "MSG_BAT_USB_CONFIRM_WARN=[^!] CANH BAO GHI USB: Van muon ghi EFI vao {usr}\ ? Nhap Y de tiep tuc, phim khac de huy: "
set "MSG_BAT_USB_CONFIRM_OK=Xac nhan ghi EFI vao {usr}\ ? [Y/N]: "
set "MSG_BAT_USB_CANCELLED=Da huy thao tac, khong co thay doi nao."
set "MSG_BAT_USB_ERR_MKDIR_1=[^!^!] Khong the tao thu muc {usr}\EFI\Boot"
set "MSG_BAT_USB_ERR_MKDIR_2=     Nguyen nhan: USB chong ghi (write-protected) / khong co quyen / chon sai o. Thu Run as administrator."
set "MSG_BAT_USB_BAK_CREATED=[i] Da sao luu bootx64.efi cu tren USB thanh bootx64.efi.40hx.bak"
set "MSG_BAT_USB_BAK_EXISTS=[i] Da co ban sao luu cu bootx64.efi.40hx.bak, bo qua ghi de."
set "MSG_BAT_USB_BAK_SAME=[i] File bootx64.efi tren USB da la ban EFI mo khoa nay, bo qua sao luu."
set "MSG_BAT_USB_CHK_1=[1/2] Kiem tra \EFI\40HX\40HXUNLK.EFI ..."
set "MSG_BAT_USB_CHK_2=[2/2] Kiem tra \EFI\Boot\bootx64.efi ..."
set "MSG_BAT_USB_CHK_OK=      Kiem tra OK"
set "MSG_BAT_USB_CHK_FAIL=      [^!^!] Kiem tra THAT BAI"
set "MSG_BAT_USB_VERIFY_FAIL_1=[^!^!] Kiem tra ghi file khong dat, KHONG dung USB nay de boot mo khoa."
set "MSG_BAT_USB_VERIFY_FAIL_2=     Hay doi USB khac hoac chay make_usb_efi.bat /restore de khoi phuc."
set "MSG_BAT_USB_OK_HDR=  Tao USB thanh cong^! Huong dan su dung:"
set "MSG_BAT_USB_OK_1=  1. Tat may, cam USB va bat nguon, an Boot Menu (Asus/Gigabyte: F8, MSI: F11, Lenovo: F12) chon UEFI USB."
set "MSG_BAT_USB_OK_2=  2. Xuat hien dong chu mo khoa 40HX khoang 10-30 giay = mo khoa thanh cong."
set "MSG_BAT_USB_OK_3=  3. Neu khong tu vao Windows: Khoi dong lai, vao Boot Menu chon o cung Windows."
set "MSG_BAT_USB_OK_4=  4. Vao Windows chay 40HXCheck.exe de kiem tra (SS0=0x88888888 la thanh cong)."
set "MSG_BAT_USB_OK_SB=  Luu y: Neu BIOS dang bat Secure Boot, can tat Secure Boot truoc, neu khong USB se bi chan."
set "MSG_BAT_USB_OK_REST=  Sau khi dung xong chay make_usb_efi.bat /restore de khoi phuc lai USB."
set "MSG_BAT_USB_COPY_FAIL=[^!^!] Sao chep that bai: {usr} khong the ghi du lieu (USB chong ghi / day / thieu quyen)."
set "MSG_BAT_USB_REST_HDR_1=  40HX - Khoi phuc USB mo khoa"
set "MSG_BAT_USB_REST_HDR_2=  Dua USB ve trang thai truoc khi cong cu ghi du lieu"
set "MSG_BAT_USB_REST_FAIL=[^!^!] Khoi phuc that bai, file sao luu van con tai: {bak}"
set "MSG_BAT_USB_REST_OK_BAK=[i] Da khoi phuc lai bootx64.efi goc tren USB"
set "MSG_BAT_USB_REST_KEEP=[i] bootx64.efi khong phai file do cong cu nay tao, giu nguyen."
set "MSG_BAT_USB_REST_DEL_BOOT=[i] Da xoa file bootx64.efi do cong cu tao"
set "MSG_BAT_USB_REST_NO_SRC=[i] Khong tim thay 40HXUNLK.EFI goc tren may de so sanh, giu nguyen."
set "MSG_BAT_USB_REST_NO_BOOT=[i] Tren USB khong co bootx64.efi, khong can khoi phuc."
set "MSG_BAT_USB_REST_DEL_UNLK=[i] Da xoa \EFI\40HX\40HXUNLK.EFI"
set "MSG_BAT_USB_REST_DONE=[ok] Qua trinh khoi phuc hoan tat, USB da tro ve trang thai binh thuong."
exit /b 0
:_i18n_load_en
set "MSG_BAT_COMMON_LANG_CHOOSE_HDR=  Chon ngon ngu / Select language / 选择语言"
set "MSG_BAT_COMMON_LANG_OPT_1=  [1] Tieng Viet (Vietnamese)"
set "MSG_BAT_COMMON_LANG_OPT_2=  [2] English"
set "MSG_BAT_COMMON_LANG_OPT_3=  [3] 简体中文 (Simplified Chinese)"
set "MSG_BAT_COMMON_LANG_PROMPT=Press [1/2/3] or Enter to keep ({cur}) / Enter={cur} / 按 Enter 保留 ({cur}): "
set "MSG_BAT_USB_BANNER_1=  40HX - Manual Unlock Bootable USB Creator v3.5.0-rc1"
set "MSG_BAT_USB_BANNER_2=  Purpose: Copies unlock EFI to USB when BIOS misses 40HX Unlock entry or boot fails."
set "MSG_BAT_USB_BANNER_3=  Note: Writes to the USB drive only; does NOT modify internal hard drives."
set "MSG_BAT_USB_ERR_NO_EFI=[^!^!] 40HXUNLK.EFI not found (in files\ or gen2\ folder)."
set "MSG_BAT_USB_ERR_SAME_DIR=     Please ensure this script is in the same folder as the release package."
set "MSG_BAT_USB_ERR_SIZE=[^!^!] Unlock EFI file is only {size} bytes; possibly corrupted, aborted."
set "MSG_BAT_USB_EFI_PATH=Unlock EFI: {src} ({size} bytes)"
set "MSG_BAT_USB_DRV_ITEM=  Drive {idx}: {ltr}:   FS={fs}   Free={free} GB"
set "MSG_BAT_USB_NO_USB_1=[i] No removable USB drive auto-detected."
set "MSG_BAT_USB_NO_USB_2=   Possible reasons: Not plugged in / unformatted / detected as local disk."
set "MSG_BAT_USB_NO_USB_3=   You can enter the drive letter manually below."
set "MSG_BAT_USB_USB_FOUND=[i] Auto-detected {cnt} removable drive(s) (listed above)."
set "MSG_BAT_USB_PROMPT_DRV=Enter USB drive letter (single letter, e.g. E) then Enter: "
set "MSG_BAT_USB_PROMPT_DRV_DEF=USB drive letter (press Enter for {pick}:, or type another letter): "
set "MSG_BAT_USB_ERR_NO_DRV=[^!^!] No drive letter entered, exiting."
set "MSG_BAT_USB_ERR_NOT_EXIST=[^!^!] Drive {usr} does not exist. Please verify and try again."
set "MSG_BAT_USB_ERR_BLOCK_C=[^!^!] Not allowed to write to system drive C:. Please choose a USB drive."
set "MSG_BAT_USB_ERR_BLOCK_SYS=[^!^!] {usr} is the OS system drive. Operation aborted."
set "MSG_BAT_USB_TARGET_INFO=Target: {usr}\   FS: {fs}   Type: {type}"
set "MSG_BAT_USB_WARN_NOT_FAT32=[^!^!] Drive is not FAT32 (current: {fs}). UEFI firmware usually requires FAT32; back up data and format FAT32 first."
set "MSG_BAT_USB_WARN_NOT_REM=[^!]  Drive is NOT Removable (current: {type}). Make sure this is NOT an internal hard disk."
set "MSG_BAT_USB_WARN_CDROM=[^!]  This is a CD-ROM drive and cannot be written."
set "MSG_BAT_USB_CONFIRM_WARN=[^!] WRITE WARNING: Proceed writing EFI to {usr}\ ? Enter Y to confirm, any other key to cancel [Ban goc VI: Van muon ghi vao USB?]: "
set "MSG_BAT_USB_CONFIRM_OK=Confirm writing EFI to {usr}\ ? [Y/N]: "
set "MSG_BAT_USB_CANCELLED=Operation cancelled; no changes made."
set "MSG_BAT_USB_ERR_MKDIR_1=[^!^!] Unable to create folder {usr}\EFI\Boot"
set "MSG_BAT_USB_ERR_MKDIR_2=     Reason: Write-protected USB / insufficient rights / wrong drive. Try Run as administrator."
set "MSG_BAT_USB_BAK_CREATED=[i] Backed up existing bootx64.efi on USB as bootx64.efi.40hx.bak"
set "MSG_BAT_USB_BAK_EXISTS=[i] Backup bootx64.efi.40hx.bak already exists; skipping overwrite."
set "MSG_BAT_USB_BAK_SAME=[i] USB bootx64.efi already matches this unlock EFI; skipping backup."
set "MSG_BAT_USB_CHK_1=[1/2] Verifying \EFI\40HX\40HXUNLK.EFI ..."
set "MSG_BAT_USB_CHK_2=[2/2] Verifying \EFI\Boot\bootx64.efi ..."
set "MSG_BAT_USB_CHK_OK=      Verify OK"
set "MSG_BAT_USB_CHK_FAIL=      [^!^!] Verify FAILED"
set "MSG_BAT_USB_VERIFY_FAIL_1=[^!^!] Write verification failed. Do NOT use this USB to boot unlock."
set "MSG_BAT_USB_VERIFY_FAIL_2=     Try another USB or run make_usb_efi.bat /restore to revert."
set "MSG_BAT_USB_OK_HDR=  USB created successfully^! Instructions:"
set "MSG_BAT_USB_OK_1=  1. Power off, plug in USB, power on and open Boot Menu (Asus/Gigabyte: F8, MSI: F11, Lenovo: F12), pick UEFI USB."
set "MSG_BAT_USB_OK_2=  2. Seeing the 40HX unlock prompt for ~10-30s = unlock succeeded."
set "MSG_BAT_USB_OK_3=  3. If it does not chainload Windows: Reboot and select your Windows drive in Boot Menu."
set "MSG_BAT_USB_OK_4=  4. In Windows, run 40HXCheck.exe to verify (SS0=0x88888888 means success)."
set "MSG_BAT_USB_OK_SB=  Note: Disable Secure Boot in BIOS first if enabled; otherwise unsigned EFI will be blocked."
set "MSG_BAT_USB_OK_REST=  When done, run make_usb_efi.bat /restore to restore your USB."
set "MSG_BAT_USB_COPY_FAIL=[^!^!] Copy failed: {usr} cannot be written (write-protected / full / permissions)."
set "MSG_BAT_USB_REST_HDR_1=  40HX - Restore Unlock USB"
set "MSG_BAT_USB_REST_HDR_2=  Restores the USB drive to its state before files were written"
set "MSG_BAT_USB_REST_FAIL=[^!^!] Restore failed; backup file remains at: {bak}"
set "MSG_BAT_USB_REST_OK_BAK=[i] Restored original bootx64.efi on USB"
set "MSG_BAT_USB_REST_KEEP=[i] bootx64.efi was not created by this tool; leaving untouched."
set "MSG_BAT_USB_REST_DEL_BOOT=[i] Deleted bootx64.efi created by this tool"
set "MSG_BAT_USB_REST_NO_SRC=[i] Original 40HXUNLK.EFI not found locally to compare; leaving untouched."
set "MSG_BAT_USB_REST_NO_BOOT=[i] No bootx64.efi on USB; nothing to restore."
set "MSG_BAT_USB_REST_DEL_UNLK=[i] Deleted \EFI\40HX\40HXUNLK.EFI"
set "MSG_BAT_USB_REST_DONE=[ok] Restore complete; USB returned to normal state."
exit /b 0
:_i18n_load_zh
set "MSG_BAT_COMMON_LANG_CHOOSE_HDR=  Chon ngon ngu / Select language / 选择语言"
set "MSG_BAT_COMMON_LANG_OPT_1=  [1] Tieng Viet (Vietnamese)"
set "MSG_BAT_COMMON_LANG_OPT_2=  [2] English"
set "MSG_BAT_COMMON_LANG_OPT_3=  [3] 简体中文 (Simplified Chinese)"
set "MSG_BAT_COMMON_LANG_PROMPT=按 [1/2/3] 或 Enter 保留 ({cur}) / Enter={cur}: "
set "MSG_BAT_USB_BANNER_1=  40HX - 手动解锁启动 U 盘制作工具 v3.5.0-rc1"
set "MSG_BAT_USB_BANNER_2=  用途：当 BIOS 未识别 40HX Unlock 启动项或启动异常时，将解锁 EFI 复制到 U 盘。"
set "MSG_BAT_USB_BANNER_3=  注意：本脚本仅写入 U 盘，不会修改计算机本地硬盘。"
set "MSG_BAT_USB_ERR_NO_EFI=[^!^!] 未找到 40HXUNLK.EFI（位于 files\ 或 gen2\ 目录）。"
set "MSG_BAT_USB_ERR_SAME_DIR=     请确保此脚本与发行包位于同一目录。"
set "MSG_BAT_USB_ERR_SIZE=[^!^!] 解锁 EFI 文件仅 {size} 字节，疑似损坏，已中止。"
set "MSG_BAT_USB_EFI_PATH=解锁 EFI：{src} ({size} 字节)"
set "MSG_BAT_USB_DRV_ITEM=  驱动器 {idx}: {ltr}:   文件系统={fs}   可用={free} GB"
set "MSG_BAT_USB_NO_USB_1=[i] 未自动检测到可移动 U 盘。"
set "MSG_BAT_USB_NO_USB_2=   可能原因：未插入 U 盘 / 未格式化 / 被识别为本地磁盘。"
set "MSG_BAT_USB_NO_USB_3=   您可以在下方手动输入盘符。"
set "MSG_BAT_USB_USB_FOUND=[i] 已自动检测到 {cnt} 个可移动驱动器（见上方列表）。"
set "MSG_BAT_USB_PROMPT_DRV=请输入 U 盘盘符（仅输入 1 个字母，例如 E）后按 Enter: "
set "MSG_BAT_USB_PROMPT_DRV_DEF=U 盘盘符（按 Enter 使用 {pick}:，或输入其他字母）: "
set "MSG_BAT_USB_ERR_NO_DRV=[^!^!] 未输入盘符，退出。"
set "MSG_BAT_USB_ERR_NOT_EXIST=[^!^!] 驱动器 {usr} 不存在，请检查后重试。"
set "MSG_BAT_USB_ERR_BLOCK_C=[^!^!] 禁止写入系统盘 C:，请选择 U 盘。"
set "MSG_BAT_USB_ERR_BLOCK_SYS=[^!^!] {usr} 为系统盘，已中止操作。"
set "MSG_BAT_USB_TARGET_INFO=目标驱动器：{usr}\   文件系统：{fs}   类型：{type}"
set "MSG_BAT_USB_WARN_NOT_FAT32=[^!^!] 该磁盘不是 FAT32（当前：{fs}）。UEFI 固件通常仅支持从 FAT32 启动，建议先备份并格式化为 FAT32。"
set "MSG_BAT_USB_WARN_NOT_REM=[^!]  该驱动器不是可移动磁盘（当前：{type}），请确认它不是本机内置硬盘。"
set "MSG_BAT_USB_WARN_CDROM=[^!]  此为 CD-ROM 驱动器，无法写入数据。"
set "MSG_BAT_USB_CONFIRM_WARN=[^!] 写入警告：确认写入 EFI 到 {usr}\ ？输入 Y 继续，其他键取消 [Ban goc VI: Van muon ghi vao USB?]: "
set "MSG_BAT_USB_CONFIRM_OK=确认将 EFI 写入 {usr}\ ？[Y/N]: "
set "MSG_BAT_USB_CANCELLED=操作已取消，未做任何更改。"
set "MSG_BAT_USB_ERR_MKDIR_1=[^!^!] 无法创建目录 {usr}\EFI\Boot"
set "MSG_BAT_USB_ERR_MKDIR_2=     原因：U 盘写保护 / 权限不足 / 盘符错误。请尝试以管理员身份运行。"
set "MSG_BAT_USB_BAK_CREATED=[i] 已将 U 盘原有 bootx64.efi 备份为 bootx64.efi.40hx.bak"
set "MSG_BAT_USB_BAK_EXISTS=[i] 已存在旧备份 bootx64.efi.40hx.bak，跳过覆盖。"
set "MSG_BAT_USB_BAK_SAME=[i] U 盘上的 bootx64.efi 已是此解锁 EFI，跳过备份。"
set "MSG_BAT_USB_CHK_1=[1/2] 正在校验 \EFI\40HX\40HXUNLK.EFI ..."
set "MSG_BAT_USB_CHK_2=[2/2] 正在校验 \EFI\Boot\bootx64.efi ..."
set "MSG_BAT_USB_CHK_OK=      校验通过"
set "MSG_BAT_USB_CHK_FAIL=      [^!^!] 校验失败"
set "MSG_BAT_USB_VERIFY_FAIL_1=[^!^!] 文件写入校验未通过，切勿使用此 U 盘启动解锁。"
set "MSG_BAT_USB_VERIFY_FAIL_2=     请更换 U 盘，或运行 make_usb_efi.bat /restore 恢复后重试。"
set "MSG_BAT_USB_OK_HDR=  U 盘制作成功！使用说明："
set "MSG_BAT_USB_OK_1=  1. 关机后插上 U 盘并开机，按 Boot Menu 键 (华硕/技嘉: F8，微星: F11，联想: F12) 选择 UEFI U 盘启动项。"
set "MSG_BAT_USB_OK_2=  2. 出现 40HX 解锁提示约 10-30 秒即表示解锁成功。"
set "MSG_BAT_USB_OK_3=  3. 若未自动进入 Windows：重启并在 Boot Menu 中选择 Windows 系统盘。"
set "MSG_BAT_USB_OK_4=  4. 进入 Windows 后运行 40HXCheck.exe 验证（SS0=0x88888888 表示成功）。"
set "MSG_BAT_USB_OK_SB=  注意：若主板已启用 Secure Boot，需先在 BIOS 中关闭，否则未签名 EFI 将被拦截。"
set "MSG_BAT_USB_OK_REST=  使用完成后可运行 make_usb_efi.bat /restore 恢复 U 盘原状。"
set "MSG_BAT_USB_COPY_FAIL=[^!^!] 复制失败：{usr} 无法写入数据（写保护 / 空间已满 / 权限不足）。"
set "MSG_BAT_USB_REST_HDR_1=  40HX - 恢复解锁 U 盘"
set "MSG_BAT_USB_REST_HDR_2=  将 U 盘恢复至写入工具文件之前的状态"
set "MSG_BAT_USB_REST_FAIL=[^!^!] 恢复失败，备份文件仍保留在：{bak}"
set "MSG_BAT_USB_REST_OK_BAK=[i] 已恢复 U 盘原有 bootx64.efi"
set "MSG_BAT_USB_REST_KEEP=[i] bootx64.efi 并非由本工具创建，保持原样。"
set "MSG_BAT_USB_REST_DEL_BOOT=[i] 已删除本工具创建的 bootx64.efi"
set "MSG_BAT_USB_REST_NO_SRC=[i] 本地未找到原始 40HXUNLK.EFI 用于比对，保持原样。"
set "MSG_BAT_USB_REST_NO_BOOT=[i] U 盘上不存在 bootx64.efi，无需恢复。"
set "MSG_BAT_USB_REST_DEL_UNLK=[i] 已删除 \EFI\40HX\40HXUNLK.EFI"
set "MSG_BAT_USB_REST_DONE=[ok] 恢复完成，U 盘已恢复正常状态。"
exit /b 0
:: === END_LOAD_LANG ===
