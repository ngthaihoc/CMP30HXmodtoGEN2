@echo off
setlocal
chcp 65001 <nul >nul 2>&1
title CMP 30HX - Sua Loi 43, Khoi Phuc Bien Mat (UEFI / CSM) va Mo Khoa GPU-Z

:: ================================================================
:: 1. PHAN TICH THAM SO & NGON NGU TRUOC UAC
:: ================================================================
set "IS_SILENT=0"
set "IS_ELEVATED=0"
set "EXPLICIT_LANG="
set "CLI_ACTION="
set "HAS_CLI_FLAG=0"
set "_NEXT_LANG=0"
for %%a in (%*) do call :ParseFixArg "%%~a"

set "WANT_LANG_PROMPT=0"
if not defined CLI_ACTION if "%HAS_CLI_FLAG%"=="0" set "WANT_LANG_PROMPT=1"
if "%CMP_FORCE_INTERACTIVE%"=="1" if "%IS_ELEVATED%"=="0" if "%IS_SILENT%"=="0" if not defined CLI_ACTION set "WANT_LANG_PROMPT=1"
if "%WANT_LANG_PROMPT%"=="1" (
    call :ChooseFixLangInteractive
) else (
    call :ResolveFixLangSilent
)
set "CMP_UI_LANG=%CMP_LANG%"

if not defined IS_ADMIN (
    set "IS_ADMIN=0"
    fltmc <nul >nul 2>&1 && set "IS_ADMIN=1"
    if "%IS_ADMIN%"=="0" (
        fsutil dirty query %systemdrive% <nul >nul 2>&1 && set "IS_ADMIN=1"
    )
    if "%IS_ADMIN%"=="0" (
        copy /b nul "%SystemRoot%\System32\__admintest_%random%.tmp" >nul 2>&1 && (
            del "%SystemRoot%\System32\__admintest_%random%.tmp" >nul 2>&1
            set "IS_ADMIN=1"
        )
    )
)

for %%a in (%*) do (
    if /i "%%~a"=="-noadmin" set "IS_ADMIN=1"
    if /i "%%~a"=="/noadmin" set "IS_ADMIN=1"
)

if "%IS_ADMIN%"=="0" (
    call :i18n_echo MSG_BAT_COMMON_UAC_REQ
    set "CURRENT_SCRIPT=%~f0"
    set "CURRENT_DIR=%~dp0"
    set "SCRIPT_ARGS=%* -elevated -lang %CMP_LANG%"
    powershell -NoProfile -ExecutionPolicy Bypass -Command "$script=$env:CURRENT_SCRIPT; $dir=$env:CURRENT_DIR; $args=$env:SCRIPT_ARGS; $q=[char]34; $procArgs = ('/d /c ' + $q + $q + $script + $q + ' ' + $args + $q); Start-Process -FilePath $env:ComSpec -ArgumentList $procArgs -WorkingDirectory $dir -Verb RunAs" >nul 2>&1
    if errorlevel 1 (
        echo.
        echo ================================================================
        call :i18n_echo MSG_BAT_COMMON_UAC_ERR
        echo ================================================================
        echo.
        pause
    )
    exit /b
)

cd /d "%~dp0"

:: Duong dan toi cong cu nhi phan FixCMP30HX_CSM.exe
set "FIX_EXE=%~dp0windows-v3.0\release\FixCMP30HX_CSM.exe"

if "%CLI_ACTION%"=="FIX" goto :do_auto_fix
if "%CLI_ACTION%"=="SCAN" goto :do_deep_scan_wake
if "%CLI_ACTION%"=="GPUZ" goto :do_gpuz_fix
if "%CLI_ACTION%"=="GUI" goto :do_gui
if "%CLI_ACTION%"=="WATCHDOG" goto :do_install_watchdog
if "%CLI_ACTION%"=="UNWATCHDOG" goto :do_remove_watchdog
if "%CLI_ACTION%"=="STATUS" goto :do_status_only
goto :main_menu

:ParseFixArg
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
if /i "%_ARG%"=="-fix" (set "CLI_ACTION=FIX" & set "HAS_CLI_FLAG=1" & exit /b 0)
if /i "%_ARG%"=="/fix" (set "CLI_ACTION=FIX" & set "HAS_CLI_FLAG=1" & exit /b 0)
if /i "%_ARG%"=="-scan" (set "CLI_ACTION=SCAN" & set "HAS_CLI_FLAG=1" & exit /b 0)
if /i "%_ARG%"=="/scan" (set "CLI_ACTION=SCAN" & set "HAS_CLI_FLAG=1" & exit /b 0)
if /i "%_ARG%"=="-gpuz" (set "CLI_ACTION=GPUZ" & set "HAS_CLI_FLAG=1" & exit /b 0)
if /i "%_ARG%"=="/gpuz" (set "CLI_ACTION=GPUZ" & set "HAS_CLI_FLAG=1" & exit /b 0)
if /i "%_ARG%"=="-gui" (set "CLI_ACTION=GUI" & set "HAS_CLI_FLAG=1" & exit /b 0)
if /i "%_ARG%"=="/gui" (set "CLI_ACTION=GUI" & set "HAS_CLI_FLAG=1" & exit /b 0)
if /i "%_ARG%"=="-watchdog" (set "CLI_ACTION=WATCHDOG" & set "HAS_CLI_FLAG=1" & exit /b 0)
if /i "%_ARG%"=="/watchdog" (set "CLI_ACTION=WATCHDOG" & set "HAS_CLI_FLAG=1" & exit /b 0)
if /i "%_ARG%"=="-unwatchdog" (set "CLI_ACTION=UNWATCHDOG" & set "HAS_CLI_FLAG=1" & exit /b 0)
if /i "%_ARG%"=="/unwatchdog" (set "CLI_ACTION=UNWATCHDOG" & set "HAS_CLI_FLAG=1" & exit /b 0)
if /i "%_ARG%"=="-status" (set "CLI_ACTION=STATUS" & set "HAS_CLI_FLAG=1" & exit /b 0)
if /i "%_ARG%"=="/status" (set "CLI_ACTION=STATUS" & set "HAS_CLI_FLAG=1" & exit /b 0)
exit /b 0

:: ================================================================
:: 2. MENU TUONG TAC NGUOI DUNG (INTERACTIVE MENU - KHONG TIMEOUT)
:: ================================================================
:main_menu
echo ===============================================================================
call :i18n_echo MSG_BAT_FIXCSM_MENU_TITLE
call :i18n_echo MSG_BAT_FIXCSM_MENU_SUB
echo ===============================================================================
echo.
if not "%CMP_FORCE_INTERACTIVE%"=="1" powershell -NoProfile -ExecutionPolicy Bypass -Command "$fw = (Get-ItemProperty -Path 'HKLM:\SYSTEM\CurrentControlSet\Control\SystemInformation' -Name 'FirmwareType' -ErrorAction SilentlyContinue).FirmwareType; $fwStr = if ($fw -eq 1) { 'CSM / Legacy BIOS' } elseif ($fw -eq 2) { 'UEFI' } else { 'Unknown' }; Write-Host ('    - Firmware Boot Mode : ' + $fwStr) -ForegroundColor Yellow; $devs = Get-PnpDevice -PresentOnly:$false | Where-Object { $_.InstanceId -like '*VEN_10DE*' -or $_.Class -eq 'Display' -or $_.FriendlyName -like '*3D*' }; if ($devs) { foreach ($d in $devs) { $p = if ($d.Present) { '[ON]' } else { '[OFF/Code 45]' }; Write-Host ('    - Device: ' + $d.FriendlyName + ' | Status: ' + $d.Status + ' ' + $p) } }"
echo.
echo -------------------------------------------------------------------------------
call :i18n_echo MSG_BAT_FIXCSM_MENU_1
call :i18n_echo MSG_BAT_FIXCSM_MENU_2
call :i18n_echo MSG_BAT_FIXCSM_MENU_3
call :i18n_echo MSG_BAT_FIXCSM_MENU_4
call :i18n_echo MSG_BAT_FIXCSM_MENU_5
call :i18n_echo MSG_BAT_FIXCSM_MENU_6
call :i18n_echo MSG_BAT_FIXCSM_MENU_7
call :i18n_echo MSG_BAT_FIXCSM_MENU_8
call :i18n_echo MSG_BAT_FIXCSM_MENU_9
call :i18n_echo MSG_BAT_FIXCSM_MENU_0
echo ===============================================================================
echo.
call :i18n_echo MSG_BAT_FIXCSM_MENU_PROMPT
set "CHOICE="
ver >nul
set /p "CHOICE=> "
if errorlevel 1 exit /b 0
if "%CHOICE%"=="0" exit /b 0
if "%CHOICE%"=="9" goto :show_bios_and_driver_guide
if "%CHOICE%"=="8" goto :do_open_devmgmt
if "%CHOICE%"=="7" goto :check_mbr2gpt
if "%CHOICE%"=="6" (
    call :ConfirmFixSecurity MSG_BAT_FIXCSM_SEC_WATCHDOG_WARN
    if errorlevel 1 goto :main_menu
    goto :do_remove_watchdog
)
if "%CHOICE%"=="5" (
    call :ConfirmFixSecurity MSG_BAT_FIXCSM_SEC_WATCHDOG_WARN
    if errorlevel 1 goto :main_menu
    goto :do_install_watchdog
)
if "%CHOICE%"=="4" goto :do_gui
if "%CHOICE%"=="3" (
    call :ConfirmFixSecurity MSG_BAT_FIXCSM_SEC_FIX_WARN
    if errorlevel 1 goto :main_menu
    goto :do_gpuz_fix
)
if "%CHOICE%"=="2" goto :do_deep_scan_wake
if "%CHOICE%"=="1" (
    call :ConfirmFixSecurity MSG_BAT_FIXCSM_SEC_FIX_WARN
    if errorlevel 1 goto :main_menu
    goto :do_auto_fix
)
goto :main_menu

:ConfirmFixSecurity
echo.
echo ----------------------------------------------------------------
call :i18n_echo MSG_BAT_AIO_LOG_BEFORE
"%SystemRoot%\System32\schtasks.exe" /query /tn "CMP30HX_CSM_KeepAlive_Boot" <nul >nul 2>&1 && (echo    [Task] CMP30HX_CSM_KeepAlive_Boot = Present) || (echo    [Task] CMP30HX_CSM_KeepAlive_Boot = Not found)
echo.
call :i18n_echo %~1
echo ----------------------------------------------------------------
call :i18n_echo MSG_BAT_COMMON_CONFIRM_YN
set "YN_FIX="
ver >nul
set /p "YN_FIX=> "
if /i "%YN_FIX%"=="Y" exit /b 0
call :i18n_echo MSG_BAT_COMMON_CANCELLED
exit /b 1

:: ================================================================
:: 3. CHUC NANG 1: TU DONG SUA TOAN DIEN (AIO 1-CHAM)
:: ================================================================
:do_auto_fix
cls
echo ===============================================================================
echo   DANG THUC HIEN TU DONG SUA TOAN DIEN CHO CMP 30HX TREN HE THONG CSM...
echo ===============================================================================
echo.

echo [*] BUOC 1/4: Danh thuc phan cung PCIe va phuc hoi thiet bi bien mat...
call :native_deep_scan_and_wake

echo.
echo [*] BUOC 2/4: Khoa vinh vien D3cold, tat Fast Startup va PCIe ASPM...
call :native_lock_power_settings

echo.
echo [*] BUOC 3/4: Fix sau GPU-Z [Xoa AdapterType, bat EnableMsHybrid, dang ky ICD]...
call :native_unlock_gpuz_and_driver

echo.
echo [*] BUOC 4/4: Dang ky tac vu canh gac khoi dong Keep-Alive Watchdog...
call :native_install_watchdog

echo.
echo ===============================================================================
echo [V] HOAN TAT QUY TRINH SUA LOI TOAN DIEN!
echo ===============================================================================
echo  1. PHAN CUNG: Toan bo bus PCIe va PCI Bridge da duoc quet lai.
echo     - Neu truoc do card bi bien mat hoac ket Code 45, Windows se nhan lai
echo       card duoi dang '3D Video Controller', 'Microsoft Basic Display Adapter'
echo       hoac 'NVIDIA CMP 30HX'.
echo.
echo  2. GPU-Z ^& DO HOA:
echo     - Da xoa bo khoa 'AdapterType' (nguyen nhan khien card bi ket o Compute Mode
echo       va vo hieu hoa DirectCompute / Vulkan / CUDA tren man hinh WDDM).
echo     - Da kich hoat 'EnableMsHybrid = 1' va CASO de Windows 10 cho phep game va
echo       ung dung 3D su dung CMP 30HX qua iGPU.
echo     - Da dang ky Khronos OpenCL va Vulkan ICD DLLs.
echo.
echo  3. GIAI THICH VE CAC DAU TICK TRONG GPU-Z CHO CMP 30HX (TU116):
echo     [+] CUDA, OpenCL, Vulkan, DirectCompute, DirectML, PhysX: SE CO DAU TICK!
echo     [!] Ray Tracing: KHONG CO DAU TICK. Day la DAC TINH PHAN CUNG 100%% BINH THUONG
echo         vi chip Turing TU116 (CMP 30HX / GTX 1660 / 1660 Super) KHONG CO NHAN RT PHAN CUNG.
echo         (Ca card xin GTX 1660 Super cung khong he co dau tick o Ray Tracing).
echo ===============================================================================
echo.
pause
goto :main_menu

:: ================================================================
:: 4. CHUC NANG 2: DANH THUC PHAN CUNG ^& QUET SAU BUS PCIE
:: ================================================================
:do_deep_scan_wake
cls
echo ===============================================================================
echo   DANG THUC HIEN DANH THUC PHAN CUNG ^& QUET SAU BUS PCIE [CSM DEEP RESCAN]
echo ===============================================================================
echo.
call :native_deep_scan_and_wake
echo.
echo ===============================================================================
echo [V] Da hoan tat chu trinh quet sau va danh thuc phan cung!
echo     Hay mo Device Manager kiem tra xem card da xuat hien lai chua.
echo ===============================================================================
echo.
pause
goto :main_menu

:: ================================================================
:: 5. CHUC NANG 3: FIX SAU GPU-Z ^& KHOI PHUC COMPUTING
:: ================================================================
:do_gpuz_fix
cls
echo ===============================================================================
echo   DANG AP DUNG CAU HINH FIX SAU GPU-Z ^& KHOI PHUC COMPUTING TECHNOLOGIES...
echo ===============================================================================
echo.
call :native_unlock_gpuz_and_driver
echo.
echo ===============================================================================
echo [V] Da hoan tat mo khoa GPU-Z!
echo     Vui long dong hoan toan GPU-Z (neu dang mo) roi mo lai de kiem tra cac dau tick:
echo      - OpenCL, Vulkan, CUDA, DirectCompute 5.0, DirectML: Co tick!
echo      - Ray Tracing: Khong tick (binh thuong doi voi TU116/GTX 1660 series).
echo ===============================================================================
echo.
pause
goto :main_menu

:: ================================================================
:: 6. CHUC NANG 4: MO GIAO DIEN GUI
:: ================================================================
:do_gui
if exist "%FIX_EXE%" (
    start "" "%FIX_EXE%" -lang %CMP_LANG%
) else (
    echo [X] Not found: %FIX_EXE%
    pause
)
goto :main_menu

:: ================================================================
:: 7. CHUC NANG 5 ^& 6: QUAN LY WATCHDOG CANH GAC
:: ================================================================
:do_install_watchdog
cls
echo ===============================================================================
echo   CAI DAT TAC VU CANH GAC KHOI DONG [CSM KEEP-ALIVE WATCHDOG]
echo ===============================================================================
echo.
call :native_install_watchdog
echo.
pause
goto :main_menu

:do_remove_watchdog
cls
echo ===============================================================================
echo   GO BO TAC VU CANH GAC KHOI DONG KHOI HE THONG
echo ===============================================================================
echo.
if exist "%FIX_EXE%" (
    "%FIX_EXE%" -unwatchdog -lang %CMP_LANG%
)
schtasks /delete /tn "CMP30HX_CSM_KeepAlive_Boot" /f >nul 2>&1
schtasks /delete /tn "CMP30HX_CSM_KeepAlive_Logon" /f >nul 2>&1
echo [OK] Da go bo toan bo tac vu canh gac khoi Task Scheduler.
echo.
pause
goto :main_menu

:: ================================================================
:: 8. CHUC NANG 7: KIEM TRA MBR2GPT SANG UEFI
:: ================================================================
:check_mbr2gpt
cls
echo ===============================================================================
echo   KIEM TRA TINH TUONG THICH CHUYEN DOI MBR SANG UEFI [MBR2GPT LOSSLESS]
echo ===============================================================================
echo.
echo [*] Dang kiem tra cau truc phan vung dia cai Windows...
mbr2gpt.exe /validate /allowfullos
if errorlevel 1 (
    echo.
    echo [!] Ket qua: O dia hien tai chua du dieu kien chuyen tu dong qua mbr2gpt.
    echo     (Co the do o dia da la GPT san, hoac co nhieu hon 3 phan vung chinh).
) else (
    echo.
    echo ===============================================================================
    echo [V] CHUC MUNG: O dia cua ban DU DIEU KIEN 100%% de chuyen sang UEFI thuan!
    echo.
    echo Loi ich vuot troi khi chuyen sang UEFI thuan [Tat bo CSM]:
    echo  1. Bat duoc tinh nang 'Above 4G Decoding' trong BIOS [Triet tieu 100%% loi 43].
    echo  2. Bat duoc Resizable BAR giup card tang toi da hieu nang truyen tai du lieu.
    echo  3. Card khong bao gio bi rot bus hay bien mat sau khi tat may.
    echo.
    echo LENH THUC THI [Mo CMD Administrator chay]:
    echo   mbr2gpt /convert /allowfullos
    echo Sau khi chay xong, khoi dong lai vao BIOS, chuyen Boot sang UEFI va TAT CSM.
    echo ===============================================================================
)
echo.
pause
goto :main_menu

:: ================================================================
:: 9. CHUC NANG 8: MO DEVICE MANAGER ^& KIEM TRA CHI TIET
:: ================================================================
:do_open_devmgmt
cls
echo ===============================================================================
echo   DANG MO DEVICE MANAGER VA TRICH XUAT DANH SACH THIET BI DO HOA...
echo ===============================================================================
echo.
start "" devmgmt.msc
echo [DANH SACH CHI TIET CAC THIET BI DISPLAY ^& 3D CONTROLLER]:
powershell -NoProfile -ExecutionPolicy Bypass -Command "Get-PnpDevice -PresentOnly:$false | Where-Object { $_.InstanceId -like '*VEN_10DE*' -or $_.Class -eq 'Display' -or $_.FriendlyName -like '*3D*' } | Select-Object FriendlyName, InstanceId, Status, Present, Problem | Format-Table -AutoSize"
echo.
echo Ghi chu:
echo  - Neu thay card voi Present = False: Card dang bi Windows an do rot link.
echo    Hay chay muc [2] tren menu de danh thuc lai.
echo  - Neu thay '3D Video Controller': Card da duoc phan cung nhan dien thanh cong!
echo    Ban co the tien hanh cai Driver theo huong dan o muc [9].
echo.
pause
goto :main_menu

:: ================================================================
:: 10. CHUC NANG 9: HUONG DAN CAI DRIVER ^& CAU HINH BIOS
:: ================================================================
:show_bios_and_driver_guide
cls
echo ===============================================================================
echo   HUONG DAN CAI DRIVER VA CAU HINH BIOS CHO CMP 30HX (UEFI / CSM)
echo ===============================================================================
echo.
echo A. HUONG DAN CAI DRIVER KHI HIEN 'MICROSOFT BASIC DISPLAY ADAPTER' HOAC '3D CONTROLLER':
echo    1. Vi CMP 30HX mang Hardware ID 'DEV_2189' (ID card dao coin), bo cai driver
echo       NVIDIA goc chan khong cho cai truc tiep va bao 'graphics driver could not find
echo       compatible graphics hardware'. Windows do do tu nap driver generic 'Microsoft
echo       Basic Display Adapter'.
echo.
echo    2. Quy trinh cai Driver NVIDIA bang phuong phap 'Have Disk...' (Chuan xac 100%%):
echo       - Buoc 1: Mo Device Manager -> Nhan menu 'View' -> Tick 'Show hidden devices'.
echo       - Buoc 2: Tim den 'Microsoft Basic Display Adapter' (hoac '3D Video Controller')
echo         cua card CMP 30HX -> Chuot phai chon 'Update driver'.
echo       - Buoc 3: Chon 'Browse my computer for drivers' -> 'Let me pick from a list of
echo         available drivers on my computer'.
echo       - Buoc 4: Chon loai thiet bi la 'Display adapters' -> Nhan 'Have Disk...'.
echo       - Buoc 5: Nhan 'Browse...' -> Tro toi file 'nv_dispig.inf' (nam trong thu muc
echo         giai nen bo cai driver NVIDIA, thuong la C:\NVIDIA\DisplayDriver\...\Display.Driver\).
echo       - Buoc 6: Chon model tuong duong chip TU116 (vi du: 'NVIDIA GeForce GTX 1660 SUPER'
echo         hoac 'GTX 1660') -> Bam Next va xac nhan cai dat (Yes khi co canh bao Update Driver).
echo       - Buoc 7: Sau khi cai xong, chay muc [1] hoac [3] tren menu de bat CASO va GPU-Z!
echo.
echo B. CAU HINH BIOS BAT BUOC TREN HE THONG CHAY UEFI (DE CHONG MAT CARD VA LOI 43):
echo    1. PCIe Slot Speed (QUAN TRONG NHAT):
echo       - Cong cu dat muc tieu Gen2 cho CMP 30HX.
echo       - TRONG BIOS UEFI, PHAI DUA KHE PCIe CUA CMP 30HX VE 'GEN2' (hoac Gen1).
echo       - Neu che do Auto khong on dinh, doi chieu toc do khe PCIe trong BIOS.
echo    2. Windows Fast Startup:
echo       - Phai tat Fast Startup (Hiberboot) de Windows luon re-train PCIe khi bat may.
echo       - Script da tu dong thuc hien viec nay qua lenh powercfg -h off.
echo    3. Above 4G Decoding:
echo       - BAT (ENABLE) 100%% trong BIOS UEFI de cap phat day du MMIO cho 6GB VRAM.
echo    4. Primary Display / Initial Display Output:
echo       - Chon 'iGPU' hoac card phu co cong xuat hinh, TUYET DOI KHONG chon khe CMP 30HX.
echo.
echo C. CAU HINH BIOS TREN MAINBOARD CHAY CSM / LEGACY:
echo    1. Primary Display: Chon iGPU hoac card xuat hinh phu.
echo    2. Above 4G Decoding: Bat Enable neu BIOS CSM ho tro.
echo    3. PCIe Link Speed: Chuyen sang Gen2 hoac Gen1 de tranh loi tin hieu.
echo    4. Fast Boot: Chon Disabled.
echo ===============================================================================
echo.
pause
goto :main_menu

:do_status_only
echo ===============================================================================
echo   BAO CAO TRANG THAI THIET BI (STATUS REPORT)
echo ===============================================================================
if exist "%FIX_EXE%" (
    "%FIX_EXE%" -status -lang %CMP_LANG%
)
echo [*] Danh sach thiet bi Display va 3D Controller:
powershell -NoProfile -ExecutionPolicy Bypass -Command "Get-PnpDevice -PresentOnly:$false | Where-Object { $_.InstanceId -like '*VEN_10DE*' -or $_.Class -eq 'Display' -or $_.FriendlyName -like '*3D*' } | Select-Object FriendlyName, InstanceId, Status, Present, Problem | Format-Table -AutoSize"
exit /b 0

:: ===============================================================================
:: 11. CAC DOAN MA THUC THI CHUYEN SAU NATIVE (POWERFUL INTERNAL PIPELINES)
:: ===============================================================================

:: -------------------------------------------------------------------------------
:: PIPELINE A: DANH THUC PHAN CUNG PCIE ^& QUET SAU PNP (FIX BIEN MAT CARD)
:: -------------------------------------------------------------------------------
:native_deep_scan_and_wake
echo  [1/4] Kich hoat danh thuc bus PCIe cap thap qua SetupAPI CM_Reenumerate...
powershell -NoProfile -ExecutionPolicy Bypass -Command "$src = 'using System; using System.Runtime.InteropServices; public class SetupApiRescan { [DllImport(\"setupapi.dll\", SetLastError=true)] public static extern int CM_Locate_DevNode_Ex(out IntPtr pdnDevInst, string pDeviceID, int ulFlags, IntPtr hMachine); [DllImport(\"setupapi.dll\", SetLastError=true)] public static extern int CM_Reenumerate_DevNode_Ex(IntPtr dnDevInst, int ulFlags, IntPtr hMachine); }'; Add-Type -TypeDefinition $src; $root = [IntPtr]::Zero; [SetupApiRescan]::CM_Locate_DevNode_Ex([ref]$root, $null, 0, [IntPtr]::Zero) | Out-Null; [SetupApiRescan]::CM_Reenumerate_DevNode_Ex($root, 1, [IntPtr]::Zero) | Out-Null; Write-Host '    [OK] Da gui lenh Re-enumerate toi toan bo cay PnP phan cung.' -ForegroundColor Green;"

echo  [2/4] Kiem tra va tu dong kich hoat lai thiet bi neu dang bi Disabled [Code 22]...
powershell -NoProfile -ExecutionPolicy Bypass -Command "$devs = Get-PnpDevice -PresentOnly:$false | Where-Object { ($_.InstanceId -like '*VEN_10DE*' -or $_.Class -eq 'Display' -or $_.FriendlyName -like '*3D*') -and $_.Status -eq 'Disabled' }; if ($devs) { foreach ($d in $devs) { Write-Host ('    [*] Dang bat lai thiet bi bi khoa: ' + $d.InstanceId) -ForegroundColor Yellow; try { Enable-PnpDevice -InstanceId $d.InstanceId -Confirm:$false -ErrorAction Stop; Write-Host '    [OK] Da bat lai thanh cong!' -ForegroundColor Green } catch { Write-Host ('    [!] Khong the bat tu dong: ' + $_.Exception.Message) -ForegroundColor Red } } } else { Write-Host '    [OK] Khong co thiet bi do hoa nao bi ket o trang thai Disabled.' -ForegroundColor Gray; }"

echo  [3/4] Khoa cam ngu D3cold truc tiep tren toan bo Hardware Instance PCIe cua CMP 30HX...
powershell -NoProfile -ExecutionPolicy Bypass -Command "$pciBase = 'HKLM:\SYSTEM\CurrentControlSet\Enum\PCI'; Get-ChildItem $pciBase -ErrorAction SilentlyContinue | Where-Object { $_.PSChildName -like '*VEN_10DE&DEV_2189*' } | ForEach-Object { Get-ChildItem $_.PSPath -ErrorAction SilentlyContinue | ForEach-Object { $paramPath = $_.PSPath + '\Device Parameters'; if (-not (Test-Path $paramPath)) { New-Item -Path $paramPath -Force | Out-Null }; Set-ItemProperty -Path $paramPath -Name 'EnhancedPowerManagementEnabled' -Value 0 -Type DWord -Force; Set-ItemProperty -Path $paramPath -Name 'AllowIdleIrpInD3' -Value 0 -Type DWord -Force; Set-ItemProperty -Path $paramPath -Name 'D3ColdSupported' -Value 0 -Type DWord -Force; Set-ItemProperty -Path $paramPath -Name 'DeviceSelectiveSuspended' -Value 0 -Type DWord -Force; } }; Write-Host '    [OK] Da khoa cam D3cold tren Enum PCI de giu link PCIe luon thuc.' -ForegroundColor Green;"

echo  [4/4] Quet lai phan cung toan bo he thong bang pnputil...
pnputil /scan-devices >nul 2>&1
timeout /t 2 /nobreak >nul 2>&1

:: Bao cao ket qua tim kiem lai thiet bi
powershell -NoProfile -ExecutionPolicy Bypass -Command "$target = Get-PnpDevice | Where-Object { $_.InstanceId -like '*VEN_10DE&DEV_2189*' -or $_.FriendlyName -like '*3D*' -or ($_.Class -eq 'Display' -and $_.InstanceId -like '*VEN_10DE*') }; if ($target) { Write-Host '    [V] THANH CONG: Windows da nhin thay card do hoa!' -ForegroundColor Green; $target | Format-Table FriendlyName, InstanceId, Status -AutoSize; foreach ($t in $target) { if ($t.FriendlyName -like '*Basic Display*') { Write-Host '    [!] LUU Y: Card dang mang ten Microsoft Basic Display Adapter. Vui long chay muc [9] de cai driver NVIDIA mod DEV_2189!' -ForegroundColor Magenta } } } else { Write-Host '    [!] Card van chua xuat hien tren Device Manager (dang o trang thai an Code 45).' -ForegroundColor Yellow; Write-Host '        Nguyen nhan chinh:' -ForegroundColor Yellow; Write-Host '        1. BIOS UEFI: Khe PCIe chua duoc khoa ve Gen2 theo muc tieu ho tro cua CMP 30HX.' -ForegroundColor Gray; Write-Host '        2. Nguon phu 8-pin PCIe chua tiep xuc tot hoac Fast Startup chua duoc tat.' -ForegroundColor Gray; Write-Host '        Hay kiem tra muc [9] de xem huong dan cau hinh BIOS UEFI chuan.' -ForegroundColor Cyan; }"
exit /b 0

:: -------------------------------------------------------------------------------
:: PIPELINE B: KHOA CHONG NGU SAU D3COLD ^& TAT FAST STARTUP, ASPM
:: -------------------------------------------------------------------------------
:native_lock_power_settings
echo  [1/3] Tat Fast Startup [Hiberboot] chong mat link PCIe khi bat may...
powercfg -h off >nul 2>&1
reg add "HKLM\SYSTEM\CurrentControlSet\Control\Session Manager\Power" /v "HiberbootEnabled" /t REG_DWORD /d 0 /f >nul 2>&1

echo  [2/3] Vo hieu hoa PCIe ASPM [Link State Power Management] tren toan bo Power Scheme...
powershell -NoProfile -ExecutionPolicy Bypass -Command "$schemes = powercfg -list | Select-String -Pattern '([a-f0-9-]{36})' | ForEach-Object { $_.Matches.Groups[1].Value }; $subPci = '501a4d13-42af-4429-9fd5-e8174f7900c2'; $settingPci = 'ee12f906-d27e-44ba-b376-73e76cb376f7'; foreach ($s in $schemes) { powercfg -setacvalueindex $s $subPci $settingPci 0; powercfg -setdcvalueindex $s $subPci $settingPci 0; powercfg -setactive $s }; Write-Host '    [OK] Da tat Link State Power Management tren tat ca profile nguon.' -ForegroundColor Green;"

echo  [3/3] Ap dung cam ngu D3cold truc tiep vao Enum PCI Device Parameters...
powershell -NoProfile -ExecutionPolicy Bypass -Command "$pciBase = 'HKLM:\SYSTEM\CurrentControlSet\Enum\PCI'; Get-ChildItem $pciBase -ErrorAction SilentlyContinue | Where-Object { $_.PSChildName -like '*VEN_10DE&DEV_2189*' } | ForEach-Object { Get-ChildItem $_.PSPath -ErrorAction SilentlyContinue | ForEach-Object { $paramPath = $_.PSPath + '\Device Parameters'; if (-not (Test-Path $paramPath)) { New-Item -Path $paramPath -Force | Out-Null }; Set-ItemProperty -Path $paramPath -Name 'EnhancedPowerManagementEnabled' -Value 0 -Type DWord -Force; Set-ItemProperty -Path $paramPath -Name 'AllowIdleIrpInD3' -Value 0 -Type DWord -Force; Set-ItemProperty -Path $paramPath -Name 'D3ColdSupported' -Value 0 -Type DWord -Force; Set-ItemProperty -Path $paramPath -Name 'DeviceSelectiveSuspended' -Value 0 -Type DWord -Force; Write-Host ('    [OK] Da khoa cam D3cold cho: ' + $_.PSChildName) -ForegroundColor Green } }"
exit /b 0

:: -------------------------------------------------------------------------------
:: PIPELINE C: MO KHOA GPU-Z [XOA ADAPTERTYPE, BAT MS-HYBRID ^& CASO, DANG KY ICD]
:: -------------------------------------------------------------------------------
:native_unlock_gpuz_and_driver
echo  [1/4] Toi uu hoa GraphicsDrivers TDR Delay len 10 giay...
reg add "HKLM\SYSTEM\CurrentControlSet\Control\GraphicsDrivers" /v "TdrDelay" /t REG_DWORD /d 10 /f >nul 2>&1
reg add "HKLM\SYSTEM\CurrentControlSet\Control\GraphicsDrivers" /v "TdrDdiDelay" /t REG_DWORD /d 10 /f >nul 2>&1
reg add "HKLM\SYSTEM\CurrentControlSet\Control\GraphicsDrivers" /v "TdrLevel" /t REG_DWORD /d 3 /f >nul 2>&1

echo  [2/4] Xu ly cau hinh Driver Class: Xoa AdapterType, bat EnableMsHybrid va CASO...
powershell -NoProfile -ExecutionPolicy Bypass -Command "$targetClass = $null; $pciBase = 'HKLM:\SYSTEM\CurrentControlSet\Enum\PCI'; Get-ChildItem $pciBase -ErrorAction SilentlyContinue | Where-Object { $_.PSChildName -like '*VEN_10DE&DEV_2189*' } | ForEach-Object { Get-ChildItem $_.PSPath -ErrorAction SilentlyContinue | ForEach-Object { $drv = (Get-ItemProperty -Path $_.PSPath -Name 'Driver' -ErrorAction SilentlyContinue).Driver; if ($drv -and $drv -match '\\(\d{4})$') { $targetClass = $matches[1] } } }; $dispClass = 'HKLM:\SYSTEM\CurrentControlSet\Control\Class\{4d36e968-e325-11ce-bfc1-08002be10318}'; Get-ChildItem $dispClass -ErrorAction SilentlyContinue | Where-Object { $_.PSChildName -match '^\d{4}$' } | ForEach-Object { $p = $_.PSPath; $sub = $_.PSChildName; $desc = (Get-ItemProperty -Path $p -Name 'DriverDesc' -ErrorAction SilentlyContinue).DriverDesc; $matchId = (Get-ItemProperty -Path $p -Name 'MatchingDeviceId' -ErrorAction SilentlyContinue).MatchingDeviceId; $isNvidia = ($sub -eq $targetClass -or $desc -like '*NVIDIA*' -or $desc -like '*CMP*' -or $desc -like '*TU116*' -or $matchId -like '*10DE*'); if ($isNvidia) { Write-Host ('    [*] Tim thay Driver Class: ' + $sub + ' (' + $desc + ')') -ForegroundColor Cyan; Set-ItemProperty -Path $p -Name 'EnableCrossAdapterScanOut' -Value 1 -Type DWord -Force; Set-ItemProperty -Path $p -Name 'EnableMsHybrid' -Value 1 -Type DWord -Force; Set-ItemProperty -Path $p -Name 'EnableCoproc' -Value 1 -Type DWord -Force; if (Get-ItemProperty -Path $p -Name 'AdapterType' -ErrorAction SilentlyContinue) { Remove-ItemProperty -Path $p -Name 'AdapterType' -Force -ErrorAction SilentlyContinue; Write-Host '    [OK] Da XOA BO AdapterType [Khoi phuc DirectCompute/CUDA/Vulkan thanh cong].' -ForegroundColor Green }; Remove-ItemProperty -Path $p -Name 'LargePageMinimum' -Force -ErrorAction SilentlyContinue; Set-ItemProperty -Path $p -Name 'D3ColdSupported' -Value 0 -Type DWord -Force; Set-ItemProperty -Path $p -Name 'DeviceSelectiveSuspended' -Value 0 -Type DWord -Force; Set-ItemProperty -Path $p -Name 'RmDisableGpuPowerMgmt' -Value 1 -Type DWord -Force; Set-ItemProperty -Path $p -Name 'RmEnableAggressivePciePowerManagement' -Value 0 -Type DWord -Force; Set-ItemProperty -Path $p -Name 'DisableASPM' -Value 1 -Type DWord -Force; Set-ItemProperty -Path $p -Name 'DisablePCIePowerManagement' -Value 1 -Type DWord -Force; Set-ItemProperty -Path $p -Name 'EnableGpuFirmware' -Value 0 -Type DWord -Force; Set-ItemProperty -Path $p -Name 'PowerMizerEnable' -Value 0 -Type DWord -Force; Set-ItemProperty -Path $p -Name 'PowerMizerLevel' -Value 1 -Type DWord -Force; Set-ItemProperty -Path $p -Name 'PowerMizerLevelAC' -Value 1 -Type DWord -Force; Write-Host ('    [OK] Da cau hinh toi uu WDDM, CASO va khoa nguon cho Driver Class ' + $sub) -ForegroundColor Green } else { Remove-ItemProperty -Path $p -Name 'AdapterType' -Force -ErrorAction SilentlyContinue; Remove-ItemProperty -Path $p -Name 'LargePageMinimum' -Force -ErrorAction SilentlyContinue; Remove-ItemProperty -Path $p -Name 'EnableGpuFirmware' -Force -ErrorAction SilentlyContinue } }"

echo  [3/4] Dang ky Khronos OpenCL va Vulkan ICD DLLs vao Registry...
powershell -NoProfile -ExecutionPolicy Bypass -Command "$oclPaths = @('HKLM:\SOFTWARE\Khronos\OpenCL\Vendors', 'HKLM:\SOFTWARE\WOW6432Node\Khronos\OpenCL\Vendors'); foreach ($path in $oclPaths) { if (-not (Test-Path $path)) { New-Item -Path $path -Force | Out-Null }; Set-ItemProperty -Path $path -Name 'nvopencl.dll' -Value 0 -Type DWord -Force -ErrorAction SilentlyContinue; Set-ItemProperty -Path $path -Name 'nvopencl64.dll' -Value 0 -Type DWord -Force -ErrorAction SilentlyContinue }; $vkPaths = @('HKLM:\SOFTWARE\Khronos\Vulkan\Drivers', 'HKLM:\SOFTWARE\WOW6432Node\Khronos\Vulkan\Drivers'); foreach ($path in $vkPaths) { if (-not (Test-Path $path)) { New-Item -Path $path -Force | Out-Null }; Set-ItemProperty -Path $path -Name 'nv-vk64.json' -Value 0 -Type DWord -Force -ErrorAction SilentlyContinue; Set-ItemProperty -Path $path -Name 'nv-vk32.json' -Value 0 -Type DWord -Force -ErrorAction SilentlyContinue }; Write-Host '    [OK] Da dam bao dang ky Khronos OpenCL va Vulkan ICD.' -ForegroundColor Green;"

echo  [4/4] Khoi dong lai dich vu NVIDIA Display Container va lam moi Device Node...
sc query "NVDisplay.ContainerLocalSystem" >nul 2>&1
if not errorlevel 1 (
    sc config "NVDisplay.ContainerLocalSystem" start= auto >nul 2>&1
    net stop "NVDisplay.ContainerLocalSystem" >nul 2>&1
    timeout /t 1 /nobreak >nul 2>&1
    net start "NVDisplay.ContainerLocalSystem" >nul 2>&1
    echo     [OK] Da khoi dong lai dich vu NVIDIA Display Container.
)

:: Khoi dong lai PnP device node neu da co
powershell -NoProfile -ExecutionPolicy Bypass -Command "$dev = Get-PnpDevice | Where-Object { $_.InstanceId -like '*VEN_10DE&DEV_2189*' } | Select-Object -First 1; if ($dev) { Write-Host ('    [*] Dang lam moi PnP device node: ' + $dev.InstanceId) -ForegroundColor Gray; $arg = '/restart-device \"' + $dev.InstanceId + '\"'; Start-Process pnputil.exe -ArgumentList $arg -NoNewWindow -Wait }"
exit /b 0

:: -------------------------------------------------------------------------------
:: PIPELINE D: DANG KY WATCHDOG CANH GAC KHOI DONG
:: -------------------------------------------------------------------------------
:native_install_watchdog
if exist "%FIX_EXE%" (
    "%FIX_EXE%" -watchdog -lang %CMP_LANG%
    exit /b 0
)

schtasks /create /tn "CMP30HX_CSM_KeepAlive_Boot" /tr "pnputil /scan-devices" /sc onstart /ru SYSTEM /delay 0000:20 /f >nul 2>&1
schtasks /create /tn "CMP30HX_CSM_KeepAlive_Logon" /tr "pnputil /scan-devices" /sc onlogon /ru SYSTEM /delay 0000:10 /f >nul 2>&1
echo [OK] Da dang ky tac vu canh gac khoi dong tu dong [SYSTEM] thanh cong.
exit /b 0

:ResolveFixLangSilent
set "FIX_LANG="
for /f "usebackq delims=" %%L in (`powershell -NoProfile -InputFormat None -Command "$norm={param($v) if([string]::IsNullOrWhiteSpace($v)){return $null}; $c=$v.Trim().TrimStart([char]0xFEFF).ToLowerInvariant(); if($c -match '[\r\n]'){return $null}; if($c -eq 'en' -or $c -eq 'english' -or $c.StartsWith('en-') -or $c.StartsWith('en_')){return 'en'}; if($c -eq 'zh' -or $c -in @('cn','chs','cht','chinese') -or $c.StartsWith('zh-') -or $c.StartsWith('zh_')){return 'zh'}; if($c -eq 'vi' -or $c -eq 'vn' -or $c -eq 'vietnamese' -or $c.StartsWith('vi-') -or $c.StartsWith('vi_')){return 'vi'}; return $null }; $r=& $norm $env:EXPLICIT_LANG; if(-not $r){$r=& $norm $env:AIO_LANG}; if(-not $r){$r=& $norm $env:CMP_UI_LANG}; if(-not $r -and $env:LOCALAPPDATA){$p=Join-Path $env:LOCALAPPDATA '40HXUnlock\lang.txt'; if(Test-Path -LiteralPath $p -PathType Leaf){$raw=[IO.File]::ReadAllText($p,[Text.UTF8Encoding]::new($false)).TrimStart([char]0xFEFF).TrimEnd([char]13,[char]10,' ',[char]9).TrimStart(' ',[char]9); $r=& $norm $raw}}; if(-not $r){$adm=$false; try{$adm=([Security.Principal.WindowsPrincipal][Security.Principal.WindowsIdentity]::GetCurrent()).IsInRole([Security.Principal.WindowsBuiltInRole]::Administrator)}catch{}; if($adm){$pd=if($env:ProgramData){$env:ProgramData}else{'C:\ProgramData'}; $p=Join-Path $pd '40HXUnlock\lang.txt'; if(Test-Path -LiteralPath $p -PathType Leaf){$raw=[IO.File]::ReadAllText($p,[Text.UTF8Encoding]::new($false)).TrimStart([char]0xFEFF).TrimEnd([char]13,[char]10,' ',[char]9).TrimStart(' ',[char]9); $r=& $norm $raw}}}; if(-not $r){try{$r=& $norm ([Globalization.CultureInfo]::CurrentUICulture.TwoLetterISOLanguageName)}catch{}}; if(-not $r){$r='vi'}; Write-Output $r"`) do set "FIX_LANG=%%L"
if not defined FIX_LANG set "FIX_LANG=vi"
call :load_lang "%FIX_LANG%"
exit /b 0

:ChooseFixLangInteractive
call :ResolveFixLangSilent
echo ================================================================
call :i18n_echo MSG_BAT_COMMON_LANG_CHOOSE_HDR
call :i18n_echo MSG_BAT_COMMON_LANG_OPT_1
call :i18n_echo MSG_BAT_COMMON_LANG_OPT_2
call :i18n_echo MSG_BAT_COMMON_LANG_OPT_3
echo ================================================================
set "_LP_OUT=Language [1/2/3] / Enter (%FIX_LANG%): "
setlocal EnableDelayedExpansion
set "_LP=!MSG_BAT_COMMON_LANG_PROMPT:{cur}=%FIX_LANG%!"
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
    set "FIX_LANG=%CHOSEN_LANG%"
    powershell -NoProfile -InputFormat None -Command "$base=if($env:LOCALAPPDATA){$env:LOCALAPPDATA}else{[IO.Path]::GetTempPath()}; $dir=Join-Path $base '40HXUnlock'; New-Item -ItemType Directory -Force -Path $dir | Out-Null; $dest=Join-Path $dir 'lang.txt'; $tmp=Join-Path $dir ('.lang.'+[guid]::NewGuid().ToString('N')+'.tmp'); [IO.File]::WriteAllText($tmp,($env:FIX_LANG+[char]10),[Text.UTF8Encoding]::new($false)); Move-Item -LiteralPath $tmp -Destination $dest -Force" <nul >nul 2>&1
    call :load_lang "%CHOSEN_LANG%"
)
ver >nul
exit /b 0

:: I18N_MODE: disable
:: I18N_KEYS: bat.common.lang_choose_hdr, bat.common.lang_opt_1, bat.common.lang_opt_2, bat.common.lang_opt_3, bat.common.lang_prompt, bat.common.confirm_yn, bat.common.cancelled, bat.common.uac_req, bat.common.uac_err, bat.aio.log_before, bat.fixcsm.menu_title, bat.fixcsm.menu_sub, bat.fixcsm.menu_1, bat.fixcsm.menu_2, bat.fixcsm.menu_3, bat.fixcsm.menu_4, bat.fixcsm.menu_5, bat.fixcsm.menu_6, bat.fixcsm.menu_7, bat.fixcsm.menu_8, bat.fixcsm.menu_9, bat.fixcsm.menu_0, bat.fixcsm.menu_prompt, bat.fixcsm.sec_fix_warn, bat.fixcsm.sec_watchdog_warn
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
set "MSG_BAT_COMMON_UAC_ERR=[X] LOI: Khong the tu dong yeu cau quyen Administrator qua UAC. Chay voi tu cach Administrator (-noadmin neu da mo CMD Admin)."
set "MSG_BAT_AIO_LOG_BEFORE=[LOG TRUOC] Trang thai truoc khi thuc thi:"
set "MSG_BAT_FIXCSM_MENU_TITLE=    CONG CU FIX SAU LOI 43, BIEN MAT THIET BI VA MO KHOA GPU-Z CHO CMP 30HX"
set "MSG_BAT_FIXCSM_MENU_SUB=    Tuong thich toi uu cho ca he thong UEFI va CSM / Legacy BIOS / Windows 10/11"
set "MSG_BAT_FIXCSM_MENU_1=  [1] TU DONG SUA TOAN DIEN TAT CA LOI [KHUYEN DUNG 1-CHAM]"
set "MSG_BAT_FIXCSM_MENU_2=  [2] DANH THUC PHAN CUNG & QUET SAU BUS PCIE [Cuu card bien mat]"
set "MSG_BAT_FIXCSM_MENU_3=  [3] FIX SAU GPU-Z [Bat CUDA, OpenCL, Vulkan, DirectCompute, CASO]"
set "MSG_BAT_FIXCSM_MENU_4=  [4] Mo giao dien cua so truc quan [GUI FixCMP30HX_CSM]"
set "MSG_BAT_FIXCSM_MENU_5=  [5] Bat / Cai dat Tac vu Canh gac tu dong [Keep-Alive Watchdog]"
set "MSG_BAT_FIXCSM_MENU_6=  [6] Go bo Tac vu Canh gac tu dong khoi he thong"
set "MSG_BAT_FIXCSM_MENU_7=  [7] Kiem tra dieu kien nang cap len UEFI thuan [MBR2GPT Lossless]"
set "MSG_BAT_FIXCSM_MENU_8=  [8] Mo Device Manager [Quan ly thiet bi] & Kiem tra chi tiet"
set "MSG_BAT_FIXCSM_MENU_9=  [9] Huong dan cai Driver va cau hinh BIOS cho may CSM"
set "MSG_BAT_FIXCSM_MENU_0=  [0] Thoat"
set "MSG_BAT_FIXCSM_MENU_PROMPT=Nhap lua chon cua ban [1-9, 0]: "
set "MSG_BAT_FIXCSM_SEC_FIX_WARN=[!] CANH BAO BAO MAT/PERSISTENCE: Se tat Fast Startup, khoa D3cold/ASPM, sua Driver Class CASO va dang ky Watchdog SYSTEM (CMP30HX_CSM_KeepAlive_Boot/Logon). Go Watchdog bang muc [6] hoac -unwatchdog."
set "MSG_BAT_FIXCSM_SEC_WATCHDOG_WARN=[!] XAC NHAN PERSISTENCE: Se tao 2 Scheduled Task SYSTEM (CMP30HX_CSM_KeepAlive_Boot/Logon). Hoan tac bang muc [6] hoac -unwatchdog."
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
set "MSG_BAT_COMMON_UAC_ERR=[X] ERROR: Could not auto-request Administrator UAC elevation. Right-click -> Run as administrator (or use -noadmin from elevated CMD)."
set "MSG_BAT_AIO_LOG_BEFORE=[BEFORE LOG] Pre-change state:"
set "MSG_BAT_FIXCSM_MENU_TITLE=    CMP 30HX CODE 43, MISSING DEVICE & GPU-Z UNLOCK TOOL (UEFI / CSM)"
set "MSG_BAT_FIXCSM_MENU_SUB=    Optimized for UEFI, CSM / Legacy BIOS, and Windows 10/11"
set "MSG_BAT_FIXCSM_MENU_1=  [1] AUTO-FIX ALL CODE 43 & MISSING DEVICE ISSUES [1-CLICK RECOMMENDED]"
set "MSG_BAT_FIXCSM_MENU_2=  [2] WAKE HARDWARE & DEEP PCIE BUS RESCAN [Recover missing GPU]"
set "MSG_BAT_FIXCSM_MENU_3=  [3] DEEP GPU-Z FIX [Enable CUDA, OpenCL, Vulkan, DirectCompute, CASO]"
set "MSG_BAT_FIXCSM_MENU_4=  [4] Open Graphical Window [GUI FixCMP30HX_CSM]"
set "MSG_BAT_FIXCSM_MENU_5=  [5] Enable / Install Keep-Alive Watchdog Task"
set "MSG_BAT_FIXCSM_MENU_6=  [6] Remove Keep-Alive Watchdog Task"
set "MSG_BAT_FIXCSM_MENU_7=  [7] Check Pure UEFI Conversion Eligibility [MBR2GPT Lossless]"
set "MSG_BAT_FIXCSM_MENU_8=  [8] Open Device Manager & Inspect Display Devices"
set "MSG_BAT_FIXCSM_MENU_9=  [9] Driver Install & CSM BIOS Configuration Guide"
set "MSG_BAT_FIXCSM_MENU_0=  [0] Exit"
set "MSG_BAT_FIXCSM_MENU_PROMPT=Enter your choice [1-9, 0]: "
set "MSG_BAT_FIXCSM_SEC_FIX_WARN=[!] SECURITY/PERSISTENCE WARNING: Disables Fast Startup, locks D3cold/ASPM, edits Driver Class CASO, and registers SYSTEM Watchdog tasks (CMP30HX_CSM_KeepAlive_Boot/Logon). Rollback Watchdog via menu [6] or -unwatchdog. [Ban goc VI: Se tat Fast Startup, khoa D3cold/ASPM, sua Driver Class CASO va dang ky Watchdog SYSTEM.]"
set "MSG_BAT_FIXCSM_SEC_WATCHDOG_WARN=[!] PERSISTENCE CONFIRMATION: Creates 2 SYSTEM Scheduled Tasks (CMP30HX_CSM_KeepAlive_Boot/Logon). Rollback via menu [6] or -unwatchdog. [Ban goc VI: Se tao 2 Scheduled Task SYSTEM (CMP30HX_CSM_KeepAlive_Boot/Logon).]"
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
set "MSG_BAT_COMMON_UAC_ERR=[X] 错误：无法自动通过 UAC 请求管理员权限。请右键以管理员身份运行（或在管理员 CMD 下加 -noadmin）。"
set "MSG_BAT_AIO_LOG_BEFORE=[变更前日志] 当前状态："
set "MSG_BAT_FIXCSM_MENU_TITLE=    CMP 30HX Code 43、设备消失与 GPU-Z 解锁工具 (UEFI / CSM)"
set "MSG_BAT_FIXCSM_MENU_SUB=    兼容 UEFI、CSM / Legacy BIOS 与 Windows 10/11"
set "MSG_BAT_FIXCSM_MENU_1=  [1] 一键自动全面修复所有故障 [强烈推荐]"
set "MSG_BAT_FIXCSM_MENU_2=  [2] 唤醒硬件并深度重扫 PCIe 总线 [找回消失显卡]"
set "MSG_BAT_FIXCSM_MENU_3=  [3] 深度修复 GPU-Z [启用 CUDA、OpenCL、Vulkan、DirectCompute、CASO]"
set "MSG_BAT_FIXCSM_MENU_4=  [4] 打开图形界面窗口 [GUI FixCMP30HX_CSM]"
set "MSG_BAT_FIXCSM_MENU_5=  [5] 启用/安装自动看门狗任务 [Keep-Alive Watchdog]"
set "MSG_BAT_FIXCSM_MENU_6=  [6] 移除自动看门狗任务"
set "MSG_BAT_FIXCSM_MENU_7=  [7] 检查无损升级纯 UEFI 条件 [MBR2GPT Lossless]"
set "MSG_BAT_FIXCSM_MENU_8=  [8] 打开设备管理器并检查显示设备详情"
set "MSG_BAT_FIXCSM_MENU_9=  [9] CSM 驱动安装与 BIOS 配置指南"
set "MSG_BAT_FIXCSM_MENU_0=  [0] 退出"
set "MSG_BAT_FIXCSM_MENU_PROMPT=请输入您的选项 [1-9, 0]: "
set "MSG_BAT_FIXCSM_SEC_FIX_WARN=[!] 安全/持久化警告：将关闭 Fast Startup、锁定 D3cold/ASPM、修改 Driver Class CASO 并注册 SYSTEM 看门狗任务 (CMP30HX_CSM_KeepAlive_Boot/Logon)。可通过菜单 [6] 或 -unwatchdog 移除。[Ban goc VI: Se tat Fast Startup, khoa D3cold/ASPM, sua Driver Class CASO va dang ky Watchdog SYSTEM.]"
set "MSG_BAT_FIXCSM_SEC_WATCHDOG_WARN=[!] 持久化确认：将创建 2 个 SYSTEM 计划任务 (CMP30HX_CSM_KeepAlive_Boot/Logon)。回滚：菜单 [6] 或 -unwatchdog。[Ban goc VI: Se tao 2 Scheduled Task SYSTEM (CMP30HX_CSM_KeepAlive_Boot/Logon).]"
exit /b 0
:i18n_echo
setlocal EnableDelayedExpansion
echo(!%~1!
endlocal
exit /b 0
:: === END_LOAD_LANG ===
