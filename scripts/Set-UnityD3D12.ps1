# Script cấu hình Direct3D 12 (-force-d3d12) cho các Game chạy Unity Engine trên CMP 40HX / 30HX
param(
    [string]$GamePath = "",
    [switch]$ScanDesktop = $true,
    [string]$Lang = ""
)

function Resolve-UnityLang([string]$Explicit) {
    $norm = {
        param($v)
        if ([string]::IsNullOrWhiteSpace($v)) { return $null }
        $c = $v.Trim().TrimStart([char]0xFEFF).ToLowerInvariant()
        if ($c -match '[\r\n]') { return $null }
        if ($c -eq 'en' -or $c -eq 'english' -or $c.StartsWith('en-') -or $c.StartsWith('en_')) { return 'en' }
        if ($c -eq 'zh' -or $c -in @('cn','chs','cht','chinese') -or $c.StartsWith('zh-') -or $c.StartsWith('zh_')) { return 'zh' }
        if ($c -eq 'vi' -or $c -eq 'vn' -or $c -eq 'vietnamese' -or $c.StartsWith('vi-') -or $c.StartsWith('vi_')) { return 'vi' }
        return $null
    }
    foreach ($cand in @($Explicit, $env:AIO_LANG, $env:CMP_UI_LANG)) {
        $r = & $norm $cand
        if ($r) { return $r }
    }
    if ($env:LOCALAPPDATA) {
        $p = Join-Path $env:LOCALAPPDATA '40HXUnlock\lang.txt'
        if (Test-Path -LiteralPath $p -PathType Leaf) {
            $raw = [IO.File]::ReadAllText($p, [Text.UTF8Encoding]::new($false)).TrimStart([char]0xFEFF).TrimEnd([char]13,[char]10,' ',[char]9).TrimStart(' ',[char]9)
            $r = & $norm $raw
            if ($r) { return $r }
        }
    }
    try {
        $r = & $norm ([Globalization.CultureInfo]::CurrentUICulture.TwoLetterISOLanguageName)
        if ($r) { return $r }
    } catch {}
    return 'vi'
}

$activeLang = Resolve-UnityLang $Lang
$uMsgs = @{
    vi = @{
        FoundExe = "  [+] Phát hiện Game Unity: {0}"
        FoundShortcut = "  [*] Game Unity tìm thấy qua Shortcut: {0}"
        Target = "      Mục tiêu: {0}"
        AddedFlag = "      [V] Đã bổ sung tham số -force-d3d12 vào Shortcut thành công!"
        AlreadyFlag = "      [V] Shortcut đã có sẵn tham số -force-d3d12."
        Done = "[V] Hoàn tất quét và cấu hình DirectX 12 cho Game Unity."
    }
    en = @{
        FoundExe = "  [+] Detected Unity game: {0}"
        FoundShortcut = "  [*] Unity game found via Shortcut: {0}"
        Target = "      Target: {0}"
        AddedFlag = "      [V] Added -force-d3d12 argument to Shortcut successfully!"
        AlreadyFlag = "      [V] Shortcut already includes -force-d3d12."
        Done = "[V] Finished scanning and configuring DirectX 12 for Unity games."
    }
    zh = @{
        FoundExe = "  [+] 检测到 Unity 游戏：{0}"
        FoundShortcut = "  [*] 通过快捷方式发现 Unity 游戏：{0}"
        Target = "      目标路径：{0}"
        AddedFlag = "      [V] 已成功将 -force-d3d12 参数添加到快捷方式！"
        AlreadyFlag = "      [V] 快捷方式已包含 -force-d3d12 参数。"
        Done = "[V] 已完成 Unity 游戏的扫描与 DirectX 12 配置。"
    }
}[$activeLang]

$wsh = New-Object -ComObject WScript.Shell
$regGpuPref = 'HKCU:\Software\Microsoft\DirectX\UserGpuPreferences'
if (-not (Test-Path $regGpuPref)) {
    New-Item -Path $regGpuPref -Force | Out-Null
}

function Configure-UnityExe {
    param([string]$ExePath)

    if (-not (Test-Path $ExePath)) { return }
    $dir = Split-Path -Parent $ExePath
    $exeName = [System.IO.Path]::GetFileNameWithoutExtension($ExePath)
    $dataDir = Join-Path $dir "${exeName}_Data"
    $unityCrash = Join-Path $dir "UnityCrashHandler64.exe"
    $unityCrash32 = Join-Path $dir "UnityCrashHandler32.exe"

    $isUnity = (Test-Path $dataDir) -or (Test-Path $unityCrash) -or (Test-Path $unityCrash32)
    if ($isUnity) {
        Write-Host ($uMsgs.FoundExe -f $ExePath) -ForegroundColor Green
        Set-ItemProperty -Path $regGpuPref -Name $ExePath -Value 'GpuPreference=2;' -ErrorAction SilentlyContinue
    }
}

function Add-D3D12ToShortcut {
    param([string]$LnkPath)

    try {
        $shortcut = $wsh.CreateShortcut($LnkPath)
        $target = $shortcut.TargetPath
        if ($target -and (Test-Path $target) -and ($target.EndsWith(".exe", [System.StringComparison]::OrdinalIgnoreCase))) {
            $dir = Split-Path -Parent $target
            $exeName = [System.IO.Path]::GetFileNameWithoutExtension($target)
            $dataDir = Join-Path $dir "${exeName}_Data"
            $unityCrash = Join-Path $dir "UnityCrashHandler64.exe"

            if ((Test-Path $dataDir) -or (Test-Path $unityCrash)) {
                Write-Host ($uMsgs.FoundShortcut -f $LnkPath) -ForegroundColor Cyan
                Write-Host ($uMsgs.Target -f $target)

                $currentArgs = $shortcut.Arguments
                if ($currentArgs -notmatch '-force-d3d12') {
                    $shortcut.Arguments = ("$currentArgs -force-d3d12").Trim()
                    $shortcut.Save()
                    Write-Host $uMsgs.AddedFlag -ForegroundColor Green
                } else {
                    Write-Host $uMsgs.AlreadyFlag -ForegroundColor Yellow
                }

                Configure-UnityExe -ExePath $target
            }
        }
    } catch {
    }
}

if ($GamePath) {
    if ($GamePath.EndsWith(".lnk", [System.StringComparison]::OrdinalIgnoreCase)) {
        Add-D3D12ToShortcut -LnkPath $GamePath
    } elseif ($GamePath.EndsWith(".exe", [System.StringComparison]::OrdinalIgnoreCase)) {
        Configure-UnityExe -ExePath $GamePath
    } elseif (Test-Path $GamePath) {
        Get-ChildItem -Path $GamePath -Filter "*.exe" -Recurse -Depth 2 -ErrorAction SilentlyContinue | ForEach-Object {
            Configure-UnityExe -ExePath $_.FullName
        }
    }
}

if ($ScanDesktop) {
    $desktopDirs = @(
        [Environment]::GetFolderPath('Desktop'),
        [Environment]::GetFolderPath('CommonDesktopDirectory')
    )

    foreach ($d in $desktopDirs) {
        if ($d -and (Test-Path $d)) {
            Get-ChildItem -Path $d -Filter "*.lnk" -ErrorAction SilentlyContinue | ForEach-Object {
                Add-D3D12ToShortcut -LnkPath $_.FullName
            }
        }
    }
}

Write-Host $uMsgs.Done -ForegroundColor Green
