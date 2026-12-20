@echo off
setlocal DisableDelayedExpansion
chcp 65001 >nul
title Thu thập báo cáo VGA - CMP30HXmodtoGEN2

if /i not "%PROCESSOR_ARCHITECTURE%"=="AMD64" (
    if /i not "%PROCESSOR_ARCHITEW6432%"=="AMD64" (
        echo [ERROR] 64-bit Windows 10/11 x64 required / Chi ho tro x64 / 仅支持 64 位 Windows 10/11。
        pause
        exit /b 1
    )
)

set "VGA_BAT_SELF=%~f0"
set "VGA_BAT_DIR=%~dp0"
set "VGA_COLLECTOR_LIB_ONLY=0"

:parse_args
if "%~1"=="" goto args_done
if /i "%~1"=="-SaveOnly" set "VGA_SAVE_ONLY=1"
if /i "%~1"=="-KeepHistory" set "VGA_KEEP_HISTORY=1"
if /i "%~1"=="-DetailedContext" set "VGA_DETAILED_CONTEXT=1"
if /i "%~1"=="-SelectGpu" set "VGA_SELECT_GPU=1"
if /i "%~1"=="-RunLoadTest" set "VGA_RUN_LOAD_TEST=1"
if /i "%~1"=="-TargetBdf" if not "%~2"=="" (
    set "VGA_TARGET_BDF=%~2"
    shift
)
if /i "%~1"=="-IdleSec" if not "%~2"=="" (
    set "VGA_IDLE_SEC=%~2"
    shift
)
if /i "%~1"=="-LoadSec" if not "%~2"=="" (
    set "VGA_LOAD_SEC=%~2"
    shift
)
if /i "%~1"=="-RecoverySec" if not "%~2"=="" (
    set "VGA_RECOVERY_SEC=%~2"
    shift
)
if /i "%~1"=="-FailureSession" if not "%~2"=="" (
    set "VGA_FAILURE_SESSION=%~2"
    shift
)
if /i "%~1"=="-ErrorActionChoice" if not "%~2"=="" (
    set "VGA_ERROR_ACTION=%~2"
    shift
)
if /i "%~1"=="-JsonResultOut" if not "%~2"=="" (
    set "VGA_JSON_RESULT_OUT=%~2"
    shift
)
if /i "%~1"=="-ResendPending" if not "%~2"=="" (
    set "VGA_RESEND_PENDING=%~2"
    shift
)
if /i "%~1"=="-Lang" if not "%~2"=="" (
    set "VGA_LANG=%~2"
    shift
)
if /i "%~1"=="-lang=vi" set "VGA_LANG=vi"
if /i "%~1"=="-lang=en" set "VGA_LANG=en"
if /i "%~1"=="-lang=zh" set "VGA_LANG=zh"
if /i "%~1"=="-Silent" set "VGA_SILENT=1"
if /i "%~1"=="/Silent" set "VGA_SILENT=1"
if /i "%~1"=="-Elevated" set "VGA_ELEVATED=1"
if /i "%~1"=="/Elevated" set "VGA_ELEVATED=1"
if /i "%~1"=="-PromptOnError" set "VGA_PROMPT_ON_ERROR=1"
shift
goto parse_args
:args_done

powershell.exe -NoProfile -Command "& { $raw = [System.IO.File]::ReadAllText($env:VGA_BAT_SELF, [System.Text.Encoding]::UTF8); $m = '# === BEGIN_POWERSHELL ==='; $idx = $raw.LastIndexOf($m); if ($idx -lt 0) { Write-Error 'Không tìm thấy khối PowerShell trong file BAT.'; exit 1 }; $code = $raw.Substring($idx + $m.Length); . ([ScriptBlock]::Create($code)) }"
set "EXIT_CODE=%ERRORLEVEL%"
exit /b %EXIT_CODE%

# === BEGIN_POWERSHELL ===
$ErrorActionPreference = 'Stop'
[Console]::OutputEncoding = New-Object System.Text.UTF8Encoding($false)
$OutputEncoding = [Console]::OutputEncoding

if ($PSVersionTable.PSVersion.Major -lt 5 -or ($PSVersionTable.PSVersion.Major -eq 5 -and $PSVersionTable.PSVersion.Minor -lt 1)) {
    throw 'Yêu cầu Windows PowerShell 5.1 trở lên.'
}
if (-not [Environment]::Is64BitOperatingSystem) {
    throw 'Yêu cầu Windows 10/11 64-bit (x64).'
}

$script:CollectorVersion = '1.1.0'
$script:SchemaVersion = 2
# Khóa định danh client công khai dùng để giới hạn tần suất (anti-spam rate-limit tag) trên Worker.
# Đây KHÔNG phải khóa bí mật cá nhân. Mã nguồn máy chủ công khai tại: worker/vga-reports/src/index.js
# Nếu muốn vô hiệu hóa hoàn toàn tính năng gửi mạng, hãy đổi giá trị $script:SigningKey thành 'REPLACE_WITH_DISABLED'.
$script:AllowedEndpointHost = 'cmp-vga-reports.wellynguyen.workers.dev'
$script:DefaultEndpoint = "https://$($script:AllowedEndpointHost)/v1/reports"
$script:TargetHostname = $script:AllowedEndpointHost
$script:SigningKeyId = 'k1'
$script:SigningKey = 'bEsyUvbb55hLMnm5i8ul/dBC+Eo4iVXPLDNoCuJOrs0='
$script:FallbackIssueUrl = 'https://github.com/ngthaihoc/CMP30HXmodtoGEN2/issues/new?template=vga-report.yml'

$script:GpuProfileDetails = [ordered]@{
    '10DE:1F0B' = [ordered]@{
        id                = '10DE:1F0B'
        name              = 'CMP 40HX (TU106)'
        family            = 'TU106'
        category          = 'cmp'
        target_pcie_gen   = 2
        tensor_applicable = 'unverified'
        identity_note     = $null
    }
    '10DE:2189' = [ordered]@{
        id                = '10DE:2189'
        name              = 'CMP 30HX (TU116)'
        family            = 'TU116'
        category          = 'cmp'
        target_pcie_gen   = 2
        tensor_applicable = 'no'
        identity_note     = $null
    }
    '10DE:1C07' = [ordered]@{
        id                = '10DE:1C07'
        name              = 'P106-100 (GP106)'
        family            = 'GP106'
        category          = 'mining'
        target_pcie_gen   = $null
        tensor_applicable = 'no'
        identity_note     = $null
    }
    '10DE:1C09' = [ordered]@{
        id                = '10DE:1C09'
        name              = 'P106-090 (GP106)'
        family            = 'GP106'
        category          = 'mining'
        target_pcie_gen   = $null
        tensor_applicable = 'no'
        identity_note     = $null
    }
    '10DE:15F8' = [ordered]@{
        id                = '10DE:15F8'
        name              = 'Tesla P100 PCIe 16GB (GP100)'
        family            = 'GP100'
        category          = 'datacenter'
        target_pcie_gen   = 3
        tensor_applicable = 'no'
        identity_note     = 'Xác minh SUBSYS/dạng card trước khi áp định mức 250W'
    }
    '10DE:15F7' = [ordered]@{
        id                = '10DE:15F7'
        name              = 'Tesla P100 PCIe 12GB (GP100)'
        family            = 'GP100'
        category          = 'datacenter'
        target_pcie_gen   = 3
        tensor_applicable = 'no'
        identity_note     = 'Xác minh SUBSYS/dạng card trước khi áp định mức 250W'
    }
    '10DE:15F9' = [ordered]@{
        id                = '10DE:15F9'
        name              = 'Tesla P100 SXM2 (GP100)'
        family            = 'GP100'
        category          = 'datacenter'
        target_pcie_gen   = 3
        tensor_applicable = 'no'
        identity_note     = 'SXM2 dùng baseline công suất/kết nối riêng'
    }
}

$script:GpuProfiles = [ordered]@{}
foreach ($pk in $script:GpuProfileDetails.Keys) {
    $script:GpuProfiles[$pk] = $script:GpuProfileDetails[$pk].name
}

$script:NvidiaRequiredFields = @(
    'name',
    'driver_version',
    'vbios_version',
    'pci.bus_id',
    'pci.device_id',
    'pci.sub_device_id',
    'memory.total',
    'compute_cap',
    'pcie.link.gen.max',
    'pcie.link.gen.gpucurrent',
    'pcie.link.width.max',
    'pcie.link.width.current',
    'temperature.gpu',
    'power.draw',
    'clocks.sm',
    'clocks.mem',
    'clocks.max.sm',
    'pstate'
)

$script:NvidiaExtendedFields = @(
    'power.limit',
    'enforced.power.limit',
    'power.default_limit',
    'power.min_limit',
    'power.max_limit',
    'temperature.gpu.tlimit',
    'temperature.memory',
    'fan.speed',
    'utilization.gpu',
    'utilization.memory',
    'memory.used',
    'memory.free',
    'ecc.mode.current',
    'clocks_throttle_reasons.active',
    'clocks_throttle_reasons.sw_power_cap',
    'clocks_throttle_reasons.hw_slowdown',
    'clocks_throttle_reasons.hw_thermal_slowdown',
    'clocks_throttle_reasons.hw_power_brake_slowdown'
)

$script:NumericNvidiaFields = @{
    'memory.total'            = 'MiB'
    'pcie.link.gen.max'       = 'gen'
    'pcie.link.gen.gpucurrent'= 'gen'
    'pcie.link.width.max'     = 'lanes'
    'pcie.link.width.current' = 'lanes'
    'temperature.gpu'         = 'C'
    'power.draw'              = 'W'
    'clocks.sm'               = 'MHz'
    'clocks.mem'              = 'MHz'
    'clocks.max.sm'           = 'MHz'
    'power.limit'             = 'W'
    'enforced.power.limit'    = 'W'
    'power.default_limit'     = 'W'
    'power.min_limit'         = 'W'
    'power.max_limit'         = 'W'
    'temperature.gpu.tlimit'  = 'C'
    'temperature.memory'      = 'C'
    'fan.speed'               = '%'
    'utilization.gpu'         = '%'
    'utilization.memory'      = '%'
    'memory.used'             = 'MiB'
    'memory.free'             = 'MiB'
}

$script:LastSourceTimestamps = @{
    pnp_utc        = $null
    cim_utc        = $null
    nvidia_smi_utc = $null
    security_utc   = $null
}

function Remove-Pii {
    param([AllowNull()][string]$Text, [switch]$SkipIpv4)
    if ($null -eq $Text -or $Text -eq '') { return '' }
    $out = $Text
    $out = [regex]::Replace($out, '(?i)[A-Za-z]:\\{1,2}Users\\{1,2}(?:[^\\\r\n"''<>|]+\\{1,2})*(?:[^\s\\\r\n"''<>|]+(?:[ \t]+[^\s\\\r\n"''<>|.]+)*?\.[A-Za-z0-9]{1,8}(?=\s|$|["''<>|,;\)\]])|[^\\\r\n"''<>|]+?(?=["''<>|])|[^\\\r\n"''<>|,;\)\]]+)', '[PATH_USER]')
    $out = [regex]::Replace($out, '(?i)(?<![A-Za-z]:)(?<!\\)\\{2}(?:\\{2})?[^\\\s\r\n"''<>|]+(?:[ \t]+[^\\\s\r\n"''<>|]+)*\\{1,2}(?:[^\\\r\n"''<>|]+\\{1,2})*(?:[^\s\\\r\n"''<>|]+(?:[ \t]+[^\s\\\r\n"''<>|.]+)*?\.[A-Za-z0-9]{1,8}(?=\s|$|["''<>|,;\)\]])|[^\\\r\n"''<>|]+?(?=["''<>|])|[^\s\\\r\n"''<>|]+)', '[PATH_USER]')
    $out = [regex]::Replace($out, '(?i)(?:^|(?<=[\s"'':]))/(?:home|Users)/(?:[^/\r\n"''<>|]+/)*(?:[^\s/\r\n"''<>|]+(?:[ \t]+[^\s/\r\n"''<>|.]+)*?\.[A-Za-z0-9]{1,8}(?=\s|$|["''<>|,;\)\]])|[^/\r\n"''<>|]+?(?=["''<>|])|[^\s/\r\n"''<>|]+)', '[PATH_USER]')
    $out = [regex]::Replace($out, '(?i)%USERPROFILE%', '[PATH_USER]')
    $out = [regex]::Replace($out, '(?<![0-9a-fA-F:-])(?:[0-9a-fA-F]{2}[:-]){5}[0-9a-fA-F]{2}(?![0-9a-fA-F:-])', '[MAC]')
    $out = [regex]::Replace($out, '(?:(?<![\w:.])(?!:::)|(?<=\b[A-Za-z][A-Za-z0-9_-]*:))(?:(?:[a-fA-F0-9]{1,4}:(?!:)){2,}|(?:[a-fA-F0-9]{1,4}:(?!:))*[a-fA-F0-9]{1,4}::(?!:)|::(?!:))[a-fA-F0-9:.]*(?:%[a-zA-Z0-9_.~-]+)?(?![A-Za-z0-9_])', {
        param($match)
        $trimmed = $match.Value.TrimEnd('.')
        $trailingDots = $match.Value.Substring($trimmed.Length)
        $baseAddr = ($trimmed -split '%', 2)[0]
        $address = $null
        if ([System.Net.IPAddress]::TryParse($baseAddr, [ref]$address) -and $address.AddressFamily -eq [System.Net.Sockets.AddressFamily]::InterNetworkV6) {
            return '[IPV6]' + $trailingDots
        }
        $colonList = New-Object System.Collections.Generic.List[int]
        for ($ci = 0; $ci -lt $baseAddr.Length; $ci += 1) {
            if ($baseAddr[$ci] -eq ':') { [void]$colonList.Add($ci) }
        }
        $startCi = [Math]::Max(0, $colonList.Count - 9)
        for ($idx = $startCi; $idx -lt $colonList.Count; $idx += 1) {
            $pos = $colonList[$idx]
            $segStart = if ($idx -eq 0) { 0 } else { $colonList[$idx - 1] + 1 }
            $prefixSeg = $baseAddr.Substring($segStart, $pos - $segStart)
            if ($prefixSeg -match '^[A-Za-z][A-Za-z0-9_-]*$') {
                $suffix = $baseAddr.Substring($pos + 1)
                $subAddr = $null
                if ($suffix.Contains(':') -and [System.Net.IPAddress]::TryParse($suffix, [ref]$subAddr) -and $subAddr.AddressFamily -eq [System.Net.Sockets.AddressFamily]::InterNetworkV6) {
                    return $match.Value.Substring(0, $pos + 1) + '[IPV6]' + $trailingDots
                }
            }
        }
        return $match.Value
    })
    if (-not ($SkipIpv4 -and $Text -cmatch '\A[0-9]+(?:\.[0-9]+){1,4}\z')) {
        $out = [regex]::Replace($out, '(?<![.\dA-Za-z])(?:25[0-5]|2[0-4]\d|1\d\d|[1-9]\d|\d)(?:\.(?:25[0-5]|2[0-4]\d|1\d\d|[1-9]\d|\d)){3}(?![.\dA-Za-z])', '[IPV4]')
    }
    $out = [regex]::Replace($out, '(?i)\b(?:MIG-)?GPU-[0-9a-fA-F]{8}-[0-9a-fA-F]{4}-[0-9a-fA-F]{4}-[0-9a-fA-F]{4}-[0-9a-fA-F]{12}\b', '[UUID_GPU]')
    $out = [regex]::Replace($out, '(?i)\b(?:serial(?:\s*(?:number|no|#))?|s/n|sn)\s*[:=]\s*[A-Za-z0-9_-]{4,}', '[SERIAL]')
    return $out
}

function Invoke-RedactReportInPlace {
    param($Node, [string]$Path = 'root')
    if ($null -eq $Node) { return }
    # Keep synced with structured version path regex in scripts/vga-report/report.cjs (checked by scripts/Test-VGA-Collector.ps1).
    $versionPath = '\Aroot\.(?:gpus\[[0-9]+\]\.driver_version|(?:gpus\[[0-9]+\]\.)?nvidia\.fields\.(?:driver_version|vbios_version)|platform\.os_version)(?:\.value)?\z'
    if ($Node -is [System.Collections.IDictionary]) {
        $keys = @($Node.Keys)
        foreach ($k in $keys) {
            $val = $Node[$k]
            $childPath = $Path + '.' + ([string]$k -replace '[.\[\]]', '?')
            if ($val -is [string]) {
                $Node[$k] = Remove-Pii -Text $val -SkipIpv4:($childPath -cmatch $versionPath)
            } elseif ($null -ne $val -and -not ($val.GetType().IsPrimitive -or $val -is [decimal])) {
                Invoke-RedactReportInPlace -Node $val -Path $childPath
            }
        }
        return
    }
    if ($Node -is [System.Collections.IList]) {
        for ($i = 0; $i -lt $Node.Count; $i += 1) {
            $item = $Node[$i]
            if ($item -is [string]) {
                $Node[$i] = Remove-Pii -Text $item
            } elseif ($null -ne $item -and -not ($item.GetType().IsPrimitive -or $item -is [decimal])) {
                Invoke-RedactReportInPlace -Node $item -Path ($Path + '[' + $i + ']')
            }
        }
        return
    }
    if ($Node -is [pscustomobject]) {
        foreach ($p in @($Node.PSObject.Properties)) {
            if ($p.IsSettable) {
                $val = $p.Value
                $childPath = $Path + '.' + ($p.Name -replace '[.\[\]]', '?')
                if ($val -is [string]) {
                    $p.Value = Remove-Pii -Text $val -SkipIpv4:($childPath -cmatch $versionPath)
                } elseif ($null -ne $val -and -not ($val.GetType().IsPrimitive -or $val -is [decimal])) {
                    Invoke-RedactReportInPlace -Node $val -Path $childPath
                }
            }
        }
    }
}

function Redact-ReportObject {
    param($InputObject)
    if ($null -eq $InputObject) { return $null }
    if ($InputObject -is [string]) {
        return (Remove-Pii -Text $InputObject)
    }
    Invoke-RedactReportInPlace -Node $InputObject
    if ($InputObject -is [System.Collections.IList]) {
        return ,$InputObject
    }
    return $InputObject
}

function Test-ReportBasicValidity {
    param($Report)
    if ($null -eq $Report) { return $false }
    if ($Report -isnot [System.Collections.IDictionary] -and $Report -isnot [pscustomobject]) {
        return $false
    }
    $schemaVer = Get-ObjProp $Report 'schema_version'
    if ($schemaVer -notin @(1, 2, [int64]1, [int64]2)) { return $false }
    $uuidPattern = '^[0-9a-fA-F]{8}-[0-9a-fA-F]{4}-[0-9a-fA-F]{4}-[0-9a-fA-F]{4}-[0-9a-fA-F]{12}$'
    $repId = Get-ObjProp $Report 'report_id'
    $expId = Get-ObjProp $Report 'experiment_id'
    if ([string]::IsNullOrWhiteSpace([string]$repId) -or ([string]$repId -notmatch $uuidPattern)) { return $false }
    if ([string]::IsNullOrWhiteSpace([string]$expId) -or ([string]$expId -notmatch $uuidPattern)) { return $false }
    $created = Get-ObjProp $Report 'created_utc'
    if ([string]::IsNullOrWhiteSpace([string]$created)) { return $false }
    $gpusProp = if ($Report -is [System.Collections.IDictionary]) {
        if ($Report.Contains('gpus')) { [pscustomobject]@{ Exists = $true; Value = $Report['gpus'] } } else { $null }
    } else {
        $p = $Report.PSObject.Properties['gpus']
        if ($p) { [pscustomobject]@{ Exists = $true; Value = $p.Value } } else { $null }
    }
    if ($null -eq $gpusProp -or $null -eq $gpusProp.Value) { return $false }
    if ($gpusProp.Value -isnot [System.Collections.IList]) { return $false }
    foreach ($reqKey in @('nvidia', 'pcie', 'platform', 'context')) {
        if ($null -eq (Get-ObjProp $Report $reqKey)) { return $false }
    }
    return $true
}

function ConvertTo-SanitizedReportJson {
    param([Parameter(Mandatory = $true)]$Report)
    $obj = $Report
    if ($Report -is [string]) {
        try {
            $obj = $Report | ConvertFrom-Json -ErrorAction Stop
        } catch {
            return [pscustomobject]@{
                Ok       = $false
                Object   = $null
                JsonText = $null
                Reason   = 'Báo cáo chờ cục bộ không phải JSON hợp lệ (đã giữ tệp trên máy, không gửi).'
            }
        }
    }
    if (-not (Test-ReportBasicValidity -Report $obj)) {
        return [pscustomobject]@{
            Ok       = $false
            Object   = $null
            JsonText = $null
            Reason   = 'Báo cáo chờ cục bộ sai cấu trúc/schema cơ bản (đã giữ tệp trên máy, không gửi).'
        }
    }
    [void](Redact-ReportObject -InputObject $obj)
    $jsonText = $obj | ConvertTo-Json -Depth 12
    return [pscustomobject]@{
        Ok       = $true
        Object   = $obj
        JsonText = $jsonText
        Reason   = $null
    }
}

function New-ReportField {
    param(
        $Value,
        [string]$Source,
        [AllowNull()][string]$Unit = $null,
        [string]$Status = 'ok',
        [switch]$VersionField
    )
    if ($Status -ne 'ok') {
        return [ordered]@{
            value  = $null
            source = $Source
            unit   = $Unit
            status = $Status
        }
    }
    if ($null -eq $Value) {
        return [ordered]@{
            value  = $null
            source = $Source
            unit   = $Unit
            status = 'unsupported'
        }
    }
    if ($Value -is [string]) {
        $trimmed = $Value.Trim()
        if ($trimmed -eq '' -or $trimmed -eq '[N/A]' -or $trimmed -eq '[Not Supported]' -or $trimmed -eq 'N/A') {
            return [ordered]@{
                value  = $null
                source = $Source
                unit   = $Unit
                status = 'unsupported'
            }
        }
        $clean = Remove-Pii -Text $trimmed -SkipIpv4:($VersionField -and $Value -cmatch '\A[0-9]+(?:\.[0-9]+){1,4}\z')
        if ($clean.Length -gt 500) {
            $clean = $clean.Substring(0, 500)
        }
        return [ordered]@{
            value  = $clean
            source = $Source
            unit   = $Unit
            status = 'ok'
        }
    }
    return [ordered]@{
        value  = $Value
        source = $Source
        unit   = $Unit
        status = 'ok'
    }
}

function Normalize-Bdf {
    param([AllowNull()][string]$BusId)
    if ([string]::IsNullOrWhiteSpace($BusId)) { return $null }
    $t = $BusId.Trim().ToLowerInvariant()
    if ($t -match '^0000([0-9a-f]{4}:[0-9a-f]{2}:[0-9a-f]{2}\.[0-7])$') {
        return $Matches[1]
    }
    if ($t -match '^([0-9a-f]{4}:[0-9a-f]{2}:[0-9a-f]{2}\.[0-7])$') {
        return $Matches[1]
    }
    if ($t -match '^([0-9a-f]{2}:[0-9a-f]{2}\.[0-7])$') {
        return "0000:$($Matches[1])"
    }
    return $t
}

function Get-RawCimDisplayDevices {
    try {
        return @(Get-CimInstance -ClassName Win32_VideoController -ErrorAction Stop | Select-Object Name, PNPDeviceID, DriverVersion, Status, ConfigManagerErrorCode)
    } catch {
        return @()
    }
}

function Get-RawPnpDisplayDevices {
    try {
        return @(Get-PnpDevice -Class Display -PresentOnly -ErrorAction Stop | Select-Object InstanceId, FriendlyName, Status)
    } catch {
        return @()
    }
}

function Get-RawPnpDeviceProperties {
    param([string]$InstanceId)
    try {
        return @(Get-PnpDeviceProperty -InstanceId $InstanceId -ErrorAction Stop | Select-Object KeyName, Data)
    } catch {
        return @()
    }
}

function Get-RawPnpDeviceByInstanceId {
    param([string]$InstanceId)
    if ([string]::IsNullOrWhiteSpace($InstanceId)) { return $null }
    try {
        return (Get-PnpDevice -InstanceId $InstanceId -ErrorAction Stop | Select-Object -First 1 InstanceId, FriendlyName, Status)
    } catch {
        return $null
    }
}

function Get-RawPowerCfgAspm {
    try {
        $run = Invoke-ExternalCommandWithTimeout -FilePath 'powercfg.exe' -Arguments @('/query', 'SCHEME_CURRENT', 'SUB_PCIEXPRESS', 'ee12f906-d277-404b-b6da-e5fa1a576df5') -TimeoutMs 5000
        if ($run -and -not $run.TimedOut -and $run.ExitCode -eq 0) {
            return ([string]$run.Output)
        }
    } catch {}
    return $null
}

function Get-RawNvidiaXml {
    $exe = Find-NvidiaSmiExecutable
    if (-not $exe) { return $null }
    try {
        $run = Invoke-ExternalCommandWithTimeout -FilePath $exe -Arguments @('-q', '-x') -TimeoutMs 8000
        if ($run -and -not $run.TimedOut -and $run.ExitCode -eq 0) {
            return ([string]$run.Output)
        }
    } catch {}
    return $null
}

function Get-RawCimDeviceMemoryRanges {
    param([AllowNull()][string]$PnpDeviceId)
    if ([string]::IsNullOrWhiteSpace($PnpDeviceId)) { return @() }
    try {
        $escapedId = $PnpDeviceId.Replace('\', '\\').Replace('''', '\''')
        $ent = Get-CimInstance -ClassName 'Win32_PnPEntity' -Filter "PNPDeviceID='$escapedId'" -ErrorAction Stop | Select-Object -First 1
        if ($ent) {
            return @(Get-CimAssociatedInstance -InputObject $ent -ResultClassName 'Win32_DeviceMemoryAddress' -ErrorAction Stop | Select-Object StartingAddress, EndingAddress)
        }
    } catch {}
    return @()
}

function Get-RawPlatformInfo {
    $cpuName = $null
    $board = $null
    $bios = $null
    $os = $null
    try {
        $c = Get-CimInstance -ClassName Win32_Processor -ErrorAction Stop | Select-Object -First 1 Name
        if ($c -and $c.Name) { $cpuName = $c.Name.Trim() }
    } catch {}
    try {
        $b = Get-CimInstance -ClassName Win32_BaseBoard -ErrorAction Stop | Select-Object -First 1 Manufacturer, Product
        if ($b) {
            $parts = @($b.Manufacturer, $b.Product) | Where-Object { -not [string]::IsNullOrWhiteSpace($_) } | ForEach-Object { $_.Trim() }
            if ($parts.Count -gt 0) { $board = ($parts -join ' ') }
        }
    } catch {}
    try {
        $bi = Get-CimInstance -ClassName Win32_BIOS -ErrorAction Stop | Select-Object -First 1 SMBIOSBIOSVersion
        if ($bi -and $bi.SMBIOSBIOSVersion) { $bios = $bi.SMBIOSBIOSVersion.Trim() }
    } catch {}
    try {
        $o = Get-CimInstance -ClassName Win32_OperatingSystem -ErrorAction Stop | Select-Object -First 1 Version, BuildNumber
        if ($o -and $o.Version) { $os = $o.Version.Trim() }
        elseif ($o -and $o.BuildNumber) { $os = $o.BuildNumber.Trim() }
    } catch {}
    return [pscustomobject]@{
        Cpu       = $cpuName
        Mainboard = $board
        Bios      = $bios
        OsBuild   = $os
    }
}

function Parse-PciIdsFromInstanceId {
    param([AllowNull()][string]$InstanceId)
    $ven = $null; $dev = $null; $subsys = $null; $rev = $null
    if ($InstanceId) {
        if ($InstanceId -match 'VEN_([0-9A-Fa-f]{4})') { $ven = $Matches[1].ToUpperInvariant() }
        if ($InstanceId -match 'DEV_([0-9A-Fa-f]{4})') { $dev = $Matches[1].ToUpperInvariant() }
        if ($InstanceId -match 'SUBSYS_([0-9A-Fa-f]{8})') { $subsys = $Matches[1].ToUpperInvariant() }
        if ($InstanceId -match 'REV_([0-9A-Fa-f]{2})') { $rev = $Matches[1].ToUpperInvariant() }
    }
    return [pscustomobject]@{ Vendor = $ven; Device = $dev; Subsys = $subsys; Revision = $rev }
}

function Get-VgaInventory {
    $cimList = @(Get-RawCimDisplayDevices)
    $script:LastSourceTimestamps['cim_utc'] = (Get-Date).ToUniversalTime().ToString('yyyy-MM-ddTHH:mm:ssZ')
    $pnpList = @(Get-RawPnpDisplayDevices)
    $script:LastSourceTimestamps['pnp_utc'] = (Get-Date).ToUniversalTime().ToString('yyyy-MM-ddTHH:mm:ssZ')

    $cimById = @{}
    foreach ($c in $cimList) {
        if ($c -and $c.PNPDeviceID) {
            $cimById[$c.PNPDeviceID.ToUpperInvariant()] = $c
        }
    }

    $seenIds = @{}
    $records = @()

    foreach ($p in $pnpList) {
        if (-not $p -or -not $p.InstanceId) { continue }
        $key = $p.InstanceId.ToUpperInvariant()
        $seenIds[$key] = $true
        $cim = if ($cimById.ContainsKey($key)) { $cimById[$key] } else { $null }
        $propMap = @{}
        $propError = $false
        try {
            $props = @(Get-RawPnpDeviceProperties -InstanceId $p.InstanceId)
            foreach ($pr in $props) {
                if ($pr -and $pr.KeyName) { $propMap[$pr.KeyName] = $pr.Data }
            }
        } catch {
            $propError = $true
        }
        $records += [pscustomobject]@{
            InstanceId = $p.InstanceId
            Pnp        = $p
            Cim        = $cim
            Props      = $propMap
            PropError  = $propError
        }
    }

    foreach ($c in $cimList) {
        if (-not $c -or -not $c.PNPDeviceID) { continue }
        $key = $c.PNPDeviceID.ToUpperInvariant()
        if (-not $seenIds.ContainsKey($key)) {
            $records += [pscustomobject]@{
                InstanceId = $c.PNPDeviceID
                Pnp        = $null
                Cim        = $c
                Props      = @{}
                PropError  = $false
            }
        }
    }

    $gpus = @()
    foreach ($rec in $records) {
        $ids = Parse-PciIdsFromInstanceId -InstanceId $rec.InstanceId
        $propMap = $rec.Props
        $propErr = [bool]$rec.PropError

        $nameVal = $null; $nameSrc = 'pnp'
        if ($rec.Cim -and -not [string]::IsNullOrWhiteSpace($rec.Cim.Name)) {
            $nameVal = $rec.Cim.Name
            $nameSrc = 'cim'
        } elseif ($rec.Pnp -and -not [string]::IsNullOrWhiteSpace($rec.Pnp.FriendlyName)) {
            $nameVal = $rec.Pnp.FriendlyName
            $nameSrc = 'pnp'
        }

        $pnpStatusVal = $null
        if ($rec.Pnp -and $rec.Pnp.Status) { $pnpStatusVal = [string]$rec.Pnp.Status }
        elseif ($rec.Cim -and $rec.Cim.Status) { $pnpStatusVal = [string]$rec.Cim.Status }

        try {
            $bdfStr = $null
            if ($propMap.ContainsKey('DEVPKEY_Device_BusNumber') -and $null -ne $propMap['DEVPKEY_Device_BusNumber'] -and $propMap.ContainsKey('DEVPKEY_Device_Address') -and $null -ne $propMap['DEVPKEY_Device_Address']) {
                $busNum = [int]$propMap['DEVPKEY_Device_BusNumber']
                $addrVal = [int]$propMap['DEVPKEY_Device_Address']
                $devNum = ($addrVal -shr 16) -band 0x1F
                $fnNum = $addrVal -band 0x07
                $bdfStr = ('0000:{0:x2}:{1:x2}.{2}' -f $busNum, $devNum, $fnNum)
            } elseif ($propMap.ContainsKey('DEVPKEY_Device_LocationInfo') -and $propMap['DEVPKEY_Device_LocationInfo'] -match '(\d+)\D+(\d+)\D+(\d+)') {
                $bdfStr = ('0000:{0:x2}:{1:x2}.{2}' -f [int]$Matches[1], [int]$Matches[2], [int]$Matches[3])
            }

            $drvVal = $null; $drvSrc = 'cim'
            if ($rec.Cim -and -not [string]::IsNullOrWhiteSpace($rec.Cim.DriverVersion)) {
                $drvVal = [string]$rec.Cim.DriverVersion
                $drvSrc = 'cim'
            } elseif ($propMap.ContainsKey('DEVPKEY_Device_DriverVersion') -and -not [string]::IsNullOrWhiteSpace([string]$propMap['DEVPKEY_Device_DriverVersion'])) {
                $drvVal = [string]$propMap['DEVPKEY_Device_DriverVersion']
                $drvSrc = 'pnp'
            }

            $maxGen = if ($propMap.ContainsKey('DEVPKEY_PciDevice_MaxLinkSpeed') -and $null -ne $propMap['DEVPKEY_PciDevice_MaxLinkSpeed']) { [int]$propMap['DEVPKEY_PciDevice_MaxLinkSpeed'] } else { $null }
            $curGen = if ($propMap.ContainsKey('DEVPKEY_PciDevice_CurrentLinkSpeed') -and $null -ne $propMap['DEVPKEY_PciDevice_CurrentLinkSpeed']) { [int]$propMap['DEVPKEY_PciDevice_CurrentLinkSpeed'] } else { $null }
            $maxW = if ($propMap.ContainsKey('DEVPKEY_PciDevice_MaxLinkWidth') -and $null -ne $propMap['DEVPKEY_PciDevice_MaxLinkWidth']) { [int]$propMap['DEVPKEY_PciDevice_MaxLinkWidth'] } else { $null }
            $curW = if ($propMap.ContainsKey('DEVPKEY_PciDevice_CurrentLinkWidth') -and $null -ne $propMap['DEVPKEY_PciDevice_CurrentLinkWidth']) { [int]$propMap['DEVPKEY_PciDevice_CurrentLinkWidth'] } else { $null }

            if ($curGen -eq 0) { $curGen = $null }
            if ($maxGen -eq 0) { $maxGen = $null }
            if ($curW -eq 0) { $curW = $null }
            if ($maxW -eq 0) { $maxW = $null }

            $drvProvider = if ($propMap.ContainsKey('DEVPKEY_Device_DriverProvider') -and -not [string]::IsNullOrWhiteSpace([string]$propMap['DEVPKEY_Device_DriverProvider'])) { [string]$propMap['DEVPKEY_Device_DriverProvider'] } else { $null }
            $drvDateStr = $null
            if ($propMap.ContainsKey('DEVPKEY_Device_DriverDate') -and $null -ne $propMap['DEVPKEY_Device_DriverDate']) {
                $rawDate = $propMap['DEVPKEY_Device_DriverDate']
                if ($rawDate -is [datetime]) {
                    $drvDateStr = $rawDate.ToString('yyyy-MM-dd')
                } elseif ($rawDate -is [DateTimeOffset]) {
                    $drvDateStr = $rawDate.DateTime.ToString('yyyy-MM-dd')
                } else {
                    $parsedDate = [datetime]::MinValue
                    if ([datetime]::TryParse([string]$rawDate, [ref]$parsedDate)) {
                        $drvDateStr = $parsedDate.ToString('yyyy-MM-dd')
                    }
                }
            }
            $infName = $null
            if ($propMap.ContainsKey('DEVPKEY_Device_DriverInfPath') -and -not [string]::IsNullOrWhiteSpace([string]$propMap['DEVPKEY_Device_DriverInfPath'])) {
                $infName = [System.IO.Path]::GetFileName(([string]$propMap['DEVPKEY_Device_DriverInfPath']).Trim())
            }
            $drvService = if ($propMap.ContainsKey('DEVPKEY_Device_Service') -and -not [string]::IsNullOrWhiteSpace([string]$propMap['DEVPKEY_Device_Service'])) { [string]$propMap['DEVPKEY_Device_Service'] } else { $null }
            $problemCode = $null; $problemSrc = 'pnp'
            if ($propMap.ContainsKey('DEVPKEY_Device_ProblemCode') -and $null -ne $propMap['DEVPKEY_Device_ProblemCode']) {
                $problemCode = [int]$propMap['DEVPKEY_Device_ProblemCode']
            } elseif ($rec.Cim -and $null -ne $rec.Cim.ConfigManagerErrorCode) {
                $problemCode = [int]$rec.Cim.ConfigManagerErrorCode
                $problemSrc = 'cim'
            }
            $locPath = $null
            if ($propMap.ContainsKey('DEVPKEY_Device_LocationPaths') -and $null -ne $propMap['DEVPKEY_Device_LocationPaths']) {
                $lpRaw = @($propMap['DEVPKEY_Device_LocationPaths']) | Where-Object { -not [string]::IsNullOrWhiteSpace([string]$_) } | Select-Object -First 1
                if ($lpRaw) { $locPath = [string]$lpRaw }
            }

            $bdfField = if ($propErr -and $null -eq $bdfStr) { New-ReportField -Value $null -Source 'pnp' -Status 'error' } else { New-ReportField -Value $bdfStr -Source 'pnp' }
            $pcieStatus = if ($propErr) { 'error' } else { 'ok' }
            $drvDetailStatus = if ($propErr) { 'error' } else { 'ok' }

            $gpus += [pscustomobject]@{
                bdf            = $bdfField
                vendor_id      = New-ReportField -Value $ids.Vendor -Source 'pnp'
                device_id      = New-ReportField -Value $ids.Device -Source 'pnp'
                subsystem_id   = New-ReportField -Value $ids.Subsys -Source 'pnp'
                revision       = New-ReportField -Value $ids.Revision -Source 'pnp'
                name           = New-ReportField -Value $nameVal -Source $nameSrc
                pnp_status     = New-ReportField -Value $pnpStatusVal -Source 'pnp'
                driver_version = if ($propErr -and $null -eq $drvVal) { New-ReportField -Value $null -Source 'pnp' -Status 'error' } else { New-ReportField -Value $drvVal -Source $drvSrc -VersionField }
                profile        = Get-GpuProfileDetails -VendorId $ids.Vendor -DeviceId $ids.Device -Name $nameVal
                driver         = [ordered]@{
                    provider      = if ($propErr -and $null -eq $drvProvider) { New-ReportField -Value $null -Source 'pnp' -Status 'error' } else { New-ReportField -Value $drvProvider -Source 'pnp' }
                    date          = if ($propErr -and $null -eq $drvDateStr) { New-ReportField -Value $null -Source 'pnp' -Status 'error' } else { New-ReportField -Value $drvDateStr -Source 'pnp' }
                    inf_name      = if ($propErr -and $null -eq $infName) { New-ReportField -Value $null -Source 'pnp' -Status 'error' } else { New-ReportField -Value $infName -Source 'pnp' }
                    service       = if ($propErr -and $null -eq $drvService) { New-ReportField -Value $null -Source 'pnp' -Status 'error' } else { New-ReportField -Value $drvService -Source 'pnp' }
                    problem_code  = if ($propErr -and $null -eq $problemCode) { New-ReportField -Value $null -Source 'pnp' -Status 'error' } else { New-ReportField -Value $problemCode -Source $problemSrc }
                    location_path = if ($propErr -and $null -eq $locPath) { New-ReportField -Value $null -Source 'pnp' -Status 'error' } else { New-ReportField -Value $locPath -Source 'pnp' }
                }
                pcie           = [ordered]@{
                    max_gen       = if ($propErr -and $null -eq $maxGen) { New-ReportField -Value $null -Source 'pnp' -Unit 'gen' -Status $pcieStatus } else { New-ReportField -Value $maxGen -Source 'pnp' -Unit 'gen' }
                    current_gen   = if ($propErr -and $null -eq $curGen) { New-ReportField -Value $null -Source 'pnp' -Unit 'gen' -Status $pcieStatus } else { New-ReportField -Value $curGen -Source 'pnp' -Unit 'gen' }
                    max_width     = if ($propErr -and $null -eq $maxW) { New-ReportField -Value $null -Source 'pnp' -Unit 'lanes' -Status $pcieStatus } else { New-ReportField -Value $maxW -Source 'pnp' -Unit 'lanes' }
                    current_width = if ($propErr -and $null -eq $curW) { New-ReportField -Value $null -Source 'pnp' -Unit 'lanes' -Status $pcieStatus } else { New-ReportField -Value $curW -Source 'pnp' -Unit 'lanes' }
                }
                nvidia         = $null
                instance_id    = $rec.InstanceId
            }
        } catch {
            $gpus += [pscustomobject]@{
                bdf            = New-ReportField -Value $null -Source 'pnp' -Status 'error'
                vendor_id      = New-ReportField -Value $ids.Vendor -Source 'pnp'
                device_id      = New-ReportField -Value $ids.Device -Source 'pnp'
                subsystem_id   = New-ReportField -Value $ids.Subsys -Source 'pnp'
                revision       = New-ReportField -Value $ids.Revision -Source 'pnp'
                name           = New-ReportField -Value $nameVal -Source $nameSrc
                pnp_status     = New-ReportField -Value $pnpStatusVal -Source 'pnp'
                driver_version = New-ReportField -Value $null -Source 'pnp' -Status 'error'
                profile        = Get-GpuProfileDetails -VendorId $ids.Vendor -DeviceId $ids.Device -Name $nameVal
                driver         = [ordered]@{
                    provider      = New-ReportField -Value $null -Source 'pnp' -Status 'error'
                    date          = New-ReportField -Value $null -Source 'pnp' -Status 'error'
                    inf_name      = New-ReportField -Value $null -Source 'pnp' -Status 'error'
                    service       = New-ReportField -Value $null -Source 'pnp' -Status 'error'
                    problem_code  = New-ReportField -Value $null -Source 'pnp' -Status 'error'
                    location_path = New-ReportField -Value $null -Source 'pnp' -Status 'error'
                }
                pcie           = [ordered]@{
                    max_gen       = New-ReportField -Value $null -Source 'pnp' -Unit 'gen' -Status 'error'
                    current_gen   = New-ReportField -Value $null -Source 'pnp' -Unit 'gen' -Status 'error'
                    max_width     = New-ReportField -Value $null -Source 'pnp' -Unit 'lanes' -Status 'error'
                    current_width = New-ReportField -Value $null -Source 'pnp' -Unit 'lanes' -Status 'error'
                }
                nvidia         = $null
                instance_id    = $rec.InstanceId
            }
        }
    }
    return $gpus
}

function Find-NvidiaSmiExecutable {
    $cmd = Get-Command -Name 'nvidia-smi.exe' -ErrorAction SilentlyContinue
    if ($cmd -and $cmd.Source) { return $cmd.Source }
    $sysCandidate = Join-Path -Path $env:SystemRoot -ChildPath 'System32\nvidia-smi.exe'
    if (Test-Path -LiteralPath $sysCandidate) { return $sysCandidate }
    $nvSmiCandidate = Join-Path -Path $env:ProgramFiles -ChildPath 'NVIDIA Corporation\NVSMI\nvidia-smi.exe'
    if (Test-Path -LiteralPath $nvSmiCandidate) { return $nvSmiCandidate }
    return $null
}

function Invoke-NvidiaSmiRaw {
    param([string[]]$Arguments)
    $exe = Find-NvidiaSmiExecutable
    if (-not $exe) {
        return [pscustomobject]@{ ExitCode = -1; Output = '' }
    }
    $out = & $exe @Arguments 2>&1 | Out-String
    return [pscustomobject]@{ ExitCode = $LASTEXITCODE; Output = $out }
}

function Get-NvidiaSupportedFields {
    $exe = Find-NvidiaSmiExecutable
    if (-not $exe) { return @() }
    $res = Invoke-NvidiaSmiRaw -Arguments @('--help-query-gpu')
    if (-not $res -or $res.ExitCode -ne 0 -or [string]::IsNullOrWhiteSpace($res.Output)) {
        return @()
    }
    $supported = New-Object System.Collections.Generic.HashSet[string]
    $lines = $res.Output -split "`r?`n"
    foreach ($line in $lines) {
        $trimmed = $line.Trim()
        if ($trimmed.StartsWith('"')) {
            foreach ($m in [regex]::Matches($trimmed, '"([a-z0-9_.]+)"')) {
                [void]$supported.Add($m.Groups[1].Value)
            }
        } elseif ($trimmed -match '^([a-z0-9_.]+)\s*$') {
            [void]$supported.Add($Matches[1])
        }
    }
    return @($supported)
}

function Convert-NvidiaCellToField {
    param([string]$FieldName, [AllowNull()][string]$RawValue)
    $unit = if ($script:NumericNvidiaFields.ContainsKey($FieldName)) { $script:NumericNvidiaFields[$FieldName] } else { $null }
    if ($null -eq $RawValue) {
        return New-ReportField -Value $null -Source 'nvidia-smi' -Unit $unit -Status 'unsupported'
    }
    $t = $RawValue.Trim()
    if ($t -eq '' -or $t -eq '[N/A]' -or $t -eq '[Not Supported]' -or $t -eq 'N/A' -or $t -eq '[Unknown Error]') {
        return New-ReportField -Value $null -Source 'nvidia-smi' -Unit $unit -Status 'unsupported'
    }
    if ($FieldName -eq 'pci.bus_id') {
        $t = Normalize-Bdf -BusId $t
    }
    if ($script:NumericNvidiaFields.ContainsKey($FieldName)) {
        $num = 0.0
        if ([double]::TryParse($t, [System.Globalization.NumberStyles]::Float, [System.Globalization.CultureInfo]::InvariantCulture, [ref]$num)) {
            if ($FieldName -in @('memory.total','pcie.link.gen.max','pcie.link.gen.gpucurrent','pcie.link.width.max','pcie.link.width.current','clocks.sm','clocks.mem','clocks.max.sm','fan.speed','utilization.gpu','utilization.memory','memory.used','memory.free')) {
                return New-ReportField -Value ([int][Math]::Round($num)) -Source 'nvidia-smi' -Unit $unit -Status 'ok'
            }
            return New-ReportField -Value $num -Source 'nvidia-smi' -Unit $unit -Status 'ok'
        }
        return New-ReportField -Value $null -Source 'nvidia-smi' -Unit $unit -Status 'unsupported'
    }
    return New-ReportField -Value $t -Source 'nvidia-smi' -Unit $unit -Status 'ok' -VersionField:($FieldName -cin @('driver_version', 'vbios_version') -and $RawValue -cmatch '\A[0-9]+(?:\.[0-9]+){1,4}\z')
}

function New-EmptyNvidiaExtendedBlock {
    param([string]$Status = 'unsupported')
    $extended = [ordered]@{}
    $extMissing = New-Object 'System.Collections.Generic.List[string]'
    foreach ($k in $script:NvidiaExtendedFields) {
        $unit = if ($script:NumericNvidiaFields.ContainsKey($k)) { $script:NumericNvidiaFields[$k] } else { $null }
        $extended[$k] = New-ReportField -Value $null -Source 'nvidia-smi' -Unit $unit -Status $Status
        [void]$extMissing.Add($k)
    }
    return [ordered]@{
        extended         = $extended
        extended_missing = $extMissing.ToArray()
    }
}

function Build-NvidiaExtendedFromMap {
    param([hashtable]$RawMap)
    $extended = [ordered]@{}
    $extMissing = New-Object 'System.Collections.Generic.List[string]'
    foreach ($k in $script:NvidiaExtendedFields) {
        if ($RawMap.ContainsKey($k)) {
            $f = Convert-NvidiaCellToField -FieldName $k -RawValue $RawMap[$k]
        } else {
            $unit = if ($script:NumericNvidiaFields.ContainsKey($k)) { $script:NumericNvidiaFields[$k] } else { $null }
            $f = New-ReportField -Value $null -Source 'nvidia-smi' -Unit $unit -Status 'unsupported'
        }
        $extended[$k] = $f
        if ($f.status -ne 'ok') {
            [void]$extMissing.Add($k)
        }
    }
    return [ordered]@{
        extended         = $extended
        extended_missing = $extMissing.ToArray()
    }
}

function New-EmptyNvidiaBlock {
    param([string]$Status = 'skipped')
    $fields = [ordered]@{}
    $missing = New-Object 'System.Collections.Generic.List[string]'
    foreach ($k in $script:NvidiaRequiredFields) {
        $unit = if ($script:NumericNvidiaFields.ContainsKey($k)) { $script:NumericNvidiaFields[$k] } else { $null }
        $fields[$k] = New-ReportField -Value $null -Source 'nvidia-smi' -Unit $unit -Status $Status
        [void]$missing.Add($k)
    }
    $extObj = New-EmptyNvidiaExtendedBlock -Status $Status
    return [ordered]@{
        complete         = $false
        missing          = $missing.ToArray()
        fields           = $fields
        extended         = $extObj.extended
        extended_missing = $extObj.extended_missing
    }
}

function Build-NvidiaBlockFromMap {
    param([hashtable]$RawMap)
    $fields = [ordered]@{}
    $missing = New-Object 'System.Collections.Generic.List[string]'
    foreach ($k in $script:NvidiaRequiredFields) {
        if ($RawMap.ContainsKey($k)) {
            $f = Convert-NvidiaCellToField -FieldName $k -RawValue $RawMap[$k]
        } else {
            $unit = if ($script:NumericNvidiaFields.ContainsKey($k)) { $script:NumericNvidiaFields[$k] } else { $null }
            $f = New-ReportField -Value $null -Source 'nvidia-smi' -Unit $unit -Status 'unsupported'
        }
        $fields[$k] = $f
        if ($f.status -ne 'ok') {
            [void]$missing.Add($k)
        }
    }
    return [ordered]@{
        complete = ($missing.Count -eq 0)
        missing  = $missing.ToArray()
        fields   = $fields
    }
}

function Get-GpuProfileDetails {
    param(
        [AllowNull()][string]$VendorId,
        [AllowNull()][string]$DeviceId,
        [AllowNull()][string]$Name = $null
    )
    if (-not [string]::IsNullOrWhiteSpace($VendorId) -and -not [string]::IsNullOrWhiteSpace($DeviceId)) {
        $key = '{0}:{1}' -f $VendorId.Trim().ToUpperInvariant(), $DeviceId.Trim().ToUpperInvariant()
        if ($script:GpuProfileDetails.Contains($key)) {
            $src = $script:GpuProfileDetails[$key]
            return [ordered]@{
                id                = $src.id
                name              = $src.name
                family            = $src.family
                category          = $src.category
                target_pcie_gen   = $src.target_pcie_gen
                tensor_applicable = $src.tensor_applicable
                identity_note     = $src.identity_note
            }
        }
    }
    $note = $null
    if (-not [string]::IsNullOrWhiteSpace($Name) -and $Name -match '(?i)\bP100\b') {
        $note = 'Tên báo P100 nhưng PCI ID chưa khớp Tesla GP100; cần xác minh trước khi áp thông số Tesla'
    }
    return [ordered]@{
        id                = $null
        name              = $null
        family            = $null
        category          = 'unknown'
        target_pcie_gen   = $null
        tensor_applicable = 'unknown'
        identity_note     = $note
    }
}

function Get-GpuProfileName {
    param(
        [AllowNull()][string]$VendorId,
        [AllowNull()][string]$DeviceId
    )
    $details = Get-GpuProfileDetails -VendorId $VendorId -DeviceId $DeviceId
    return $details.name
}

function Select-TargetGpu {
    param(
        [Parameter(Mandatory = $false)][object[]]$Inventory,
        [AllowNull()][string]$TargetBdf = $null
    )
    $invArray = @($Inventory | Where-Object { $null -ne $_ })
    if ($invArray.Count -eq 0) { return $null }

    if (-not [string]::IsNullOrWhiteSpace($TargetBdf) -and $TargetBdf.Trim().ToLowerInvariant() -ne 'auto') {
        $wantedBdf = Normalize-Bdf -BusId $TargetBdf
        foreach ($gpu in $invArray) {
            $gpuBdf = if ($gpu.bdf -and $gpu.bdf.status -eq 'ok') { Normalize-Bdf -BusId ([string]$gpu.bdf.value) } else { $null }
            if ($gpuBdf -and $gpuBdf -eq $wantedBdf) {
                return $gpu
            }
        }
    }

    foreach ($gpu in $invArray) {
        $vid = if ($gpu.vendor_id -and $gpu.vendor_id.status -eq 'ok') { [string]$gpu.vendor_id.value } else { $null }
        $did = if ($gpu.device_id -and $gpu.device_id.status -eq 'ok') { [string]$gpu.device_id.value } else { $null }
        if (Get-GpuProfileName -VendorId $vid -DeviceId $did) {
            return $gpu
        }
    }

    foreach ($gpu in $invArray) {
        $vid = if ($gpu.vendor_id -and $gpu.vendor_id.status -eq 'ok') { [string]$gpu.vendor_id.value } else { $null }
        if ($vid -and $vid.Trim().ToUpperInvariant() -eq '10DE') {
            return $gpu
        }
    }

    return $invArray[0]
}

function Select-TargetNvidiaBlock {
    param(
        [object[]]$Inventory,
        [hashtable]$BlocksByBdf,
        [AllowNull()][string]$TargetBdf = $null
    )
    $targetGpu = Select-TargetGpu -Inventory $Inventory -TargetBdf $TargetBdf
    if ($targetGpu) {
        $bdf = if ($targetGpu.bdf -and $targetGpu.bdf.status -eq 'ok') { Normalize-Bdf -BusId ([string]$targetGpu.bdf.value) } else { $null }
        if ($bdf -and $BlocksByBdf.ContainsKey($bdf)) {
            return $BlocksByBdf[$bdf]
        }
        $vid = if ($targetGpu.vendor_id -and $targetGpu.vendor_id.status -eq 'ok') { ([string]$targetGpu.vendor_id.value).Trim().ToUpperInvariant() } else { $null }
        if ($vid -eq '10DE') {
            return New-EmptyNvidiaBlock -Status 'unsupported'
        }
        return New-EmptyNvidiaBlock -Status 'skipped'
    }
    foreach ($key in $BlocksByBdf.Keys) {
        return $BlocksByBdf[$key]
    }
    return New-EmptyNvidiaBlock -Status 'unsupported'
}

function Add-NvidiaRowsToMap {
    param(
        [string]$Output,
        [string[]]$QueryFields,
        [hashtable]$RowsByBdf
    )
    if ([string]::IsNullOrWhiteSpace($Output)) { return }
    $lines = @($Output -split "`r?`n" | Where-Object { -not [string]::IsNullOrWhiteSpace($_) })
    foreach ($line in $lines) {
        $cols = $line -split ',\s*'
        if ($cols.Count -eq $QueryFields.Count) {
            $rowMap = @{}
            for ($i = 0; $i -lt $QueryFields.Count; $i += 1) {
                $rowMap[$QueryFields[$i]] = $cols[$i]
            }
            $bdfKey = Normalize-Bdf -BusId $rowMap['pci.bus_id']
            if ($bdfKey) {
                $RowsByBdf[$bdfKey] = $rowMap
            }
        }
    }
}

function Get-NvidiaInfo {
    param(
        [Parameter(Mandatory = $false)]$Inventory,
        [AllowNull()][string]$TargetBdf = $null
    )
    $invArray = @($Inventory)
    $hasNvidia = $false
    foreach ($g in $invArray) {
        if ($g -and $g.vendor_id -and $g.vendor_id.value -eq '10DE') {
            $hasNvidia = $true
            break
        }
    }
    if (-not $hasNvidia) {
        $script:LastSourceTimestamps['nvidia_smi_utc'] = $null
        return New-EmptyNvidiaBlock -Status 'skipped'
    }

    $exe = Find-NvidiaSmiExecutable
    if (-not $exe) {
        $script:LastSourceTimestamps['nvidia_smi_utc'] = $null
        return New-EmptyNvidiaBlock -Status 'skipped'
    }

    $rowsByBdf = @{}
    $supported = @()
    $allFields = @($script:NvidiaRequiredFields)
    $combinedRes = Invoke-NvidiaSmiRaw -Arguments @("--query-gpu=$($allFields -join ',')", '--format=csv,noheader,nounits')
    if ($combinedRes -and $combinedRes.ExitCode -eq 0 -and -not [string]::IsNullOrWhiteSpace($combinedRes.Output)) {
        Add-NvidiaRowsToMap -Output $combinedRes.Output -QueryFields $allFields -RowsByBdf $rowsByBdf
    } else {
        $supported = @(Get-NvidiaSupportedFields)
        $queryFields = if ($supported.Count -gt 0) {
            @($script:NvidiaRequiredFields | Where-Object { $supported -contains $_ })
        } else {
            @($script:NvidiaRequiredFields)
        }
        if ($queryFields -notcontains 'pci.bus_id') {
            $queryFields = @('pci.bus_id') + $queryFields
        }
        $filteredRes = Invoke-NvidiaSmiRaw -Arguments @("--query-gpu=$($queryFields -join ',')", '--format=csv,noheader,nounits')
        if ($filteredRes -and $filteredRes.ExitCode -eq 0 -and -not [string]::IsNullOrWhiteSpace($filteredRes.Output)) {
            Add-NvidiaRowsToMap -Output $filteredRes.Output -QueryFields $queryFields -RowsByBdf $rowsByBdf
        } else {
            # Truy vấn lại từng trường để không mất dữ liệu còn lại khi driver cũ thiếu một trường
            foreach ($field in $script:NvidiaRequiredFields) {
                $pairFields = if ($field -eq 'pci.bus_id') { @('pci.bus_id') } else { @('pci.bus_id', $field) }
                $singleRes = Invoke-NvidiaSmiRaw -Arguments @("--query-gpu=$($pairFields -join ',')", '--format=csv,noheader,nounits')
                if ($singleRes -and $singleRes.ExitCode -eq 0 -and -not [string]::IsNullOrWhiteSpace($singleRes.Output)) {
                    $lines = @($singleRes.Output -split "`r?`n" | Where-Object { -not [string]::IsNullOrWhiteSpace($_) })
                    foreach ($line in $lines) {
                        $cols = $line -split ',\s*'
                        if ($cols.Count -eq $pairFields.Count) {
                            $bdfKey = Normalize-Bdf -BusId $cols[0]
                            if ($bdfKey) {
                                if (-not $rowsByBdf.ContainsKey($bdfKey)) {
                                    $rowsByBdf[$bdfKey] = @{ 'pci.bus_id' = $cols[0] }
                                }
                                if ($field -ne 'pci.bus_id') {
                                    $rowsByBdf[$bdfKey][$field] = $cols[1]
                                }
                            }
                        }
                    }
                }
            }
        }
    }

    $script:LastSourceTimestamps['nvidia_smi_utc'] = (Get-Date).ToUniversalTime().ToString('yyyy-MM-ddTHH:mm:ssZ')

    if ($rowsByBdf.Count -eq 0) {
        $targetOnEmpty = Select-TargetGpu -Inventory $invArray -TargetBdf $TargetBdf
        if ($targetOnEmpty -and $targetOnEmpty.vendor_id -and $targetOnEmpty.vendor_id.value -ne '10DE') {
            return New-EmptyNvidiaBlock -Status 'skipped'
        }
        return New-EmptyNvidiaBlock -Status 'error'
    }

    if ($supported.Count -eq 0) {
        $supported = @(Get-NvidiaSupportedFields)
    }

    $extQueryNames = New-Object 'System.Collections.Generic.List[string]'
    $queryToCanonical = @{}
    foreach ($cf in $script:NvidiaExtendedFields) {
        if ($supported.Count -gt 0) {
            if ($supported -contains $cf) {
                [void]$extQueryNames.Add($cf)
                $queryToCanonical[$cf] = $cf
            } elseif ($cf.StartsWith('clocks_throttle_reasons.')) {
                $alt = $cf.Replace('clocks_throttle_reasons.', 'clocks_event_reasons.')
                if ($supported -contains $alt) {
                    [void]$extQueryNames.Add($alt)
                    $queryToCanonical[$alt] = $cf
                }
            }
        } else {
            [void]$extQueryNames.Add($cf)
            $queryToCanonical[$cf] = $cf
        }
    }

    $extRowsByBdf = @{}
    if ($extQueryNames.Count -gt 0) {
        $extQueryFull = @('pci.bus_id') + $extQueryNames.ToArray()
        $extRes = Invoke-NvidiaSmiRaw -Arguments @("--query-gpu=$($extQueryFull -join ',')", '--format=csv,noheader,nounits')
        $tempExt = @{}
        if ($extRes -and $extRes.ExitCode -eq 0 -and -not [string]::IsNullOrWhiteSpace($extRes.Output)) {
            Add-NvidiaRowsToMap -Output $extRes.Output -QueryFields $extQueryFull -RowsByBdf $tempExt
        } else {
            foreach ($qf in $extQueryNames) {
                $pair = @('pci.bus_id', $qf)
                $sRes = Invoke-NvidiaSmiRaw -Arguments @("--query-gpu=$($pair -join ',')", '--format=csv,noheader,nounits')
                if ($sRes -and $sRes.ExitCode -eq 0 -and -not [string]::IsNullOrWhiteSpace($sRes.Output)) {
                    $lines = @($sRes.Output -split "`r?`n" | Where-Object { -not [string]::IsNullOrWhiteSpace($_) })
                    foreach ($line in $lines) {
                        $cols = $line -split ',\s*'
                        if ($cols.Count -eq 2) {
                            $bk = Normalize-Bdf -BusId $cols[0]
                            if ($bk -and $bk -match '^[0-9a-f]{4}:[0-9a-f]{2}:[0-9a-f]{2}\.[0-7]$') {
                                if (-not $tempExt.ContainsKey($bk)) { $tempExt[$bk] = @{} }
                                $tempExt[$bk][$qf] = $cols[1]
                            }
                        }
                    }
                }
            }
        }
        foreach ($bk in $tempExt.Keys) {
            if ($bk -match '^[0-9a-f]{4}:[0-9a-f]{2}:[0-9a-f]{2}\.[0-7]$' -and $rowsByBdf.ContainsKey($bk)) {
                $mapped = @{}
                foreach ($qk in $tempExt[$bk].Keys) {
                    if ($queryToCanonical.ContainsKey($qk)) {
                        $mapped[$queryToCanonical[$qk]] = $tempExt[$bk][$qk]
                    }
                }
                $extRowsByBdf[$bk] = $mapped
            }
        }
    }

    $blocksByBdf = @{}
    foreach ($bdfKey in $rowsByBdf.Keys) {
        $blk = Build-NvidiaBlockFromMap -RawMap $rowsByBdf[$bdfKey]
        $extRaw = if ($extRowsByBdf.ContainsKey($bdfKey)) { $extRowsByBdf[$bdfKey] } else { @{} }
        $extBuilt = Build-NvidiaExtendedFromMap -RawMap $extRaw
        $blk['extended'] = $extBuilt.extended
        $blk['extended_missing'] = $extBuilt.extended_missing
        $blocksByBdf[$bdfKey] = $blk
    }

    foreach ($gpu in $invArray) {
        if ($gpu -and $gpu.bdf -and $gpu.bdf.value) {
            $normBdf = Normalize-Bdf -BusId ([string]$gpu.bdf.value)
            if ($normBdf -and $blocksByBdf.ContainsKey($normBdf)) {
                $gpu | Add-Member -MemberType NoteProperty -Name 'nvidia' -Value $blocksByBdf[$normBdf] -Force
            }
        }
    }

    return Select-TargetNvidiaBlock -Inventory $invArray -BlocksByBdf $blocksByBdf -TargetBdf $TargetBdf
}

function Get-RawSecurityState {
    $bootMode = $null
    if (-not [string]::IsNullOrWhiteSpace($env:firmware_type)) {
        $fw = $env:firmware_type.Trim().ToUpperInvariant()
        if ($fw -eq 'UEFI') { $bootMode = 'UEFI' }
        elseif ($fw -eq 'LEGACY') { $bootMode = 'Legacy' }
    }
    if (-not $bootMode) {
        if (Test-Path -LiteralPath 'HKLM:\SYSTEM\CurrentControlSet\Control\SecureBoot\State') {
            $bootMode = 'UEFI'
        } else {
            $bootMode = 'Legacy'
        }
    }

    $sbState = $null
    $sbStatus = 'unsupported'
    if ($bootMode -eq 'UEFI') {
        try {
            $sbVal = (Get-ItemProperty -LiteralPath 'HKLM:\SYSTEM\CurrentControlSet\Control\SecureBoot\State' -Name 'UEFISecureBootEnabled' -ErrorAction Stop).UEFISecureBootEnabled
            if ($null -ne $sbVal) {
                $sbState = [int]$sbVal
                $sbStatus = 'ok'
            }
        } catch [System.Security.SecurityException], [System.UnauthorizedAccessException] {
            $sbStatus = 'permission_denied'
        } catch {
            $sbStatus = 'unsupported'
        }
    }

    $hvciEnabled = $null
    $hvciStatus = 'unsupported'
    $hvciSource = 'cim'
    try {
        $dg = Get-CimInstance -Namespace 'root\Microsoft\Windows\DeviceGuard' -ClassName 'Win32_DeviceGuard' -ErrorAction Stop | Select-Object -First 1 SecurityServicesRunning
        if ($dg -and $null -ne $dg.SecurityServicesRunning) {
            $hvciEnabled = (@($dg.SecurityServicesRunning) -contains 2)
            $hvciStatus = 'ok'
            $hvciSource = 'cim'
        }
    } catch {
        $hvciStatus = 'unsupported'
    }
    if ($hvciStatus -ne 'ok') {
        $hvciSource = 'registry'
        try {
            $dgParent = 'HKLM:\SYSTEM\CurrentControlSet\Control\DeviceGuard'
            $hvKey = "$dgParent\Scenarios\HypervisorEnforcedCodeIntegrity"
            if (Test-Path -LiteralPath $hvKey) {
                $hvVal = (Get-ItemProperty -LiteralPath $hvKey -Name 'Enabled' -ErrorAction Stop).Enabled
                $hvciEnabled = ([int]$hvVal -eq 1)
                $hvciStatus = 'ok'
            } elseif (Test-Path -LiteralPath $dgParent) {
                $hvciEnabled = $false
                $hvciStatus = 'ok'
            } else {
                $hvciEnabled = $null
                $hvciStatus = 'unsupported'
            }
        } catch [System.Security.SecurityException], [System.UnauthorizedAccessException] {
            $hvciStatus = 'permission_denied'
        } catch {
            $hvciStatus = 'unsupported'
        }
    }

    $tsEnabled = $null
    $tsStatus = 'unsupported'
    try {
        $sso = (Get-ItemProperty -LiteralPath 'HKLM:\SYSTEM\CurrentControlSet\Control' -Name 'SystemStartOptions' -ErrorAction Stop).SystemStartOptions
        $tsEnabled = ([string]$sso -match '(?i)\bTESTSIGNING\b')
        $tsStatus = 'ok'
    } catch [System.Security.SecurityException], [System.UnauthorizedAccessException] {
        $tsStatus = 'permission_denied'
    } catch {
        $tsStatus = 'unsupported'
    }

    return [pscustomobject]@{
        BootMode         = $bootMode
        SecureBootState  = $sbState
        SecureBootStatus = $sbStatus
        HvciEnabled      = $hvciEnabled
        HvciStatus       = $hvciStatus
        HvciSource       = $hvciSource
        TestSigning      = $tsEnabled
        TestSigningStatus= $tsStatus
    }
}

function Get-SecurityAndBootInfo {
    $raw = Get-RawSecurityState
    $script:LastSourceTimestamps['security_utc'] = (Get-Date).ToUniversalTime().ToString('yyyy-MM-ddTHH:mm:ssZ')

    $bootField = if ($raw -and -not [string]::IsNullOrWhiteSpace([string]$raw.BootMode)) {
        New-ReportField -Value ([string]$raw.BootMode) -Source 'windows_env'
    } else {
        New-ReportField -Value $null -Source 'windows_env' -Status 'unsupported'
    }

    $sbStatus = if ($raw -and $raw.SecureBootStatus) { [string]$raw.SecureBootStatus } elseif ($raw -and $null -ne $raw.SecureBootState) { 'ok' } else { 'unsupported' }
    if ($raw -and $raw.BootMode -eq 'Legacy') { $sbStatus = 'unsupported' }
    $sbField = if ($sbStatus -eq 'ok' -and $null -ne $raw.SecureBootState) {
        New-ReportField -Value ([int]$raw.SecureBootState -eq 1) -Source 'registry'
    } else {
        New-ReportField -Value $null -Source 'registry' -Status $sbStatus
    }

    $hvSrc = if ($raw -and $raw.HvciSource) { [string]$raw.HvciSource } else { 'cim' }
    $hvStatus = if ($raw -and $raw.HvciStatus) { [string]$raw.HvciStatus } elseif ($raw -and $null -ne $raw.HvciEnabled) { 'ok' } else { 'unsupported' }
    $hvField = if ($hvStatus -eq 'ok' -and $null -ne $raw.HvciEnabled) {
        New-ReportField -Value ([bool]$raw.HvciEnabled) -Source $hvSrc
    } else {
        New-ReportField -Value $null -Source $hvSrc -Status $hvStatus
    }

    $tsStatus = if ($raw -and $raw.TestSigningStatus) { [string]$raw.TestSigningStatus } elseif ($raw -and $null -ne $raw.TestSigning) { 'ok' } else { 'unsupported' }
    $tsField = if ($tsStatus -eq 'ok' -and $null -ne $raw.TestSigning) {
        New-ReportField -Value ([bool]$raw.TestSigning) -Source 'registry'
    } else {
        New-ReportField -Value $null -Source 'registry' -Status $tsStatus
    }

    return [ordered]@{
        boot_mode    = $bootField
        secure_boot  = $sbField
        hvci_running = $hvField
        test_signing = $tsField
    }
}

function Get-LegacyUnlockStatus {
    param([AllowNull()][string]$StatusDir = $null)
    $dir = if (-not [string]::IsNullOrWhiteSpace($StatusDir)) { $StatusDir } elseif (-not [string]::IsNullOrWhiteSpace($env:ProgramData)) { Join-Path $env:ProgramData '40HXUnlock' } else { $null }
    $empty = [ordered]@{
        present       = $false
        source        = 'none'
        status_code   = 'NONE'
        error_code    = 'NONE'
        speed_current = $null
        width_current = $null
        tls_target    = $null
        device_id     = $null
        mrrs_bytes    = $null
        observed_utc  = $null
    }
    if (-not $dir -or -not (Test-Path -LiteralPath $dir)) {
        return $empty
    }

    $candidates = @(
        @{ Name = 'gen2_status.txt'; Source = 'gen2_status' },
        @{ Name = 'cmp30hx_batch_status.txt'; Source = 'batch_status' }
    )
    $newest = $null
    $newestTime = [DateTimeOffset]::MinValue
    $allowedCodes = @('GEN2_SUCCESS', 'GEN2_SKIPPED', 'GEN1_STUCK', 'GEN2_HARDWARE_LIMIT', 'DRV_FAIL', 'NO_GPU', 'UNKNOWN', 'NONE')
    foreach ($c in $candidates) {
        $chosenFile = Join-Path $dir $c.Name
        try {
            $file = Get-Item -LiteralPath $chosenFile -ErrorAction Stop
            if ($file.PSIsContainer) { continue }
            $rawLines = [System.IO.File]::ReadAllLines($chosenFile, [System.Text.Encoding]::UTF8)
        } catch {
            continue
        }
        $observed = [DateTimeOffset]$file.LastWriteTimeUtc
        $res = [ordered]@{
            present       = $true
            source        = $c.Source
            status_code   = 'UNKNOWN'
            error_code    = 'NONE'
            speed_current = $null
            width_current = $null
            tls_target    = $null
            device_id     = $null
            mrrs_bytes    = $null
            observed_utc  = $null
        }

        foreach ($rawLine in $rawLines) {
            $line = $rawLine.Trim()
            if ([string]::IsNullOrEmpty($line) -or $line.IndexOf('=') -le 0) { continue }
            $eqIdx = $line.IndexOf('=')
            $k = $line.Substring(0, $eqIdx).Trim()
            $v = $line.Substring($eqIdx + 1).Trim()
            switch ($k) {
                'STATUS_CODE' {
                    $up = $v.ToUpperInvariant()
                    if ($allowedCodes -contains $up) { $res.status_code = $up }
                }
                'ERROR_CODE' {
                    $up = $v.ToUpperInvariant()
                    if ($up -match '^[A-Z0-9_]{1,64}$') { $res.error_code = $up }
                }
                'SPEED_CURRENT' {
                    $iv = 0
                    if ([int]::TryParse($v, [ref]$iv) -and $iv -ge 0) { $res.speed_current = $iv }
                }
                'WIDTH_CURRENT' {
                    $iv = 0
                    if ([int]::TryParse($v, [ref]$iv) -and $iv -ge 0) { $res.width_current = $iv }
                }
                'TLS_TARGET' {
                    $iv = 0
                    if ([int]::TryParse($v, [ref]$iv) -and $iv -ge 0) { $res.tls_target = $iv }
                }
                'MRRS_BYTES' {
                    $iv = 0
                    if ([int]::TryParse($v, [ref]$iv) -and $iv -ge 0) { $res.mrrs_bytes = $iv }
                }
                'DEVICE_ID' {
                    if ($v -match '^[0-9A-Fa-f]{4}$') { $res.device_id = $v.ToUpperInvariant() }
                }
                'OBSERVED_AT' {
                    $dto = [DateTimeOffset]::MinValue
                    if ([DateTimeOffset]::TryParse($v, [System.Globalization.CultureInfo]::InvariantCulture, [System.Globalization.DateTimeStyles]::AssumeUniversal, [ref]$dto)) {
                        $observed = $dto
                        $res.observed_utc = $dto.ToUniversalTime().ToString('yyyy-MM-ddTHH:mm:ssZ')
                    }
                }
            }
        }
        if ($null -eq $newest -or $observed -gt $newestTime) {
            $newest = $res
            $newestTime = $observed
        }
    }
    if ($null -ne $newest) { return $newest }
    return $empty
}

function Get-OrCreateExperimentId {
    param(
        [AllowNull()][string]$BaseDir,
        [switch]$KeepHistory
    )
    if (-not $KeepHistory -and $env:VGA_KEEP_HISTORY -ne '1') {
        return [guid]::NewGuid().ToString()
    }
    $dir = if (-not [string]::IsNullOrWhiteSpace($BaseDir)) { $BaseDir } else { $env:VGA_BAT_DIR }
    if (-not [string]::IsNullOrWhiteSpace($dir)) {
        try {
            $idPath = Join-Path -Path $dir -ChildPath 'experiment_id.txt'
            if (Test-Path -LiteralPath $idPath) {
                $existing = ([System.IO.File]::ReadAllText($idPath, [System.Text.Encoding]::UTF8)).Trim()
                $parsed = [guid]::Empty
                if ([guid]::TryParse($existing, [ref]$parsed)) {
                    return $parsed.ToString()
                }
            }
        } catch {}
    }
    return [guid]::NewGuid().ToString()
}

function Save-ExperimentId {
    param(
        [AllowNull()][string]$BaseDir,
        [Parameter(Mandatory = $true)][string]$ExperimentId,
        [switch]$KeepHistory
    )
    if (-not $KeepHistory -and $env:VGA_KEEP_HISTORY -ne '1') {
        return
    }
    $parsed = [guid]::Empty
    if (-not [guid]::TryParse($ExperimentId, [ref]$parsed)) {
        return
    }
    $dir = if (-not [string]::IsNullOrWhiteSpace($BaseDir)) { $BaseDir } else { $env:VGA_BAT_DIR }
    if (-not [string]::IsNullOrWhiteSpace($dir)) {
        try {
            $idPath = Join-Path -Path $dir -ChildPath 'experiment_id.txt'
            if (Test-Path -LiteralPath $idPath) {
                $existing = ([System.IO.File]::ReadAllText($idPath, [System.Text.Encoding]::UTF8)).Trim()
                $exParsed = [guid]::Empty
                if ([guid]::TryParse($existing, [ref]$exParsed)) {
                    return
                }
            }
            [void][System.IO.Directory]::CreateDirectory($dir)
            [System.IO.File]::WriteAllText($idPath, $parsed.ToString(), (New-Object System.Text.UTF8Encoding($false)))
        } catch {}
    }
}

function Get-PreviousReportId {
    param(
        [AllowNull()][string]$BaseDir,
        [switch]$KeepHistory
    )
    if (-not $KeepHistory -and $env:VGA_KEEP_HISTORY -ne '1') {
        return $null
    }
    $dir = if (-not [string]::IsNullOrWhiteSpace($BaseDir)) { $BaseDir } else { $env:VGA_BAT_DIR }
    if (-not [string]::IsNullOrWhiteSpace($dir)) {
        try {
            $prevPath = Join-Path -Path $dir -ChildPath 'last_report_id.txt'
            if (Test-Path -LiteralPath $prevPath) {
                $existing = ([System.IO.File]::ReadAllText($prevPath, [System.Text.Encoding]::UTF8)).Trim()
                $parsed = [guid]::Empty
                if ([guid]::TryParse($existing, [ref]$parsed)) {
                    return $parsed.ToString()
                }
            }
        } catch {}
    }
    return $null
}

function Save-LastReportId {
    param(
        [AllowNull()][string]$BaseDir,
        [Parameter(Mandatory = $true)][string]$ReportId,
        [switch]$KeepHistory
    )
    if (-not $KeepHistory -and $env:VGA_KEEP_HISTORY -ne '1') {
        return
    }
    $dir = if (-not [string]::IsNullOrWhiteSpace($BaseDir)) { $BaseDir } else { $env:VGA_BAT_DIR }
    if (-not [string]::IsNullOrWhiteSpace($dir)) {
        $tmpPath = $null
        try {
            [void][System.IO.Directory]::CreateDirectory($dir)
            $prevPath = Join-Path -Path $dir -ChildPath 'last_report_id.txt'
            $tmpPath = Join-Path -Path $dir -ChildPath ("last_report_id.tmp." + [guid]::NewGuid().ToString('N'))
            $utf8NoBom = New-Object System.Text.UTF8Encoding($false)
            [System.IO.File]::WriteAllText($tmpPath, $ReportId, $utf8NoBom)
            if (Test-Path -LiteralPath $prevPath) {
                try {
                    [System.IO.File]::Replace($tmpPath, $prevPath, $null, $true)
                    $tmpPath = $null
                } catch {
                    Move-Item -LiteralPath $tmpPath -Destination $prevPath -Force
                    $tmpPath = $null
                }
            } else {
                Move-Item -LiteralPath $tmpPath -Destination $prevPath -Force
                $tmpPath = $null
            }
        } catch {
        } finally {
            if ($tmpPath -and (Test-Path -LiteralPath $tmpPath)) {
                Remove-Item -LiteralPath $tmpPath -Force -ErrorAction SilentlyContinue
            }
        }
    }
}

function Find-PreviousReportInDir {
    param(
        [AllowNull()][string]$Dir,
        [AllowNull()][string]$ReportId
    )
    if ([string]::IsNullOrWhiteSpace($Dir) -or [string]::IsNullOrWhiteSpace($ReportId)) {
        return [pscustomobject]@{ Found = $false; Valid = $false; Report = $null }
    }
    $parsedId = [guid]::Empty
    if (-not [guid]::TryParse($ReportId.Trim(), [ref]$parsedId)) {
        return [pscustomobject]@{ Found = $false; Valid = $false; Report = $null }
    }
    if (-not (Test-Path -LiteralPath $Dir)) {
        return [pscustomobject]@{ Found = $false; Valid = $false; Report = $null }
    }
    $targetId = $parsedId.ToString()
    $utf8 = [System.Text.Encoding]::UTF8
    $files = Get-ChildItem -LiteralPath $Dir -Filter 'vga-report-*.json' -File -ErrorAction SilentlyContinue | Sort-Object LastWriteTimeUtc -Descending
    foreach ($f in @($files)) {
        if ($f.Name -like '*.pending.json' -or $f.Name -like '*-timeseries.json' -or $f.Name -like '*-manifest.json') { continue }
        try {
            $raw = [System.IO.File]::ReadAllText($f.FullName, $utf8)
            $obj = $raw | ConvertFrom-Json
            if ($null -eq $obj) { continue }
            $repId = [string](Get-ObjProp $obj 'report_id')
            if ([string]::IsNullOrWhiteSpace($repId) -or ($repId.Trim() -ine $targetId)) { continue }
            if (Test-ReportBasicValidity -Report $obj) {
                return [pscustomobject]@{ Found = $true; Valid = $true; Report = $obj }
            }
            return [pscustomobject]@{ Found = $true; Valid = $false; Report = $null }
        } catch {
            continue
        }
    }
    return [pscustomobject]@{ Found = $false; Valid = $false; Report = $null }
}

function Get-ReportPrimaryGpuTuple {
    param($Report)
    if ($null -eq $Report) { return $null }
    $gpus = @(Get-ObjProp $Report 'gpus')
    $tBdf = [string](Get-ObjProp $Report 'target_bdf')
    $matchGpu = $null
    foreach ($g in $gpus) {
        $gb = Get-ObjProp $g 'bdf'
        $gbVal = if ($gb -and $gb.status -eq 'ok') { [string]$gb.value } else { '' }
        if ($tBdf -and ($gbVal -ieq $tBdf)) { $matchGpu = $g; break }
    }
    if ($null -eq $matchGpu -and $gpus.Count -gt 0) { $matchGpu = $gpus[0] }
    if ($null -eq $matchGpu) { return $null }
    $getOk = {
        param($fld)
        if ($fld -and (Get-ObjProp $fld 'status') -eq 'ok' -and $null -ne (Get-ObjProp $fld 'value')) {
            return ([string](Get-ObjProp $fld 'value')).Trim().ToUpperInvariant()
        }
        return ''
    }
    return [pscustomobject]@{
        Bdf    = (& $getOk (Get-ObjProp $matchGpu 'bdf'))
        Vendor = (& $getOk (Get-ObjProp $matchGpu 'vendor_id'))
        Device = (& $getOk (Get-ObjProp $matchGpu 'device_id'))
        Subsys = (& $getOk (Get-ObjProp $matchGpu 'subsystem_id'))
        Rev    = (& $getOk (Get-ObjProp $matchGpu 'revision'))
        Driver = (& $getOk (Get-ObjProp $matchGpu 'driver_version'))
    }
}

function Get-ExperimentComparison {
    param(
        [Parameter(Mandatory = $true)]$CurrentReport,
        [AllowNull()][string]$PreviousReportId,
        [Parameter(Mandatory = $true)][string]$ExperimentId,
        [AllowNull()][string]$ExperimentDir,
        [AllowNull()]$Inventory
    )
    $trunc = {
        param([string]$Txt, [int]$MaxLen = 200)
        $clean = Remove-Pii -Text ([string]$Txt)
        if ($clean.Length -gt $MaxLen) { return $clean.Substring(0, $MaxLen) }
        return $clean
    }
    $resolvedDir = if (-not [string]::IsNullOrWhiteSpace($ExperimentDir)) { $ExperimentDir } else { $env:VGA_BAT_DIR }
    $lookup = Find-PreviousReportInDir -Dir $resolvedDir -ReportId $PreviousReportId
    if (-not $lookup.Found) {
        return [pscustomobject]@{
            Comparison = [ordered]@{
                status                 = 'missing_previous'
                previous_report_id     = $PreviousReportId
                previous_experiment_id = $null
                experiment_matched     = $false
                gpu_identity_matched   = $false
                stage_transition       = $null
                stage_order_valid      = $false
                intentional_changes    = @()
                confounders            = @('previous_report_not_found_locally')
                deltas                 = @()
                reason                 = (& $trunc "Không tìm thấy tệp báo cáo trước ($PreviousReportId) trong thư mục cục bộ." 300)
            }
            Complete   = $false
            CompStatus = 'partial'
            Missing    = @('previous_report_file')
            Reason     = 'Không tìm thấy tệp JSON báo cáo trước trong thư mục cục bộ'
        }
    }
    if (-not $lookup.Valid -or $null -eq $lookup.Report) {
        return [pscustomobject]@{
            Comparison = [ordered]@{
                status                 = 'invalid_previous'
                previous_report_id     = $PreviousReportId
                previous_experiment_id = $null
                experiment_matched     = $false
                gpu_identity_matched   = $false
                stage_transition       = $null
                stage_order_valid      = $false
                intentional_changes    = @()
                confounders            = @('previous_report_invalid')
                deltas                 = @()
                reason                 = (& $trunc "Tệp báo cáo trước ($PreviousReportId) không hợp lệ theo schema cơ bản." 300)
            }
            Complete   = $false
            CompStatus = 'partial'
            Missing    = @('valid_previous_report')
            Reason     = 'Báo cáo trước không hợp lệ nên không thể đối chứng'
        }
    }

    $prev = $lookup.Report
    $prevExpRaw = [string](Get-ObjProp $prev 'experiment_id')
    $expGuid = [guid]::Empty
    $prevExpId = if ([guid]::TryParse($prevExpRaw, [ref]$expGuid)) { $expGuid.ToString() } else { $null }
    $expMatched = ($null -ne $prevExpId -and ($prevExpId -ieq $ExperimentId))

    $intentional = New-Object 'System.Collections.Generic.List[string]'
    $confounders = New-Object 'System.Collections.Generic.List[string]'
    $addIntentional = { param([string]$s) if ($intentional.Count -lt 20 -and -not [string]::IsNullOrWhiteSpace($s)) { [void]$intentional.Add((& $trunc $s 200)) } }
    $addConfounder = { param([string]$s) if ($confounders.Count -lt 20 -and -not [string]::IsNullOrWhiteSpace($s)) { [void]$confounders.Add((& $trunc $s 200)) } }

    if (-not $expMatched) {
        & $addConfounder "experiment_id_mismatch: $prevExpId -> $ExperimentId"
    }

    $prevCtx = Get-ObjProp $prev 'context'
    $curCtx = Get-ObjProp $CurrentReport 'context'
    $prevStage = if ($prevCtx -and (Get-ObjProp $prevCtx 'stage')) { [string](Get-ObjProp $prevCtx 'stage') } else { 'unknown' }
    $curStage = if ($curCtx -and (Get-ObjProp $curCtx 'stage')) { [string](Get-ObjProp $curCtx 'stage') } else { 'unknown' }
    $stageTransition = "$prevStage -> $curStage"
    $stageOrderValid = $false
    switch ($prevStage) {
        'baseline'      { $stageOrderValid = ($curStage -in @('before_unlock', 'after_unlock', 'troubleshooting')) }
        'before_unlock' { $stageOrderValid = ($curStage -in @('after_unlock', 'troubleshooting')) }
        'after_unlock'  { $stageOrderValid = ($curStage -in @('after_unlock', 'troubleshooting')) }
        default         { $stageOrderValid = $false }
    }
    if (-not $stageOrderValid) {
        & $addConfounder "stage_order_invalid: $stageTransition"
    }

    $prevModState = if ($prevCtx -and (Get-ObjProp $prevCtx 'mod_state')) { [string](Get-ObjProp $prevCtx 'mod_state') } else { 'unknown' }
    $curModState = if ($curCtx -and (Get-ObjProp $curCtx 'mod_state')) { [string](Get-ObjProp $curCtx 'mod_state') } else { 'unknown' }
    if ($prevModState -ne $curModState) { & $addIntentional "mod_state: $prevModState -> $curModState" }
    $prevModType = if ($prevCtx -and (Get-ObjProp $prevCtx 'mod_type')) { [string](Get-ObjProp $prevCtx 'mod_type') } else { 'unknown' }
    $curModType = if ($curCtx -and (Get-ObjProp $curCtx 'mod_type')) { [string](Get-ObjProp $curCtx 'mod_type') } else { 'unknown' }
    if ($prevModType -ne $curModType) { & $addIntentional "mod_type: $prevModType -> $curModType" }

    $prevRiser = if ($prevCtx -and (Get-ObjProp $prevCtx 'riser')) { [string](Get-ObjProp $prevCtx 'riser') } else { 'unknown' }
    $curRiser = if ($curCtx -and (Get-ObjProp $curCtx 'riser')) { [string](Get-ObjProp $curCtx 'riser') } else { 'unknown' }
    if ($prevRiser -ne $curRiser) { & $addConfounder "riser_changed: $prevRiser -> $curRiser" }
    $prevSlot = if ($prevCtx -and (Get-ObjProp $prevCtx 'slot')) { [string](Get-ObjProp $prevCtx 'slot') } else { 'unknown' }
    $curSlot = if ($curCtx -and (Get-ObjProp $curCtx 'slot')) { [string](Get-ObjProp $curCtx 'slot') } else { 'unknown' }
    if ($prevSlot -ne $curSlot) { & $addConfounder "slot_changed: $prevSlot -> $curSlot" }

    $prevGpu = Get-ReportPrimaryGpuTuple -Report $prev
    $curGpu = Get-ReportPrimaryGpuTuple -Report $CurrentReport
    $gpuMatched = $false
    if ($null -ne $prevGpu -and $null -ne $curGpu -and $prevGpu.Vendor -and $curGpu.Vendor -and $prevGpu.Vendor -eq $curGpu.Vendor -and $prevGpu.Device -eq $curGpu.Device) {
        $sameSubsys = (-not $prevGpu.Subsys -or -not $curGpu.Subsys -or $prevGpu.Subsys -eq $curGpu.Subsys)
        $sameRev = (-not $prevGpu.Rev -or -not $curGpu.Rev -or $prevGpu.Rev -eq $curGpu.Rev)
        if ($sameSubsys -and $sameRev) {
            if ($prevGpu.Bdf -and $curGpu.Bdf -and $prevGpu.Bdf -eq $curGpu.Bdf) {
                $gpuMatched = $true
            } else {
                $countSameInList = {
                    param($List)
                    $cnt = 0
                    foreach ($ig in @($List)) {
                        $iv = if ($ig.vendor_id -and $ig.vendor_id.status -eq 'ok') { ([string]$ig.vendor_id.value).Trim().ToUpperInvariant() } else { '' }
                        $id = if ($ig.device_id -and $ig.device_id.status -eq 'ok') { ([string]$ig.device_id.value).Trim().ToUpperInvariant() } else { '' }
                        $isub = if ($ig.subsystem_id -and $ig.subsystem_id.status -eq 'ok') { ([string]$ig.subsystem_id.value).Trim().ToUpperInvariant() } else { '' }
                        $irev = if ($ig.revision -and $ig.revision.status -eq 'ok') { ([string]$ig.revision.value).Trim().ToUpperInvariant() } else { '' }
                        if ($iv -eq $curGpu.Vendor -and $id -eq $curGpu.Device -and (-not $curGpu.Subsys -or -not $isub -or $isub -eq $curGpu.Subsys) -and (-not $curGpu.Rev -or -not $irev -or $irev -eq $curGpu.Rev)) {
                            $cnt += 1
                        }
                    }
                    return $cnt
                }
                $matchCount = [Math]::Max((& $countSameInList $Inventory), (& $countSameInList (Get-ObjProp $prev 'gpus')))
                if ($matchCount -ge 2) {
                    $gpuMatched = $false
                    & $addConfounder 'ambiguous_multi_gpu_bdf_shift'
                } elseif ($prevSlot -ne 'unknown' -and $curSlot -ne 'unknown' -and $prevSlot -ne $curSlot) {
                    $gpuMatched = $false
                    & $addConfounder "bdf_shifted_with_slot_change: $($prevGpu.Bdf) -> $($curGpu.Bdf)"
                } else {
                    $gpuMatched = $true
                    & $addIntentional "bdf_shifted_same_gpu: $($prevGpu.Bdf) -> $($curGpu.Bdf)"
                }
            }
        } else {
            & $addConfounder 'gpu_subsys_or_rev_changed'
        }
    } else {
        & $addConfounder 'gpu_pci_identity_changed'
    }

    $getNvFieldOk = {
        param($Rep, [string]$FieldName)
        $nv = Get-ObjProp $Rep 'nvidia'
        $flds = if ($nv) { Get-ObjProp $nv 'fields' } else { $null }
        $f = if ($flds) { Get-ObjProp $flds $FieldName } else { $null }
        if ($f -and (Get-ObjProp $f 'status') -eq 'ok' -and $null -ne (Get-ObjProp $f 'value')) {
            return ([string](Get-ObjProp $f 'value')).Trim()
        }
        return $null
    }
    $prevDrv = & $getNvFieldOk $prev 'driver_version'
    if (-not $prevDrv -and $prevGpu) { $prevDrv = $prevGpu.Driver }
    $curDrv = & $getNvFieldOk $CurrentReport 'driver_version'
    if (-not $curDrv -and $curGpu) { $curDrv = $curGpu.Driver }
    if ($prevDrv -and $curDrv -and $prevDrv -ne $curDrv) {
        if ($curModType -in @('driver', 'software_aio', 'multi')) {
            & $addIntentional "driver_version: $prevDrv -> $curDrv"
        } else {
            & $addConfounder "driver_version_changed: $prevDrv -> $curDrv"
        }
    }

    $prevVbios = & $getNvFieldOk $prev 'vbios_version'
    $curVbios = & $getNvFieldOk $CurrentReport 'vbios_version'
    if ($prevVbios -and $curVbios -and $prevVbios -ne $curVbios) {
        if ($curModType -in @('vbios', 'multi')) {
            & $addIntentional "vbios_version: $prevVbios -> $curVbios"
        } else {
            & $addConfounder "vbios_version_changed: $prevVbios -> $curVbios"
        }
    }

    $getPlatOk = {
        param($Rep, [string]$Key)
        $pl = Get-ObjProp $Rep 'platform'
        $f = if ($pl) { Get-ObjProp $pl $Key } else { $null }
        if ($f -and (Get-ObjProp $f 'status') -eq 'ok' -and $null -ne (Get-ObjProp $f 'value')) {
            return ([string](Get-ObjProp $f 'value')).Trim()
        }
        return $null
    }
    $prevBios = & $getPlatOk $prev 'bios_version'
    $curBios = & $getPlatOk $CurrentReport 'bios_version'
    if ($prevBios -and $curBios -and $prevBios -ne $curBios) {
        & $addConfounder "bios_version_changed: $prevBios -> $curBios"
    }

    $prevLt = Get-ObjProp $prev 'load_test'
    $curLt = Get-ObjProp $CurrentReport 'load_test'
    $prevBw = if ($prevLt) { Get-ObjProp $prevLt 'pcie_bandwidth' } else { $null }
    $curBw = if ($curLt) { Get-ObjProp $curLt 'pcie_bandwidth' } else { $null }
    $bwCompatible = $gpuMatched
    if ($prevBw -and $curBw) {
        $pm = [string](Get-ObjProp $prevBw 'method'); $cm = [string](Get-ObjProp $curBw 'method')
        $pp = [bool](Get-ObjProp $prevBw 'pinned_host'); $cp = [bool](Get-ObjProp $curBw 'pinned_host')
        $ps = [int](Get-ObjProp $prevBw 'transfer_size_mb'); $cs = [int](Get-ObjProp $curBw 'transfer_size_mb')
        $pi = [int](Get-ObjProp $prevBw 'iterations'); $ci = [int](Get-ObjProp $curBw 'iterations')
        if ($pm -ne $cm) { $bwCompatible = $false; & $addConfounder "bandwidth_method_changed: $pm -> $cm" }
        if ($pp -ne $cp) { $bwCompatible = $false; & $addConfounder "pinned_host_changed: $pp -> $cp" }
        if ($ps -ne $cs) { $bwCompatible = $false; & $addConfounder "transfer_size_mb_changed: $ps -> $cs" }
        if ($pi -ne $ci) { & $addConfounder "iterations_changed: $pi -> $ci" }
    } else {
        $bwCompatible = $false
    }

    $deltas = New-Object 'System.Collections.Generic.List[object]'
    $getNumField = {
        param($Field)
        if ($null -eq $Field) { return $null }
        if ((Get-ObjProp $Field 'status') -ne 'ok') { return $null }
        $v = Get-ObjProp $Field 'value'
        if ($null -eq $v) { return $null }
        $dv = 0.0
        if ([double]::TryParse([string]$v, [System.Globalization.NumberStyles]::Float, [System.Globalization.CultureInfo]::InvariantCulture, [ref]$dv) -and -not [double]::IsNaN($dv) -and -not [double]::IsInfinity($dv)) {
            return $dv
        }
        return $null
    }
    $addDelta = {
        param([string]$Metric, [string]$Unit, $BeforeField, $AfterField, [bool]$Compatible, [string]$IncompatNote)
        if ($deltas.Count -ge 20) { return $false }
        $b = & $getNumField $BeforeField
        $a = & $getNumField $AfterField
        if ($null -eq $b -and $null -eq $a) { return $false }
        $dVal = if ($Compatible -and $null -ne $b -and $null -ne $a) { [math]::Round(($a - $b), 4) } else { $null }
        $noteTxt = if ($null -eq $b -or $null -eq $a) {
            'Thiếu giá trị trước hoặc sau để tính delta'
        } elseif (-not $Compatible) {
            $IncompatNote
        } else {
            'Tương thích để đối chứng'
        }
        [void]$deltas.Add([ordered]@{
            metric     = $Metric
            unit       = $Unit
            before     = $b
            after      = $a
            delta      = $dVal
            compatible = $Compatible
            note       = (& $trunc $noteTxt 200)
        })
        return ($Compatible -and $null -ne $dVal)
    }

    $pPcie = Get-ObjProp $prev 'pcie'; $cPcie = Get-ObjProp $CurrentReport 'pcie'
    $pGenFld = Get-ObjProp $pPcie 'current_gen'; $cGenFld = Get-ObjProp $cPcie 'current_gen'
    $pGenSrc = if ($pGenFld) { [string](Get-ObjProp $pGenFld 'source') } else { '' }
    $cGenSrc = if ($cGenFld) { [string](Get-ObjProp $cGenFld 'source') } else { '' }
    $genSameSource = ($gpuMatched -and $pGenSrc -and $cGenSrc -and ($pGenSrc -ieq $cGenSrc))
    $genIncompatNote = if (-not $gpuMatched) { 'Không tương thích do danh tính GPU không khớp' } else { "Không tương thích do khác nguồn đo ($pGenSrc vs $cGenSrc)" }
    [void](& $addDelta 'pcie_gen_idle' 'gen' $pGenFld $cGenFld $genSameSource $genIncompatNote)
    $h2dOk = & $addDelta 'h2d_median_gbps' 'GB/s' (Get-ObjProp $prevBw 'h2d_median_gbps') (Get-ObjProp $curBw 'h2d_median_gbps') $bwCompatible 'Không tương thích do khác phương pháp/pinned/transfer_size hoặc GPU'
    $d2hOk = & $addDelta 'd2h_median_gbps' 'GB/s' (Get-ObjProp $prevBw 'd2h_median_gbps') (Get-ObjProp $curBw 'd2h_median_gbps') $bwCompatible 'Không tương thích do khác phương pháp/pinned/transfer_size hoặc GPU'
    $pCt = if ($prevLt) { Get-ObjProp $prevLt 'compute_test' } else { $null }
    $cCt = if ($curLt) { Get-ObjProp $curLt 'compute_test' } else { $null }
    [void](& $addDelta 'fp32_gflops' 'GFLOPS' (Get-ObjProp $pCt 'fp32_gflops') (Get-ObjProp $cCt 'fp32_gflops') $gpuMatched 'Không tương thích do danh tính GPU không khớp')
    $pRb = if (Get-ObjProp $prev 'topology') { Get-ObjProp (Get-ObjProp $prev 'topology') 'rebar' } else { $null }
    $cRb = if (Get-ObjProp $CurrentReport 'topology') { Get-ObjProp (Get-ObjProp $CurrentReport 'topology') 'rebar' } else { $null }
    [void](& $addDelta 'bar1_total_mib' 'MiB' (Get-ObjProp $pRb 'bar1_total_mib') (Get-ObjProp $cRb 'bar1_total_mib') $gpuMatched 'Không tương thích do danh tính GPU không khớp')
    $getNvExt = {
        param($Rep, [string]$Key)
        $nv = Get-ObjProp $Rep 'nvidia'
        if (-not $nv) { return $null }
        $ext = Get-ObjProp $nv 'extended'
        if ($ext) {
            $ef = Get-ObjProp $ext $Key
            if ($null -ne $ef) { return $ef }
        }
        $f = Get-ObjProp $nv 'fields'
        if ($f) { return (Get-ObjProp $f $Key) }
        return $null
    }
    [void](& $addDelta 'enforced_power_limit_w' 'W' (& $getNvExt $prev 'enforced.power.limit') (& $getNvExt $CurrentReport 'enforced.power.limit') $gpuMatched 'Không tương thích do danh tính GPU không khớp')

    $hasCompatibleLoadDeltas = ($h2dOk -and $d2hOk)
    $cmpStatus = 'partial'
    $compComplete = $false
    $compStatus = 'partial'
    $compMiss = New-Object 'System.Collections.Generic.List[string]'
    if (-not $hasCompatibleLoadDeltas) { [void]$compMiss.Add('paired_load_metrics') }
    if ($expMatched -and $gpuMatched -and $stageOrderValid -and $hasCompatibleLoadDeltas -and $confounders.Count -eq 0) {
        $cmpStatus = 'ok'
        $compComplete = $true
        $compStatus = 'ok'
        $compMiss.Clear()
        $cmpReason = "Đối chứng hợp lệ ($stageTransition): đã khớp experiment, GPU và băng thông PCIe dưới tải."
    } elseif ((-not $expMatched) -or (-not $gpuMatched) -or (-not $stageOrderValid)) {
        $cmpStatus = 'mismatched'
        if (-not $expMatched) { [void]$compMiss.Add('matching_experiment_id') }
        if (-not $gpuMatched) { [void]$compMiss.Add('matching_gpu_identity') }
        if (-not $stageOrderValid) { [void]$compMiss.Add('valid_stage_transition') }
        $cmpReason = "Đối chứng không khớp điều kiện ($stageTransition): $(($confounders.ToArray()) -join '; ')."
    } else {
        $cmpStatus = 'partial'
        if ($confounders.Count -gt 0) { [void]$compMiss.Add('confounder_free_pair') }
        $cmpReason = "Đã liên kết báo cáo trước ($stageTransition) nhưng chưa đủ cặp đo tải tương thích hoặc có yếu tố gây nhiễu."
    }

    return [pscustomobject]@{
        Comparison = [ordered]@{
            status                 = $cmpStatus
            previous_report_id     = $PreviousReportId
            previous_experiment_id = $prevExpId
            experiment_matched     = $expMatched
            gpu_identity_matched   = $gpuMatched
            stage_transition       = $stageTransition
            stage_order_valid      = $stageOrderValid
            intentional_changes    = $intentional.ToArray()
            confounders            = $confounders.ToArray()
            deltas                 = $deltas.ToArray()
            reason                 = (& $trunc $cmpReason 300)
        }
        Complete   = $compComplete
        CompStatus = $compStatus
        Missing    = $compMiss.ToArray()
        Reason     = (& $trunc $cmpReason 200)
    }
}

function Invoke-ExternalCommandWithTimeout {
    param(
        [Parameter(Mandatory = $true)][string]$FilePath,
        [string[]]$Arguments = @(),
        [AllowNull()][string]$WorkingDirectory = $null,
        [int]$TimeoutMs = 20000
    )
    $utf8NoBom = New-Object System.Text.UTF8Encoding($false)
    $psi = New-Object System.Diagnostics.ProcessStartInfo
    $psi.FileName = $FilePath
    $quotedArgs = @()
    foreach ($a in @($Arguments)) {
        $s = [string]$a
        if ($s -eq '' -or $s -match '[\s"]') {
            $escaped = ($s -replace '(\\*)"', '$1$1\"') -replace '(\\+)$', '$1$1'
            $quotedArgs += ('"' + $escaped + '"')
        } else {
            $quotedArgs += $s
        }
    }
    $psi.Arguments = ($quotedArgs -join ' ')
    if (-not [string]::IsNullOrWhiteSpace($WorkingDirectory)) {
        $psi.WorkingDirectory = $WorkingDirectory
    }
    $psi.UseShellExecute = $false
    $psi.CreateNoWindow = $true
    $psi.RedirectStandardOutput = $true
    $psi.RedirectStandardError = $true
    $psi.StandardOutputEncoding = $utf8NoBom
    $psi.StandardErrorEncoding = $utf8NoBom

    $proc = New-Object System.Diagnostics.Process
    $proc.StartInfo = $psi
    try {
        [void]$proc.Start()
        $stdoutTask = $proc.StandardOutput.ReadToEndAsync()
        $stderrTask = $proc.StandardError.ReadToEndAsync()
        $finished = $proc.WaitForExit($TimeoutMs)
        if (-not $finished) {
            try { & taskkill.exe /PID $proc.Id /T /F 2>$null | Out-Null } catch {}
            try { if (-not $proc.HasExited) { $proc.Kill() } } catch {}
            [void]$proc.WaitForExit(2000)
            $outPartial = ''
            try { if ($stdoutTask.Wait(500)) { $outPartial = $stdoutTask.Result } } catch {}
            return [pscustomobject]@{
                ExitCode = -1
                Output   = $outPartial
                StdErr   = ''
                TimedOut = $true
            }
        }
        $stdout = $stdoutTask.GetAwaiter().GetResult()
        $stderr = $stderrTask.GetAwaiter().GetResult()
        return [pscustomobject]@{
            ExitCode = [int]$proc.ExitCode
            Output   = $stdout
            StdErr   = $stderr
            TimedOut = $false
        }
    } finally {
        $proc.Dispose()
    }
}

function Invoke-VgaBenchRaw {
    param(
        [Parameter(Mandatory = $true)][string]$TargetBdf,
        [int]$SizeMB = 64,
        [int]$Iterations = 5,
        [int]$TimeoutMs = 15000,
        [int]$ProcessTimeoutMs = 0,
        [int]$DurationMs = 0
    )
    $rootDir = if (-not [string]::IsNullOrWhiteSpace($env:VGA_BAT_DIR)) { $env:VGA_BAT_DIR } else { (Get-Location).Path }
    $exeCandidates = @(
        (Join-Path $rootDir 'windows-v3.0\release\vgabench.exe'),
        (Join-Path $rootDir 'vgabench.exe'),
        (Join-Path $rootDir 'windows-v3.0\tools\vgabench\vgabench.exe')
    )
    $exePath = $null
    foreach ($c in $exeCandidates) {
        if (Test-Path -LiteralPath $c -PathType Leaf) {
            $exePath = $c
            break
        }
    }
    $toolDir = Join-Path $rootDir 'windows-v3.0\tools\vgabench'
    $argsList = @('-bdf', $TargetBdf, '-size-mb', "$SizeMB", '-iters', "$Iterations", '-timeout-ms', "$TimeoutMs")
    if ($DurationMs -gt 0) {
        $argsList += @('-duration-ms', "$DurationMs")
    }
    $hardTimeout = if ($ProcessTimeoutMs -gt 0) { $ProcessTimeoutMs } else { $TimeoutMs + 5000 }
    try {
        if ($exePath) {
            $run = Invoke-ExternalCommandWithTimeout -FilePath $exePath -Arguments $argsList -WorkingDirectory $rootDir -TimeoutMs $hardTimeout
            if ($run.TimedOut) {
                return (@{ status = 'timeout'; bdf = $TargetBdf; reason = 'collector_process_timeout_killed'; partial_output = (Remove-Pii -Text ([string]$run.Output)) } | ConvertTo-Json -Compress)
            }
            return ([string]$run.Output).Trim()
        }
        $goCmd = Get-Command go -ErrorAction SilentlyContinue
        if ($goCmd -and (Test-Path -LiteralPath (Join-Path $toolDir 'main.go') -PathType Leaf)) {
            $run = Invoke-ExternalCommandWithTimeout -FilePath $goCmd.Source -Arguments (@('run', '.') + $argsList) -WorkingDirectory $toolDir -TimeoutMs ($hardTimeout + 15000)
            if ($run.TimedOut) {
                return (@{ status = 'timeout'; bdf = $TargetBdf; reason = 'collector_process_timeout_killed'; partial_output = (Remove-Pii -Text ([string]$run.Output)) } | ConvertTo-Json -Compress)
            }
            return ([string]$run.Output).Trim()
        }
    } catch {
        return (@{ status = 'error'; bdf = $TargetBdf; reason = $_.Exception.Message } | ConvertTo-Json -Compress)
    }
    return $null
}

function Get-VgaBenchInfo {
    param(
        [AllowNull()][string]$TargetBdf,
        [int]$SizeMB = 64,
        [int]$Iterations = 5,
        [int]$TimeoutMs = 15000
    )
    if ([string]::IsNullOrWhiteSpace($TargetBdf)) {
        return [pscustomobject]@{ status = 'skipped'; reason = 'missing_target_bdf' }
    }
    $normBdf = Normalize-Bdf -BusId $TargetBdf
    if ([string]::IsNullOrWhiteSpace($normBdf) -or ($normBdf -notmatch '^[0-9a-f]{4}:[0-9a-f]{2}:[0-9a-f]{2}\.[0-7]$')) {
        return [pscustomobject]@{ status = 'error'; bdf = $TargetBdf; reason = "invalid_target_bdf: $TargetBdf" }
    }
    $raw = Invoke-VgaBenchRaw -TargetBdf $normBdf -SizeMB $SizeMB -Iterations $Iterations -TimeoutMs $TimeoutMs
    if ([string]::IsNullOrWhiteSpace($raw)) {
        return [pscustomobject]@{ status = 'unsupported'; bdf = $normBdf; reason = 'vgabench_helper_not_found' }
    }
    try {
        return ($raw | ConvertFrom-Json -ErrorAction Stop)
    } catch {
        return [pscustomobject]@{ status = 'error'; bdf = $normBdf; reason = 'invalid_vgabench_json' }
    }
}

function Get-RawSystemWinEvents {
    param(
        [datetime]$StartTime,
        [datetime]$EndTime
    )
    $providers = @('Microsoft-Windows-WHEA-Logger', 'nvlddmkm', 'Display')
    $all = New-Object System.Collections.ArrayList
    $succeeded = 0
    $lastNotFound = $null
    $lastErr = $null
    foreach ($prov in $providers) {
        try {
            $items = @(Get-WinEvent -FilterHashtable @{ LogName = 'System'; ProviderName = $prov; StartTime = $StartTime.ToLocalTime(); EndTime = $EndTime.ToLocalTime() } -ErrorAction Stop)
            $succeeded += 1
            foreach ($it in $items) {
                if ($null -ne $it) { [void]$all.Add($it) }
            }
        } catch [System.Security.SecurityException], [System.UnauthorizedAccessException] {
            throw
        } catch [System.Diagnostics.Eventing.Reader.EventLogNotFoundException] {
            $lastNotFound = $_.Exception
        } catch {
            $fqid = [string]$_.FullyQualifiedErrorId
            $msg = [string]$_.Exception.Message
            if ($fqid -like 'NoMatchingEventsFound*' -or $msg -match 'No events were found') {
                $succeeded += 1
                continue
            }
            if ($msg -match '(?i)unauthorized|access is denied') {
                throw
            }
            if ($msg -match '(?i)provider|publisher|could not be found') {
                $lastNotFound = $_.Exception
                continue
            }
            $lastErr = $_.Exception
        }
    }
    if ($succeeded -eq 0) {
        if ($lastErr) { throw $lastErr }
        if ($lastNotFound) { throw $lastNotFound }
    }
    return $all.ToArray()
}

function Get-StabilityEvents {
    param(
        [datetime]$WindowStartedUtc,
        [datetime]$WindowFinishedUtc,
        [AllowNull()][string]$TargetBdf = $null,
        [string[]]$UpstreamBdfs = @()
    )
    $normTarget = Normalize-Bdf -BusId $TargetBdf
    $upstreamSet = New-Object 'System.Collections.Generic.HashSet[string]'
    foreach ($ub in @($UpstreamBdfs)) {
        $nub = Normalize-Bdf -BusId $ub
        if ($nub) { [void]$upstreamSet.Add($nub) }
    }

    $queryStatus = 'ok'
    $queryError = $null
    $rawEvents = @()
    try {
        $rawEvents = @(Get-RawSystemWinEvents -StartTime $WindowStartedUtc -EndTime $WindowFinishedUtc)
    } catch [System.Security.SecurityException], [System.UnauthorizedAccessException] {
        $queryStatus = 'permission_denied'
        $queryError = Remove-Pii -Text ([string]$_.Exception.Message)
    } catch [System.Diagnostics.Eventing.Reader.EventLogNotFoundException] {
        $queryStatus = 'provider_unavailable'
        $queryError = Remove-Pii -Text ([string]$_.Exception.Message)
    } catch {
        $msg = [string]$_.Exception.Message
        if ($msg -match '(?i)unauthorized|access is denied') {
            $queryStatus = 'permission_denied'
        } elseif ($msg -match '(?i)provider|publisher|could not be found') {
            $queryStatus = 'provider_unavailable'
        } else {
            $queryStatus = 'error'
        }
        $queryError = Remove-Pii -Text $msg
    }
    if ($queryError -and $queryError.Length -gt 200) { $queryError = $queryError.Substring(0, 200) }

    $wheaTotal = 0; $wheaPcieMatched = 0; $wheaOther = 0; $wheaOut = 0
    $tdrTotal = 0; $tdrCandidates = 0; $dispResets = 0; $tdrUnattrib = 0
    $wheaList = New-Object System.Collections.ArrayList
    $tdrList = New-Object System.Collections.ArrayList

    $extractBdf = {
        param([string]$Txt)
        if ([string]::IsNullOrWhiteSpace($Txt)) { return $null }
        if ($Txt -match '([0-9a-fA-F]{4}:[0-9a-fA-F]{2}:[0-9a-fA-F]{2}\.[0-7])') {
            return (Normalize-Bdf -BusId $Matches[1])
        }
        if ($Txt -match 'Primary\s*Bus\s*:\s*Device\s*:\s*Function\s*[:=]\s*(?:0x)?([0-9a-fA-F]+)\s*:\s*(?:0x)?([0-9a-fA-F]+)\s*:\s*(?:0x)?([0-9a-fA-F]+)') {
            return ('0000:{0:x2}:{1:x2}.{2}' -f [Convert]::ToInt32($Matches[1], 16), [Convert]::ToInt32($Matches[2], 16), ([Convert]::ToInt32($Matches[3], 16) -band 7))
        }
        if ($Txt -match 'Bus\s*[:=]\s*0x([0-9a-fA-F]+)\D+Device\s*[:=]\s*0x([0-9a-fA-F]+)\D+Function\s*[:=]\s*0x([0-9a-fA-F]+)') {
            return ('0000:{0:x2}:{1:x2}.{2}' -f [Convert]::ToInt32($Matches[1], 16), [Convert]::ToInt32($Matches[2], 16), ([Convert]::ToInt32($Matches[3], 16) -band 7))
        }
        if ($Txt -match '(?s)<Data\s+Name=[''"]PrimaryBus[''"]>\s*(0x[0-9a-fA-F]+|\d+)\s*</Data>.*?<Data\s+Name=[''"]PrimaryDevice[''"]>\s*(0x[0-9a-fA-F]+|\d+)\s*</Data>.*?<Data\s+Name=[''"]PrimaryFunction[''"]>\s*(0x[0-9a-fA-F]+|\d+)\s*</Data>') {
            $parseNum = {
                param([string]$s)
                if ($s -match '^0x') { return [Convert]::ToInt32($s.Substring(2), 16) }
                return [int]$s
            }
            return ('0000:{0:x2}:{1:x2}.{2}' -f (& $parseNum $Matches[1]), (& $parseNum $Matches[2]), ((& $parseNum $Matches[3]) -band 7))
        }
        return $null
    }

    if ($queryStatus -eq 'ok') {
        foreach ($ev in $rawEvents) {
            if ($null -eq $ev) { continue }
            $prov = [string](Get-ObjProp $ev 'ProviderName')
            $evId = [int](Get-ObjProp $ev 'Id')
            $lvl = [string](Get-ObjProp $ev 'LevelDisplayName')
            if ([string]::IsNullOrWhiteSpace($lvl)) { $lvl = 'Unknown' }
            if ($lvl.Length -gt 32) { $lvl = $lvl.Substring(0, 32) }
            $tcRaw = Get-ObjProp $ev 'TimeCreated'
            $tcParsed = [DateTime]::MinValue
            $tcUtc = $null
            if ($tcRaw -is [datetime]) {
                $tcUtc = $tcRaw.ToUniversalTime()
            } elseif ($null -ne $tcRaw -and [DateTime]::TryParse([string]$tcRaw, [System.Globalization.CultureInfo]::InvariantCulture, [System.Globalization.DateTimeStyles]::RoundtripKind, [ref]$tcParsed)) {
                $tcUtc = $tcParsed.ToUniversalTime()
            } elseif ($null -ne $tcRaw -and [DateTime]::TryParse([string]$tcRaw, [ref]$tcParsed)) {
                $tcUtc = $tcParsed.ToUniversalTime()
            }
            if ($null -eq $tcUtc) { continue }

            if ($tcUtc -lt $WindowStartedUtc -or $tcUtc -gt $WindowFinishedUtc) {
                if ($prov -eq 'Microsoft-Windows-WHEA-Logger') { $wheaOut += 1 }
                continue
            }

            $xmlText = ''
            if ($ev.PSObject.Methods['ToXml']) {
                try { $xmlText = [string]$ev.ToXml() } catch { $xmlText = '' }
            }
            if ([string]::IsNullOrWhiteSpace($xmlText)) {
                $xmlText = [string](Get-ObjProp $ev 'Xml')
            }
            $evText = (([string](Get-ObjProp $ev 'Message')) + ' ' + $xmlText)
            $evBdf = & $extractBdf $evText
            $evUtcStr = $tcUtc.ToString('yyyy-MM-ddTHH:mm:ssZ')

            if ($prov -eq 'Microsoft-Windows-WHEA-Logger') {
                $wheaTotal += 1
                $isPcie = ($evId -eq 17) -or ($evText -match '(?i)PCI\s*Express|AER|PCIe')
                $scope = 'unattributed'
                $storedBdf = $evBdf
                if (-not $isPcie) {
                    $scope = 'system_non_pcie'
                    $storedBdf = $null
                    $wheaOther += 1
                } elseif ($normTarget -and $evBdf -eq $normTarget) {
                    $scope = 'target_gpu'
                    $wheaPcieMatched += 1
                } elseif ($evBdf -and $upstreamSet.Contains($evBdf)) {
                    $scope = 'upstream'
                    $wheaPcieMatched += 1
                } else {
                    $scope = 'unattributed'
                    $wheaOther += 1
                }
                if ($wheaList.Count -lt 50) {
                    [void]$wheaList.Add([ordered]@{
                        source   = 'whea'
                        event_id = $evId
                        level    = $lvl
                        utc      = $evUtcStr
                        scope    = $scope
                        bdf      = $storedBdf
                    })
                }
            } elseif ($prov -in @('nvlddmkm', 'Display')) {
                if ($normTarget -and $evBdf -and $evBdf -ne $normTarget -and -not $upstreamSet.Contains($evBdf)) {
                    continue
                }
                $tdrTotal += 1
                $isDispReset = ($prov -eq 'Display' -and $evId -eq 4101)
                $isCand = $isDispReset -or ($prov -eq 'nvlddmkm' -and $evId -in @(13, 14, 153)) -or ($evText -match '(?i)TDR|stopped responding|reset')
                if ($isCand) { $tdrCandidates += 1 }
                if ($isDispReset) { $dispResets += 1 }
                $scope = if ($normTarget -and $evBdf -eq $normTarget) { 'target_gpu' } else { $tdrUnattrib += 1; 'unattributed' }
                if ($tdrList.Count -lt 50) {
                    [void]$tdrList.Add([ordered]@{
                        source   = $prov
                        event_id = $evId
                        level    = $lvl
                        utc      = $evUtcStr
                        scope    = $scope
                        bdf      = if ($scope -eq 'target_gpu') { $normTarget } else { $null }
                    })
                }
            }
        }
    }

    return [ordered]@{
        window_started_utc  = $WindowStartedUtc.ToString('yyyy-MM-ddTHH:mm:ssZ')
        window_finished_utc = $WindowFinishedUtc.ToString('yyyy-MM-ddTHH:mm:ssZ')
        query_status        = $queryStatus
        query_error         = $queryError
        whea                = [ordered]@{
            query_status        = $queryStatus
            total_in_window     = $wheaTotal
            pcie_matched_count  = $wheaPcieMatched
            other_whea_count    = $wheaOther
            out_of_window_count = $wheaOut
            events              = $wheaList.ToArray()
        }
        tdr                 = [ordered]@{
            query_status        = $queryStatus
            provider            = 'nvlddmkm'
            total_in_window     = $tdrTotal
            candidate_tdr_count = $tdrCandidates
            display_reset_count = $dispResets
            unattributed_count  = $tdrUnattrib
            events              = $tdrList.ToArray()
        }
    }
}

function Get-GpuTelemetrySample {
    param([Parameter(Mandatory = $true)][string]$TargetBdf)
    $normTarget = Normalize-Bdf -BusId $TargetBdf
    $qFields = @('pci.bus_id', 'pcie.link.gen.gpucurrent', 'pcie.link.width.current', 'temperature.gpu', 'power.draw', 'clocks.sm', 'clocks.mem', 'utilization.gpu', 'pstate')
    $res = Invoke-NvidiaSmiRaw -Arguments @("--query-gpu=$($qFields -join ',')", '--format=csv,noheader,nounits')
    if (-not $res -or $res.ExitCode -ne 0 -or [string]::IsNullOrWhiteSpace($res.Output)) {
        return $null
    }
    $parseD = {
        param([string]$s)
        $t = $s.Trim(); $v = 0.0
        if ([double]::TryParse($t, [System.Globalization.NumberStyles]::Float, [System.Globalization.CultureInfo]::InvariantCulture, [ref]$v)) { return $v }
        return $null
    }
    $parseI = {
        param([string]$s)
        $dv = & $parseD $s
        if ($null -ne $dv) { return [int][Math]::Round($dv) }
        return $null
    }
    foreach ($line in ($res.Output -split "`r?`n")) {
        if ([string]::IsNullOrWhiteSpace($line)) { continue }
        $cols = $line -split ',\s*'
        if ($cols.Count -lt $qFields.Count) { continue }
        $rowBdf = Normalize-Bdf -BusId $cols[0]
        if ($rowBdf -eq $normTarget) {
            $ps = $cols[8].Trim()
            if ($ps -in @('[N/A]', '[Not Supported]', 'N/A', '')) { $ps = $null }
            return [pscustomobject]@{
                pcie_gen       = & $parseI $cols[1]
                pcie_width     = & $parseI $cols[2]
                temp_c         = & $parseD $cols[3]
                power_w        = & $parseD $cols[4]
                clocks_sm_mhz  = & $parseI $cols[5]
                clocks_mem_mhz = & $parseI $cols[6]
                util_gpu_pct   = & $parseI $cols[7]
                pstate         = $ps
            }
        }
    }
    return $null
}

function Get-LoadSafetyThresholds {
    param($TargetGpu, $Nvidia, [double]$MaxTempC = 0, [double]$MaxPowerW = 0)
    $cat = if ($TargetGpu -and $TargetGpu.profile -and $TargetGpu.profile.category) { [string]$TargetGpu.profile.category } else { 'unknown' }
    $tempLimit = if ($MaxTempC -gt 0) { $MaxTempC } elseif ($cat -eq 'datacenter') { 80.0 } else { 85.0 }
    $powerLimit = $MaxPowerW
    if ($powerLimit -le 0 -and $Nvidia -and $Nvidia.extended) {
        $enf = Get-ObjProp $Nvidia.extended 'enforced.power.limit'
        if ($enf -and $enf.status -eq 'ok' -and $null -ne $enf.value) {
            $powerLimit = [double]$enf.value * 1.15
        }
    }
    if ($powerLimit -le 0) { $powerLimit = if ($cat -eq 'datacenter') { 265.0 } else { 290.0 } }
    return [pscustomobject]@{ MaxTempC = [Math]::Round($tempLimit, 1); MaxPowerW = [Math]::Round($powerLimit, 1) }
}

function Invoke-LoadTestWorkflow {
    param(
        $TargetGpu,
        $Nvidia,
        [int]$IdleSec = 10,
        [int]$LoadSec = 30,
        [int]$RecoverySec = 10,
        [int]$SampleIntervalMs = 1000,
        [int]$SizeMB = 64,
        [int]$Iterations = 5,
        [int]$TimeoutMs = 45000,
        [double]$MaxTempC = 0,
        [double]$MaxPowerW = 0
    )
    $rawTargetBdf = if ($TargetGpu -and $TargetGpu.bdf -and $TargetGpu.bdf.status -eq 'ok') { Normalize-Bdf -BusId ([string]$TargetGpu.bdf.value) } else { $null }
    $targetBdf = if ($rawTargetBdf -and ($rawTargetBdf -match '^[0-9a-f]{4}:[0-9a-f]{2}:[0-9a-f]{2}\.[0-7]$')) { $rawTargetBdf } else { $null }
    $wfStart = [DateTime]::UtcNow
    $limits = Get-LoadSafetyThresholds -TargetGpu $TargetGpu -Nvidia $Nvidia -MaxTempC $MaxTempC -MaxPowerW $MaxPowerW
    $samples = New-Object System.Collections.ArrayList
    $stopReason = 'completed'
    $benchRes = $null
    $abortLoad = $false

    $recordSample = {
        param([string]$Phase)
        $s = Get-GpuTelemetrySample -TargetBdf $targetBdf
        if ($null -eq $s) {
            return 'gpu_lost'
        }
        $now = [DateTime]::UtcNow
        [void]$samples.Add([ordered]@{
            phase          = $Phase
            rel_ms         = [int][Math]::Max(0, ($now - $wfStart).TotalMilliseconds)
            utc            = $now.ToString('yyyy-MM-ddTHH:mm:ssZ')
            pcie_gen       = $s.pcie_gen
            pcie_width     = $s.pcie_width
            temp_c         = $s.temp_c
            power_w        = $s.power_w
            clocks_sm_mhz  = $s.clocks_sm_mhz
            clocks_mem_mhz = $s.clocks_mem_mhz
            util_gpu_pct   = $s.util_gpu_pct
            pstate         = $s.pstate
        })
        if ($null -ne $s.temp_c -and [double]$s.temp_c -ge $limits.MaxTempC) { return 'thermal_limit' }
        if ($null -ne $s.power_w -and [double]$s.power_w -ge $limits.MaxPowerW) { return 'power_limit' }
        return $null
    }

    if (-not $targetBdf) {
        return [pscustomobject]@{
            BenchResult    = [pscustomobject]@{ status = 'skipped'; reason = 'missing_target_bdf' }
            FullSamples    = @()
            LoadTest       = $null
        }
    }

    # Phase 1: Idle baseline
    $idleLoops = [Math]::Max(0, [int][Math]::Ceiling(($IdleSec * 1000.0) / [Math]::Max(100, $SampleIntervalMs)))
    for ($i = 0; $i -lt $idleLoops; $i += 1) {
        $trip = & $recordSample 'idle'
        if ($trip) { $stopReason = $trip; $abortLoad = $true; break }
        if ($i -lt ($idleLoops - 1)) { Start-Sleep -Milliseconds $SampleIntervalMs }
    }

    # Phase 2: Pre-load threshold check (still idle before helper starts) + Sustained load + concurrent sampling
    if (-not $abortLoad) {
        $tripPre = & $recordSample 'idle'
        if ($tripPre) {
            $stopReason = $tripPre
            $abortLoad = $true
        }
    }

    if (-not $abortLoad) {
        $rootDir = if (-not [string]::IsNullOrWhiteSpace($env:VGA_BAT_DIR)) { $env:VGA_BAT_DIR } else { (Get-Location).Path }
        $exePath = @(
            (Join-Path $rootDir 'windows-v3.0\release\vgabench.exe'),
            (Join-Path $rootDir 'vgabench.exe'),
            (Join-Path $rootDir 'windows-v3.0\tools\vgabench\vgabench.exe')
        ) | Where-Object { Test-Path -LiteralPath $_ -PathType Leaf } | Select-Object -First 1

        $invokeCmdInfo = Get-Command Invoke-VgaBenchRaw -ErrorAction SilentlyContinue
        $hasMockRaw = $false
        if ($invokeCmdInfo -and $invokeCmdInfo.Definition -notmatch 'Invoke-ExternalCommandWithTimeout') {
            $hasMockRaw = $true
        }

        $loadDurationMs = [Math]::Max(0, $LoadSec * 1000)
        $benchTimeoutMs = [Math]::Max($TimeoutMs, $loadDurationMs + 15000)
        $toolDir = Join-Path $rootDir 'windows-v3.0\tools\vgabench'
        $goCmd = if (-not $exePath) { Get-Command go -ErrorAction SilentlyContinue } else { $null }
        $hasGoFallback = ($null -ne $goCmd) -and (Test-Path -LiteralPath (Join-Path $toolDir 'main.go') -PathType Leaf)

        if (-not $hasMockRaw -and ($exePath -or $hasGoFallback)) {
            # Run real vgabench (EXE or go run . fallback) asynchronously while draining stdout+stderr and watching thermal/power limits.
            $utf8NoBom = New-Object System.Text.UTF8Encoding($false)
            $psi = New-Object System.Diagnostics.ProcessStartInfo
            if ($exePath) {
                $psi.FileName = $exePath
                $psi.Arguments = "-bdf $targetBdf -size-mb $SizeMB -iters $Iterations -timeout-ms $benchTimeoutMs -duration-ms $loadDurationMs"
                $psi.WorkingDirectory = $rootDir
                $hardLimitMs = $benchTimeoutMs + 5000
            } else {
                $psi.FileName = $goCmd.Source
                $psi.Arguments = "run . -bdf $targetBdf -size-mb $SizeMB -iters $Iterations -timeout-ms $benchTimeoutMs -duration-ms $loadDurationMs"
                $psi.WorkingDirectory = $toolDir
                $hardLimitMs = $benchTimeoutMs + 20000
            }
            $psi.UseShellExecute = $false
            $psi.CreateNoWindow = $true
            $psi.RedirectStandardOutput = $true
            $psi.RedirectStandardError = $true
            $psi.StandardOutputEncoding = $utf8NoBom
            $psi.StandardErrorEncoding = $utf8NoBom
            $proc = New-Object System.Diagnostics.Process
            $proc.StartInfo = $psi
            try {
                [void]$proc.Start()
                $outTask = $proc.StandardOutput.ReadToEndAsync()
                $errTask = $proc.StandardError.ReadToEndAsync()
                $loadDeadline = [DateTime]::UtcNow.AddMilliseconds($hardLimitMs)
                while (-not $proc.HasExited) {
                    if ([DateTime]::UtcNow -gt $loadDeadline) {
                        $stopReason = 'timeout'
                        try { & taskkill.exe /PID $proc.Id /T /F 2>$null | Out-Null } catch {}
                        try { if (-not $proc.HasExited) { $proc.Kill() } } catch {}
                        break
                    }
                    Start-Sleep -Milliseconds $SampleIntervalMs
                    if ($proc.HasExited) { break }
                    $trip = & $recordSample 'load'
                    if ($trip) {
                        $stopReason = $trip
                        try { & taskkill.exe /PID $proc.Id /T /F 2>$null | Out-Null } catch {}
                        try { if (-not $proc.HasExited) { $proc.Kill() } } catch {}
                        break
                    }
                }
                [void]$proc.WaitForExit(2000)
                try { [void]$errTask.Wait(500) } catch {}
                if ($stopReason -eq 'completed' -and $outTask.Wait(1000)) {
                    $rawJson = ([string]$outTask.Result).Trim()
                    try { $benchRes = $rawJson | ConvertFrom-Json -ErrorAction Stop } catch { $benchRes = [pscustomobject]@{ status = 'error'; reason = 'invalid_vgabench_json' } }
                }
            } finally {
                $proc.Dispose()
            }
        } else {
            $rawJson = Invoke-VgaBenchRaw -TargetBdf $targetBdf -SizeMB $SizeMB -Iterations $Iterations -TimeoutMs $benchTimeoutMs -DurationMs $loadDurationMs
            if ([string]::IsNullOrWhiteSpace($rawJson)) {
                $benchRes = [pscustomobject]@{ status = 'unsupported'; reason = 'vgabench_helper_not_found' }
            } else {
                try { $benchRes = $rawJson | ConvertFrom-Json -ErrorAction Stop } catch { $benchRes = [pscustomobject]@{ status = 'error'; reason = 'invalid_vgabench_json' } }
            }
            if ($hasMockRaw -and $benchRes -and $benchRes.status -eq 'ok') {
                $loadLoops = [Math]::Max(1, [int][Math]::Ceiling($loadDurationMs / [Math]::Max(100, $SampleIntervalMs)))
                for ($li = 0; $li -lt $loadLoops; $li += 1) {
                    if ($li -gt 0) { Start-Sleep -Milliseconds $SampleIntervalMs }
                    $trip = & $recordSample 'load'
                    if ($trip) { $stopReason = $trip; break }
                }
            }
        }
    }

    # Phase 3: Recovery
    if ($stopReason -eq 'completed' -and $RecoverySec -gt 0) {
        $recLoops = [Math]::Max(1, [int][Math]::Ceiling(($RecoverySec * 1000.0) / [Math]::Max(100, $SampleIntervalMs)))
        for ($ri = 0; $ri -lt $recLoops; $ri += 1) {
            Start-Sleep -Milliseconds $SampleIntervalMs
            $trip = & $recordSample 'recovery'
            if ($trip) { $stopReason = $trip; break }
        }
    }

    $wfEnd = [DateTime]::UtcNow
    if ($null -eq $benchRes) {
        $benchRes = [pscustomobject]@{ status = $(if ($stopReason -eq 'timeout') { 'timeout' } else { 'error' }); bdf = $targetBdf; reason = "stopped_$stopReason" }
    }
    if ($stopReason -eq 'completed' -and $benchRes.status -ne 'ok') {
        if ($benchRes.status -eq 'timeout') {
            $stopReason = 'timeout'
        } elseif ($benchRes.status -in @('unsupported', 'skipped')) {
            $stopReason = 'not_run'
        } else {
            $stopReason = 'gpu_error'
        }
    }

    $allSamplesArr = $samples.ToArray()
    $truncated = ($allSamplesArr.Count -gt 120)
    $includedArr = if ($truncated) { @($allSamplesArr | Select-Object -First 120) } else { $allSamplesArr }

    $h2dMed = if ($null -ne (Get-ObjProp $benchRes 'h2d_bandwidth_gbps')) { [double]$benchRes.h2d_bandwidth_gbps } else { $null }
    $h2dMin = if ($null -ne (Get-ObjProp $benchRes 'h2d_min_gbps')) { [double]$benchRes.h2d_min_gbps } else { $h2dMed }
    $h2dMax = if ($null -ne (Get-ObjProp $benchRes 'h2d_max_gbps')) { [double]$benchRes.h2d_max_gbps } else { $h2dMed }
    $d2hMed = if ($null -ne (Get-ObjProp $benchRes 'd2h_bandwidth_gbps')) { [double]$benchRes.d2h_bandwidth_gbps } else { $null }
    $d2hMin = if ($null -ne (Get-ObjProp $benchRes 'd2h_min_gbps')) { [double]$benchRes.d2h_min_gbps } else { $d2hMed }
    $d2hMax = if ($null -ne (Get-ObjProp $benchRes 'd2h_max_gbps')) { [double]$benchRes.d2h_max_gbps } else { $d2hMed }
    $gflops = if ($null -ne (Get-ObjProp $benchRes 'fp32_gflops')) { [double]$benchRes.fp32_gflops } else { $null }

    $ltStatus = if ($stopReason -eq 'completed' -and $benchRes.status -eq 'ok') { 'ok' } elseif ($allSamplesArr.Count -gt 0 -and $stopReason -in @('thermal_limit', 'power_limit')) { 'partial' } elseif ($benchRes.status -in @('unsupported', 'skipped', 'timeout')) { [string]$benchRes.status } else { 'error' }
    $ltReason = if ($benchRes -and $benchRes.status -in @('unsupported', 'skipped') -and $benchRes.reason) {
        [string]$benchRes.reason
    } elseif ($stopReason -ne 'completed') {
        "Dừng tải do $stopReason ($($allSamplesArr.Count) mẫu đã lưu)"
    } else {
        "Idle ${IdleSec}s -> Load ${LoadSec}s -> Recovery ${RecoverySec}s ($($allSamplesArr.Count) mẫu)"
    }
    if ($ltReason.Length -gt 300) { $ltReason = $ltReason.Substring(0, 300) }

    $bwMethod = if ($benchRes.benchmark_method) { [string]$benchRes.benchmark_method } elseif ($benchRes.pinned_host -eq $true) { 'nvcuda_pinned_host' } else { 'nvcuda_pageable_host' }

    $loadTestObj = [ordered]@{
        status             = $ltStatus
        reason             = $ltReason
        helper_name        = 'vgabench'
        helper_version     = '1.0.0'
        target_bdf         = $targetBdf
        started_utc        = $wfStart.ToString('yyyy-MM-ddTHH:mm:ssZ')
        finished_utc       = $wfEnd.ToString('yyyy-MM-ddTHH:mm:ssZ')
        stop_reason        = $stopReason
        schedule           = [ordered]@{
            idle_sec           = $IdleSec
            load_sec           = $LoadSec
            recovery_sec       = $RecoverySec
            sample_interval_ms = $SampleIntervalMs
            warmup_included    = $true
        }
        actual_duration_ms = [int][Math]::Max(0, ($wfEnd - $wfStart).TotalMilliseconds)
        thresholds         = [ordered]@{
            max_temp_c  = $limits.MaxTempC
            max_power_w = $limits.MaxPowerW
            timeout_ms  = $TimeoutMs
        }
        pcie_bandwidth     = [ordered]@{
            method           = $bwMethod
            pinned_host      = [bool](Get-ObjProp $benchRes 'pinned_host')
            transfer_size_mb = [int]$(if ($null -ne (Get-ObjProp $benchRes 'transfer_size_mb')) { $benchRes.transfer_size_mb } else { 0 })
            iterations       = [int]$(if ($null -ne (Get-ObjProp $benchRes 'iterations')) { $benchRes.iterations } else { 0 })
            h2d_median_gbps  = New-ReportField -Value $h2dMed -Source 'vgabench' -Unit 'GB/s'
            h2d_min_gbps     = New-ReportField -Value $h2dMin -Source 'vgabench' -Unit 'GB/s'
            h2d_max_gbps     = New-ReportField -Value $h2dMax -Source 'vgabench' -Unit 'GB/s'
            d2h_median_gbps  = New-ReportField -Value $d2hMed -Source 'vgabench' -Unit 'GB/s'
            d2h_min_gbps     = New-ReportField -Value $d2hMin -Source 'vgabench' -Unit 'GB/s'
            d2h_max_gbps     = New-ReportField -Value $d2hMax -Source 'vgabench' -Unit 'GB/s'
        }
        compute_test       = [ordered]@{
            driver_api_version  = $(if ($null -ne (Get-ObjProp $benchRes 'driver_version')) { [int]$benchRes.driver_version } else { $null })
            compute_capability  = $(if (Get-ObjProp $benchRes 'compute_capability') { [string]$benchRes.compute_capability } else { $null })
            fp32_kernel_name    = 'fp32_saxpy'
            fp32_kernel_ok      = [bool](Get-ObjProp $benchRes 'fp32_kernel_ok')
            fp32_gflops         = New-ReportField -Value $gflops -Source 'vgabench' -Unit 'GFLOPS'
            tensor_check_status = 'skipped'
            tensor_reason       = 'Chưa chạy bài thử Tensor chuyên biệt'
        }
        timeseries         = [ordered]@{
            total_samples      = $allSamplesArr.Count
            included_samples   = $includedArr.Count
            truncated_to_local = $truncated
            samples            = [object[]]@($includedArr)
        }
    }

    if ($benchRes -is [pscustomobject]) {
        $benchRes | Add-Member -MemberType NoteProperty -Name 'has_timeseries' -Value ($allSamplesArr.Count -gt 0) -Force
    }

    return [pscustomobject]@{
        BenchResult = $benchRes
        LoadTest    = $loadTestObj
        FullSamples = $allSamplesArr
    }
}

function Convert-PcieSizeCodeToBytes {
    param($Code)
    if ($null -eq $Code) { return $null }
    $iv = 0
    if ([int]::TryParse([string]$Code, [ref]$iv) -and $iv -ge 0 -and $iv -le 5) {
        return [int](128 * [Math]::Pow(2, $iv))
    }
    return $null
}

function Parse-MibString {
    param([AllowNull()][string]$Raw)
    if ([string]::IsNullOrWhiteSpace($Raw)) { return $null }
    if ($Raw -match '([0-9]+(?:\.[0-9]+)?)\s*(MiB|GiB)?') {
        $v = [double]::Parse($Matches[1], [System.Globalization.CultureInfo]::InvariantCulture)
        if ($Matches[2] -eq 'GiB') { $v = $v * 1024.0 }
        return [int][Math]::Round($v)
    }
    return $null
}

function Get-PcieTopologyInfo {
    param([Parameter(Mandatory = $false)]$TargetGpu)
    $collectedUtc = (Get-Date).ToUniversalTime().ToString('yyyy-MM-ddTHH:mm:ssZ')
    $targetBdf = if ($TargetGpu -and $TargetGpu.bdf -and $TargetGpu.bdf.status -eq 'ok') {
        Normalize-Bdf -BusId ([string]$TargetGpu.bdf.value)
    } else {
        $null
    }
    $startId = if ($TargetGpu -and (Get-ObjProp $TargetGpu 'instance_id')) { [string](Get-ObjProp $TargetGpu 'instance_id') } else { $null }

    $chain = New-Object System.Collections.ArrayList
    $visited = New-Object 'System.Collections.Generic.HashSet[string]'
    $curId = $startId
    $gpuPropMap = @{}
    $hop = 0

    while (-not [string]::IsNullOrWhiteSpace($curId) -and $hop -lt 10) {
        if (-not $visited.Add($curId.ToUpperInvariant())) { break }
        $devObj = Get-RawPnpDeviceByInstanceId -InstanceId $curId
        $props = @(Get-RawPnpDeviceProperties -InstanceId $curId)
        $pMap = @{}
        foreach ($pr in $props) {
            if ($pr -and $pr.KeyName) { $pMap[$pr.KeyName] = $pr.Data }
        }
        if ($hop -eq 0) { $gpuPropMap = $pMap }

        $ids = Parse-PciIdsFromInstanceId -InstanceId $curId
        $nodeBdf = $null
        if ($pMap.ContainsKey('DEVPKEY_Device_BusNumber') -and $null -ne $pMap['DEVPKEY_Device_BusNumber'] -and $pMap.ContainsKey('DEVPKEY_Device_Address') -and $null -ne $pMap['DEVPKEY_Device_Address']) {
            $bNum = [int]$pMap['DEVPKEY_Device_BusNumber']
            $aVal = [int]$pMap['DEVPKEY_Device_Address']
            $dNum = ($aVal -shr 16) -band 0x1F
            $fNum = $aVal -band 0x07
            $nodeBdf = ('0000:{0:x2}:{1:x2}.{2}' -f $bNum, $dNum, $fNum)
        } elseif ($hop -eq 0) {
            $nodeBdf = $targetBdf
        }

        $dtCode = if ($pMap.ContainsKey('DEVPKEY_PciDevice_DeviceType') -and $null -ne $pMap['DEVPKEY_PciDevice_DeviceType']) { [int]$pMap['DEVPKEY_PciDevice_DeviceType'] } else { -1 }
        $devType = 'unknown'
        if ($curId -like 'ACPI\*') {
            $devType = 'root_complex'
        } else {
            switch ($dtCode) {
                { $_ -in @(2, 3, 4, 5) } { $devType = 'endpoint' }
                8 { $devType = 'root_port' }
                9 { $devType = 'upstream_switch' }
                10 { $devType = 'downstream_switch' }
                { $_ -in @(6, 7, 11, 12, 13) } { $devType = 'bridge' }
                default {
                    if ($hop -eq 0) { $devType = 'endpoint' }
                    elseif ($devObj -and $devObj.FriendlyName -match '(?i)Root Port') { $devType = 'root_port' }
                    elseif ($devObj -and $devObj.FriendlyName -match '(?i)Bridge|Switch') { $devType = 'bridge' }
                }
            }
        }
        $parentId = if ($pMap.ContainsKey('DEVPKEY_Device_Parent') -and -not [string]::IsNullOrWhiteSpace([string]$pMap['DEVPKEY_Device_Parent'])) { [string]$pMap['DEVPKEY_Device_Parent'] } else { $null }
        if ($hop -gt 0 -and $devType -eq 'bridge' -and $parentId -like 'ACPI\*') {
            $devType = 'root_port'
        }

        $role = if ($hop -eq 0) {
            'endpoint'
        } elseif ($devType -eq 'root_port') {
            'root_port'
        } elseif ($devType -eq 'root_complex') {
            'root_complex'
        } else {
            'bridge_or_switch'
        }

        $nMaxG = if ($pMap.ContainsKey('DEVPKEY_PciDevice_MaxLinkSpeed') -and [int]$pMap['DEVPKEY_PciDevice_MaxLinkSpeed'] -gt 0) { [int]$pMap['DEVPKEY_PciDevice_MaxLinkSpeed'] } else { $null }
        $nCurG = if ($pMap.ContainsKey('DEVPKEY_PciDevice_CurrentLinkSpeed') -and [int]$pMap['DEVPKEY_PciDevice_CurrentLinkSpeed'] -gt 0) { [int]$pMap['DEVPKEY_PciDevice_CurrentLinkSpeed'] } else { $null }
        $nMaxW = if ($pMap.ContainsKey('DEVPKEY_PciDevice_MaxLinkWidth') -and [int]$pMap['DEVPKEY_PciDevice_MaxLinkWidth'] -gt 0) { [int]$pMap['DEVPKEY_PciDevice_MaxLinkWidth'] } else { $null }
        $nCurW = if ($pMap.ContainsKey('DEVPKEY_PciDevice_CurrentLinkWidth') -and [int]$pMap['DEVPKEY_PciDevice_CurrentLinkWidth'] -gt 0) { [int]$pMap['DEVPKEY_PciDevice_CurrentLinkWidth'] } else { $null }

        $nodeName = if ($devObj -and $devObj.FriendlyName) { Remove-Pii -Text ([string]$devObj.FriendlyName) } elseif ($hop -eq 0 -and $TargetGpu -and $TargetGpu.name -and $TargetGpu.name.status -eq 'ok') { [string]$TargetGpu.name.value } else { $null }
        if ($nodeName -and $nodeName.Length -gt 200) { $nodeName = $nodeName.Substring(0, 200) }
        $nodeStatus = if ($pMap.Count -gt 0 -or $devObj) { 'ok' } else { 'unsupported' }

        [void]$chain.Add([ordered]@{
            role          = $role
            bdf           = $nodeBdf
            vendor_id     = $ids.Vendor
            device_id     = $ids.Device
            subsystem_id  = $ids.Subsys
            revision      = $ids.Revision
            name          = $nodeName
            device_type   = $devType
            source        = 'pnp'
            status        = $nodeStatus
            max_gen       = (New-ReportField -Value $nMaxG -Source 'pnp' -Unit 'gen')
            current_gen   = (New-ReportField -Value $nCurG -Source 'pnp' -Unit 'gen')
            max_width     = (New-ReportField -Value $nMaxW -Source 'pnp' -Unit 'lanes')
            current_width = (New-ReportField -Value $nCurW -Source 'pnp' -Unit 'lanes')
        })

        $curId = $parentId
        $hop += 1
    }

    $rpNode = $null
    $bridgeHops = 0
    foreach ($n in $chain) {
        if ($n.role -eq 'root_port') { $rpNode = $n; break }
        if ($n.role -eq 'bridge_or_switch') { $bridgeHops += 1 }
    }
    if ($rpNode) {
        $rpReason = if ($bridgeHops -gt 0) {
            "Đã nhận diện Root Port qua $bridgeHops nút bridge/switch trung gian; loại khe vật lý cần xác nhận"
        } else {
            'Đã nhận diện Root Port trực tiếp từ chuỗi cha PnP; loại khe vật lý cần xác nhận'
        }
        $rootPortObj = [ordered]@{
            identified = $true
            bdf        = $rpNode.bdf
            vendor_id  = $rpNode.vendor_id
            device_id  = $rpNode.device_id
            name       = $rpNode.name
            slot_type  = 'unknown'
            source     = 'pnp'
            reason     = $rpReason
        }
    } else {
        $rootPortObj = [ordered]@{
            identified = $false
            bdf        = $null
            vendor_id  = $null
            device_id  = $null
            name       = $null
            slot_type  = 'unknown'
            source     = 'pnp'
            reason     = 'Không xác định được nút PCIe Root Port từ DEVPKEY_Device_Parent'
        }
    }

    # ASPM policy via powercfg
    $rawPowerCfg = Get-RawPowerCfgAspm
    $schemeGuid = $null
    $acPolicyField = New-ReportField -Value $null -Source 'powercfg' -Status 'unsupported'
    $dcPolicyField = New-ReportField -Value $null -Source 'powercfg' -Status 'unsupported'
    $mapAspmIdx = {
        param([string]$HexIdx)
        switch ($HexIdx.ToLowerInvariant()) {
            '00000000' { return 'off' }
            '00000001' { return 'moderate_power_savings' }
            '00000002' { return 'maximum_power_savings' }
            default { return "index_0x$HexIdx" }
        }
    }
    if (-not [string]::IsNullOrWhiteSpace($rawPowerCfg)) {
        if ($rawPowerCfg -match 'Power Scheme GUID:\s*([0-9a-fA-F-]+)') {
            $schemeGuid = $Matches[1].ToLowerInvariant()
        } elseif ($rawPowerCfg -match '\b([0-9a-fA-F]{8}-[0-9a-fA-F]{4}-[0-9a-fA-F]{4}-[0-9a-fA-F]{4}-[0-9a-fA-F]{12})\b') {
            $schemeGuid = $Matches[1].ToLowerInvariant()
        }
        $acHex = $null; $dcHex = $null
        if ($rawPowerCfg -match 'Current AC Power Setting Index:\s*0x([0-9a-fA-F]+)') { $acHex = $Matches[1] }
        if ($rawPowerCfg -match 'Current DC Power Setting Index:\s*0x([0-9a-fA-F]+)') { $dcHex = $Matches[1] }
        if (-not $acHex -or -not $dcHex) {
            $hexMatches = [regex]::Matches($rawPowerCfg, '0x([0-9a-fA-F]{8})')
            if ($hexMatches.Count -ge 2) {
                if (-not $acHex) { $acHex = $hexMatches[$hexMatches.Count - 2].Groups[1].Value }
                if (-not $dcHex) { $dcHex = $hexMatches[$hexMatches.Count - 1].Groups[1].Value }
            }
        }
        if ($acHex) { $acPolicyField = New-ReportField -Value (& $mapAspmIdx $acHex) -Source 'powercfg' }
        if ($dcHex) { $dcPolicyField = New-ReportField -Value (& $mapAspmIdx $dcHex) -Source 'powercfg' }
    }
    $aspmObj = [ordered]@{
        policy_scheme_guid    = $schemeGuid
        policy_ac             = $acPolicyField
        policy_dc             = $dcPolicyField
        endpoint_link_control = New-ReportField -Value $null -Source 'pnp' -Status 'unsupported'
        upstream_link_control = New-ReportField -Value $null -Source 'pnp' -Status 'unsupported'
        policy_note           = 'Chính sách powercfg chỉ phản ánh cấu hình nguồn Windows; chưa đọc thanh ghi LnkCtl ASPM phần cứng.'
    }

    # MPS / MRRS / AER + nvidia-smi XML BAR1 & Replay
    $mpsMax = if ($gpuPropMap.ContainsKey('DEVPKEY_PciDevice_MaxPayloadSize')) { Convert-PcieSizeCodeToBytes $gpuPropMap['DEVPKEY_PciDevice_MaxPayloadSize'] } else { $null }
    $mpsCur = if ($gpuPropMap.ContainsKey('DEVPKEY_PciDevice_CurrentPayloadSize')) { Convert-PcieSizeCodeToBytes $gpuPropMap['DEVPKEY_PciDevice_CurrentPayloadSize'] } else { $null }
    $mrrsCur = if ($gpuPropMap.ContainsKey('DEVPKEY_PciDevice_MaxReadRequestSize')) { Convert-PcieSizeCodeToBytes $gpuPropMap['DEVPKEY_PciDevice_MaxReadRequestSize'] } else { $null }
    $aerPresent = if ($gpuPropMap.ContainsKey('DEVPKEY_PciDevice_AERCapabilityPresent') -and $null -ne $gpuPropMap['DEVPKEY_PciDevice_AERCapabilityPresent']) { [bool]$gpuPropMap['DEVPKEY_PciDevice_AERCapabilityPresent'] } else { $null }

    $replayVal = $null; $replayRollVal = $null; $hostMaxGenVal = $null
    $bar1Total = $null; $bar1Used = $null; $bar1Free = $null
    $rawXml = Get-RawNvidiaXml
    if (-not [string]::IsNullOrWhiteSpace($rawXml)) {
        try {
            [xml]$xDoc = $rawXml
            $xGpus = @($xDoc.nvidia_smi_log.gpu)
            $matchedX = $null
            foreach ($xg in $xGpus) {
                $xBdf = Normalize-Bdf -BusId ([string]$xg.pci.pci_bus_id)
                if ($targetBdf -and $xBdf -eq $targetBdf) { $matchedX = $xg; break }
            }
            if (-not $matchedX -and $xGpus.Count -eq 1 -and -not $targetBdf) {
                $matchedX = $xGpus[0]
            }
            if ($matchedX) {
                $iv = 0
                if ($matchedX.pci.replay_counter -and [int]::TryParse(([string]$matchedX.pci.replay_counter).Trim(), [ref]$iv)) { $replayVal = $iv }
                if ($matchedX.pci.replay_rollover_counter -and [int]::TryParse(([string]$matchedX.pci.replay_rollover_counter).Trim(), [ref]$iv)) { $replayRollVal = $iv }
                if ($matchedX.pci.pci_gpu_link_info -and $matchedX.pci.pci_gpu_link_info.pcie_gen -and $matchedX.pci.pci_gpu_link_info.pcie_gen.max_host_link_gen -and [int]::TryParse(([string]$matchedX.pci.pci_gpu_link_info.pcie_gen.max_host_link_gen).Trim(), [ref]$iv)) {
                    $hostMaxGenVal = $iv
                }
                if ($matchedX.bar1_memory_usage) {
                    $bar1Total = Parse-MibString ([string]$matchedX.bar1_memory_usage.total)
                    $bar1Used = Parse-MibString ([string]$matchedX.bar1_memory_usage.used)
                    $bar1Free = Parse-MibString ([string]$matchedX.bar1_memory_usage.free)
                }
            }
        } catch {}
    }

    $pcieCapsObj = [ordered]@{
        mps_supported_bytes     = New-ReportField -Value $mpsMax -Source 'pnp' -Unit 'bytes'
        mps_current_bytes       = New-ReportField -Value $mpsCur -Source 'pnp' -Unit 'bytes'
        mrrs_current_bytes      = New-ReportField -Value $mrrsCur -Source 'pnp' -Unit 'bytes'
        aer_capable             = New-ReportField -Value $aerPresent -Source 'pnp'
        replay_counter          = New-ReportField -Value $replayVal -Source 'nvidia-smi-xml' -Unit 'count'
        replay_rollover_counter = New-ReportField -Value $replayRollVal -Source 'nvidia-smi-xml' -Unit 'count'
        link_gen_host_max       = New-ReportField -Value $hostMaxGenVal -Source 'nvidia-smi-xml' -Unit 'gen'
        tls_target              = New-ReportField -Value $null -Source 'pnp' -Unit 'gen' -Status 'unsupported'
    }

    $bars = New-Object System.Collections.ArrayList
    $rawMem = @(Get-RawCimDeviceMemoryRanges -PnpDeviceId $startId)
    $barIdx = 0
    foreach ($rm in $rawMem) {
        if ($barIdx -ge 16) { break }
        if ($null -ne $rm -and $null -ne $rm.StartingAddress -and $null -ne $rm.EndingAddress) {
            $sAddr = [double]$rm.StartingAddress
            $eAddr = [double]$rm.EndingAddress
            if ($eAddr -ge $sAddr) {
                $szMib = [Math]::Round(($eAddr - $sAddr + 1.0) / 1048576.0, 2)
                [void]$bars.Add([ordered]@{
                    index    = $barIdx
                    size_mib = $szMib
                    above_4g = ($eAddr -gt 4294967295.0)
                    source   = 'cim_memory'
                })
                $barIdx += 1
            }
        }
    }

    $rebarObj = [ordered]@{
        bar1_total_mib          = New-ReportField -Value $bar1Total -Source 'nvidia-smi-xml' -Unit 'MiB'
        bar1_used_mib           = New-ReportField -Value $bar1Used -Source 'nvidia-smi-xml' -Unit 'MiB'
        bar1_free_mib           = New-ReportField -Value $bar1Free -Source 'nvidia-smi-xml' -Unit 'MiB'
        allocated_memory_bars   = $bars.ToArray()
        rebar_capability_status = 'unknown'
        rebar_status_reason     = 'Chỉ đọc BAR1 Total từ nvidia-smi và tài nguyên bộ nhớ Windows; chưa đọc thanh ghi PCIe ReBAR Extended Capability.'
    }

    return [ordered]@{
        target_bdf    = $targetBdf
        collected_utc = $collectedUtc
        upstream_chain= $chain.ToArray()
        root_port     = $rootPortObj
        aspm          = $aspmObj
        pcie_caps     = $pcieCapsObj
        rebar         = $rebarObj
    }
}

function New-Report {
    param(
        [Parameter(Mandatory = $false)]$Inventory,
        [Parameter(Mandatory = $false)]$Nvidia,
        [Parameter(Mandatory = $false)]$Context,
        [AllowNull()][string]$ExperimentDir = $null,
        [AllowNull()][string]$TargetBdf = $null,
        [Parameter(Mandatory = $false)]$Security = $null,
        [AllowNull()][string]$LegacyStatusDir = $null,
        [AllowNull()][string]$CollectionStartedUtc = $null,
        [switch]$KeepHistory,
        [Parameter(Mandatory = $false)]$LoadBench = $null,
        [Parameter(Mandatory = $false)]$Topology = $null,
        [Parameter(Mandatory = $false)]$LoadTest = $null,
        [Parameter(Mandatory = $false)]$Stability = $null,
        [Parameter(Mandatory = $false)]$ErrorReport = $null
    )
    $startedUtc = if (-not [string]::IsNullOrWhiteSpace($CollectionStartedUtc)) { $CollectionStartedUtc } else { (Get-Date).ToUniversalTime().ToString('yyyy-MM-ddTHH:mm:ssZ') }
    $invArray = @($Inventory)
    $gpuEntries = New-Object System.Collections.ArrayList
    $hasInvError = $false
    foreach ($g in $invArray) {
        $vidVal = if ($g.vendor_id -and $g.vendor_id.status -eq 'ok') { [string]$g.vendor_id.value } else { $null }
        $didVal = if ($g.device_id -and $g.device_id.status -eq 'ok') { [string]$g.device_id.value } else { $null }
        $nameVal = if ($g.name -and $g.name.status -eq 'ok') { [string]$g.name.value } else { $null }
        $profObj = if ($null -ne $g.profile) { $g.profile } else { Get-GpuProfileDetails -VendorId $vidVal -DeviceId $didVal -Name $nameVal }
        $drvObj = if ($null -ne $g.driver) {
            $g.driver
        } else {
            [ordered]@{
                provider      = New-ReportField -Value $null -Source 'pnp' -Status 'unsupported'
                date          = New-ReportField -Value $null -Source 'pnp' -Status 'unsupported'
                inf_name      = New-ReportField -Value $null -Source 'pnp' -Status 'unsupported'
                service       = New-ReportField -Value $null -Source 'pnp' -Status 'unsupported'
                problem_code  = New-ReportField -Value $null -Source 'pnp' -Status 'unsupported'
                location_path = New-ReportField -Value $null -Source 'pnp' -Status 'unsupported'
            }
        }
        if ($g.bdf -and $g.bdf.status -eq 'error') { $hasInvError = $true }
        $entry = [ordered]@{
            bdf            = $g.bdf
            vendor_id      = $g.vendor_id
            device_id      = $g.device_id
            subsystem_id   = $g.subsystem_id
            revision       = $g.revision
            name           = $g.name
            pnp_status     = $g.pnp_status
            driver_version = $g.driver_version
            profile        = $profObj
            driver         = $drvObj
        }
        if ($null -ne $g.pcie) { $entry['pcie'] = $g.pcie }
        if ($null -ne $g.nvidia) { $entry['nvidia'] = $g.nvidia }
        [void]$gpuEntries.Add($entry)
    }

    $primaryGpu = Select-TargetGpu -Inventory $invArray -TargetBdf $TargetBdf
    $resolvedTargetBdf = if ($primaryGpu -and $primaryGpu.bdf -and $primaryGpu.bdf.status -eq 'ok') {
        Normalize-Bdf -BusId ([string]$primaryGpu.bdf.value)
    } else {
        $null
    }

    $topPcie = $null
    if ($primaryGpu -and $primaryGpu.pcie) {
        $topPcie = $primaryGpu.pcie
    } elseif ($Nvidia -and $Nvidia.fields) {
        $topPcie = [ordered]@{
            max_gen       = $Nvidia.fields['pcie.link.gen.max']
            current_gen   = $Nvidia.fields['pcie.link.gen.gpucurrent']
            max_width     = $Nvidia.fields['pcie.link.width.max']
            current_width = $Nvidia.fields['pcie.link.width.current']
        }
    } else {
        $topPcie = [ordered]@{
            max_gen       = New-ReportField -Value $null -Source 'pnp' -Unit 'gen' -Status 'unsupported'
            current_gen   = New-ReportField -Value $null -Source 'pnp' -Unit 'gen' -Status 'unsupported'
            max_width     = New-ReportField -Value $null -Source 'pnp' -Unit 'lanes' -Status 'unsupported'
            current_width = New-ReportField -Value $null -Source 'pnp' -Unit 'lanes' -Status 'unsupported'
        }
    }

    $plat = Get-RawPlatformInfo
    $secObj = if ($null -ne $Security) { $Security } else { Get-SecurityAndBootInfo }
    $legacyObj = Get-LegacyUnlockStatus -StatusDir $LegacyStatusDir
    $notesClean = if ($Context -and $Context.notes) { Remove-Pii -Text ([string]$Context.notes) } else { '' }
    if ($notesClean.Length -gt 500) { $notesClean = $notesClean.Substring(0, 500) }

    $ctxObj = [ordered]@{
        mod_state = if ($Context -and $Context.mod_state) { [string]$Context.mod_state } else { 'unknown' }
        mod_type  = if ($Context -and $Context.mod_type) { [string]$Context.mod_type } else { 'unknown' }
        riser     = if ($Context -and $Context.riser) { [string]$Context.riser } else { 'unknown' }
        slot      = if ($Context -and $Context.slot) { [string]$Context.slot } else { 'unknown' }
        stage     = if ($Context -and $Context.stage) { [string]$Context.stage } else { 'unknown' }
        notes     = $notesClean
    }

    $missingList = New-Object 'System.Collections.Generic.List[string]'
    if ($Nvidia -and $null -ne $Nvidia.missing) {
        foreach ($m in @($Nvidia.missing)) {
            if (-not [string]::IsNullOrEmpty([string]$m)) {
                [void]$missingList.Add([string]$m)
            }
        }
    }
    $nvBlock = [ordered]@{
        complete = if ($Nvidia) { [bool]$Nvidia.complete } else { $false }
        missing  = $missingList.ToArray()
        fields   = if ($Nvidia -and $Nvidia.fields) { $Nvidia.fields } else { (New-EmptyNvidiaBlock -Status 'skipped').fields }
    }
    if ($Nvidia -and $null -ne $Nvidia.extended) {
        $extMiss = New-Object 'System.Collections.Generic.List[string]'
        if ($null -ne $Nvidia.extended_missing) {
            foreach ($em in @($Nvidia.extended_missing)) {
                if (-not [string]::IsNullOrEmpty([string]$em)) { [void]$extMiss.Add([string]$em) }
            }
        }
        $nvBlock['extended'] = $Nvidia.extended
        $nvBlock['extended_missing'] = $extMiss.ToArray()
    }

    $prevReportId = Get-PreviousReportId -BaseDir $ExperimentDir -KeepHistory:$KeepHistory
    $finishedUtc = (Get-Date).ToUniversalTime().ToString('yyyy-MM-ddTHH:mm:ssZ')
    $pnpTs = if ($script:LastSourceTimestamps['pnp_utc']) { $script:LastSourceTimestamps['pnp_utc'] } else { $finishedUtc }
    $cimTs = if ($script:LastSourceTimestamps['cim_utc']) { $script:LastSourceTimestamps['cim_utc'] } else { $finishedUtc }
    $nvTs = $script:LastSourceTimestamps['nvidia_smi_utc']
    $secTs = if ($script:LastSourceTimestamps['security_utc']) { $script:LastSourceTimestamps['security_utc'] } else { $finishedUtc }

    $linkIdleMissing = New-Object 'System.Collections.Generic.List[string]'
    if (-not ($topPcie.current_gen -and $topPcie.current_gen.status -eq 'ok')) { [void]$linkIdleMissing.Add('pcie.current_gen') }
    if (-not ($topPcie.current_width -and $topPcie.current_width.status -eq 'ok')) { [void]$linkIdleMissing.Add('pcie.current_width') }
    if (-not $nvBlock.complete) { [void]$linkIdleMissing.Add('nvidia_basic_fields') }
    $linkIdleOk = ($linkIdleMissing.Count -eq 0)

    $invMissing = New-Object 'System.Collections.Generic.List[string]'
    if ($invArray.Count -eq 0) { [void]$invMissing.Add('gpus') }
    if ($hasInvError) { [void]$invMissing.Add('gpu_pnp_properties') }

    $compMissing = New-Object 'System.Collections.Generic.List[string]'
    [void]$compMissing.Add($(if ($prevReportId) { 'paired_load_metrics' } else { 'previous_report_id' }))

    $newCompEntry = {
        param([bool]$Complete, [string]$Status, [string[]]$Missing, [string]$Reason)
        $list = New-Object 'System.Collections.Generic.List[string]'
        foreach ($m in @($Missing)) {
            if (-not [string]::IsNullOrEmpty([string]$m)) { [void]$list.Add([string]$m) }
        }
        return [ordered]@{
            complete = $Complete
            status   = $Status
            missing  = $list.ToArray()
            reason   = $Reason
        }
    }

    $truncateReason = {
        param([string]$Txt)
        $clean = Remove-Pii -Text $Txt
        if ($clean.Length -gt 200) { return $clean.Substring(0, 200) }
        return $clean
    }

    $evidenceLevel = 'reported'
    $linkLoadEntry = & $newCompEntry $false 'skipped' @('h2d_d2h', 'load_timeseries') 'Chưa chạy bài thử tải GPU (chế độ P2)'
    $computeEntry = & $newCompEntry $false 'skipped' @('cuda_runtime', 'tensor_check') 'Chưa chạy helper kiểm tra tính toán/Tensor (chế độ P2)'
    $targetTensorApp = 'unknown'
    if ($primaryGpu) {
        $pVid = if ($primaryGpu.vendor_id -and $primaryGpu.vendor_id.status -eq 'ok') { [string]$primaryGpu.vendor_id.value } else { $null }
        $pDid = if ($primaryGpu.device_id -and $primaryGpu.device_id.status -eq 'ok') { [string]$primaryGpu.device_id.value } else { $null }
        $pName = if ($primaryGpu.name -and $primaryGpu.name.status -eq 'ok') { [string]$primaryGpu.name.value } else { $null }
        $pDet = if ($primaryGpu.profile) { $primaryGpu.profile } else { Get-GpuProfileDetails -VendorId $pVid -DeviceId $pDid -Name $pName }
        if ($pDet -and $pDet.tensor_applicable) { $targetTensorApp = [string]$pDet.tensor_applicable }
    }
    if ($null -ne $LoadBench) {
        if ($LoadBench.status -eq 'ok' -and $LoadBench.fp32_kernel_ok -eq $true) {
            $evidenceLevel = 'observed'
            $loadReason = & $truncateReason ("H2D=$($LoadBench.h2d_bandwidth_gbps) GB/s, D2H=$($LoadBench.d2h_bandwidth_gbps) GB/s ($($LoadBench.transfer_size_mb) MiB, pinned=$($LoadBench.pinned_host))")
            $compReason = & $truncateReason ("CUDA PTX FP32 OK ($($LoadBench.fp32_gflops) GFLOPS, CC $($LoadBench.compute_capability))")
            $hasTs = ([bool](Get-ObjProp $LoadBench 'has_timeseries')) -or ($null -ne (Get-ObjProp $LoadBench 'timeseries') -and [int](Get-ObjProp (Get-ObjProp $LoadBench 'timeseries') 'total_samples') -gt 0)
            if ($hasTs) {
                $linkLoadEntry = & $newCompEntry $true 'ok' @() $loadReason
            } else {
                $linkLoadEntry = & $newCompEntry $false 'partial' @('load_timeseries') (& $truncateReason "$loadReason (chưa có chuỗi mẫu time-series)")
            }
            $hasTensorCheck = [bool](Get-ObjProp $LoadBench 'tensor_checked')
            if ($targetTensorApp -eq 'no') {
                $computeEntry = & $newCompEntry $true 'ok' @() (& $truncateReason "$compReason (Tensor N/A theo hồ sơ GPU)")
            } elseif ($hasTensorCheck) {
                $computeEntry = & $newCompEntry $true 'ok' @() $compReason
            } else {
                $computeEntry = & $newCompEntry $false 'partial' @('tensor_check') (& $truncateReason "$compReason (chưa thử Tensor chuyên biệt)")
            }
        } else {
            $bStatus = if ($LoadBench.status -in @('ok', 'partial', 'skipped', 'unsupported', 'error')) { [string]$LoadBench.status } else { 'error' }
            if ($bStatus -eq 'ok') { $bStatus = 'error' }
            $bReason = if ($LoadBench.reason) { & $truncateReason ([string]$LoadBench.reason) } else { "vgabench status=$bStatus" }
            $linkLoadEntry = & $newCompEntry $false $bStatus @('h2d_d2h', 'load_timeseries') $bReason
            $computeEntry = & $newCompEntry $false $bStatus @('cuda_runtime', 'fp32_kernel', 'tensor_check') $bReason
        }
    }

    $topoObj = $Topology
    if ($null -eq $topoObj -and $primaryGpu -and (Get-ObjProp $primaryGpu 'instance_id')) {
        $topoObj = Get-PcieTopologyInfo -TargetGpu $primaryGpu
    }

    $topoMissing = New-Object 'System.Collections.Generic.List[string]'
    $topoReason = 'Chế độ cơ bản P1 chưa đọc topology upstream và PCIe BAR (chờ P3)'
    if ($null -ne $topoObj) {
        if (-not ($topoObj.root_port -and $topoObj.root_port.identified)) { [void]$topoMissing.Add('upstream_root_port') }
        if (-not ($topoObj.pcie_caps -and $topoObj.pcie_caps.tls_target -and $topoObj.pcie_caps.tls_target.status -eq 'ok')) { [void]$topoMissing.Add('tls') }
        if (-not ($topoObj.aspm -and $topoObj.aspm.endpoint_link_control -and $topoObj.aspm.endpoint_link_control.status -eq 'ok')) { [void]$topoMissing.Add('aspm_hw_state') }
        if (-not ($topoObj.rebar -and $topoObj.rebar.rebar_capability_status -in @('enabled', 'disabled'))) { [void]$topoMissing.Add('rebar_capability') }
        $rpTag = if ($topoObj.root_port -and $topoObj.root_port.identified) { "$($topoObj.root_port.vendor_id):$($topoObj.root_port.device_id)" } else { 'unknown' }
        $aspmAcTag = if ($topoObj.aspm -and $topoObj.aspm.policy_ac -and $null -ne $topoObj.aspm.policy_ac.value -and '' -ne [string]$topoObj.aspm.policy_ac.value) { [string]$topoObj.aspm.policy_ac.value } else { 'unknown' }
        $mrrsTag = if ($topoObj.pcie_caps -and $topoObj.pcie_caps.mrrs_current_bytes -and $null -ne $topoObj.pcie_caps.mrrs_current_bytes.value) { "$($topoObj.pcie_caps.mrrs_current_bytes.value)B" } else { 'unknown' }
        $bar1Tag = if ($topoObj.rebar -and $topoObj.rebar.bar1_total_mib -and $null -ne $topoObj.rebar.bar1_total_mib.value) { "$($topoObj.rebar.bar1_total_mib.value)MiB" } else { 'unknown' }
        $topoReason = & $truncateReason ("RootPort=$rpTag, ASPM_AC=$aspmAcTag, MRRS=$mrrsTag, BAR1=$bar1Tag (thiếu thanh ghi HW TLS/LnkCtl/ReBAR)")
    } else {
        [void]$topoMissing.Add('upstream_root_port')
        [void]$topoMissing.Add('tls')
        [void]$topoMissing.Add('aspm')
        [void]$topoMissing.Add('rebar_capability')
    }
    $topoOk = ($topoMissing.Count -eq 0)

    $stabObj = $Stability
    $stabMissing = New-Object 'System.Collections.Generic.List[string]'
    $stabComplete = $false
    $stabStatus = 'skipped'
    $stabReason = 'Chưa ghi cửa sổ ổn định dưới tải (chế độ P2)'
    $hasRanLoad = ($null -ne $LoadBench -and $LoadBench.status -eq 'ok') -or ($null -ne $LoadTest -and $LoadTest.status -in @('ok', 'partial'))
    if ($null -ne $stabObj) {
        if ($stabObj.query_status -ne 'ok') {
            $stabStatus = if ($stabObj.query_status -in @('permission_denied', 'error', 'timeout')) { 'error' } else { 'partial' }
            [void]$stabMissing.Add('whea_events')
            [void]$stabMissing.Add('tdr_events')
            $stabReason = & $truncateReason ("Không thể đọc Event Log System: query_status=$($stabObj.query_status)")
        } else {
            $wMatched = if ($stabObj.whea) { [int]$stabObj.whea.pcie_matched_count } else { 0 }
            $tCand = if ($stabObj.tdr) { [int]$stabObj.tdr.candidate_tdr_count } else { 0 }
            $tDisp = if ($stabObj.tdr) { [int]$stabObj.tdr.display_reset_count } else { 0 }
            if ($wMatched -gt 0 -or $tCand -gt 0 -or $tDisp -gt 0) {
                $stabStatus = 'error'
                $stabComplete = $false
                $stabReason = & $truncateReason ("Phát hiện sự kiện lỗi trong cửa sổ đo: WHEA_PCIe=$wMatched, TDR=$tCand, DisplayReset=$tDisp")
            } elseif ($hasRanLoad) {
                $stabStatus = 'ok'
                $stabComplete = $true
                $stabReason = 'Truy vấn thành công: không thấy sự kiện WHEA/TDR khớp trong cửa sổ đo dưới tải'
            } else {
                $stabStatus = 'partial'
                $stabComplete = $false
                [void]$stabMissing.Add('load_stability_window')
                $stabReason = 'Truy vấn thành công (nhàn rỗi): không thấy sự kiện WHEA/TDR khớp trong cửa sổ đo (chưa thử dưới tải)'
            }
        }
    } else {
        [void]$stabMissing.Add('whea_events')
        [void]$stabMissing.Add('tdr_events')
    }

    $experimentId = Get-OrCreateExperimentId -BaseDir $ExperimentDir -KeepHistory:$KeepHistory

    $completeness = [ordered]@{
        inventory  = (& $newCompEntry ($invMissing.Count -eq 0) $(if ($invMissing.Count -eq 0) { 'ok' } elseif ($invArray.Count -gt 0) { 'partial' } else { 'error' }) $invMissing.ToArray() $(if ($invMissing.Count -eq 0) { '' } else { 'Một hoặc nhiều GPU lỗi đọc thuộc tính PnP' }))
        topology   = (& $newCompEntry $topoOk $(if ($topoOk) { 'ok' } else { 'partial' }) $topoMissing.ToArray() $topoReason)
        link_idle  = (& $newCompEntry $linkIdleOk $(if ($linkIdleOk) { 'ok' } else { 'partial' }) $linkIdleMissing.ToArray() $(if ($linkIdleOk) { '' } else { 'Thiếu một phần thông số link hoặc nvidia-smi cơ bản ở trạng thái nhàn rỗi' }))
        link_load  = $linkLoadEntry
        compute    = $computeEntry
        stability  = (& $newCompEntry $stabComplete $stabStatus $stabMissing.ToArray() $stabReason)
        comparison = (& $newCompEntry $false $(if ($prevReportId) { 'partial' } else { 'skipped' }) $compMissing.ToArray() $(if ($prevReportId) { 'Đã liên kết báo cáo trước nhưng chưa có dữ liệu đối chứng dưới tải' } else { 'Chưa có báo cáo trước trong experiment này' }))
    }

    $resultReport = [ordered]@{
        schema_version          = $script:SchemaVersion
        collector_version       = $script:CollectorVersion
        report_id               = [guid]::NewGuid().ToString()
        previous_report_id      = $prevReportId
        created_utc             = $finishedUtc
        collection_started_utc  = $startedUtc
        collection_finished_utc = $finishedUtc
        source_timestamps       = [ordered]@{
            pnp_utc        = $pnpTs
            cim_utc        = $cimTs
            nvidia_smi_utc = $nvTs
            security_utc   = $secTs
        }
        experiment_id           = $experimentId
        target_bdf              = $resolvedTargetBdf
        evidence_level          = $evidenceLevel
        consent                 = $true
        gpus                    = $gpuEntries.ToArray()
        nvidia                  = $nvBlock
        pcie                    = $topPcie
        platform                = [ordered]@{
            cpu             = New-ReportField -Value $plat.Cpu -Source 'cim'
            mainboard_model = New-ReportField -Value $plat.Mainboard -Source 'cim'
            bios_version    = New-ReportField -Value $plat.Bios -Source 'cim'
            os_build        = New-ReportField -Value $plat.OsBuild -Source 'cim'
        }
        security                = $secObj
        completeness            = $completeness
        legacy_status           = $legacyObj
        context                 = $ctxObj
    }
    if ($null -ne $topoObj) {
        $resultReport['topology'] = $topoObj
    }
    if ($null -ne $LoadTest) {
        $resultReport['load_test'] = $LoadTest
    }
    if ($null -ne $stabObj) {
        $resultReport['stability'] = $stabObj
    }
    if ($null -ne $ErrorReport) {
        $resultReport['error_report'] = $ErrorReport
    }
    if (-not [string]::IsNullOrWhiteSpace($prevReportId)) {
        $cmpRes = Get-ExperimentComparison -CurrentReport $resultReport -PreviousReportId $prevReportId -ExperimentId $experimentId -ExperimentDir $ExperimentDir -Inventory $invArray
        if ($null -ne $cmpRes -and $null -ne $cmpRes.Comparison) {
            $resultReport['comparison'] = $cmpRes.Comparison
            $resultReport['completeness']['comparison'] = (& $newCompEntry ([bool]$cmpRes.Complete) ([string]$cmpRes.CompStatus) ([string[]]$cmpRes.Missing) ([string]$cmpRes.Reason))
            if ($cmpRes.Comparison.status -eq 'ok' -and $resultReport['evidence_level'] -eq 'observed') {
                $resultReport['evidence_level'] = 'compared'
            }
        }
    }
    return $resultReport
}

function Get-ObjProp {
    param($Obj, [string]$Name)
    if ($null -eq $Obj) { return $null }
    if ($Obj -is [System.Collections.IDictionary]) {
        if ($Obj.Contains($Name)) { return $Obj[$Name] }
        return $null
    }
    $prop = $Obj.PSObject.Properties[$Name]
    if ($prop) { return $prop.Value }
    return $null
}

function Format-PcieLink {
    param($GenField, $WidthField)
    $genText = if ($GenField -and $GenField.status -eq 'ok' -and $null -ne $GenField.value) { "$($GenField.value)" } else { '?' }
    $widthText = if ($WidthField -and $WidthField.status -eq 'ok' -and $null -ne $WidthField.value) { "$($WidthField.value)" } else { '?' }
    return "Gen$genText ×$widthText"
}

function Get-PcieSourceWarnings {
    param(
        $Report,
        [AllowNull()][string]$Lang = 'vi'
    )
    $normLang = Resolve-CollectorLangCode -Raw $Lang
    if (-not $normLang) { $normLang = 'vi' }
    $warnings = New-Object 'System.Collections.Generic.List[string]'
    if (-not $Report -or -not $Report.pcie -or -not $Report.nvidia -or -not $Report.nvidia.fields) {
        return $warnings.ToArray()
    }
    $pcie = $Report.pcie
    $nvFields = $Report.nvidia.fields

    $pnpCurGen = Get-ObjProp $pcie 'current_gen'
    $pnpCurW = Get-ObjProp $pcie 'current_width'
    $nvCurGen = Get-ObjProp $nvFields 'pcie.link.gen.gpucurrent'
    $nvCurW = Get-ObjProp $nvFields 'pcie.link.width.current'
    $warnings = New-Object 'System.Collections.Generic.List[string]'
    $diagnostics = New-Object 'System.Collections.Generic.List[string]'
    $targetGpu = Select-TargetGpu -Inventory @($Report.gpus) -TargetBdf $Report.target_bdf
    $problemCode = if ($targetGpu -and $targetGpu.driver) { Get-ObjProp $targetGpu.driver 'problem_code' } else { $null }
    $legacyStatus = Get-ObjProp $Report 'legacy_status'
    $hasPnpDriverProblem = $problemCode -and $problemCode.status -eq 'ok' -and [int]$problemCode.value -gt 0
    $hasExplicitDriverFailure = $legacyStatus -and $legacyStatus.present -and $legacyStatus.status_code -eq 'DRV_FAIL'
    $targetPcie = if ($targetGpu) { Get-ObjProp $targetGpu 'pcie' } else { $null }
    $pnpMaxGen = if ($targetPcie) { Get-ObjProp $targetPcie 'max_gen' } else { $null }
    $nvMaxGen = Get-ObjProp $nvFields 'pcie.link.gen.max'
    $hasPnpMaxGen = $pnpMaxGen -and $pnpMaxGen.source -eq 'pnp' -and $pnpMaxGen.status -eq 'ok' -and $null -ne $pnpMaxGen.value
    $hasNvMaxGen = $nvMaxGen -and $nvMaxGen.status -eq 'ok' -and $null -ne $nvMaxGen.value
    $targetGen = if ($targetGpu -and $targetGpu.profile) { $targetGpu.profile.target_pcie_gen } else { $null }

    if ($hasExplicitDriverFailure) {
        [void]$diagnostics.Add("Driver: legacy status explicitly reports DRV_FAIL (error=$($legacyStatus.error_code)).")
    } elseif ($hasPnpDriverProblem) {
        [void]$diagnostics.Add("Driver: PnP problem code $($problemCode.value) is reported; this alone does not identify the root cause.")
    }
    if ($null -ne $targetGen -and (($hasPnpMaxGen -and [int]$pnpMaxGen.value -lt [int]$targetGen) -or ($hasNvMaxGen -and [int]$nvMaxGen.value -lt [int]$targetGen))) {
        $maxEvidence = @()
        if ($hasPnpMaxGen) { $maxEvidence += "PnP Gen$($pnpMaxGen.value)" }
        if ($hasNvMaxGen) { $maxEvidence += "nvidia-smi Gen$($nvMaxGen.value)" }
        [void]$diagnostics.Add("Capability: reported maximum is below target Gen$targetGen ($($maxEvidence -join ', ')); this does not isolate GPU, slot, root-port, or firmware limits.")
    }
    $observedCurrentGen = if ($pnpCurGen -and $pnpCurGen.status -eq 'ok') { $pnpCurGen } elseif ($nvCurGen -and $nvCurGen.status -eq 'ok') { $nvCurGen } else { $null }
    if ($null -ne $targetGen -and $observedCurrentGen -and [int]$observedCurrentGen.value -lt [int]$targetGen) {
        $loadSamples = @()
        if ($Report.load_test -and $Report.load_test.timeseries -and $Report.load_test.timeseries.samples) {
            $loadSamples = @($Report.load_test.timeseries.samples | Where-Object { $_.phase -eq 'load' -and $null -ne $_.pcie_gen })
        }
        if ($loadSamples.Count -gt 0) {
            $loadBelowTarget = @($loadSamples | Where-Object { [int]$_.pcie_gen -lt [int]$targetGen }).Count -eq $loadSamples.Count
            if ($loadBelowTarget) {
                [void]$diagnostics.Add("Link: all $($loadSamples.Count) recorded load samples were below target Gen$targetGen; this confirms behavior under this test only, not its cause.")
            }
        } else {
            [void]$diagnostics.Add("Link: current Gen$($observedCurrentGen.value) was observed below target Gen$targetGen at sample time; idle downclock is possible, and load behavior was not verified.")
        }
    }
    $curGenDiff = ($pnpCurGen -and $pnpCurGen.source -eq 'pnp' -and $pnpCurGen.status -eq 'ok' -and $nvCurGen -and $nvCurGen.status -eq 'ok' -and ([string]$pnpCurGen.value -ne [string]$nvCurGen.value))
    $curWDiff = ($pnpCurW -and $pnpCurW.source -eq 'pnp' -and $pnpCurW.status -eq 'ok' -and $nvCurW -and $nvCurW.status -eq 'ok' -and ([string]$pnpCurW.value -ne [string]$nvCurW.value))
    if ($curGenDiff -or $curWDiff) {
        $pnpCurTxt = Format-PcieLink $pnpCurGen $pnpCurW
        $nvCurTxt = Format-PcieLink $nvCurGen $nvCurW
        if ($normLang -eq 'en') {
            [void]$warnings.Add("Warning: PnP reports current $pnpCurTxt, nvidia-smi reports $nvCurTxt. Sources sample at different times; link may downclock at idle.")
        } elseif ($normLang -eq 'zh') {
            [void]$warnings.Add("警告：PnP 报告当前速率为 $pnpCurTxt，nvidia-smi 报告为 $nvCurTxt。两数据源采样时刻不同，链路可能在空闲时降速。")
        } else {
            [void]$warnings.Add("Cảnh báo: PnP báo hiện tại $pnpCurTxt, nvidia-smi báo $nvCurTxt. Hai nguồn đọc khác thời điểm; link có thể hạ tốc khi nhàn rỗi. Chưa kết luận nguồn nào sai.")
        }
    }

    $pnpMaxGen = Get-ObjProp $pcie 'max_gen'
    $pnpMaxW = Get-ObjProp $pcie 'max_width'
    $nvMaxGen = Get-ObjProp $nvFields 'pcie.link.gen.max'
    $nvMaxW = Get-ObjProp $nvFields 'pcie.link.width.max'

    $pnpMaxGenCompare = Get-ObjProp $pcie 'max_gen'
    $maxGenDiff = ($pnpMaxGenCompare -and $pnpMaxGenCompare.source -eq 'pnp' -and $pnpMaxGenCompare.status -eq 'ok' -and $nvMaxGen -and $nvMaxGen.status -eq 'ok' -and ([string]$pnpMaxGenCompare.value -ne [string]$nvMaxGen.value))
    $maxWDiff = ($pnpMaxW -and $pnpMaxW.source -eq 'pnp' -and $pnpMaxW.status -eq 'ok' -and $nvMaxW -and $nvMaxW.status -eq 'ok' -and ([string]$pnpMaxW.value -ne [string]$nvMaxW.value))
    if ($maxGenDiff -or $maxWDiff) {
        $pnpMaxTxt = Format-PcieLink $pnpMaxGenCompare $pnpMaxW
        $nvMaxTxt = Format-PcieLink $nvMaxGen $nvMaxW
        if ($normLang -eq 'en') {
            [void]$warnings.Add("Warning: PnP reports max $pnpMaxTxt, nvidia-smi reports $nvMaxTxt. Sources read at different times or represent slot/device capability differently.")
        } elseif ($normLang -eq 'zh') {
            [void]$warnings.Add("警告：PnP 报告最大速率为 $pnpMaxTxt，nvidia-smi 报告为 $nvMaxTxt。两数据源采样时刻或插槽/设备能力口径可能不同。")
        } else {
            [void]$warnings.Add("Cảnh báo: PnP báo tối đa $pnpMaxTxt, nvidia-smi báo $nvMaxTxt. Hai nguồn đọc khác thời điểm hoặc khác cách báo cáo khả năng khe/card. Chưa kết luận nguồn nào sai.")
        }
    }

    foreach ($diagnostic in $diagnostics) {
        if ($normLang -eq 'en') {
            [void]$warnings.Add("PCIe diagnostic: $diagnostic")
        } elseif ($normLang -eq 'zh') {
            [void]$warnings.Add("PCIe 诊断：$diagnostic")
        } else {
            [void]$warnings.Add("Chẩn đoán PCIe: $diagnostic")
        }
    }
    return $warnings.ToArray()
}

function Format-VietnameseSummary {
    param(
        $Report,
        [AllowNull()][string]$Lang = 'vi'
    )
    $normLang = Resolve-CollectorLangCode -Raw $Lang
    if (-not $normLang) { $normLang = 'vi' }
    $sTxt = switch ($normLang) {
        'en' { @{
            hdr = '=== VGA DIAGNOSTIC REPORT SUMMARY ==='
            rid = 'Report ID    '
            eid = 'Experiment ID'
            prev = 'Previous Rpt '
            prev_null = 'null (first report in experiment chain)'
            utc = 'Timestamp UTC'
            win = 'Window UTC   '
            ver = 'Collector Ver'
            evi = 'Evidence Lvl '
            tgt = 'Target GPU   '
            prof = 'profile'
            unid = 'unidentified'
            unset = 'unset'
            tgt_none = 'Target GPU   : undetermined'
            src_ts = 'Source Times '
            gpus = '--- Detected GPUs ---'
            gpu_prof = 'Profile'
            tgt_tag = ' (target)'
            id_note = 'Identity note'
            sec = 'Security & Boot'
            pcie_lnk = 'PCIe Link'
            max_w = 'max'
            cur_w = 'current'
            nv_basic = 'NVIDIA basic fields (nvidia-smi)'
            nv_all = 'complete 18/18'
            nv_note = 'Note: 18/18 covers core NVIDIA fields only, not full research/mod telemetry.'
            nv_miss = 'Missing / unsupported fields'
            nv_ext = 'NVIDIA extended fields (power/thermal/throttle)'
            nv_pwr = 'Power & throttle'
            leg_lbl = 'Legacy unlock status'
            leg_none = 'Legacy unlock status: no local status file detected (present=false)'
            topo = '--- PCIe Topology, ASPM, DMA & ReBAR ---'
            aspm_note = 'Windows OS policy, not hardware LnkCtl register'
            load = '--- PCIe Load & Bandwidth Benchmark ---'
            load_st = 'Status       '
            load_samples = 'samples'
            stab = '--- Stability Monitor (WHEA / TDR) ---'
            stab_q = 'Query        '
            cmp = '--- Experiment Chain Comparison ---'
            cmp_st = 'Status       '
            cmp_conf = 'Confounders  '
            comp = '--- Evidence Completeness by Group ---'
            comp_miss = 'missing'
        } }
        'zh' { @{
            hdr = '=== VGA 诊断报告摘要 ==='
            rid = '报告 ID      '
            eid = '实验 ID      '
            prev = '前序报告     '
            prev_null = 'null（实验序列中的首份报告）'
            utc = 'UTC 时间     '
            win = '采样窗口 UTC '
            ver = '采集器版本   '
            evi = '证据级别     '
            tgt = '目标 GPU     '
            prof = '配置档案'
            unid = '未识别'
            unset = '未设定'
            tgt_none = '目标 GPU     ：未确定'
            src_ts = '数据源时间戳 '
            gpus = '--- 检测到的 GPU ---'
            gpu_prof = '配置'
            tgt_tag = ' (目标)'
            id_note = '型号说明'
            sec = '安全与启动模式'
            pcie_lnk = 'PCIe 链路'
            max_w = '最大'
            cur_w = '当前'
            nv_basic = 'NVIDIA 基础字段 (nvidia-smi)'
            nv_all = '完整 18/18'
            nv_note = '注意：18/18 仅为 NVIDIA 基础字段集，并非全部研究/改卡数据。'
            nv_miss = '缺失/不支持的字段'
            nv_ext = 'NVIDIA 扩展字段 (功耗/温度/降频)'
            nv_pwr = '功耗与降频'
            leg_lbl = '旧版解锁状态'
            leg_none = '旧版解锁状态：未检测到本地状态文件 (present=false)'
            topo = '--- PCIe 拓扑、ASPM、DMA 与 ReBAR ---'
            aspm_note = 'Windows 电源策略，非硬件 LnkCtl 寄存器'
            load = '--- PCIe 负载与带宽测试 (Load Benchmark) ---'
            load_st = '状态         '
            load_samples = '个样本'
            stab = '--- 稳定性监控 (WHEA / TDR) ---'
            stab_q = '查询结果     '
            cmp = '--- 同实验序列对比 (Comparison) ---'
            cmp_st = '状态         '
            cmp_conf = '干扰因素     '
            comp = '--- 各组证据完整度 ---'
            comp_miss = '缺失'
        } }
        default { @{
            hdr = '=== TÓM TẮT BÁO CÁO CHẨN ĐOÁN VGA ==='
            rid = 'Mã báo cáo   '
            eid = 'Mã thử nghiệm'
            prev = 'Báo cáo trước'
            prev_null = 'null (báo cáo đầu tiên trong chuỗi thử nghiệm)'
            utc = 'Thời gian UTC'
            win = 'Cửa sổ đo UTC'
            ver = 'Phiên bản    '
            evi = 'Mức bằng chứng'
            tgt = 'GPU mục tiêu '
            prof = 'hồ sơ'
            unid = 'chưa nhận diện'
            unset = 'chưa đặt'
            tgt_none = 'GPU mục tiêu : chưa xác định'
            src_ts = 'Mốc thời gian'
            gpus = '--- GPU phát hiện ---'
            gpu_prof = 'Hồ sơ'
            tgt_tag = ' (mục tiêu)'
            id_note = 'Lưu ý danh tính'
            sec = 'Bảo mật & Boot'
            pcie_lnk = 'Liên kết PCIe'
            max_w = 'tối đa'
            cur_w = 'hiện tại'
            nv_basic = 'Trường NVIDIA cơ bản (nvidia-smi)'
            nv_all = 'đủ 18/18'
            nv_note = 'Lưu ý: 18/18 chỉ là nhóm trường NVIDIA cơ bản, không phải đủ dữ liệu nghiên cứu/mod.'
            nv_miss = 'Các trường thiếu / không hỗ trợ'
            nv_ext = 'Trường NVIDIA mở rộng (power/thermal/throttle)'
            nv_pwr = 'Công suất & giảm xung'
            leg_lbl = 'Trạng thái mở khóa cũ'
            leg_none = 'Trạng thái mở khóa cũ: không phát hiện tệp trạng thái cục bộ (present=false)'
            topo = '--- Cấu trúc PCIe, ASPM, DMA & ReBAR ---'
            aspm_note = 'chính sách Windows, không phải thanh ghi LnkCtl'
            load = '--- Thử tải & băng thông PCIe (Load Benchmark) ---'
            load_st = 'Trạng thái   '
            load_samples = 'mẫu'
            stab = '--- Giám sát độ ổn định (WHEA / TDR) ---'
            stab_q = 'Truy vấn     '
            cmp = '--- Đối chứng cùng chuỗi thử nghiệm (Comparison) ---'
            cmp_st = 'Trạng thái   '
            cmp_conf = 'Yếu tố nhiễu '
            comp = '--- Mức độ đầy đủ theo nhóm bằng chứng ---'
            comp_miss = 'thiếu'
        } }
    }
    $sb = New-Object System.Text.StringBuilder
    [void]$sb.AppendLine($sTxt.hdr)
    [void]$sb.AppendLine("$($sTxt.rid): $($Report.report_id)")
    [void]$sb.AppendLine("$($sTxt.eid): $($Report.experiment_id)")
    if ($Report.previous_report_id) {
        [void]$sb.AppendLine("$($sTxt.prev): $($Report.previous_report_id)")
    } elseif ($Report.schema_version -eq 2) {
        [void]$sb.AppendLine("$($sTxt.prev): $($sTxt.prev_null)")
    }
    [void]$sb.AppendLine("$($sTxt.utc): $($Report.created_utc)")
    if ($Report.collection_started_utc -or $Report.collection_finished_utc) {
        [void]$sb.AppendLine("$($sTxt.win): $($Report.collection_started_utc) -> $($Report.collection_finished_utc)")
    }
    [void]$sb.AppendLine("$($sTxt.ver): $($Report.collector_version) (schema v$($Report.schema_version))")
    if ($Report.evidence_level) {
        [void]$sb.AppendLine("$($sTxt.evi): $($Report.evidence_level)")
    }

    $nvFields = if ($Report.nvidia -and $Report.nvidia.fields) { $Report.nvidia.fields } else { $null }
    $explicitBdf = if ($Report.target_bdf) { Normalize-Bdf -BusId ([string]$Report.target_bdf) } else { $null }
    $nvBusField = Get-ObjProp $nvFields 'pci.bus_id'
    $nvTargetBdf = if ($nvBusField -and $nvBusField.status -eq 'ok') { Normalize-Bdf -BusId ([string]$nvBusField.value) } else { $null }
    $targetHintBdf = if ($explicitBdf) { $explicitBdf } else { $nvTargetBdf }
    $targetGpu = Select-TargetGpu -Inventory @($Report.gpus) -TargetBdf $targetHintBdf
    if ($targetGpu) {
        $tBdf = if ($targetGpu.bdf.status -eq 'ok') { $targetGpu.bdf.value } else { $targetGpu.bdf.status }
        $tName = if ($targetGpu.name.status -eq 'ok') { $targetGpu.name.value } else { $targetGpu.name.status }
        $tVid = if ($targetGpu.vendor_id.status -eq 'ok') { [string]$targetGpu.vendor_id.value } else { $null }
        $tDid = if ($targetGpu.device_id.status -eq 'ok') { [string]$targetGpu.device_id.value } else { $null }
        $tProfDetails = if ($targetGpu.profile) { $targetGpu.profile } else { Get-GpuProfileDetails -VendorId $tVid -DeviceId $tDid -Name $tName }
        $tProfText = if ($tProfDetails.name) { $tProfDetails.name } else { $sTxt.unid }
        $tFam = if ($tProfDetails.family) { $tProfDetails.family } else { 'unknown' }
        $tCat = if ($tProfDetails.category) { $tProfDetails.category } else { 'unknown' }
        $tTargetGen = if ($tProfDetails.target_pcie_gen) { "Gen$($tProfDetails.target_pcie_gen)" } else { $sTxt.unset }
        $tTensor = if ($tProfDetails.tensor_applicable) { $tProfDetails.tensor_applicable } else { 'unknown' }
        [void]$sb.AppendLine("$($sTxt.tgt): [$tBdf] $tName — $($sTxt.prof): $tProfText (family=$tFam, category=$tCat, target_pcie_gen=$tTargetGen, tensor_applicable=$tTensor)")
    } else {
        [void]$sb.AppendLine($sTxt.tgt_none)
    }
    if ($Report.source_timestamps) {
        $ts = $Report.source_timestamps
        [void]$sb.AppendLine("$($sTxt.src_ts): pnp=$($ts.pnp_utc) | cim=$($ts.cim_utc) | nvidia=$($ts.nvidia_smi_utc) | sec=$($ts.security_utc)")
    }
    [void]$sb.AppendLine('')

    [void]$sb.AppendLine($sTxt.gpus)
    $targetNormBdf = if ($targetGpu -and $targetGpu.bdf -and $targetGpu.bdf.status -eq 'ok') { Normalize-Bdf -BusId ([string]$targetGpu.bdf.value) } else { $null }
    foreach ($g in @($Report.gpus)) {
        $bdf = if ($g.bdf.status -eq 'ok') { $g.bdf.value } else { $g.bdf.status }
        $name = if ($g.name.status -eq 'ok') { $g.name.value } else { $g.name.status }
        $vidRaw = if ($g.vendor_id.status -eq 'ok') { [string]$g.vendor_id.value } else { $null }
        $didRaw = if ($g.device_id.status -eq 'ok') { [string]$g.device_id.value } else { $null }
        $vid = if ($vidRaw) { $vidRaw } else { '?' }
        $did = if ($didRaw) { $didRaw } else { '?' }
        $drv = if ($g.driver_version.status -eq 'ok') { $g.driver_version.value } else { $g.driver_version.status }
        $profDetails = if ($g.profile) { $g.profile } else { Get-GpuProfileDetails -VendorId $vidRaw -DeviceId $didRaw -Name $name }
        $profText = if ($profDetails.name) { $profDetails.name } else { $sTxt.unid }
        $gFam = if ($profDetails.family) { $profDetails.family } else { 'unknown' }
        $gCat = if ($profDetails.category) { $profDetails.category } else { 'unknown' }
        $gTargetGen = if ($profDetails.target_pcie_gen) { "Gen$($profDetails.target_pcie_gen)" } else { $sTxt.unset }
        $gTensor = if ($profDetails.tensor_applicable) { $profDetails.tensor_applicable } else { 'unknown' }
        $gPcieTag = if ($g.pcie) {
            " | PCIe(PnP): $(Format-PcieLink -GenField (Get-ObjProp $g.pcie 'current_gen') -WidthField (Get-ObjProp $g.pcie 'current_width')) / max $(Format-PcieLink -GenField (Get-ObjProp $g.pcie 'max_gen') -WidthField (Get-ObjProp $g.pcie 'max_width'))"
        } else { '' }
        $gNormBdf = if ($g.bdf -and $g.bdf.status -eq 'ok') { Normalize-Bdf -BusId ([string]$g.bdf.value) } else { $null }
        $targetTag = if ($targetNormBdf -and $gNormBdf -eq $targetNormBdf) { $sTxt.tgt_tag } else { '' }
        $infTag = if ($g.driver -and $g.driver.inf_name -and $g.driver.inf_name.status -eq 'ok') { " | INF: $($g.driver.inf_name.value)" } else { '' }
        $probTag = if ($g.driver -and $g.driver.problem_code -and $g.driver.problem_code.status -eq 'ok') { " | ProblemCode: $($g.driver.problem_code.value)" } else { '' }
        [void]$sb.AppendLine("  [$bdf] $name ($vid`:$did) | $($sTxt.gpu_prof): $profText [$gFam/$gCat, Target=$gTargetGen, Tensor=$gTensor]$gPcieTag | Driver: $drv$infTag$probTag$targetTag")
        if ($profDetails.identity_note) {
            [void]$sb.AppendLine("    $($sTxt.id_note): $($profDetails.identity_note)")
        }
    }
    [void]$sb.AppendLine('')

    if ($Report.security) {
        $sec = $Report.security
        $bm = if ($sec.boot_mode -and $sec.boot_mode.status -eq 'ok') { $sec.boot_mode.value } else { $sec.boot_mode.status }
        $sbv = if ($sec.secure_boot -and $sec.secure_boot.status -eq 'ok') { $sec.secure_boot.value } else { $sec.secure_boot.status }
        $hv = if ($sec.hvci_running -and $sec.hvci_running.status -eq 'ok') { $sec.hvci_running.value } else { $sec.hvci_running.status }
        $tsv = if ($sec.test_signing -and $sec.test_signing.status -eq 'ok') { $sec.test_signing.value } else { $sec.test_signing.status }
        [void]$sb.AppendLine("$($sTxt.sec): Boot=$bm | SecureBoot=$sbv | HVCI=$hv | TestSigning=$tsv")
        [void]$sb.AppendLine('')
    }

    if ($Report.pcie) {
        $maxLink = Format-PcieLink -GenField (Get-ObjProp $Report.pcie 'max_gen') -WidthField (Get-ObjProp $Report.pcie 'max_width')
        $curLink = Format-PcieLink -GenField (Get-ObjProp $Report.pcie 'current_gen') -WidthField (Get-ObjProp $Report.pcie 'current_width')
        $curGenField = Get-ObjProp $Report.pcie 'current_gen'
        $pcieSrc = if ($curGenField -and $curGenField.source) { $curGenField.source } else { 'unknown' }
        [void]$sb.AppendLine("$($sTxt.pcie_lnk) ($pcieSrc): $($sTxt.max_w) $maxLink | $($sTxt.cur_w) $curLink")
        if ($nvFields) {
            $nvMaxLink = Format-PcieLink -GenField (Get-ObjProp $nvFields 'pcie.link.gen.max') -WidthField (Get-ObjProp $nvFields 'pcie.link.width.max')
            $nvCurLink = Format-PcieLink -GenField (Get-ObjProp $nvFields 'pcie.link.gen.gpucurrent') -WidthField (Get-ObjProp $nvFields 'pcie.link.width.current')
            [void]$sb.AppendLine("$($sTxt.pcie_lnk) (nvidia-smi): $($sTxt.max_w) $nvMaxLink | $($sTxt.cur_w) $nvCurLink")
        }
        foreach ($warn in @(Get-PcieSourceWarnings -Report $Report -Lang $normLang)) {
            [void]$sb.AppendLine($warn)
        }
        [void]$sb.AppendLine('')
    }

    if ($Report.nvidia) {
        $okCount = 0
        foreach ($k in $script:NvidiaRequiredFields) {
            $f = Get-ObjProp $nvFields $k
            if ($f -and $f.status -eq 'ok') { $okCount += 1 }
        }
        [void]$sb.AppendLine("$($sTxt.nv_basic): $okCount/$($script:NvidiaRequiredFields.Count) ($($sTxt.nv_all): $($Report.nvidia.complete))")
        [void]$sb.AppendLine($sTxt.nv_note)
        if (@($Report.nvidia.missing).Count -gt 0) {
            [void]$sb.AppendLine("$($sTxt.nv_miss): $((@($Report.nvidia.missing)) -join ', ')")
        }
        if ($Report.nvidia.extended) {
            $ext = $Report.nvidia.extended
            $extOkCount = 0
            foreach ($ek in $script:NvidiaExtendedFields) {
                $ef = Get-ObjProp $ext $ek
                if ($ef -and $ef.status -eq 'ok') { $extOkCount += 1 }
            }
            [void]$sb.AppendLine("$($sTxt.nv_ext): $extOkCount/$($script:NvidiaExtendedFields.Count)")
            $enf = Get-ObjProp $ext 'enforced.power.limit'
            $def = Get-ObjProp $ext 'power.default_limit'
            $maxP = Get-ObjProp $ext 'power.max_limit'
            $act = Get-ObjProp $ext 'clocks_throttle_reasons.active'
            $enfStr = if ($enf -and $enf.status -eq 'ok') { "$($enf.value) W" } elseif ($enf) { $enf.status } else { 'unsupported' }
            $defStr = if ($def -and $def.status -eq 'ok') { "$($def.value) W" } elseif ($def) { $def.status } else { 'unsupported' }
            $maxPStr = if ($maxP -and $maxP.status -eq 'ok') { "$($maxP.value) W" } elseif ($maxP) { $maxP.status } else { 'unsupported' }
            $actStr = if ($act -and $act.status -eq 'ok') { "$($act.value)" } elseif ($act) { $act.status } else { 'unsupported' }
            [void]$sb.AppendLine("$($sTxt.nv_pwr): enforced=$enfStr | default=$defStr | max=$maxPStr | active_reasons=$actStr")
        }
    }

    if ($Report.legacy_status) {
        $leg = $Report.legacy_status
        if ($leg.present) {
            $devTxt = if ($leg.device_id) { $leg.device_id } else { 'null' }
            $mrrsTxt = if ($null -ne $leg.mrrs_bytes) { $leg.mrrs_bytes } else { 'null' }
            [void]$sb.AppendLine("$($sTxt.leg_lbl) ($($leg.source)): $($leg.status_code) (error=$($leg.error_code), device_id=$devTxt, Gen$($leg.speed_current) ×$($leg.width_current), TLS=$($leg.tls_target), mrrs=$mrrsTxt)")
        } else {
            [void]$sb.AppendLine($sTxt.leg_none)
        }
    }

    if ($Report.topology) {
        $tp = $Report.topology
        [void]$sb.AppendLine('')
        [void]$sb.AppendLine($sTxt.topo)
        if ($tp.root_port) {
            $rp = $tp.root_port
            [void]$sb.AppendLine("Root Port    : identified=$($rp.identified) | $($rp.name) ($($rp.vendor_id):$($rp.device_id)) | BDF=$($rp.bdf) | slot_type=$($rp.slot_type)")
        }
        if ($tp.aspm) {
            $acVal = if ($tp.aspm.policy_ac -and $tp.aspm.policy_ac.status -eq 'ok') { $tp.aspm.policy_ac.value } else { 'unsupported' }
            $dcVal = if ($tp.aspm.policy_dc -and $tp.aspm.policy_dc.status -eq 'ok') { $tp.aspm.policy_dc.value } else { 'unsupported' }
            [void]$sb.AppendLine("ASPM (OS)    : AC=$acVal | DC=$dcVal ($($sTxt.aspm_note))")
        }
        if ($tp.pcie_caps) {
            $c = $tp.pcie_caps
            $mpsM = if ($c.mps_supported_bytes -and $c.mps_supported_bytes.status -eq 'ok') { "$($c.mps_supported_bytes.value)B" } else { 'unsupported' }
            $mpsC = if ($c.mps_current_bytes -and $c.mps_current_bytes.status -eq 'ok') { "$($c.mps_current_bytes.value)B" } else { 'unsupported' }
            $mrrs = if ($c.mrrs_current_bytes -and $c.mrrs_current_bytes.status -eq 'ok') { "$($c.mrrs_current_bytes.value)B" } else { 'unsupported' }
            $repC = if ($c.replay_counter -and $c.replay_counter.status -eq 'ok') { "$($c.replay_counter.value)" } else { 'unsupported' }
            [void]$sb.AppendLine("DMA & Replay : MPS max=$mpsM | MPS cur=$mpsC | MRRS=$mrrs | Replay=$repC")
        }
        if ($tp.rebar) {
            $rb = $tp.rebar
            $b1 = if ($rb.bar1_total_mib -and $rb.bar1_total_mib.status -eq 'ok') { "$($rb.bar1_total_mib.value) MiB" } else { 'unsupported' }
            [void]$sb.AppendLine("BAR1 & ReBAR : BAR1=$b1 | ReBAR=$($rb.rebar_capability_status) | $($rb.rebar_status_reason)")
        }
    }

    if ($Report.load_test) {
        $lt = $Report.load_test
        [void]$sb.AppendLine('')
        [void]$sb.AppendLine($sTxt.load)
        [void]$sb.AppendLine("$($sTxt.load_st): $($lt.status) | stop_reason=$($lt.stop_reason) | actual=$($lt.actual_duration_ms)ms")
        if ($lt.pcie_bandwidth) {
            $bw = $lt.pcie_bandwidth
            [void]$sb.AppendLine("PCIe BW      : H2D=$($bw.h2d_median_gbps.value) GB/s | D2H=$($bw.d2h_median_gbps.value) GB/s (pinned=$($bw.pinned_host))")
        }
        if ($lt.timeseries) {
            [void]$sb.AppendLine("Time-series  : $($lt.timeseries.included_samples)/$($lt.timeseries.total_samples) $($sTxt.load_samples) (truncated=$($lt.timeseries.truncated_to_local))")
        }
    }

    if ($Report.stability) {
        $st = $Report.stability
        [void]$sb.AppendLine('')
        [void]$sb.AppendLine($sTxt.stab)
        [void]$sb.AppendLine("$($sTxt.stab_q): $($st.query_status) | WHEA(in=$($st.whea.total_in_window), PCIe=$($st.whea.pcie_matched_count), out=$($st.whea.out_of_window_count)) | TDR(in=$($st.tdr.total_in_window), cand=$($st.tdr.candidate_tdr_count), Display4101=$($st.tdr.display_reset_count))")
    }

    if ($Report.comparison) {
        $cmp = $Report.comparison
        [void]$sb.AppendLine('')
        [void]$sb.AppendLine($sTxt.cmp)
        [void]$sb.AppendLine("$($sTxt.cmp_st): $($cmp.status) | prev=$($cmp.previous_report_id) | stage=$($cmp.stage_transition) (valid=$($cmp.stage_order_valid)) | gpu_match=$($cmp.gpu_identity_matched)")
        foreach ($dl in @($cmp.deltas)) {
            if ($dl.compatible -and $null -ne $dl.delta) {
                $sign = if ($dl.delta -ge 0) { '+' } else { '' }
                [void]$sb.AppendLine("  Delta $($dl.metric): $($dl.before) -> $($dl.after) ($sign$($dl.delta) $($dl.unit))")
            }
        }
        if (@($cmp.confounders).Count -gt 0) {
            [void]$sb.AppendLine("  $($sTxt.cmp_conf): $((@($cmp.confounders)) -join '; ')")
        }
    }

    if ($Report.completeness) {
        [void]$sb.AppendLine('')
        [void]$sb.AppendLine($sTxt.comp)
        foreach ($gk in @('inventory', 'topology', 'link_idle', 'link_load', 'compute', 'stability', 'comparison')) {
            $grp = Get-ObjProp $Report.completeness $gk
            if ($grp) {
                $missTxt = if (@($grp.missing).Count -gt 0) { " | $($sTxt.comp_miss): $((@($grp.missing)) -join ', ')" } else { '' }
                [void]$sb.AppendLine("  [$gk] $($grp.status)$missTxt")
            }
        }
    }
    return $sb.ToString()
}

function Save-LocalReport {
    param(
        [Parameter(Mandatory = $true)]$Report,
        [Parameter(Mandatory = $true)][string]$Dir,
        [switch]$KeepHistory,
        $FullSamples = $null,
        $DiagnosticBundle = $null,
        [AllowNull()][string]$Lang = 'vi'
    )
    [void][System.IO.Directory]::CreateDirectory($Dir)
    $san = ConvertTo-SanitizedReportJson -Report $Report
    if (-not $san.Ok) {
        [void](Redact-ReportObject -InputObject $Report)
        $jsonText = $Report | ConvertTo-Json -Depth 12
    } else {
        $jsonText = $san.JsonText
    }
    $stamp = (Get-Date).ToUniversalTime().ToString('yyyyMMdd-HHmmss')
    $shortId = ([string]$Report.report_id).Split('-')[0]
    $baseName = "vga-report-$stamp-$shortId"

    $jsonPath = Join-Path -Path $Dir -ChildPath "$baseName.json"
    $summaryPath = Join-Path -Path $Dir -ChildPath "$baseName-summary.txt"
    $manifestPath = Join-Path -Path $Dir -ChildPath "$baseName-manifest.json"
    $zipPath = Join-Path -Path $Dir -ChildPath "$baseName.zip"

    $utf8NoBom = New-Object System.Text.UTF8Encoding($false)
    $summaryText = Remove-Pii -Text (Format-VietnameseSummary -Report $Report -Lang $Lang)

    [System.IO.File]::WriteAllText($jsonPath, $jsonText, $utf8NoBom)
    [System.IO.File]::WriteAllText($summaryPath, $summaryText, $utf8NoBom)
    $tsFullPath = $null
    if ($null -ne $FullSamples -and @($FullSamples).Count -gt 0) {
        $tsFullPath = Join-Path -Path $Dir -ChildPath "$baseName-timeseries.json"
        [void](Redact-ReportObject -InputObject $FullSamples)
        $tsFullText = ConvertTo-Json -InputObject @($FullSamples) -Depth 6
        [System.IO.File]::WriteAllText($tsFullPath, $tsFullText, $utf8NoBom)
    }

    $filesInZip = New-Object 'System.Collections.Generic.List[string]'
    [void]$filesInZip.Add('report.json')
    [void]$filesInZip.Add('summary.txt')
    [void]$filesInZip.Add('manifest.json')
    if ($tsFullPath -and (Test-Path -LiteralPath $tsFullPath)) {
        [void]$filesInZip.Add('timeseries-full.json')
    }
    if ($DiagnosticBundle -and $DiagnosticBundle.ZipFiles) {
        foreach ($zf in @($DiagnosticBundle.ZipFiles)) {
            [void]$filesInZip.Add("logs/$($zf.EntryName)")
        }
    }

    $manifestObj = [ordered]@{
        report_id    = [string]$Report.report_id
        created_utc  = [string]$Report.created_utc
        session_id   = if ($DiagnosticBundle -and $DiagnosticBundle.SessionId) { [string]$DiagnosticBundle.SessionId } else { $null }
        files_in_zip = $filesInZip.ToArray()
        sources      = if ($DiagnosticBundle -and $DiagnosticBundle.ManifestSources) { @($DiagnosticBundle.ManifestSources) } else { @() }
    }
    [void](Redact-ReportObject -InputObject $manifestObj)
    $manifestJson = $manifestObj | ConvertTo-Json -Depth 10
    [System.IO.File]::WriteAllText($manifestPath, $manifestJson, $utf8NoBom)

    $stageDir = Join-Path -Path ([System.IO.Path]::GetTempPath()) ("vga-zip-" + [guid]::NewGuid().ToString())
    $savedOk = $false
    $zipError = $null
    try {
        [void][System.IO.Directory]::CreateDirectory($stageDir)
        [System.IO.File]::Copy($jsonPath, (Join-Path -Path $stageDir -ChildPath 'report.json'), $true)
        [System.IO.File]::Copy($summaryPath, (Join-Path -Path $stageDir -ChildPath 'summary.txt'), $true)
        [System.IO.File]::Copy($manifestPath, (Join-Path -Path $stageDir -ChildPath 'manifest.json'), $true)
        if ($tsFullPath -and (Test-Path -LiteralPath $tsFullPath)) {
            [System.IO.File]::Copy($tsFullPath, (Join-Path -Path $stageDir -ChildPath 'timeseries-full.json'), $true)
        }
        if ($DiagnosticBundle -and $DiagnosticBundle.ZipFiles -and @($DiagnosticBundle.ZipFiles).Count -gt 0) {
            $logsStage = Join-Path -Path $stageDir -ChildPath 'logs'
            [void][System.IO.Directory]::CreateDirectory($logsStage)
            foreach ($zf in @($DiagnosticBundle.ZipFiles)) {
                [System.IO.File]::WriteAllText((Join-Path -Path $logsStage -ChildPath $zf.EntryName), [string]$zf.Content, $utf8NoBom)
            }
        }
        if ($env:VGA_TEST_FAIL_ZIP -eq '1') {
            throw 'Simulated ZIP write failure (VGA_TEST_FAIL_ZIP=1)'
        }
        if (Test-Path -LiteralPath $zipPath) {
            Remove-Item -LiteralPath $zipPath -Force
        }
        Add-Type -AssemblyName System.IO.Compression.FileSystem
        [System.IO.Compression.ZipFile]::CreateFromDirectory($stageDir, $zipPath)
        $savedOk = $true
    } catch {
        $zipError = $_.Exception.Message
    } finally {
        Remove-Item -LiteralPath $stageDir -Recurse -Force -ErrorAction SilentlyContinue
    }
    if ($savedOk) {
        Save-ExperimentId -BaseDir $Dir -ExperimentId ([string]$Report.experiment_id) -KeepHistory:$KeepHistory
        Save-LastReportId -BaseDir $Dir -ReportId ([string]$Report.report_id) -KeepHistory:$KeepHistory
    }

    $savedFiles = New-Object 'System.Collections.Generic.List[string]'
    if ($savedOk) { [void]$savedFiles.Add($zipPath) }
    [void]$savedFiles.Add($jsonPath)
    [void]$savedFiles.Add($summaryPath)
    [void]$savedFiles.Add($manifestPath)
    if ($tsFullPath -and (Test-Path -LiteralPath $tsFullPath)) { [void]$savedFiles.Add($tsFullPath) }

    return [pscustomobject]@{
        JsonPath     = $jsonPath
        SummaryPath  = $summaryPath
        ManifestPath = $manifestPath
        ZipPath      = if ($savedOk) { $zipPath } else { $null }
        ZipOk        = $savedOk
        ZipError     = $zipError
        SavedFiles   = $savedFiles.ToArray()
        ReportId     = $Report.report_id
        JsonText     = $jsonText
        BaseName     = $baseName
    }
}

function New-RequestSignature {
    param(
        [Parameter(Mandatory = $false)][AllowEmptyString()][string]$Body = '',
        [Parameter(Mandatory = $false)][byte[]]$BodyBytes = $null,
        [Parameter(Mandatory = $true)][string]$KeyId,
        [Parameter(Mandatory = $true)][string]$Key,
        [Parameter(Mandatory = $false)][long]$Timestamp = 0
    )
    if ($Timestamp -le 0) {
        $Timestamp = [DateTimeOffset]::UtcNow.ToUnixTimeSeconds()
    }
    $utf8NoBom = New-Object System.Text.UTF8Encoding($false)
    $bytes = if ($null -ne $BodyBytes) { $BodyBytes } else { $utf8NoBom.GetBytes($Body) }

    $sha = [System.Security.Cryptography.SHA256]::Create()
    try {
        $hashBytes = $sha.ComputeHash($bytes)
    } finally {
        $sha.Dispose()
    }
    $bodyShaHex = -join ($hashBytes | ForEach-Object { $_.ToString('x2') })
    $payloadBytes = $utf8NoBom.GetBytes("$Timestamp.$bodyShaHex")

    $keyBytes = [Convert]::FromBase64String($Key)
    $hmac = New-Object System.Security.Cryptography.HMACSHA256 (,$keyBytes)
    try {
        $sigBytes = $hmac.ComputeHash($payloadBytes)
    } finally {
        $hmac.Dispose()
    }
    $sigHex = -join ($sigBytes | ForEach-Object { $_.ToString('x2') })

    return @{
        'X-Report-Key-Id'    = $KeyId
        'X-Report-Timestamp' = [string]$Timestamp
        'X-Report-Signature' = $sigHex
    }
}

function Invoke-HttpPostBytes {
    param(
        [string]$Url,
        [byte[]]$BodyBytes,
        [hashtable]$Headers,
        [int]$TimeoutSec = 15
    )
    $req = [System.Net.HttpWebRequest]::Create($Url)
    $req.Method = 'POST'
    $req.ContentType = 'application/json; charset=utf-8'
    $req.Timeout = $TimeoutSec * 1000
    $req.ReadWriteTimeout = $TimeoutSec * 1000
    $req.AllowAutoRedirect = $false
    $req.ServicePoint.Expect100Continue = $false
    $req.ContentLength = $BodyBytes.Length
    foreach ($hk in $Headers.Keys) {
        $req.Headers[$hk] = [string]$Headers[$hk]
    }

    try {
        $reqStream = $req.GetRequestStream()
        try {
            $reqStream.Write($BodyBytes, 0, $BodyBytes.Length)
        } finally {
            $reqStream.Close()
        }
        $resp = [System.Net.HttpWebResponse]$req.GetResponse()
        try {
            $sr = New-Object System.IO.StreamReader($resp.GetResponseStream(), [System.Text.Encoding]::UTF8)
            $body = $sr.ReadToEnd()
            $sr.Close()
            return [pscustomobject]@{
                StatusCode     = [int]$resp.StatusCode
                Body           = $body
                RetryAfter     = $null
                TransportError = $null
            }
        } finally {
            $resp.Close()
        }
    } catch [System.Net.WebException] {
        $wex = $_.Exception
        $errResp = $wex.Response
        if ($null -ne $errResp) {
            $httpResp = [System.Net.HttpWebResponse]$errResp
            $retrySec = $null
            $raVal = $httpResp.Headers['Retry-After']
            $parsedRa = 0
            if ($raVal -and [int]::TryParse($raVal.Trim(), [ref]$parsedRa)) {
                $retrySec = $parsedRa
            }
            $sr = New-Object System.IO.StreamReader($httpResp.GetResponseStream(), [System.Text.Encoding]::UTF8)
            $errBody = $sr.ReadToEnd()
            $sr.Close()
            $code = [int]$httpResp.StatusCode
            $httpResp.Close()
            return [pscustomobject]@{
                StatusCode     = $code
                Body           = $errBody
                RetryAfter     = $retrySec
                TransportError = $null
            }
        }
        return [pscustomobject]@{
            StatusCode     = 0
            Body           = ''
            RetryAfter     = $null
            TransportError = $wex.Message
        }
    }
}

function Send-Report {
    param(
        [Parameter(Mandatory = $true)]$Report,
        [Parameter(Mandatory = $false)][string]$Endpoint = $script:DefaultEndpoint,
        [Parameter(Mandatory = $false)][string]$KeyId = $script:SigningKeyId,
        [Parameter(Mandatory = $false)][string]$Key = $script:SigningKey,
        [Parameter(Mandatory = $false)][string]$AllowedHost = $script:AllowedEndpointHost,
        [Parameter(Mandatory = $false)][int]$TimeoutSec = 15,
        [Parameter(Mandatory = $false)][AllowNull()][string]$ReportDir = $null,
        [Parameter(Mandatory = $false)][long]$NowUnix = 0,
        [Parameter(Mandatory = $false)][switch]$AllowLoopbackHttp,
        [Parameter(Mandatory = $false)][AllowNull()][string]$ExistingPendingPath = $null,
        [Parameter(Mandatory = $false)][switch]$KeepHistory,
        [Parameter(Mandatory = $false)]$FullSamples = $null,
        [Parameter(Mandatory = $false)]$DiagnosticBundle = $null,
        [Parameter(Mandatory = $false)][AllowNull()][string]$Lang = 'vi'
    )

    $parsedUri = $null
    if (-not [Uri]::TryCreate($Endpoint, [UriKind]::Absolute, [ref]$parsedUri)) {
        return [pscustomobject]@{ Status = 'rejected'; IssueUrl = $null; Error = 'URL endpoint không hợp lệ.'; RetryAfter = $null }
    }
    if ($AllowLoopbackHttp) {
        if ($parsedUri.Scheme -notin @('http', 'https') -or $parsedUri.Host -notin @('127.0.0.1', '::1')) {
            return [pscustomobject]@{ Status = 'rejected'; IssueUrl = $null; Error = 'Loopback test chỉ cho phép 127.0.0.1.'; RetryAfter = $null }
        }
    } else {
        if ($parsedUri.Scheme -ne 'https' -or -not $parsedUri.Host.Equals($AllowedHost, [StringComparison]::OrdinalIgnoreCase)) {
            return [pscustomobject]@{ Status = 'rejected'; IssueUrl = $null; Error = 'Endpoint phải dùng HTTPS và đúng hostname cố định.'; RetryAfter = $null }
        }
    }

    [System.Net.ServicePointManager]::SecurityProtocol = [System.Net.ServicePointManager]::SecurityProtocol -bor [System.Net.SecurityProtocolType]::Tls12

    $utf8NoBom = New-Object System.Text.UTF8Encoding($false)
    $pendingPath = $ExistingPendingPath
    $bodyText = $null
    $savedLocal = $null
    $resolvedReportId = $null

    if ($Report -is [string]) {
        $san = ConvertTo-SanitizedReportJson -Report $Report
        if (-not $san.Ok) {
            return [pscustomobject]@{ Status = 'rejected_local'; IssueUrl = $null; Error = $san.Reason; RetryAfter = $null; PendingPath = $pendingPath; ReportId = $null }
        }
        $bodyText = $san.JsonText
        if ($san.Object -and $san.Object.report_id) { $resolvedReportId = [string]$san.Object.report_id }
    } else {
        [void](Redact-ReportObject -InputObject $Report)
        if ($Report -and $Report.report_id) { $resolvedReportId = [string]$Report.report_id }
        if (-not [string]::IsNullOrWhiteSpace($ReportDir)) {
            $savedLocal = Save-LocalReport -Report $Report -Dir $ReportDir -KeepHistory:$KeepHistory -FullSamples $FullSamples -DiagnosticBundle $DiagnosticBundle -Lang $Lang
            $bodyText = $savedLocal.JsonText
            if ([string]::IsNullOrWhiteSpace($pendingPath)) {
                $pendingPath = Join-Path -Path $ReportDir -ChildPath "$($savedLocal.BaseName).pending.json"
                [System.IO.File]::WriteAllText($pendingPath, $bodyText, $utf8NoBom)
            }
        } else {
            $sanObj = ConvertTo-SanitizedReportJson -Report $Report
            if ($sanObj.Ok) {
                $bodyText = $sanObj.JsonText
            } else {
                [void](Redact-ReportObject -InputObject $Report)
                $bodyText = $Report | ConvertTo-Json -Depth 12
            }
        }
    }

    if ($Endpoint -match 'REPLACE_WITH_' -or $Key -match 'REPLACE_WITH_') {
        return [pscustomobject]@{
            Status      = 'offline'
            IssueUrl    = $null
            Error       = 'Endpoint hoặc khóa ký chưa được cấu hình (xem docs/vga-report/runbook.md).'
            RetryAfter  = $null
            PendingPath = $pendingPath
            SavedLocal  = $savedLocal
            ReportId    = $resolvedReportId
        }
    }

    $bodyBytes = $utf8NoBom.GetBytes($bodyText)
    $ts = if ($NowUnix -gt 0) { $NowUnix } else { [DateTimeOffset]::UtcNow.ToUnixTimeSeconds() }

    $legacyFallbackUsed = $false
    $clockSkewRetried = $false
    for ($attempt = 0; $attempt -lt 3; $attempt += 1) {
        $sigHeaders = New-RequestSignature -BodyBytes $bodyBytes -KeyId $KeyId -Key $Key -Timestamp $ts
        $httpRes = Invoke-HttpPostBytes -Url $Endpoint -BodyBytes $bodyBytes -Headers $sigHeaders -TimeoutSec $TimeoutSec

        if ($httpRes.StatusCode -eq 0) {
            return [pscustomobject]@{ Status = 'offline'; IssueUrl = $null; Error = $httpRes.TransportError; RetryAfter = $null; PendingPath = $pendingPath; SavedLocal = $savedLocal; ReportId = $resolvedReportId }
        }

        $parsedBody = $null
        if (-not [string]::IsNullOrWhiteSpace($httpRes.Body)) {
            try { $parsedBody = $httpRes.Body | ConvertFrom-Json } catch {}
        }

        if ($httpRes.StatusCode -in @(200, 201)) {
            $issueUrl = if ($parsedBody -and $parsedBody.issue_url) { [string]$parsedBody.issue_url } else { $null }
            if ([string]::IsNullOrWhiteSpace($issueUrl)) {
                return [pscustomobject]@{ Status = 'retry_later'; IssueUrl = $null; Error = 'Máy chủ không trả về issue_url hợp lệ.'; RetryAfter = $null; PendingPath = $pendingPath; SavedLocal = $savedLocal; ReportId = $resolvedReportId }
            }
            if ($pendingPath -and (Test-Path -LiteralPath $pendingPath)) {
                Remove-Item -LiteralPath $pendingPath -Force -ErrorAction SilentlyContinue
            }
            $st = if ($httpRes.StatusCode -eq 201) { 'sent' } else { 'duplicate' }
            return [pscustomobject]@{ Status = $st; IssueUrl = $issueUrl; Error = $null; RetryAfter = $null; PendingPath = $null; SavedLocal = $savedLocal; ReportId = $resolvedReportId }
        }

        if ($httpRes.StatusCode -eq 401) {
            $reason = if ($parsedBody -and $parsedBody.reason) { [string]$parsedBody.reason } else { 'unauthorized' }
            if (-not $clockSkewRetried -and $reason -eq 'clock_skew' -and $parsedBody -and $null -ne $parsedBody.server_time) {
                $clockSkewRetried = $true
                $ts = [long]$parsedBody.server_time
                continue
            }
            return [pscustomobject]@{ Status = 'rejected'; IssueUrl = $null; Error = "Xác thực thất bại (401: $reason)."; RetryAfter = $null; PendingPath = $pendingPath; SavedLocal = $savedLocal; ReportId = $resolvedReportId }
        }

        # ponytail: chỉ nhận lỗi root của Worker cũ; mở rộng khi có định dạng validator mới được kiểm chứng.
        if ($httpRes.StatusCode -eq 400 -and -not $legacyFallbackUsed -and $parsedBody -is [pscustomobject] -and $httpRes.Body.TrimStart().StartsWith('{') -and
            $parsedBody.PSObject.Properties['error'] -and $parsedBody.error -is [string] -and $parsedBody.error -ceq 'invalid_schema' -and
            $parsedBody.PSObject.Properties['details'] -and $parsedBody.details -is [System.Collections.IList] -and $parsedBody.details.Count -gt 0 -and
            @($parsedBody.details | Where-Object { -not ($_ -is [string] -and $_ -cmatch '^(?:root: )?unexpected property "error_report"$') }).Count -eq 0) {
            $legacyReport = $bodyText | ConvertFrom-Json
            if ($legacyReport.PSObject.Properties['error_report'] -and $legacyReport.error_report -is [pscustomobject] -and
                $legacyReport.PSObject.Properties['context'] -and $legacyReport.context -is [pscustomobject]) {
                $err = $legacyReport.error_report
                $summary = Remove-Pii -Text ("[err:{0} step:{1} status:{2}]" -f $err.error_code, $err.failed_step, $err.status_code)
                $existingNotes = if ($legacyReport.context.PSObject.Properties['notes']) { [string]$legacyReport.context.notes } else { '' }
                $legacyNotes = Remove-Pii -Text ("$summary " + $existingNotes)
                if ($legacyNotes.Length -gt 500) {
                    $legacyNotes = $legacyNotes.Substring(0, 500)
                    if ([char]::IsHighSurrogate($legacyNotes[499])) { $legacyNotes = $legacyNotes.Substring(0, 499) }
                }
                $legacyReport.context | Add-Member -MemberType NoteProperty -Name 'notes' -Value ($legacyNotes.TrimEnd()) -Force
                $legacyReport.PSObject.Properties.Remove('error_report')
                $bodyText = $legacyReport | ConvertTo-Json -Depth 12
                $bodyBytes = $utf8NoBom.GetBytes($bodyText)
                $legacyFallbackUsed = $true
                continue
            }
        }

        if ($httpRes.StatusCode -in @(400, 409, 413, 415, 422)) {
            return [pscustomobject]@{ Status = 'rejected'; IssueUrl = $null; Error = "Báo cáo bị từ chối ($($httpRes.StatusCode)): $($httpRes.Body)"; RetryAfter = $null; PendingPath = $pendingPath; SavedLocal = $savedLocal; ReportId = $resolvedReportId }
        }

        if ($httpRes.StatusCode -eq 429) {
            return [pscustomobject]@{ Status = 'retry_later'; IssueUrl = $null; Error = 'Giới hạn tần suất (429). Vui lòng thử lại sau.'; RetryAfter = $httpRes.RetryAfter; PendingPath = $pendingPath; SavedLocal = $savedLocal; ReportId = $resolvedReportId }
        }

        return [pscustomobject]@{ Status = 'retry_later'; IssueUrl = $null; Error = "Máy chủ lỗi hoặc bảo trì ($($httpRes.StatusCode))."; RetryAfter = $httpRes.RetryAfter; PendingPath = $pendingPath; SavedLocal = $savedLocal; ReportId = $resolvedReportId }
    }

    return [pscustomobject]@{ Status = 'rejected'; IssueUrl = $null; Error = 'Không thể xác thực sau khi đồng bộ giờ.'; RetryAfter = $null; PendingPath = $pendingPath; SavedLocal = $savedLocal; ReportId = $resolvedReportId }
}

function Open-FallbackForm {
    param(
        [Parameter(Mandatory = $true)]$Report,
        [AllowNull()][string]$Lang = 'vi'
    )
    $normLang = Resolve-CollectorLangCode -Raw $Lang
    if (-not $normLang) { $normLang = 'vi' }
    $san = ConvertTo-SanitizedReportJson -Report $Report
    if ($san.Ok) {
        $jsonText = $san.JsonText
    } elseif ($Report -is [string]) {
        $jsonText = Remove-Pii -Text $Report
    } else {
        [void](Redact-ReportObject -InputObject $Report)
        $jsonText = $Report | ConvertTo-Json -Depth 12
    }
    try {
        Set-Clipboard -Value $jsonText -ErrorAction Stop
        if ($normLang -eq 'en') {
            Write-Host 'Copied PII-redacted report JSON to clipboard.'
        } elseif ($normLang -eq 'zh') {
            Write-Host '已将脱敏后的报告 JSON 内容复制到剪贴板。'
        } else {
            Write-Host 'Đã chép nội dung JSON báo cáo đã lọc PII vào clipboard.'
        }
    } catch {
        if ($normLang -eq 'en') {
            Write-Host 'Could not copy automatically to clipboard; please copy from the local JSON file.'
        } elseif ($normLang -eq 'zh') {
            Write-Host '无法自动复制到剪贴板，请从本地 JSON 文件手动复制。'
        } else {
            Write-Host 'Không chép được tự động vào clipboard; vui lòng sao chép từ tệp JSON cục bộ.'
        }
    }
    try {
        Start-Process -FilePath $script:FallbackIssueUrl | Out-Null
    } catch {
        if ($normLang -eq 'en') {
            Write-Host "Please open this link in your browser: $($script:FallbackIssueUrl)"
        } elseif ($normLang -eq 'zh') {
            Write-Host "请在浏览器中打开以下链接：$($script:FallbackIssueUrl)"
        } else {
            Write-Host "Vui lòng mở liên kết sau trên trình duyệt: $($script:FallbackIssueUrl)"
        }
    }
}

function Read-ChoiceWithDefault {
    param(
        [string]$Prompt,
        [hashtable]$Map,
        [string]$DefaultKey,
        [AllowNull()][string]$Lang = 'vi'
    )
    $normLang = Resolve-CollectorLangCode -Raw $Lang
    if (-not $normLang) { $normLang = 'vi' }
    Write-Host $Prompt
    foreach ($k in $Map.Keys) {
        Write-Host "  [$k] $($Map[$k].Label)"
    }
    $selPrompt = if ($normLang -eq 'en') { "Choice (default [$DefaultKey])" } elseif ($normLang -eq 'zh') { "请选择（默认 [$DefaultKey]）" } else { "Chọn (mặc định [$DefaultKey])" }
    $ans = Read-Host $selPrompt
    if ([string]::IsNullOrWhiteSpace($ans)) { return $Map[$DefaultKey].Value }
    $key = $ans.Trim()
    if ($Map.ContainsKey($key)) { return $Map[$key].Value }
    return $Map[$DefaultKey].Value
}

function Save-CollectorLangFile {
    param([Parameter(Mandatory = $true)][string]$Lang)
    $base = if (-not [string]::IsNullOrWhiteSpace($env:LOCALAPPDATA)) { $env:LOCALAPPDATA } else { [System.IO.Path]::GetTempPath() }
    $dir = Join-Path $base '40HXUnlock'
    [void][System.IO.Directory]::CreateDirectory($dir)
    $dest = Join-Path $dir 'lang.txt'
    $tmp = Join-Path $dir ('.lang.' + [guid]::NewGuid().ToString('N') + '.tmp')
    $utf8NoBom = New-Object System.Text.UTF8Encoding($false)
    [System.IO.File]::WriteAllText($tmp, ($Lang + "`n"), $utf8NoBom)
    Move-Item -LiteralPath $tmp -Destination $dest -Force
}

function Select-CollectorLangInteractive {
    param([string]$CurrentLang = 'vi')
    Write-Host '================================================================'
    Write-Host '  Chon ngon ngu / Select language / 选择语言'
    Write-Host '  [1] Tieng Viet (Vietnamese)'
    Write-Host '  [2] English'
    Write-Host '  [3] 简体中文 (Simplified Chinese)'
    Write-Host '================================================================'
    $prompt = if ($CurrentLang -eq 'en') {
        "Press [1/2/3] or Enter to keep ($CurrentLang) / Enter=$CurrentLang"
    } elseif ($CurrentLang -eq 'zh') {
        "按 [1/2/3] 或 Enter 保留 ($CurrentLang) / Enter=$CurrentLang"
    } else {
        "Nhan [1/2/3] hoac Enter ($CurrentLang) / Enter=$CurrentLang / 按 Enter 保留 ($CurrentLang)"
    }
    $pick = Read-Host $prompt
    $chosen = $null
    if ($pick -eq '1') { $chosen = 'vi' }
    elseif ($pick -eq '2') { $chosen = 'en' }
    elseif ($pick -eq '3') { $chosen = 'zh' }
    if ($chosen) {
        Save-CollectorLangFile -Lang $chosen
        $env:VGA_LANG = $chosen
        $env:CMP_UI_LANG = $chosen
        return $chosen
    }
    return $CurrentLang
}

function Start-CollectorInteractive {
    param(
        [switch]$SaveOnly,
        [switch]$KeepHistory,
        [switch]$DetailedContext,
        [switch]$SelectGpu,
        [switch]$RunLoadTest,
        [AllowNull()][string]$Lang = $null
    )
    $useSaveOnly = $SaveOnly -or ($env:VGA_SAVE_ONLY -eq '1')
    $useKeepHistory = $KeepHistory -or ($env:VGA_KEEP_HISTORY -eq '1')
    $useDetailedContext = $DetailedContext -or ($env:VGA_DETAILED_CONTEXT -eq '1')
    $useSelectGpu = $SelectGpu -or ($env:VGA_SELECT_GPU -eq '1')
    $useRunLoadTest = $RunLoadTest -or ($env:VGA_RUN_LOAD_TEST -eq '1')

    $hasExplicitLang = -not [string]::IsNullOrWhiteSpace($Lang) -or -not [string]::IsNullOrWhiteSpace($env:VGA_LANG)
    $activeLang = Normalize-CollectorLang -Lang $Lang
    $canPromptLang = (-not $useSaveOnly) -and ($env:VGA_SILENT -ne '1') -and ($env:VGA_ELEVATED -ne '1') -and (-not $hasExplicitLang) -and ((-not [Console]::IsInputRedirected) -or ($env:CMP_FORCE_INTERACTIVE -eq '1'))
    if ($canPromptLang) {
        $activeLang = Select-CollectorLangInteractive -CurrentLang $activeLang
    }
    $ui = switch ($activeLang) {
        'en' { @{
            b1 = '  COLLECT VGA DIAGNOSTIC REPORT (READ-ONLY — NO SYSTEM CHANGES)'
            b2 = 'Reads VGA/PCIe/platform info only (does NOT edit registry,'
            b3 = 'does NOT write MMIO, does NOT install Persistence, no Admin needed).'
            b4 = 'Privacy: Option [1] Local Save is 100% OFFLINE (zero network traffic).'
            b5 = 'By default, session tracking files (experiment_id.txt / last_report_id.txt) are NOT written.'
            b6 = "If option [2] Send is chosen: data is uploaded via $($script:TargetHostname) to a PUBLIC GitHub Issue."
            b7 = 'Server source: worker/vga-reports/src/index.js | Policy: docs/vga-report/policy.md'
            scanning = 'Scanning VGA devices and nvidia-smi...'
            multi_gpu = 'Multiple GPUs detected:'
            unid = 'unidentified'
            pick_gpu = 'Select target GPU (default [{0}])'
            q1 = '1. Card resistor-mod / VBIOS state:'
            q1_1 = 'Stock (unmodified)'; q1_2 = 'Modded'; q1_3 = 'Unknown'
            q1b = '1b. Modification / intervention type:'
            q1b_1 = 'None / stock (none)'; q1b_2 = 'Driver / INF mod (driver)'; q1b_3 = 'EFI / UEFI loader (efi)'; q1b_4 = 'VBIOS flash (vbios)'; q1b_5 = 'Resistor / hardware strap (strap)'; q1b_6 = 'AIO / LNKCTL2 unlocker (software_aio)'; q1b_7 = 'Multiple combined (multi)'; q1b_8 = 'Unknown (unknown)'
            q2 = '2. Card connection method:'
            q2_1 = 'Direct in mainboard slot'; q2_2 = 'Using PCIe riser cable'; q2_3 = 'Unknown'
            q3 = '3. PCIe slot in use:'
            q3_1 = 'CPU x16 slot'; q3_2 = 'Chipset slot'; q3_3 = 'Other'; q3_4 = 'Unknown'
            q4 = '4. Collection stage:'
            q4_1 = 'Before unlock'; q4_2 = 'After unlock'; q4_3 = 'Troubleshooting'; q4_4 = 'Reference GPU (non-CMP)'; q4_5 = 'Unknown'
            q5 = '5. Additional notes (up to 500 chars, Enter to skip)'
            bench_lite = 'Running light P2 load test (vgabench)...'
            bench_wf = 'Running P2 load test workflow (idle {0}s -> load {1}s -> recovery {2}s)...'
            warn_18 = '[WARNING] nvidia-smi did not return all 18/18 basic NVIDIA fields. Missing:'
            pii_ok = '[PII CHECK] No personal info detected (user paths/IP/MAC/serial/UUID).'
            pii_clean = '[PII WARNING] Detected and automatically scrubbed sensitive strings from report.'
            act_hdr = 'Select action:'
            act_1 = '  [1] Save report locally only (JSON + summary + ZIP — 100% Offline)'
            act_2 = '  [2] Submit report to GitHub Issue (consent to make scrubbed data public)'
            act_3 = '  [3] Exit without saving'
            act_prompt = 'Enter choice (1/2/3)'
            saved_at = 'Saved local report to:'
            dup_lbl = 'Report already exists (duplicate)'
            sent_lbl = 'Report submitted successfully'
            pend_found = '[FOUND] {0} previously pending report(s) in: {1}'
            pend_ask = 'Resend these pending reports now? (Y/N, default N)'
            pend_ok = '  [OK] Submitted ({0}): {1}'
            pend_fail = '  [NOT SENT] {0}: {1} - {2}'
            send_fail = '[NOT SENT] Status: {0}'
            send_det = '  Details: {0}'
            send_kept = '  Report and .pending.json are safely kept in: {0}'
            fb_ask = 'Open fallback Issue Form in browser (copies JSON to clipboard)? (Y/N)'
            exited = 'Exited by request.'
        } }
        'zh' { @{
            b1 = '  收集 VGA 诊断报告（只读模式 — 不修改系统）'
            b2 = '本工具仅读取 VGA/PCIe/平台信息（不修改注册表、'
            b3 = '不写入 MMIO、不安装持久化任务、无需管理员权限）。'
            b4 = '隐私保护：选项 [1] 本地保存为 100% 离线模式（无网络传输）。'
            b5 = '默认不写入会话追踪文件（experiment_id.txt / last_report_id.txt）。'
            b6 = "若选择 [2] 发送：数据将经由 $($script:TargetHostname) 提交至公开的 GitHub Issue。"
            b7 = '服务端源码：worker/vga-reports/src/index.js | 隐私策略：docs/vga-report/policy.md'
            scanning = '正在扫描 VGA 设备与 nvidia-smi...'
            multi_gpu = '检测到多张 GPU：'
            unid = '未识别'
            pick_gpu = '选择目标 GPU（默认 [{0}]）'
            q1 = '1. 显卡改电阻 / VBIOS 状态：'
            q1_1 = '原厂未改 (stock)'; q1_2 = '已改造 (modded)'; q1_3 = '未知'
            q1b = '1b. 改造 / 干预类型：'
            q1b_1 = '无改造/原版 (none)'; q1b_2 = '驱动/INF 修改 (driver)'; q1b_3 = 'EFI / UEFI 加载器 (efi)'; q1b_4 = '刷写 VBIOS (vbios)'; q1b_5 = '硬件改电阻/Strap (strap)'; q1b_6 = 'AIO / LNKCTL2 软件解锁 (software_aio)'; q1b_7 = '多种组合 (multi)'; q1b_8 = '未知 (unknown)'
            q2 = '2. 显卡插接方式：'
            q2_1 = '直插主板插槽'; q2_2 = '使用 PCIe 延长线 (Riser)'; q2_3 = '未知'
            q3 = '3. 所用 PCIe 插槽：'
            q3_1 = 'CPU 直连 x16 插槽'; q3_2 = '芯片组插槽'; q3_3 = '其他'; q3_4 = '未知'
            q4 = '4. 收集阶段：'
            q4_1 = '解锁前'; q4_2 = '解锁后'; q4_3 = '故障排查'; q4_4 = '对比参考卡（非 CMP）'; q4_5 = '未知'
            q5 = '5. 补充备注（最多 500 字符，按 Enter 跳过）'
            bench_lite = '正在运行轻度 P2 负载测试 (vgabench)...'
            bench_wf = '正在运行 P2 负载测试流程（空闲 {0}s -> 负载 {1}s -> 恢复 {2}s）...'
            warn_18 = '[警告] nvidia-smi 未返回全部 18/18 基础 NVIDIA 字段。缺失：'
            pii_ok = '[PII 检查] 未检测到个人隐私信息（用户路径/IP/MAC/序列号/UUID）。'
            pii_clean = '[PII 警告] 已检测到并自动清理报告中的敏感字符串。'
            act_hdr = '请选择操作：'
            act_1 = '  [1] 仅保存至本地（JSON + 摘要 + ZIP — 100% 离线）'
            act_2 = '  [2] 提交报告至 GitHub Issue（同意公开上述脱敏数据）'
            act_3 = '  [3] 退出不保存'
            act_prompt = '请输入选项 (1/2/3)'
            saved_at = '报告已保存至本地：'
            dup_lbl = '报告已存在（重复提交）'
            sent_lbl = '报告已成功提交'
            pend_found = '[发现] 在 {1} 中有 {0} 份待重发报告'
            pend_ask = '是否现在重发这些待处理报告？(Y/N，默认 N)'
            pend_ok = '  [OK] 已发送 ({0})：{1}'
            pend_fail = '  [未发送] {0}: {1} - {2}'
            send_fail = '[未发送] 状态：{0}'
            send_det = '  详情：{0}'
            send_kept = '  报告与 .pending.json 已安全保留在：{0}'
            fb_ask = '是否在浏览器中打开备用 Issue 表单（复制 JSON 到剪贴板）？(Y/N)'
            exited = '已按要求退出。'
        } }
        default { @{
            b1 = '  THU THẬP BÁO CÁO CHẨN ĐOÁN VGA (CHỈ ĐỌC - KHÔNG GHI HỆ THỐNG)'
            b2 = 'Công cụ chỉ đọc thông tin VGA/PCIe/nền tảng (không sửa registry,'
            b3 = 'không sửa MMIO, không cài đặt Persistence, không cần Admin).'
            b4 = 'Quyền riêng tư: Chế độ [1] Lưu cục bộ là OFFLINE 100% (không gửi mạng).'
            b5 = 'Mặc định KHÔNG lưu tệp theo dõi phiên (experiment_id.txt / last_report_id.txt).'
            b6 = "Nếu chọn [2] Gửi: dữ liệu đẩy qua $($script:TargetHostname) lên GitHub Issue CÔNG KHAI."
            b7 = 'Mã nguồn mở máy chủ: worker/vga-reports/src/index.js | Chính sách: docs/vga-report/policy.md'
            scanning = 'Đang quét thiết bị VGA và nvidia-smi...'
            multi_gpu = 'Phát hiện nhiều GPU:'
            unid = 'chưa nhận diện'
            pick_gpu = 'Chọn GPU mục tiêu (mặc định [{0}])'
            q1 = '1. Trạng thái hàn trở / VBIOS của card:'
            q1_1 = 'Nguyên bản (stock)'; q1_2 = 'Đã mod (modded)'; q1_3 = 'Không biết'
            q1b = '1b. Loại can thiệp/mod đã áp dụng:'
            q1b_1 = 'Không mod / nguyên bản (none)'; q1b_2 = 'Mod driver / INF (driver)'; q1b_3 = 'EFI / UEFI loader (efi)'; q1b_4 = 'Flash VBIOS (vbios)'; q1b_5 = 'Hàn trở / strap phần cứng (strap)'; q1b_6 = 'Bộ mở khóa AIO / LNKCTL2 (software_aio)'; q1b_7 = 'Kết hợp nhiều cách (multi)'; q1b_8 = 'Không biết (unknown)'
            q2 = '2. Cách cắm card:'
            q2_1 = 'Cắm trực tiếp vào mainboard'; q2_2 = 'Dùng dây riser'; q2_3 = 'Không biết'
            q3 = '3. Khe PCIe đang cắm:'
            q3_1 = 'Khe x16 nối CPU'; q3_2 = 'Khe qua chipset'; q3_3 = 'Khác'; q3_4 = 'Không biết'
            q4 = '4. Giai đoạn thu thập:'
            q4_1 = 'Trước khi mở khóa'; q4_2 = 'Sau khi mở khóa'; q4_3 = 'Đang xử lý sự cố'; q4_4 = 'Card đối chứng (không phải CMP)'; q4_5 = 'Không biết'
            q5 = '5. Ghi chú thêm (tối đa 500 ký tự, Enter để bỏ qua)'
            bench_lite = 'Đang chạy bài thử tải nhẹ P2 (vgabench)...'
            bench_wf = 'Đang chạy quy trình đo tải P2 (idle {0}s -> load {1}s -> recovery {2}s)...'
            warn_18 = '[CẢNH BÁO] nvidia-smi không lấy đủ 18/18 trường NVIDIA cơ bản. Các trường thiếu:'
            pii_ok = '[KIỂM TRA PII] Không phát hiện thông tin cá nhân (đường dẫn người dùng/IP/MAC/serial/UUID).'
            pii_clean = '[CẢNH BÁO PII] Đã phát hiện và tự động lọc sạch chuỗi nhạy cảm trong báo cáo.'
            act_hdr = 'Lựa chọn hành động:'
            act_1 = '  [1] Chỉ lưu báo cáo cục bộ (JSON + summary + ZIP — Offline 100%)'
            act_2 = '  [2] Gửi báo cáo lên GitHub Issue (đồng ý công khai dữ liệu trên)'
            act_3 = '  [3] Thoát không lưu'
            act_prompt = 'Nhập lựa chọn (1/2/3)'
            saved_at = 'Đã lưu báo cáo cục bộ tại:'
            dup_lbl = 'Báo cáo đã tồn tại (trùng lặp)'
            sent_lbl = 'Đã gửi báo cáo thành công'
            pend_found = '[PHÁT HIỆN] Có {0} báo cáo chờ trước đó trong: {1}'
            pend_ask = 'Bạn có muốn gửi lại các báo cáo chờ này không? (C/K, mặc định K)'
            pend_ok = '  [OK] Đã gửi ({0}): {1}'
            pend_fail = '  [CHƯA GỬI] {0}: {1} - {2}'
            send_fail = '[CHƯA GỬI ĐƯỢC] Trạng thái: {0}'
            send_det = '  Chi tiết: {0}'
            send_kept = '  Báo cáo và tệp .pending.json vẫn được giữ an toàn trong: {0}'
            fb_ask = 'Bạn có muốn mở Issue Form dự phòng trên trình duyệt (chép JSON vào clipboard)? (C/K)'
            exited = 'Đã thoát theo yêu cầu.'
        } }
    }

    Write-Host '================================================================'
    Write-Host $ui.b1
    Write-Host '================================================================'
    Write-Host $ui.b2
    Write-Host $ui.b3
    Write-Host $ui.b4
    Write-Host $ui.b5
    Write-Host $ui.b6
    Write-Host $ui.b7
    Write-Host ''

    $outDir = if (-not [string]::IsNullOrWhiteSpace($env:VGA_BAT_DIR)) { Join-Path $env:VGA_BAT_DIR 'vga-reports-out' } else { Join-Path (Get-Location).Path 'vga-reports-out' }

    Write-Host $ui.scanning
    $collectionStartedUtc = (Get-Date).ToUniversalTime().ToString('yyyy-MM-ddTHH:mm:ssZ')
    $inventory = @(Get-VgaInventory)
    $targetBdf = $null
    if (-not [string]::IsNullOrWhiteSpace($env:VGA_TARGET_BDF)) {
        $targetBdf = $env:VGA_TARGET_BDF.Trim()
    } elseif ($inventory.Count -ge 2 -and $useSelectGpu) {
        $defaultGpu = Select-TargetGpu -Inventory $inventory
        $defaultIdx = 1
        Write-Host $ui.multi_gpu
        for ($i = 0; $i -lt $inventory.Count; $i += 1) {
            $g = $inventory[$i]
            $num = $i + 1
            $bdfStr = if ($g.bdf -and $g.bdf.status -eq 'ok') { [string]$g.bdf.value } else { 'unknown' }
            $nameStr = if ($g.name -and $g.name.status -eq 'ok') { [string]$g.name.value } else { 'unknown' }
            $vidStr = if ($g.vendor_id -and $g.vendor_id.status -eq 'ok') { [string]$g.vendor_id.value } else { '?' }
            $didStr = if ($g.device_id -and $g.device_id.status -eq 'ok') { [string]$g.device_id.value } else { '?' }
            $prof = Get-GpuProfileName -VendorId $vidStr -DeviceId $didStr
            $profTag = if ($prof) { $prof } else { $ui.unid }
            if ($defaultGpu -and [object]::ReferenceEquals($g, $defaultGpu)) { $defaultIdx = $num }
            Write-Host "  [$num] $bdfStr $nameStr ($vidStr`:$didStr) — $profTag"
        }
        $gpuPick = Read-Host ($ui.pick_gpu -f $defaultIdx)
        $pickedIdx = $defaultIdx
        if (-not [string]::IsNullOrWhiteSpace($gpuPick)) {
            $parsedIdx = 0
            if ([int]::TryParse($gpuPick.Trim(), [ref]$parsedIdx) -and $parsedIdx -ge 1 -and $parsedIdx -le $inventory.Count) {
                $pickedIdx = $parsedIdx
            }
        }
        $chosenGpu = $inventory[$pickedIdx - 1]
        if ($chosenGpu -and $chosenGpu.bdf -and $chosenGpu.bdf.status -eq 'ok') {
            $targetBdf = [string]$chosenGpu.bdf.value
        }
    } else {
        $autoGpu = Select-TargetGpu -Inventory $inventory
        if ($autoGpu -and $autoGpu.bdf -and $autoGpu.bdf.status -eq 'ok') {
            $targetBdf = [string]$autoGpu.bdf.value
        }
    }
    $resolvedSelectedGpu = Select-TargetGpu -Inventory $inventory -TargetBdf $targetBdf
    if ($resolvedSelectedGpu -and $resolvedSelectedGpu.bdf -and $resolvedSelectedGpu.bdf.status -eq 'ok') {
        $targetBdf = Normalize-Bdf -BusId ([string]$resolvedSelectedGpu.bdf.value)
    } else {
        $targetBdf = Normalize-Bdf -BusId $targetBdf
    }
    $nvidia = Get-NvidiaInfo -Inventory $inventory -TargetBdf $targetBdf

    if ($useDetailedContext) {
        $modState = Read-ChoiceWithDefault -Lang $activeLang -Prompt $ui.q1 -DefaultKey '3' -Map ([ordered]@{
            '1' = @{ Label = $ui.q1_1; Value = 'stock' }
            '2' = @{ Label = $ui.q1_2; Value = 'modded' }
            '3' = @{ Label = $ui.q1_3; Value = 'unknown' }
        })
        $modType = Read-ChoiceWithDefault -Lang $activeLang -Prompt $ui.q1b -DefaultKey '8' -Map ([ordered]@{
            '1' = @{ Label = $ui.q1b_1; Value = 'none' }
            '2' = @{ Label = $ui.q1b_2; Value = 'driver' }
            '3' = @{ Label = $ui.q1b_3; Value = 'efi' }
            '4' = @{ Label = $ui.q1b_4; Value = 'vbios' }
            '5' = @{ Label = $ui.q1b_5; Value = 'strap' }
            '6' = @{ Label = $ui.q1b_6; Value = 'software_aio' }
            '7' = @{ Label = $ui.q1b_7; Value = 'multi' }
            '8' = @{ Label = $ui.q1b_8; Value = 'unknown' }
        })
        $riser = Read-ChoiceWithDefault -Lang $activeLang -Prompt $ui.q2 -DefaultKey '3' -Map ([ordered]@{
            '1' = @{ Label = $ui.q2_1; Value = 'direct' }
            '2' = @{ Label = $ui.q2_2; Value = 'riser' }
            '3' = @{ Label = $ui.q2_3; Value = 'unknown' }
        })
        $slot = Read-ChoiceWithDefault -Lang $activeLang -Prompt $ui.q3 -DefaultKey '4' -Map ([ordered]@{
            '1' = @{ Label = $ui.q3_1; Value = 'cpu_x16' }
            '2' = @{ Label = $ui.q3_2; Value = 'chipset' }
            '3' = @{ Label = $ui.q3_3; Value = 'other' }
            '4' = @{ Label = $ui.q3_4; Value = 'unknown' }
        })
        $stage = Read-ChoiceWithDefault -Lang $activeLang -Prompt $ui.q4 -DefaultKey '5' -Map ([ordered]@{
            '1' = @{ Label = $ui.q4_1; Value = 'before_unlock' }
            '2' = @{ Label = $ui.q4_2; Value = 'after_unlock' }
            '3' = @{ Label = $ui.q4_3; Value = 'troubleshooting' }
            '4' = @{ Label = $ui.q4_4; Value = 'baseline' }
            '5' = @{ Label = $ui.q4_5; Value = 'unknown' }
        })
        $notes = Read-Host $ui.q5
        $ctx = [pscustomobject]@{
            mod_state = $modState
            mod_type  = $modType
            riser     = $riser
            slot      = $slot
            stage     = $stage
            notes     = $notes
        }
    } else {
        $ctx = [pscustomobject]@{
            mod_state = 'unknown'
            mod_type  = 'unknown'
            riser     = 'unknown'
            slot      = 'unknown'
            stage     = 'unknown'
            notes     = ''
        }
    }

    $topoObj = $null
    if ($resolvedSelectedGpu -and (Get-ObjProp $resolvedSelectedGpu 'instance_id')) {
        $topoObj = Get-PcieTopologyInfo -TargetGpu $resolvedSelectedGpu
    }

    $parseBoundedSec = {
        param([string]$RawVal, [int]$DefaultVal)
        $parsedSec = 0
        if (-not [string]::IsNullOrWhiteSpace($RawVal) -and [int]::TryParse($RawVal.Trim(), [ref]$parsedSec)) {
            if ($parsedSec -lt 0) { return 0 }
            if ($parsedSec -gt 60) { return 60 }
            return $parsedSec
        }
        if (-not [string]::IsNullOrWhiteSpace($RawVal) -and $RawVal.Trim() -match '^\d+$') {
            return 60
        }
        return $DefaultVal
    }
    $idleSecVal = & $parseBoundedSec $env:VGA_IDLE_SEC 10
    $loadSecVal = & $parseBoundedSec $env:VGA_LOAD_SEC 30
    $recSecVal = & $parseBoundedSec $env:VGA_RECOVERY_SEC 10

    $loadBench = $null
    $loadTestObj = $null
    $fullTsSamples = $null
    if ($useRunLoadTest) {
        $benchCmd = Get-Command Get-VgaBenchInfo -ErrorAction SilentlyContinue
        if ($benchCmd -and $benchCmd.Definition -notmatch 'Invoke-VgaBenchRaw') {
            Write-Host $ui.bench_lite
            $loadBench = Get-VgaBenchInfo -TargetBdf $targetBdf
        } else {
            Write-Host ($ui.bench_wf -f $idleSecVal, $loadSecVal, $recSecVal)
            $wf = Invoke-LoadTestWorkflow -TargetGpu $resolvedSelectedGpu -Nvidia $nvidia -IdleSec $idleSecVal -LoadSec $loadSecVal -RecoverySec $recSecVal
            $loadBench = $wf.BenchResult
            $loadTestObj = $wf.LoadTest
            $fullTsSamples = $wf.FullSamples
        }
    }

    $upstreamBdfs = @()
    if ($topoObj -and $topoObj.upstream_chain) {
        $upstreamBdfs = @($topoObj.upstream_chain | Where-Object { $_.bdf -and $_.role -ne 'endpoint' } | ForEach-Object { $_.bdf })
    }
    $stabStartUtc = [DateTime]::Parse($collectionStartedUtc).ToUniversalTime()
    $stabEndUtc = [DateTime]::UtcNow
    $stabObj = Get-StabilityEvents -WindowStartedUtc $stabStartUtc -WindowFinishedUtc $stabEndUtc -TargetBdf $targetBdf -UpstreamBdfs $upstreamBdfs

    $outDir = if (-not [string]::IsNullOrWhiteSpace($env:VGA_BAT_DIR)) { Join-Path $env:VGA_BAT_DIR 'vga-reports-out' } else { Join-Path (Get-Location).Path 'vga-reports-out' }
    $report = New-Report -Inventory $inventory -Nvidia $nvidia -Context $ctx -ExperimentDir $outDir -TargetBdf $targetBdf -CollectionStartedUtc $collectionStartedUtc -KeepHistory:$useKeepHistory -LoadBench $loadBench -Topology $topoObj -LoadTest $loadTestObj -Stability $stabObj

    $rawPreviewJson = $report | ConvertTo-Json -Depth 12
    [void](Redact-ReportObject -InputObject $report)
    $sanitizedPreviewJson = $report | ConvertTo-Json -Depth 12

    Write-Host ''
    Write-Host (Format-VietnameseSummary -Report $report -Lang $activeLang)
    if (-not $report.nvidia.complete) {
        Write-Host $ui.warn_18
        Write-Host "  $((@($report.nvidia.missing)) -join ', ')"
    }
    if ($sanitizedPreviewJson -eq $rawPreviewJson) {
        Write-Host $ui.pii_ok
    } else {
        Write-Host $ui.pii_clean
    }
    Write-Host ''
    if ($useSaveOnly) {
        $action = '1'
    } else {
        Write-Host $ui.act_hdr
        Write-Host $ui.act_1
        Write-Host $ui.act_2
        Write-Host $ui.act_3
        $action = Read-Host $ui.act_prompt
    }
    if ($action -eq '1') {
        $saved = Save-LocalReport -Report $report -Dir $outDir -KeepHistory:$useKeepHistory -FullSamples $fullTsSamples -Lang $activeLang
        Write-Host $ui.saved_at
        Write-Host "  JSON: $($saved.JsonPath)"
        Write-Host "  ZIP : $($saved.ZipPath)"
    } elseif ($action -eq '2') {
        $sendRes = Send-Report -Report $report -ReportDir $outDir -KeepHistory:$useKeepHistory -FullSamples $fullTsSamples -Lang $activeLang
        if ($sendRes.Status -in @('sent', 'duplicate') -and -not [string]::IsNullOrWhiteSpace($sendRes.IssueUrl)) {
            $label = if ($sendRes.Status -eq 'duplicate') { $ui.dup_lbl } else { $ui.sent_lbl }
            Write-Host "${label}: $($sendRes.IssueUrl)"
            if (Test-Path -LiteralPath $outDir) {
                $remainingPending = @(Get-ChildItem -LiteralPath $outDir -Filter '*.pending.json' -File -ErrorAction SilentlyContinue)
                if ($remainingPending.Count -gt 0) {
                    Write-Host ($ui.pend_found -f $remainingPending.Count, $outDir)
                    $resendChoice = Read-Host $ui.pend_ask
                    if ($resendChoice -match '^(c|co|có|y|yes)$') {
                        foreach ($pf in $remainingPending) {
                            $rawPending = [System.IO.File]::ReadAllText($pf.FullName, [System.Text.Encoding]::UTF8)
                            $resendRes = Send-Report -Report $rawPending -ExistingPendingPath $pf.FullName -KeepHistory:$useKeepHistory -Lang $activeLang
                            if ($resendRes.Status -in @('sent', 'duplicate') -and -not [string]::IsNullOrWhiteSpace($resendRes.IssueUrl)) {
                                Write-Host ($ui.pend_ok -f $resendRes.Status, $resendRes.IssueUrl)
                            } else {
                                Write-Host ($ui.pend_fail -f $pf.Name, $resendRes.Status, $resendRes.Error)
                            }
                        }
                    }
                }
            }
        } else {
            Write-Host ($ui.send_fail -f $sendRes.Status)
            if ($sendRes.Error) { Write-Host ($ui.send_det -f $sendRes.Error) }
            Write-Host ($ui.send_kept -f $outDir)
            if ($sendRes.Status -in @('offline', 'retry_later')) {
                $fb = Read-Host $ui.fb_ask
                if ($fb -match '^(c|co|có|y|yes)$') {
                    Open-FallbackForm -Report $report -Lang $activeLang
                }
            }
        }
    } else {
        Write-Host $ui.exited
    }
}

function Resolve-CollectorLangCode {
    param([AllowNull()][string]$Raw)
    if ([string]::IsNullOrWhiteSpace($Raw)) { return $null }
    $clean = $Raw.Trim().TrimStart([char]0xFEFF)
    if ($clean -match '[\r\n]') { return $null }
    $low = $clean.ToLowerInvariant()
    if ($low -eq 'en' -or $low -eq 'english' -or $low.StartsWith('en-') -or $low.StartsWith('en_')) { return 'en' }
    if ($low -eq 'zh' -or $low -in @('cn', 'chs', 'cht', 'chinese') -or $low.StartsWith('zh-') -or $low.StartsWith('zh_') -or $low.Contains('china')) { return 'zh' }
    if ($low -eq 'vi' -or $low -eq 'vn' -or $low -eq 'vietnamese' -or $low.StartsWith('vi-') -or $low.StartsWith('vi_')) { return 'vi' }
    return $null
}

function Read-SavedCollectorLangFile {
    param([string]$Path)
    if ([string]::IsNullOrWhiteSpace($Path) -or -not (Test-Path -LiteralPath $Path -PathType Leaf)) { return $null }
    try {
        $bytes = [System.IO.File]::ReadAllBytes($Path)
        if ($bytes.Length -eq 0 -or $bytes.Length -gt 256) { return $null }
        $txt = [System.Text.Encoding]::UTF8.GetString($bytes).TrimStart([char]0xFEFF)
        $txt = $txt.TrimEnd("`r", "`n", ' ', "`t").TrimStart(' ', "`t")
        if ([string]::IsNullOrWhiteSpace($txt) -or $txt -match '[\r\n]') { return $null }
        return Resolve-CollectorLangCode -Raw $txt
    } catch {
        return $null
    }
}

function Normalize-CollectorLang {
    param([AllowNull()][string]$Lang = $null)
    foreach ($cand in @($Lang, $env:VGA_LANG, $env:CMP_UI_LANG)) {
        $resolved = Resolve-CollectorLangCode -Raw $cand
        if ($resolved) { return $resolved }
    }
    $localBase = if (-not [string]::IsNullOrWhiteSpace($env:LOCALAPPDATA)) { $env:LOCALAPPDATA } else { [Environment]::GetFolderPath('LocalApplicationData') }
    if (-not [string]::IsNullOrWhiteSpace($localBase)) {
        $userLang = Read-SavedCollectorLangFile -Path (Join-Path $localBase '40HXUnlock\lang.txt')
        if ($userLang) { return $userLang }
    }
    $isAdmin = ($env:MOCK_ELEVATED_FLAG -eq '1')
    if (-not $isAdmin) {
        try {
            $isAdmin = ([Security.Principal.WindowsPrincipal][Security.Principal.WindowsIdentity]::GetCurrent()).IsInRole([Security.Principal.WindowsBuiltInRole]::Administrator)
        } catch {}
    }
    if ($isAdmin) {
        $pdBase = if (-not [string]::IsNullOrWhiteSpace($env:ProgramData)) { $env:ProgramData } else { 'C:\ProgramData' }
        $pdLang = Read-SavedCollectorLangFile -Path (Join-Path $pdBase '40HXUnlock\lang.txt')
        if ($pdLang) { return $pdLang }
    }
    try {
        $ui = [System.Globalization.CultureInfo]::CurrentUICulture.TwoLetterISOLanguageName
        $osLang = Resolve-CollectorLangCode -Raw $ui
        if ($osLang) { return $osLang }
    } catch {}
    return 'vi'
}

function Read-FailureSession {
    param([Parameter(Mandatory = $true)][string]$SessionPath)
    if (-not (Test-Path -LiteralPath $SessionPath)) {
        throw "Không tìm thấy tệp phiên lỗi: $SessionPath"
    }
    $raw = [System.IO.File]::ReadAllText($SessionPath, [System.Text.Encoding]::UTF8)
    $obj = $raw | ConvertFrom-Json
    $allowedTools = @('40HXCheck', '40HXInstaller', 'UnlockAIO', 'Setup_CMP30HX_WindowsAIO', 'RunUnlock', 'unknown')
    $rawTool = if ($obj.tool_name) { ([string]$obj.tool_name) -replace '\.(exe|bat)$', '' } else { 'unknown' }
    $toolName = if ($rawTool -in $allowedTools) { $rawTool } else { 'unknown' }

    $allowedModes = @('gui', 'web', 'cli', 'batch', 'system', 'unknown')
    $rawMode = if ($obj.run_mode) { ([string]$obj.run_mode).ToLowerInvariant() } else { 'unknown' }
    $modeVal = if ($rawMode -in $allowedModes) { $rawMode } else { 'unknown' }

    $allowedStatuses = @('GEN2_SUCCESS', 'GEN2_SKIPPED', 'GEN1_STUCK', 'GEN2_HARDWARE_LIMIT', 'DRV_FAIL', 'NO_GPU', 'UNKNOWN', 'NONE')
    $rawStatus = if ($obj.status_code) { ([string]$obj.status_code).ToUpperInvariant() } else { 'UNKNOWN' }
    $statusCode = if ($rawStatus -in $allowedStatuses) { $rawStatus } else { 'UNKNOWN' }

    $rawErrCode = if ($obj.error_code) { ([string]$obj.error_code).ToUpperInvariant() -replace '[^A-Z0-9_]', '_' } else { 'EXECUTION_FAILED' }
    if ([string]::IsNullOrWhiteSpace($rawErrCode)) { $rawErrCode = 'EXECUTION_FAILED' }
    if ($rawErrCode.Length -gt 64) { $rawErrCode = $rawErrCode.Substring(0, 64) }

    $occUtc = if ($obj.finished_utc -and ([string]$obj.finished_utc) -match '^\d{4}-\d{2}-\d{2}T\d{2}:\d{2}:\d{2}(\.\d+)?Z$') {
        [string]$obj.finished_utc
    } elseif ($obj.started_utc -and ([string]$obj.started_utc) -match '^\d{4}-\d{2}-\d{2}T\d{2}:\d{2}:\d{2}(\.\d+)?Z$') {
        [string]$obj.started_utc
    } else {
        (Get-Date).ToUniversalTime().ToString('yyyy-MM-ddTHH:mm:ssZ')
    }

    $sid = if ($obj.session_id) { ([string]$obj.session_id) } else { [guid]::NewGuid().ToString() }
    if ($sid.Length -gt 64) { $sid = $sid.Substring(0, 64) }

    $rawErrMsg = if ($obj.raw_error) { Remove-Pii -Text ([string]$obj.raw_error) } else { '' }
    if ($rawErrMsg.Length -gt 500) {
        $slice = $rawErrMsg.Substring(0, 497)
        $cutAt = [Math]::Max($slice.LastIndexOf(' '), $slice.LastIndexOf('|'))
        if ($cutAt -gt 0) {
            $slice = $slice.Substring(0, $cutAt).TrimEnd()
        }
        $rawErrMsg = $slice + '...'
    }

    $failedStep = if ($obj.last_step) { Remove-Pii -Text ([string]$obj.last_step) } else { 'unknown' }
    if ([string]::IsNullOrWhiteSpace($failedStep)) { $failedStep = 'unknown' }
    if ($failedStep.Length -gt 120) { $failedStep = $failedStep.Substring(0, 120) }

    $toolVer = if ($obj.tool_version) { [string]$obj.tool_version } else { 'unknown' }
    if ($toolVer.Length -gt 64) { $toolVer = $toolVer.Substring(0, 64) }

    $logMap = [ordered]@{}
    if ($obj.log_paths) {
        if ($obj.log_paths -is [System.Collections.IDictionary]) {
            foreach ($k in $obj.log_paths.Keys) { $logMap[[string]$k] = [string]$obj.log_paths[$k] }
        } else {
            foreach ($p in $obj.log_paths.PSObject.Properties) { $logMap[[string]$p.Name] = [string]$p.Value }
        }
    }

    return [pscustomobject]@{
        SessionId   = $sid
        StartedUtc  = [string]$obj.started_utc
        FinishedUtc = [string]$obj.finished_utc
        OccurredUtc = $occUtc
        ToolName    = $toolName
        ToolVersion = $toolVer
        RunMode     = $modeVal
        DeviceId    = if ($obj.device_id) { ([string]$obj.device_id).ToUpperInvariant() } else { '' }
        FailedStep  = $failedStep
        ExitCode    = if ($null -ne $obj.exit_code) { [int]$obj.exit_code } else { $null }
        StatusCode  = $statusCode
        ErrorCode   = $rawErrCode
        RawError    = $rawErrMsg
        LogPaths    = $logMap
    }
}

function Format-TruncatedExcerpt {
    param([string]$Text, [string]$ErrorCode, [string]$FailedStep, [int]$MaxLen = 4000)
    $clean = Remove-Pii -Text $Text
    if ($clean.Length -le $MaxLen) {
        return [pscustomobject]@{ Content = $clean; Truncated = $false }
    }
    $marker = "`n[...đã rút gọn / truncated...]`n"
    $lines = $clean -split "`r?`n"
    $priorityLines = New-Object 'System.Collections.Generic.List[string]'
    foreach ($ln in $lines) {
        if (($ErrorCode -and $ln.Contains($ErrorCode)) -or ($FailedStep -and $ln.Contains($FailedStep)) -or $ln -match 'DiagnosticReport|STATUS_CODE|ERROR_CODE|LNKCTL2|BOOT_0|\[!\]|\[X\]|GEN1_STUCK|DRV_FAIL') {
            [void]$priorityLines.Add($ln)
            if ($priorityLines.Count -ge 10) { break }
        }
    }
    $midBlock = if ($priorityLines.Count -gt 0) { ($priorityLines -join "`n") } else { '' }
    $budget = $MaxLen - $marker.Length - ($midBlock.Length + $(if ($midBlock) { $marker.Length } else { 0 }))
    if ($budget -lt 400) {
        $midBlock = ''
        $budget = $MaxLen - $marker.Length
    }
    $headLen = [Math]::Floor($budget / 2)
    $tailLen = $budget - $headLen
    $head = $clean.Substring(0, [Math]::Min($headLen, $clean.Length))
    $tailStart = [Math]::Max(0, $clean.Length - $tailLen)
    $tail = $clean.Substring($tailStart)
    $combined = if ($midBlock) {
        $head + $marker + $midBlock + $marker + $tail
    } else {
        $head + $marker + $tail
    }
    if ($combined.Length -gt $MaxLen) {
        $combined = $combined.Substring(0, $MaxLen - 3) + '...'
    }
    return [pscustomobject]@{ Content = $combined; Truncated = $true }
}

function Collect-DiagnosticSources {
    param(
        $FailureSession = $null,
        [string]$TargetDeviceId = ''
    )
    $excerpts = New-Object 'System.Collections.Generic.List[object]'
    $missingSources = New-Object 'System.Collections.Generic.List[object]'
    $manifestSources = New-Object 'System.Collections.Generic.List[object]'
    $zipFiles = New-Object 'System.Collections.Generic.List[object]'
    $seenPaths = @{}
    $usedEntryNames = @{}

    $sessStart = $null
    $sessEnd = $null
    if ($FailureSession) {
        try { if ($FailureSession.StartedUtc) { $sessStart = [DateTime]::Parse($FailureSession.StartedUtc).ToUniversalTime().AddSeconds(-15) } } catch {}
        try { if ($FailureSession.FinishedUtc) { $sessEnd = [DateTime]::Parse($FailureSession.FinishedUtc).ToUniversalTime().AddSeconds(60) } } catch {}
    }

    $candidates = New-Object 'System.Collections.Generic.List[object]'
    if ($FailureSession -and $FailureSession.LogPaths) {
        foreach ($k in $FailureSession.LogPaths.Keys) {
            $p = [string]$FailureSession.LogPaths[$k]
            if (-not [string]::IsNullOrWhiteSpace($p)) {
                $isPrev = ($k -like '*prev*') -or ($p.ToLowerInvariant().EndsWith('.prev'))
                [void]$candidates.Add([pscustomobject]@{ Key = $k; Path = $p; FromSession = $true; IsPrev = $isPrev })
            }
        }
    }

    $localLogs = if (-not [string]::IsNullOrWhiteSpace($env:CMP_LOGS_ROOT)) {
        $env:CMP_LOGS_ROOT
    } elseif (-not [string]::IsNullOrWhiteSpace($env:LOCALAPPDATA)) {
        Join-Path $env:LOCALAPPDATA '40HXUnlock\logs'
    } else {
        Join-Path ([System.IO.Path]::GetTempPath()) '40HXUnlock\logs'
    }
    $pdRoot = if (-not [string]::IsNullOrWhiteSpace($env:ProgramData)) { $env:ProgramData } else { 'C:\ProgramData' }
    $pd40 = Join-Path $pdRoot '40HXUnlock'
    $pdLogs = if (-not [string]::IsNullOrWhiteSpace($env:CMP_LOGS_ROOT)) { $env:CMP_LOGS_ROOT } else { Join-Path $pd40 'logs' }

    foreach ($std in @(
        @{ Key = 'check_diagnose'; Path = (Join-Path $localLogs 'diagnose.txt'); IsPrev = $false },
        @{ Key = 'check_log'; Path = (Join-Path $localLogs '40HXCheck.log'); IsPrev = $false },
        @{ Key = 'installer_log'; Path = (Join-Path ([System.IO.Path]::GetTempPath()) '40HX_installer.log'); IsPrev = $false },
        @{ Key = 'aio_log'; Path = (Join-Path $pdLogs 'aio.log'); IsPrev = $false },
        @{ Key = 'runner_log'; Path = (Join-Path $pdLogs 'runner.log'); IsPrev = $false },
        @{ Key = 'gen2_status'; Path = (Join-Path $pd40 'gen2_status.txt'); IsPrev = $false },
        @{ Key = 'batch_status'; Path = (Join-Path $pd40 'cmp30hx_batch_status.txt'); IsPrev = $false }
    )) {
        [void]$candidates.Add([pscustomobject]@{ Key = $std.Key; Path = $std.Path; FromSession = $false; IsPrev = $std.IsPrev })
    }

    foreach ($cand in $candidates) {
        $rawPath = [string]$cand.Path
        $normKey = $rawPath.Trim().ToLowerInvariant()
        if ($seenPaths.ContainsKey($normKey)) { continue }
        $seenPaths[$normKey] = $true

        $srcName = [System.IO.Path]::GetFileName($rawPath)
        if ([string]::IsNullOrWhiteSpace($srcName)) { $srcName = [string]$cand.Key }
        if ($srcName.Length -gt 80) { $srcName = $srcName.Substring(0, 80) }

        if (-not (Test-Path -LiteralPath $rawPath -PathType Leaf)) {
            if ($cand.FromSession) {
                if ($missingSources.Count -lt 20) {
                    [void]$missingSources.Add([ordered]@{ source = $srcName; reason = 'missing'; detail = 'Tệp log của phiên không tồn tại trên đĩa.' })
                }
                [void]$manifestSources.Add([ordered]@{ source = $srcName; status = 'missing'; session_match = 'none'; zip_entry = $null; observed_utc = $null; reason = 'not found' })
            }
            continue
        }

        try {
            $fi = Get-Item -LiteralPath $rawPath -ErrorAction Stop
            $lastWriteUtc = $fi.LastWriteTimeUtc
            $fs = New-Object System.IO.FileStream($rawPath, [System.IO.FileMode]::Open, [System.IO.FileAccess]::Read, ([System.IO.FileShare]::ReadWrite -bor [System.IO.FileShare]::Delete))
            try {
                $sr = New-Object System.IO.StreamReader($fs, [System.Text.Encoding]::UTF8, $true)
                $content = $sr.ReadToEnd()
                $sr.Close()
            } finally {
                $fs.Dispose()
            }

            $sessMatch = 'historical'
            if (-not $cand.IsPrev -and $null -ne $sessStart -and $null -ne $sessEnd -and $lastWriteUtc -ge $sessStart -and $lastWriteUtc -le $sessEnd) {
                $sessMatch = 'verified'
            }

            $cleanContent = Remove-Pii -Text $content
            $entryName = $srcName
            if ($usedEntryNames.ContainsKey($entryName.ToLowerInvariant())) {
                $entryName = "$($cand.Key)_$srcName"
            }
            $usedEntryNames[$entryName.ToLowerInvariant()] = $true
            [void]$zipFiles.Add([pscustomobject]@{ EntryName = $entryName; Content = $cleanContent })

            if ($excerpts.Count -lt 12) {
                $errC = if ($FailureSession) { $FailureSession.ErrorCode } else { '' }
                $fStep = if ($FailureSession) { $FailureSession.FailedStep } else { '' }
                $ex = Format-TruncatedExcerpt -Text $cleanContent -ErrorCode $errC -FailedStep $fStep -MaxLen 4000
                [void]$excerpts.Add([ordered]@{
                    source        = $srcName
                    session_match = $sessMatch
                    truncated     = [bool]$ex.Truncated
                    content       = [string]$ex.Content
                })
            }
            [void]$manifestSources.Add([ordered]@{
                source        = $srcName
                status        = 'collected'
                session_match = $sessMatch
                zip_entry     = "logs/$entryName"
                observed_utc  = $lastWriteUtc.ToString('yyyy-MM-ddTHH:mm:ssZ')
                reason        = ''
            })
        } catch [System.UnauthorizedAccessException] {
            if ($missingSources.Count -lt 20) {
                [void]$missingSources.Add([ordered]@{ source = $srcName; reason = 'permission_denied'; detail = 'Không đủ quyền đọc tệp log.' })
            }
            [void]$manifestSources.Add([ordered]@{ source = $srcName; status = 'permission_denied'; session_match = 'none'; zip_entry = $null; observed_utc = $null; reason = 'permission_denied' })
        } catch [System.IO.IOException] {
            $reasonCode = if ($_.Exception.Message -match 'being used|sharing|lock') { 'locked' } else { 'unreadable' }
            if ($missingSources.Count -lt 20) {
                [void]$missingSources.Add([ordered]@{ source = $srcName; reason = $reasonCode; detail = 'Tệp đang bị tiến trình khác khóa hoặc không đọc được.' })
            }
            [void]$manifestSources.Add([ordered]@{ source = $srcName; status = $reasonCode; session_match = 'none'; zip_entry = $null; observed_utc = $null; reason = $reasonCode })
        } catch {
            if ($missingSources.Count -lt 20) {
                [void]$missingSources.Add([ordered]@{ source = $srcName; reason = 'unreadable'; detail = 'Lỗi đọc tệp log.' })
            }
            [void]$manifestSources.Add([ordered]@{ source = $srcName; status = 'unreadable'; session_match = 'none'; zip_entry = $null; observed_utc = $null; reason = 'unreadable' })
        }
    }

    # EFI 40hx_log.txt handling: only applicable to 40HX EFI flows; for 30HX only mark remnant if detected.
    $efiRoot = if (-not [string]::IsNullOrWhiteSpace($env:VGA_EFI_ROOT)) { $env:VGA_EFI_ROOT } else { $null }
    $efiLogFile = if ($efiRoot) { Join-Path $efiRoot '40hx_log.txt' } else { $null }
    $is30HX = ($TargetDeviceId -eq '2189') -or ($FailureSession -and $FailureSession.DeviceId -eq '2189')
    if ($is30HX) {
        if ($efiLogFile -and (Test-Path -LiteralPath $efiLogFile -PathType Leaf)) {
            if ($missingSources.Count -lt 20) {
                [void]$missingSources.Add([ordered]@{ source = '40hx_log.txt'; reason = 'remnant_detected'; detail = 'Phát hiện tệp 40hx_log.txt tàn dư từ 40HX EFI; không áp dụng cho luồng CMP 30HX.' })
            }
            [void]$manifestSources.Add([ordered]@{ source = '40hx_log.txt'; status = 'remnant_detected'; session_match = 'none'; zip_entry = $null; observed_utc = $null; reason = 'remnant_detected' })
        } else {
            if ($missingSources.Count -lt 20) {
                [void]$missingSources.Add([ordered]@{ source = '40hx_log.txt'; reason = 'not_applicable'; detail = 'CMP 30HX không sử dụng EFI 40HX.' })
            }
            [void]$manifestSources.Add([ordered]@{ source = '40hx_log.txt'; status = 'not_applicable'; session_match = 'none'; zip_entry = $null; observed_utc = $null; reason = 'not_applicable' })
        }
    } elseif ($efiLogFile -and (Test-Path -LiteralPath $efiLogFile -PathType Leaf)) {
        try {
            $efiTxt = Remove-Pii -Text ([System.IO.File]::ReadAllText($efiLogFile, [System.Text.Encoding]::UTF8))
            [void]$zipFiles.Add([pscustomobject]@{ EntryName = '40hx_log.txt'; Content = $efiTxt })
            if ($excerpts.Count -lt 12) {
                $exEfi = Format-TruncatedExcerpt -Text $efiTxt -ErrorCode '' -FailedStep '' -MaxLen 4000
                [void]$excerpts.Add([ordered]@{ source = '40hx_log.txt'; session_match = 'historical'; truncated = [bool]$exEfi.Truncated; content = [string]$exEfi.Content })
            }
            [void]$manifestSources.Add([ordered]@{ source = '40hx_log.txt'; status = 'collected'; session_match = 'historical'; zip_entry = 'logs/40hx_log.txt'; observed_utc = $null; reason = '' })
        } catch {
            if ($missingSources.Count -lt 20) {
                [void]$missingSources.Add([ordered]@{ source = '40hx_log.txt'; reason = 'unreadable'; detail = 'Không đọc được 40hx_log.txt.' })
            }
        }
    } else {
        if ($missingSources.Count -lt 20) {
            [void]$missingSources.Add([ordered]@{ source = '40hx_log.txt'; reason = 'permission_denied'; detail = 'Collector không tự gắn kết ESP (chạy không cần Admin).' })
        }
        [void]$manifestSources.Add([ordered]@{ source = '40hx_log.txt'; status = 'permission_denied'; session_match = 'none'; zip_entry = $null; observed_utc = $null; reason = 'no_esp_mount_in_collector' })
    }

    return [pscustomobject]@{
        Excerpts        = $excerpts.ToArray()
        MissingSources  = $missingSources.ToArray()
        ManifestSources = $manifestSources.ToArray()
        ZipFiles        = $zipFiles.ToArray()
        SessionId       = if ($FailureSession) { $FailureSession.SessionId } else { $null }
    }
}

function Invoke-FailureCollectorFlow {
    param(
        [string]$FailureSession = $env:VGA_FAILURE_SESSION,
        [string]$ActionChoice = $env:VGA_ERROR_ACTION,
        [string]$Lang = $env:VGA_LANG,
        [string]$JsonResultOut = $env:VGA_JSON_RESULT_OUT,
        [string]$ResendPending = $env:VGA_RESEND_PENDING,
        [switch]$PromptOnError,
        [string]$OutputDir = $null
    )
    $normLang = Normalize-CollectorLang -Lang $Lang
    $usePrompt = $PromptOnError -or ($env:VGA_PROMPT_ON_ERROR -eq '1')
    $outDir = if (-not [string]::IsNullOrWhiteSpace($OutputDir)) { $OutputDir } elseif (-not [string]::IsNullOrWhiteSpace($env:VGA_BAT_DIR)) { Join-Path $env:VGA_BAT_DIR 'vga-reports-out' } else { Join-Path (Get-Location).Path 'vga-reports-out' }
    $utf8NoBom = New-Object System.Text.UTF8Encoding($false)

    $endpoint = $script:DefaultEndpoint
    $allowLoopback = $false
    if ($env:VGA_ALLOW_LOOPBACK_HTTP -eq '1' -and -not [string]::IsNullOrWhiteSpace($env:VGA_ENDPOINT_OVERRIDE)) {
        $endpoint = $env:VGA_ENDPOINT_OVERRIDE
        $allowLoopback = $true
    }

    $writeJsonResult = {
        param($ResObj)
        if (-not [string]::IsNullOrWhiteSpace($JsonResultOut)) {
            [void][System.IO.Directory]::CreateDirectory([System.IO.Path]::GetDirectoryName([System.IO.Path]::GetFullPath($JsonResultOut)))
            [System.IO.File]::WriteAllText($JsonResultOut, ($ResObj | ConvertTo-Json -Depth 8), $utf8NoBom)
        }
        return $ResObj
    }

    if (-not [string]::IsNullOrWhiteSpace($ResendPending)) {
        if (-not (Test-Path -LiteralPath $ResendPending -PathType Leaf)) {
            return (& $writeJsonResult ([ordered]@{ action = 'resend'; status = 'rejected_local'; error = "Pending file not found: $ResendPending"; zip_ok = $false; saved_files = @() }))
        }
        $rawPend = [System.IO.File]::ReadAllText($ResendPending, $utf8NoBom)
        $sendRes = Send-Report -Report $rawPend -Endpoint $endpoint -AllowLoopbackHttp:$allowLoopback -ExistingPendingPath $ResendPending
        return (& $writeJsonResult ([ordered]@{
            action       = 'resend'
            status       = $sendRes.Status
            report_id    = $sendRes.ReportId
            issue_url    = $sendRes.IssueUrl
            pending_path = $sendRes.PendingPath
            zip_ok       = $false
            saved_files  = @($ResendPending)
            error        = $sendRes.Error
        }))
    }

    $sessObj = if (-not [string]::IsNullOrWhiteSpace($FailureSession)) { Read-FailureSession -SessionPath $FailureSession } else { $null }

    $act = if (-not [string]::IsNullOrWhiteSpace($ActionChoice)) { $ActionChoice.Trim().ToLowerInvariant() } else { '' }
    if ($usePrompt -and [string]::IsNullOrWhiteSpace($act)) {
        while ($true) {
            $stepTxt = if ($sessObj) { $sessObj.FailedStep } else { 'unknown' }
            $codeTxt = if ($sessObj) { $sessObj.ErrorCode } else { 'UNKNOWN' }
            if ($normLang -eq 'en') {
                Write-Host "Operation failed ($codeTxt at step '$stepTxt')."
                Write-Host "Destination: public GitHub Issue on ngthaihoc/CMP30HXmodtoGEN2 (VGA specs, failed step, error code, redacted log excerpts)."
                Write-Host '  [1] Send error report (1 report)  [2] Save locally only (Offline ZIP)  [3] Skip  [L] Language (vi/en/zh)'
                $pick = Read-Host 'Choice (1/2/3/L, default [3])'
            } elseif ($normLang -eq 'zh') {
                Write-Host "操作失败（步骤 '$stepTxt'，错误代码 $codeTxt）。"
                Write-Host "接收位置：公开 GitHub Issue（ngthaihoc/CMP30HXmodtoGEN2，含 VGA 参数、失败步骤、错误代码与脱敏日志片段）。"
                Write-Host '  [1] 发送错误报告（仅本次1份）  [2] 仅保存在本地（离线 ZIP）  [3] 跳过  [L] 语言 (vi/en/zh)'
                $pick = Read-Host '请选择 (1/2/3/L，默认 [3])'
            } else {
                Write-Host "Thao tác thất bại ($codeTxt tại bước '$stepTxt')."
                Write-Host "Nơi nhận: GitHub Issue công khai tại ngthaihoc/CMP30HXmodtoGEN2 (gồm thông số VGA, bước lỗi, mã lỗi và trích đoạn log đã lọc PII)."
                Write-Host '  [1] Gửi báo cáo lỗi (1 báo cáo)  [2] Chỉ lưu trên máy (ZIP offline)  [3] Bỏ qua  [L] Ngôn ngữ (vi/en/zh)'
                $pick = Read-Host 'Chọn (1/2/3/L, mặc định [3])'
            }
            if ($null -eq $pick -or [string]::IsNullOrWhiteSpace($pick)) { $act = 'skip'; break }
            $pt = $pick.Trim().ToLowerInvariant()
            if ($pt -eq 'l') {
                $normLang = if ($normLang -eq 'vi') { 'en' } elseif ($normLang -eq 'en') { 'zh' } else { 'vi' }
                continue
            }
            if ($pt -eq '1') { $act = 'send'; break }
            if ($pt -eq '2') { $act = 'save'; break }
            $act = 'skip'; break
        }
    }
    if ($act -notin @('send', 'save')) {
        return (& $writeJsonResult ([ordered]@{ action = 'skip'; status = 'skipped'; zip_ok = $false; saved_files = @() }))
    }

    $collectionStartedUtc = (Get-Date).ToUniversalTime().ToString('yyyy-MM-ddTHH:mm:ssZ')
    $inventory = @(Get-VgaInventory)
    $targetBdf = $null
    if (-not [string]::IsNullOrWhiteSpace($env:VGA_TARGET_BDF) -and $env:VGA_TARGET_BDF -ne 'auto') {
        $targetBdf = $env:VGA_TARGET_BDF.Trim()
    } else {
        $autoGpu = Select-TargetGpu -Inventory $inventory
        if ($autoGpu -and $autoGpu.bdf -and $autoGpu.bdf.status -eq 'ok') {
            $targetBdf = [string]$autoGpu.bdf.value
        }
    }
    $resolvedGpu = Select-TargetGpu -Inventory $inventory -TargetBdf $targetBdf
    if ($resolvedGpu -and $resolvedGpu.bdf -and $resolvedGpu.bdf.status -eq 'ok') {
        $targetBdf = Normalize-Bdf -BusId ([string]$resolvedGpu.bdf.value)
    } else {
        $targetBdf = Normalize-Bdf -BusId $targetBdf
    }
    $nvidia = Get-NvidiaInfo -Inventory $inventory -TargetBdf $targetBdf
    $targetDid = if ($resolvedGpu -and $resolvedGpu.device_id -and $resolvedGpu.device_id.status -eq 'ok') { [string]$resolvedGpu.device_id.value } else { '' }
    $topoObj = if ($resolvedGpu -and (Get-ObjProp $resolvedGpu 'instance_id')) { Get-PcieTopologyInfo -TargetGpu $resolvedGpu } else { $null }
    $stabStartUtc = [DateTime]::Parse($collectionStartedUtc).ToUniversalTime()
    $stabObj = Get-StabilityEvents -WindowStartedUtc $stabStartUtc -WindowFinishedUtc ([DateTime]::UtcNow) -TargetBdf $targetBdf

    $diagBundle = Collect-DiagnosticSources -FailureSession $sessObj -TargetDeviceId $targetDid
    $errorReportBlock = $null
    if ($sessObj) {
        $errorReportBlock = [ordered]@{
            session_id      = $sessObj.SessionId
            tool_name       = $sessObj.ToolName
            tool_version    = $sessObj.ToolVersion
            mode            = $sessObj.RunMode
            lang            = $normLang
            occurred_utc    = $sessObj.OccurredUtc
            failed_step     = $sessObj.FailedStep
            status_code     = $sessObj.StatusCode
            error_code      = $sessObj.ErrorCode
            exit_code       = $sessObj.ExitCode
            raw_error       = $sessObj.RawError
            excerpts        = @($diagBundle.Excerpts)
            missing_sources = @($diagBundle.MissingSources)
        }
    }

    $ctx = [pscustomobject]@{ mod_state = 'unknown'; mod_type = 'unknown'; riser = 'unknown'; slot = 'unknown'; stage = 'troubleshooting'; notes = '' }
    $report = New-Report -Inventory $inventory -Nvidia $nvidia -Context $ctx -ExperimentDir $outDir -TargetBdf $targetBdf -CollectionStartedUtc $collectionStartedUtc -Topology $topoObj -Stability $stabObj -ErrorReport $errorReportBlock

    if ($act -eq 'save') {
        $saved = Save-LocalReport -Report $report -Dir $outDir -DiagnosticBundle $diagBundle -Lang $normLang
        $stOut = if ($saved.ZipOk) { 'saved' } else { 'zip_failed' }
        return (& $writeJsonResult ([ordered]@{
            action        = 'save'
            status        = $stOut
            report_id     = $saved.ReportId
            zip_path      = $saved.ZipPath
            zip_ok        = [bool]$saved.ZipOk
            zip_error     = $saved.ZipError
            json_path     = $saved.JsonPath
            summary_path  = $saved.SummaryPath
            manifest_path = $saved.ManifestPath
            saved_files   = @($saved.SavedFiles)
            error         = $saved.ZipError
        }))
    }

    $sendRes = Send-Report -Report $report -Endpoint $endpoint -AllowLoopbackHttp:$allowLoopback -ReportDir $outDir -DiagnosticBundle $diagBundle -Lang $normLang
    $savedLocal = $sendRes.SavedLocal
    $zipOkVal = if ($savedLocal) { [bool]$savedLocal.ZipOk } else { $false }
    return (& $writeJsonResult ([ordered]@{
        action        = 'send'
        status        = $sendRes.Status
        report_id     = if ($sendRes.ReportId) { $sendRes.ReportId } else { $report.report_id }
        issue_url     = $sendRes.IssueUrl
        zip_path      = if ($savedLocal) { $savedLocal.ZipPath } else { $null }
        zip_ok        = $zipOkVal
        zip_error     = if ($savedLocal) { $savedLocal.ZipError } else { $null }
        json_path     = if ($savedLocal) { $savedLocal.JsonPath } else { $null }
        summary_path  = if ($savedLocal) { $savedLocal.SummaryPath } else { $null }
        manifest_path = if ($savedLocal) { $savedLocal.ManifestPath } else { $null }
        pending_path  = $sendRes.PendingPath
        saved_files   = if ($savedLocal) { @($savedLocal.SavedFiles) } else { @() }
        error         = $sendRes.Error
    }))
}

if ($env:VGA_COLLECTOR_LIB_ONLY -ne '1') {
    if (-not [string]::IsNullOrWhiteSpace($env:VGA_FAILURE_SESSION) -or -not [string]::IsNullOrWhiteSpace($env:VGA_ERROR_ACTION) -or -not [string]::IsNullOrWhiteSpace($env:VGA_RESEND_PENDING) -or ($env:VGA_PROMPT_ON_ERROR -eq '1')) {
        [void](Invoke-FailureCollectorFlow)
    } else {
        Start-CollectorInteractive
    }
}
