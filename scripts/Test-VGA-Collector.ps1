$ErrorActionPreference = 'Stop'

$repoRoot = Split-Path -Path $PSScriptRoot -Parent
$batPath = Join-Path -Path $repoRoot -ChildPath 'Collect_VGA_Report.bat'
$reportCjsPath = Join-Path -Path $repoRoot -ChildPath 'scripts\vga-report\report.cjs'

$script:Passed = 0
$script:Failed = 0

$loaded = $false
try {
    if (-not (Test-Path -LiteralPath $batPath)) {
        throw "Missing collector batch file: $batPath"
    }
    $raw = [System.IO.File]::ReadAllText($batPath, [System.Text.Encoding]::UTF8)
    $marker = '# === BEGIN_POWERSHELL ==='
    $idx = $raw.LastIndexOf($marker)
    if ($idx -lt 0) {
        throw "Missing '$marker' marker in $batPath"
    }
    $env:VGA_COLLECTOR_LIB_ONLY = '1'
    $code = $raw.Substring($idx + $marker.Length)
    . ([ScriptBlock]::Create($code))
    $loaded = $true
} catch {
    Write-Host "RED load failure: $($_.Exception.Message)"
}

if (-not $loaded) {
    Write-Host "Cannot run collector tests until Collect_VGA_Report.bat implements the PowerShell library."
    exit 1
}

function Assert-True {
    param([bool]$Condition, [string]$Message)
    if (-not $Condition) {
        throw "Assertion failed: $Message"
    }
}

function Assert-Equal {
    param($Actual, $Expected, [string]$Message)
    if ($Actual -ne $Expected) {
        throw "Assertion failed ($Message): expected '$Expected', got '$Actual'"
    }
}

function Invoke-TestCase {
    param([string]$Name, [scriptblock]$Body)
    try {
        & $Body
        $script:Passed += 1
        Write-Host "PASS $Name"
    } catch {
        $script:Failed += 1
        Write-Host "FAIL $Name : $($_.Exception.Message)"
    }
}

function New-VersionTestReports {
    param($Field)
    return @(
        [ordered]@{ gpus = @([ordered]@{ driver_version = $Field }) },
        [ordered]@{ gpus = @([ordered]@{}, [ordered]@{ driver_version = $Field }) },
        [ordered]@{ nvidia = [ordered]@{ fields = [ordered]@{ driver_version = $Field; vbios_version = $Field } } },
        [ordered]@{ gpus = @([ordered]@{ nvidia = [ordered]@{ fields = [ordered]@{ driver_version = $Field; vbios_version = $Field } } }) },
        [ordered]@{ platform = [ordered]@{ os_version = $Field } }
    )
}

$script:VersionPiiVectors = New-Object 'System.Collections.Generic.List[object]'
function Assert-VersionPiiCase {
    param($Report, [bool]$Preserve)
    $before = ConvertTo-Json -InputObject $Report -Depth 12 -Compress
    foreach ($node in @([System.Management.Automation.PSSerializer]::Deserialize([System.Management.Automation.PSSerializer]::Serialize($Report, 12)), ($before | ConvertFrom-Json))) {
        [void](Redact-ReportObject -InputObject $node)
        $after = ConvertTo-Json -InputObject $node -Depth 12 -Compress
        if ($Preserve) {
            Assert-True (-not $after.Contains('[IPV4]')) 'Giữ nguyên phiên bản ở đúng vị trí'
        } else {
            Assert-True ($after.Contains('[IPV4]')) 'IPv4 ngoài ngoại lệ phải được che'
        }
        [void]$script:VersionPiiVectors.Add(@{ before = ($before | ConvertFrom-Json); after = $node; ipv4 = -not $Preserve })
    }
}

Invoke-TestCase 'pii_giu_phien_ban_thuan_trong_dictionary_pscustomobject_va_metric' {
    foreach ($value in @('1.2', '1.2.3', '10.0.31.1', '31.0.15.173', '90.06.18.80.06', '1.2.3.4.5')) {
        foreach ($field in @($value, @{ value = $value; source = 'test'; unit = $null; status = 'ok' })) {
            foreach ($report in @(New-VersionTestReports -Field $field)) {
                Assert-VersionPiiCase -Report $report -Preserve $true
            }
        }
    }
}

Invoke-TestCase 'pii_khong_mien_chuoi_lan_newline_unicode_va_sau_cum_so' {
    foreach ($value in @(
        ' 10.0.31.1', '10.0.31.1 ', "10.0.31.1`n", "10.0.31.1`r", "10.0.31.1`r`n",
        ("10.0.31.1" + [char]0x2028), ("10.0.31.1" + [char]0x2029), "10.0.31.1`0",
        'ip=10.0.31.1', '10.0.31.1 lỗi', '10.0.31.1.2.3', ('10.0.31.1.' + [char]0x0661)
    )) {
        $expected = Remove-Pii -Text $value
        foreach ($field in @($value, @{ value = $value; source = 'test'; unit = $null; status = 'ok' })) {
            foreach ($report in @(New-VersionTestReports -Field $field)) {
                $before = ConvertTo-Json -InputObject $report -Depth 12 -Compress
                [void](Redact-ReportObject -InputObject $report)
                Assert-Equal (ConvertTo-Json -InputObject $report -Depth 12 -Compress) ($before.Replace(($value | ConvertTo-Json -Compress), ($expected | ConvertTo-Json -Compress))) 'Chuỗi không thuần giữ cách lọc mặc định'
            }
        }
    }
}

Invoke-TestCase 'pii_khong_mien_mang_object_tuy_y_metadata_va_duong_dan_gia' {
    $ip = '10.0.31.1'
    foreach ($key in @('driver_version', 'os_version', 'vbios_version')) {
        foreach ($report in @(
            @{ $key = $ip }, @{ arbitrary = @{ $key = $ip } }, @{ context = @{ $key = $ip } },
            @{ notes = @{ $key = @{ value = $ip } } }, @{ log = @{ $key = $ip } },
            @{ error_report = @{ $key = @{ value = $ip }; raw_error = $ip } },
            @{ gpus = @(@{ arbitrary = @{ $key = $ip } }) },
            @{ nvidia = @{ extended = @{ $key = @{ value = $ip } } } }
        )) {
            Assert-VersionPiiCase -Report $report -Preserve $false
        }
    }
    $fields = New-Object 'System.Collections.Generic.List[object]'
    [void]$fields.Add(@($ip))
    [void]$fields.Add(@(@{ value = $ip }))
    [void]$fields.Add(@{ value = @($ip) })
    [void]$fields.Add(@{ value = @{ value = $ip } })
    [void]$fields.Add(@{ value = '1.2'; source = $ip; unit = $null; status = 'ok' })
    [void]$fields.Add(@{ value = '1.2'; source = 'test'; unit = $ip; status = 'ok' })
    foreach ($field in $fields) {
        foreach ($report in @(New-VersionTestReports -Field $field)) {
            Assert-VersionPiiCase -Report $report -Preserve $false
        }
    }
    foreach ($report in @(
        @{ context = @{ notes = $ip } }, @{ error_report = @{ excerpts = @(@{ content = $ip }) } },
        @{ 'gpus[0]' = @{ driver_version = $ip } }, @{ 'nvidia.fields' = @{ driver_version = $ip } },
        @{ nvidia = @{ fields = @{ 'driver_version.value' = $ip } } },
        @{ platform = @{ "os_version`n" = $ip } }, @{ gpus = @(@{ DRIVER_VERSION = $ip }) },
        @{ gpus = @(@{ 'driver.version' = $ip }) }, @{ nvidia = @{ fields = @{ 'vbios.version' = $ip } } },
        @{ platform = @{ 'os.version' = $ip } }
    )) {
        Assert-VersionPiiCase -Report $report -Preserve $false
    }
}

Invoke-TestCase 'pii_khong_noi_quy_tac_khac_va_metric_nvidia_khong_loc_som_phien_ban' {
    foreach ($value in @('C:\Users\Test\a.txt', '00:1A:2B:3C:4D:5E', 'serial=ABCD1234', 'GPU-12345678-1234-1234-1234-123456789abc', '2001:db8::1')) {
        $expected = Remove-Pii -Text $value
        foreach ($report in @(New-VersionTestReports -Field @{ value = $value; source = 'test'; unit = $null; status = 'ok' })) {
            [void](Redact-ReportObject -InputObject $report)
            $json = ConvertTo-Json -InputObject $report -Depth 12 -Compress
            Assert-True ($json.Contains(($expected | ConvertTo-Json -Compress))) 'Giữ các bộ lọc PII còn lại'
        }
    }
    Assert-Equal (New-ReportField -Value '10.0.31.1' -Source 'test').value '[IPV4]' 'Metric tùy ý không được miễn IPv4'
    foreach ($key in @('driver_version', 'vbios_version')) {
        Assert-Equal (Convert-NvidiaCellToField -FieldName $key -RawValue '10.0.31.1').value '10.0.31.1' 'Parser nvidia không làm mất phiên bản trước walker'
    }
    Assert-Equal (Convert-NvidiaCellToField -FieldName 'name' -RawValue '10.0.31.1').value '[IPV4]' 'Tên GPU vẫn lọc IPv4'
    foreach ($value in @(' 10.0.31.1', '10.0.31.1 ', "10.0.31.1`n", ('10.0.31.1.' + [char]0x0661))) {
        Assert-Equal (Convert-NvidiaCellToField -FieldName 'driver_version' -RawValue $value).value (Remove-Pii -Text $value.Trim()) 'Parser không biến chuỗi sai thành ngoại lệ sau Trim'
    }
}

Invoke-TestCase 'inventory_giu_phien_ban_driver_bon_cum_tu_cim_va_pnp' {
    $script:VersionCim = $true
    function Get-RawCimDisplayDevices {
        if ($script:VersionCim) {
            return @([pscustomobject]@{ Name = 'NVIDIA CMP 30HX'; PNPDeviceID = 'PCI\VEN_10DE&DEV_2189&SUBSYS_000010DE&REV_A1\4&2222&0&0009'; DriverVersion = '31.0.15.173'; Status = 'OK'; ConfigManagerErrorCode = 0 })
        }
        return @()
    }
    function Get-RawPnpDisplayDevices {
        return @([pscustomobject]@{ InstanceId = 'PCI\VEN_10DE&DEV_2189&SUBSYS_000010DE&REV_A1\4&2222&0&0009'; FriendlyName = 'NVIDIA CMP 30HX'; Status = 'OK' })
    }
    function Get-RawPnpDeviceProperties {
        param([string]$InstanceId)
        return @(
            [pscustomobject]@{ KeyName = 'DEVPKEY_Device_BusNumber'; Data = 7 },
            [pscustomobject]@{ KeyName = 'DEVPKEY_Device_Address'; Data = 0 },
            [pscustomobject]@{ KeyName = 'DEVPKEY_Device_DriverVersion'; Data = '31.0.15.173' }
        )
    }
    foreach ($useCim in @($true, $false)) {
        $script:VersionCim = $useCim
        $inventory = @(Get-VgaInventory)
        Assert-Equal $inventory.Count 1 'Mock chỉ có một GPU'
        Assert-Equal $inventory[0].driver_version.value '31.0.15.173' 'Inventory không che nhầm phiên bản từ CIM/PnP'
    }
}

Invoke-TestCase 'pii_collector_va_node_dong_nhat_ngoai_le_phien_ban' {
    $tmp = Join-Path ([IO.Path]::GetTempPath()) ('vga-version-pii-' + [guid]::NewGuid() + '.json')
    try {
        $json = ConvertTo-Json -InputObject $script:VersionPiiVectors.ToArray() -Depth 16
        [IO.File]::WriteAllText($tmp, $json, (New-Object Text.UTF8Encoding($false)))
        $out = & node -e "const fs=require('fs'),assert=require('assert/strict'),r=require(process.argv[1]); for(const v of JSON.parse(fs.readFileSync(process.argv[2],'utf8'))){assert.equal(r.findPii(v.before).includes('ipv4'),v.ipv4,JSON.stringify(v.before));if(!v.ipv4)assert.deepEqual(v.after,v.before);assert.deepEqual(r.findPii(v.after),[],JSON.stringify(v.after));}" $reportCjsPath $tmp
        Assert-Equal $LASTEXITCODE 0 "Collector và Node phải đồng nhất: $out"
    } finally {
        Remove-Item -LiteralPath $tmp -Force -ErrorAction SilentlyContinue
    }
}

$expectedNvidia18 = @(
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

# =========================================================================
# Task 4 Tests (12 cases)
# =========================================================================

Invoke-TestCase 'inventory_two_gpus_noncontiguous_bdf' {
    function Get-RawCimDisplayDevices {
        return @(
            [pscustomobject]@{ Name = 'AMD Radeon Graphics'; PNPDeviceID = 'PCI\VEN_1002&DEV_1638&SUBSYS_88091043&REV_C9\4&1111&0&0041'; DriverVersion = '31.0.21921.1000'; Status = 'OK'; ConfigManagerErrorCode = 0 },
            [pscustomobject]@{ Name = 'NVIDIA CMP 30HX'; PNPDeviceID = 'PCI\VEN_10DE&DEV_2189&SUBSYS_000010DE&REV_A1\4&2222&0&0009'; DriverVersion = '32.0.15.6094'; Status = 'OK'; ConfigManagerErrorCode = 0 }
        )
    }
    function Get-RawPnpDisplayDevices {
        return @(
            [pscustomobject]@{ InstanceId = 'PCI\VEN_10DE&DEV_2189&SUBSYS_000010DE&REV_A1\4&2222&0&0009'; FriendlyName = 'NVIDIA CMP 30HX'; Status = 'OK' },
            [pscustomobject]@{ InstanceId = 'PCI\VEN_1002&DEV_1638&SUBSYS_88091043&REV_C9\4&1111&0&0041'; FriendlyName = 'AMD Radeon Graphics'; Status = 'OK' }
        )
    }
    function Get-RawPnpDeviceProperties {
        param([string]$InstanceId)
        if ($InstanceId -like '*VEN_10DE*') {
            return @(
                [pscustomobject]@{ KeyName = 'DEVPKEY_Device_BusNumber'; Data = 7 },
                [pscustomobject]@{ KeyName = 'DEVPKEY_Device_Address'; Data = 0 },
                [pscustomobject]@{ KeyName = 'DEVPKEY_PciDevice_MaxLinkSpeed'; Data = 2 },
                [pscustomobject]@{ KeyName = 'DEVPKEY_PciDevice_CurrentLinkSpeed'; Data = 2 },
                [pscustomobject]@{ KeyName = 'DEVPKEY_PciDevice_MaxLinkWidth'; Data = 16 },
                [pscustomobject]@{ KeyName = 'DEVPKEY_PciDevice_CurrentLinkWidth'; Data = 16 },
                [pscustomobject]@{ KeyName = 'DEVPKEY_Device_DriverVersion'; Data = '32.0.15.6094' }
            )
        }
        return @(
            [pscustomobject]@{ KeyName = 'DEVPKEY_Device_BusNumber'; Data = 0 },
            [pscustomobject]@{ KeyName = 'DEVPKEY_Device_Address'; Data = 131072 },
            [pscustomobject]@{ KeyName = 'DEVPKEY_Device_DriverVersion'; Data = '31.0.21921.1000' }
        )
    }

    $inv = @(Get-VgaInventory)
    Assert-Equal $inv.Count 2 'expected 2 GPUs'
    $nv = $inv | Where-Object { $_.vendor_id.value -eq '10DE' } | Select-Object -First 1
    Assert-Equal $nv.bdf.value '0000:07:00.0' 'non-contiguous BDF for NVIDIA'
    Assert-Equal $nv.driver_version.value '32.0.15.6094' 'driver matched by InstanceId not index'
    Assert-Equal $nv.pcie.max_gen.value 2 'pcie max_gen'
}

Invoke-TestCase 'inventory_pnp_present_driver_missing_is_unsupported' {
    function Get-RawCimDisplayDevices { return @() }
    function Get-RawPnpDisplayDevices {
        return @(
            [pscustomobject]@{ InstanceId = 'PCI\VEN_10DE&DEV_2189&SUBSYS_000010DE&REV_A1\4&2222&0&0009'; FriendlyName = 'Microsoft Basic Display Adapter'; Status = 'Error' }
        )
    }
    function Get-RawPnpDeviceProperties {
        param([string]$InstanceId)
        return @(
            [pscustomobject]@{ KeyName = 'DEVPKEY_Device_BusNumber'; Data = 1 },
            [pscustomobject]@{ KeyName = 'DEVPKEY_Device_Address'; Data = 0 }
        )
    }

    $inv = @(Get-VgaInventory)
    Assert-Equal $inv.Count 1 'expected 1 GPU'
    Assert-Equal $inv[0].driver_version.status 'unsupported' 'missing driver marked unsupported'
    Assert-True ($null -eq $inv[0].driver_version.value) 'missing driver value must be null'
}

Invoke-TestCase 'no_nvidia_gpu_marks_nvidia_fields_skipped' {
    $inv = @(
        [pscustomobject]@{
            bdf = [pscustomobject]@{ value = '0000:00:02.0'; source = 'pnp'; unit = $null; status = 'ok' }
            vendor_id = [pscustomobject]@{ value = '8086'; source = 'pnp'; unit = $null; status = 'ok' }
            device_id = [pscustomobject]@{ value = '9A49'; source = 'pnp'; unit = $null; status = 'ok' }
            subsystem_id = [pscustomobject]@{ value = '10438670'; source = 'pnp'; unit = $null; status = 'ok' }
            revision = [pscustomobject]@{ value = '01'; source = 'pnp'; unit = $null; status = 'ok' }
            name = [pscustomobject]@{ value = 'Intel UHD Graphics'; source = 'cim'; unit = $null; status = 'ok' }
            pnp_status = [pscustomobject]@{ value = 'OK'; source = 'pnp'; unit = $null; status = 'ok' }
            driver_version = [pscustomobject]@{ value = '31.0.101.4502'; source = 'cim'; unit = $null; status = 'ok' }
        }
    )
    $nv = Get-NvidiaInfo -Inventory $inv
    Assert-Equal $nv.complete $false 'complete false when no NVIDIA'
    Assert-Equal $nv.missing.Count 18 'all 18 fields listed missing'
    Assert-Equal $nv.fields['name'].status 'skipped' 'name skipped'
    Assert-True ($null -eq $nv.fields['memory.total'].value) 'memory.total null'
}

Invoke-TestCase 'nvidia_all_18_fields_ok_sets_complete_true' {
    function Find-NvidiaSmiExecutable { return 'mock-nvidia-smi.exe' }
    function Invoke-NvidiaSmiRaw {
        param([string[]]$Arguments)
        if ($Arguments -contains '--help-query-gpu') {
            return [pscustomobject]@{ ExitCode = 0; Output = ($expectedNvidia18 -join "`n") }
        }
        return [pscustomobject]@{
            ExitCode = 0
            Output = 'NVIDIA CMP 30HX, 560.94, 90.16.46.00.01, 00000000:07:00.0, 0x218910DE, 0x000010DE, 6144, 7.5, 2, 2, 16, 16, 42.0, 25.5, 300, 405, 1785, P8'
        }
    }

    $inv = @([pscustomobject]@{
        bdf = [pscustomobject]@{ value = '0000:07:00.0'; source = 'pnp'; unit = $null; status = 'ok' }
        vendor_id = [pscustomobject]@{ value = '10DE'; source = 'pnp'; unit = $null; status = 'ok' }
        device_id = [pscustomobject]@{ value = '2189'; source = 'pnp'; unit = $null; status = 'ok' }
        subsystem_id = [pscustomobject]@{ value = '000010DE'; source = 'pnp'; unit = $null; status = 'ok' }
        revision = [pscustomobject]@{ value = 'A1'; source = 'pnp'; unit = $null; status = 'ok' }
        name = [pscustomobject]@{ value = 'NVIDIA CMP 30HX'; source = 'cim'; unit = $null; status = 'ok' }
        pnp_status = [pscustomobject]@{ value = 'OK'; source = 'pnp'; unit = $null; status = 'ok' }
        driver_version = [pscustomobject]@{ value = '32.0.15.6094'; source = 'cim'; unit = $null; status = 'ok' }
    })

    $nv = Get-NvidiaInfo -Inventory $inv
    Assert-Equal $nv.complete $true 'complete must be true for 18/18'
    Assert-Equal $nv.missing.Count 0 'missing must be empty'
    Assert-Equal $nv.fields['memory.total'].value 6144 'memory.total parsed'
    Assert-Equal $nv.fields['pci.bus_id'].value '0000:07:00.0' 'normalized bus_id'
}

Invoke-TestCase 'nvidia_missing_field_sets_complete_false_and_lists_it' {
    function Find-NvidiaSmiExecutable { return 'mock-nvidia-smi.exe' }
    function Invoke-NvidiaSmiRaw {
        param([string[]]$Arguments)
        if ($Arguments -contains '--help-query-gpu') {
            return [pscustomobject]@{ ExitCode = 0; Output = ($expectedNvidia18 -join "`n") }
        }
        return [pscustomobject]@{
            ExitCode = 0
            Output = 'NVIDIA CMP 30HX, 560.94, 90.16.46.00.01, 00000000:07:00.0, 0x218910DE, 0x000010DE, 6144, [N/A], 2, 2, 16, 16, 42.0, 25.5, 300, 405, 1785, P8'
        }
    }

    $inv = @([pscustomobject]@{
        bdf = [pscustomobject]@{ value = '0000:07:00.0'; source = 'pnp'; unit = $null; status = 'ok' }
        vendor_id = [pscustomobject]@{ value = '10DE'; source = 'pnp'; unit = $null; status = 'ok' }
        device_id = [pscustomobject]@{ value = '2189'; source = 'pnp'; unit = $null; status = 'ok' }
        subsystem_id = [pscustomobject]@{ value = '000010DE'; source = 'pnp'; unit = $null; status = 'ok' }
        revision = [pscustomobject]@{ value = 'A1'; source = 'pnp'; unit = $null; status = 'ok' }
        name = [pscustomobject]@{ value = 'NVIDIA CMP 30HX'; source = 'cim'; unit = $null; status = 'ok' }
        pnp_status = [pscustomobject]@{ value = 'OK'; source = 'pnp'; unit = $null; status = 'ok' }
        driver_version = [pscustomobject]@{ value = '32.0.15.6094'; source = 'cim'; unit = $null; status = 'ok' }
    })

    $nv = Get-NvidiaInfo -Inventory $inv
    Assert-Equal $nv.complete $false 'complete false when compute_cap is N/A'
    Assert-True ($nv.missing -contains 'compute_cap') 'compute_cap in missing'
}

Invoke-TestCase 'nvidia_na_and_not_supported_map_to_unsupported_not_zero' {
    function Find-NvidiaSmiExecutable { return 'mock-nvidia-smi.exe' }
    function Invoke-NvidiaSmiRaw {
        param([string[]]$Arguments)
        if ($Arguments -contains '--help-query-gpu') {
            return [pscustomobject]@{ ExitCode = 0; Output = ($expectedNvidia18 -join "`n") }
        }
        return [pscustomobject]@{
            ExitCode = 0
            Output = 'NVIDIA CMP 30HX, 560.94, 90.16.46.00.01, 00000000:07:00.0, 0x218910DE, 0x000010DE, 6144, [N/A], 2, 2, 16, 16, [Not Supported], [N/A], 300, 405, 1785, P8'
        }
    }

    $inv = @([pscustomobject]@{
        bdf = [pscustomobject]@{ value = '0000:07:00.0'; source = 'pnp'; unit = $null; status = 'ok' }
        vendor_id = [pscustomobject]@{ value = '10DE'; source = 'pnp'; unit = $null; status = 'ok' }
        device_id = [pscustomobject]@{ value = '2189'; source = 'pnp'; unit = $null; status = 'ok' }
        subsystem_id = [pscustomobject]@{ value = '000010DE'; source = 'pnp'; unit = $null; status = 'ok' }
        revision = [pscustomobject]@{ value = 'A1'; source = 'pnp'; unit = $null; status = 'ok' }
        name = [pscustomobject]@{ value = 'NVIDIA CMP 30HX'; source = 'cim'; unit = $null; status = 'ok' }
        pnp_status = [pscustomobject]@{ value = 'OK'; source = 'pnp'; unit = $null; status = 'ok' }
        driver_version = [pscustomobject]@{ value = '32.0.15.6094'; source = 'cim'; unit = $null; status = 'ok' }
    })

    $nv = Get-NvidiaInfo -Inventory $inv
    Assert-Equal $nv.fields['temperature.gpu'].status 'unsupported' 'Not Supported -> unsupported'
    Assert-True ($null -eq $nv.fields['temperature.gpu'].value) 'temperature.gpu null not 0'
    Assert-Equal $nv.fields['power.draw'].status 'unsupported' '[N/A] -> unsupported'
    Assert-True ($null -eq $nv.fields['power.draw'].value) 'power.draw null not 0'
}

Invoke-TestCase 'nvidia_one_unknown_field_does_not_lose_other_fields' {
    function Find-NvidiaSmiExecutable { return 'mock-nvidia-smi.exe' }
    function Invoke-NvidiaSmiRaw {
        param([string[]]$Arguments)
        if ($Arguments -contains '--help-query-gpu') {
            # Old driver without compute_cap
            $subset = $expectedNvidia18 | Where-Object { $_ -ne 'compute_cap' }
            return [pscustomobject]@{ ExitCode = 0; Output = ($subset -join "`n") }
        }
        $q = ($Arguments | Where-Object { $_ -like '--query-gpu=*' }) -replace '^--query-gpu=', ''
        if ($q -match 'compute_cap') {
            return [pscustomobject]@{ ExitCode = 2; Output = 'Field "compute_cap" is not a valid field to query.' }
        }
        return [pscustomobject]@{
            ExitCode = 0
            Output = 'NVIDIA CMP 30HX, 470.57, 90.16.46.00.01, 00000000:07:00.0, 0x218910DE, 0x000010DE, 6144, 2, 2, 16, 16, 40.0, 22.0, 300, 405, 1785, P8'
        }
    }

    $inv = @([pscustomobject]@{
        bdf = [pscustomobject]@{ value = '0000:07:00.0'; source = 'pnp'; unit = $null; status = 'ok' }
        vendor_id = [pscustomobject]@{ value = '10DE'; source = 'pnp'; unit = $null; status = 'ok' }
        device_id = [pscustomobject]@{ value = '2189'; source = 'pnp'; unit = $null; status = 'ok' }
        subsystem_id = [pscustomobject]@{ value = '000010DE'; source = 'pnp'; unit = $null; status = 'ok' }
        revision = [pscustomobject]@{ value = 'A1'; source = 'pnp'; unit = $null; status = 'ok' }
        name = [pscustomobject]@{ value = 'NVIDIA CMP 30HX'; source = 'cim'; unit = $null; status = 'ok' }
        pnp_status = [pscustomobject]@{ value = 'OK'; source = 'pnp'; unit = $null; status = 'ok' }
        driver_version = [pscustomobject]@{ value = '30.0.14.7057'; source = 'cim'; unit = $null; status = 'ok' }
    })

    $nv = Get-NvidiaInfo -Inventory $inv
    Assert-Equal $nv.complete $false 'missing compute_cap -> complete false'
    Assert-True ($nv.missing -contains 'compute_cap') 'compute_cap listed in missing'
    Assert-Equal $nv.fields['compute_cap'].status 'unsupported' 'compute_cap unsupported'
    Assert-Equal $nv.fields['name'].value 'NVIDIA CMP 30HX' 'remaining 17 fields preserved'
    Assert-Equal $nv.fields['clocks.max.sm'].value 1785 'clocks.max.sm preserved'
}

Invoke-TestCase 'nvidia_matches_two_gpus_by_bus_id_not_index' {
    function Find-NvidiaSmiExecutable { return 'mock-nvidia-smi.exe' }
    function Invoke-NvidiaSmiRaw {
        param([string[]]$Arguments)
        if ($Arguments -contains '--help-query-gpu') {
            return [pscustomobject]@{ ExitCode = 0; Output = ($expectedNvidia18 -join "`n") }
        }
        # Reversed order relative to inventory!
        $row1 = 'NVIDIA CMP 30HX, 560.94, 90.16.46.00.01, 00000000:08:00.0, 0x218910DE, 0x000010DE, 6144, 7.5, 2, 2, 16, 16, 44.0, 26.0, 300, 405, 1785, P8'
        $row2 = 'NVIDIA GeForce RTX 2070, 560.94, 90.06.18.80.06, 00000000:01:00.0, 0x1F0710DE, 0x86701043, 8192, 7.5, 3, 3, 16, 16, 35.0, 40.0, 300, 405, 2175, P8'
        return [pscustomobject]@{ ExitCode = 0; Output = "$row1`n$row2" }
    }

    $inv = @(
        [pscustomobject]@{
            bdf = [pscustomobject]@{ value = '0000:01:00.0'; source = 'pnp'; unit = $null; status = 'ok' }
            vendor_id = [pscustomobject]@{ value = '10DE'; source = 'pnp'; unit = $null; status = 'ok' }
            device_id = [pscustomobject]@{ value = '1F07'; source = 'pnp'; unit = $null; status = 'ok' }
            subsystem_id = [pscustomobject]@{ value = '86701043'; source = 'pnp'; unit = $null; status = 'ok' }
            revision = [pscustomobject]@{ value = 'A1'; source = 'pnp'; unit = $null; status = 'ok' }
            name = [pscustomobject]@{ value = 'NVIDIA GeForce RTX 2070'; source = 'cim'; unit = $null; status = 'ok' }
            pnp_status = [pscustomobject]@{ value = 'OK'; source = 'pnp'; unit = $null; status = 'ok' }
            driver_version = [pscustomobject]@{ value = '32.0.15.6094'; source = 'cim'; unit = $null; status = 'ok' }
        },
        [pscustomobject]@{
            bdf = [pscustomobject]@{ value = '0000:08:00.0'; source = 'pnp'; unit = $null; status = 'ok' }
            vendor_id = [pscustomobject]@{ value = '10DE'; source = 'pnp'; unit = $null; status = 'ok' }
            device_id = [pscustomobject]@{ value = '2189'; source = 'pnp'; unit = $null; status = 'ok' }
            subsystem_id = [pscustomobject]@{ value = '000010DE'; source = 'pnp'; unit = $null; status = 'ok' }
            revision = [pscustomobject]@{ value = 'A1'; source = 'pnp'; unit = $null; status = 'ok' }
            name = [pscustomobject]@{ value = 'NVIDIA CMP 30HX'; source = 'cim'; unit = $null; status = 'ok' }
            pnp_status = [pscustomobject]@{ value = 'OK'; source = 'pnp'; unit = $null; status = 'ok' }
            driver_version = [pscustomobject]@{ value = '32.0.15.6094'; source = 'cim'; unit = $null; status = 'ok' }
        }
    )

    $nv = Get-NvidiaInfo -Inventory $inv
    Assert-Equal $inv[0].nvidia.fields['name'].value 'NVIDIA GeForce RTX 2070' 'GPU 0 matched by 0000:01:00.0'
    Assert-Equal $inv[1].nvidia.fields['name'].value 'NVIDIA CMP 30HX' 'GPU 1 matched by 0000:08:00.0'
    Assert-Equal $nv.fields['pci.bus_id'].value '0000:08:00.0' 'CMP target prioritized for top-level nvidia'
}

Invoke-TestCase 'nvidia_smi_not_found_marks_skipped' {
    function Find-NvidiaSmiExecutable { return $null }
    $inv = @([pscustomobject]@{
        bdf = [pscustomobject]@{ value = '0000:07:00.0'; source = 'pnp'; unit = $null; status = 'ok' }
        vendor_id = [pscustomobject]@{ value = '10DE'; source = 'pnp'; unit = $null; status = 'ok' }
        device_id = [pscustomobject]@{ value = '2189'; source = 'pnp'; unit = $null; status = 'ok' }
        subsystem_id = [pscustomobject]@{ value = '000010DE'; source = 'pnp'; unit = $null; status = 'ok' }
        revision = [pscustomobject]@{ value = 'A1'; source = 'pnp'; unit = $null; status = 'ok' }
        name = [pscustomobject]@{ value = 'NVIDIA CMP 30HX'; source = 'cim'; unit = $null; status = 'ok' }
        pnp_status = [pscustomobject]@{ value = 'OK'; source = 'pnp'; unit = $null; status = 'ok' }
        driver_version = [pscustomobject]@{ value = '32.0.15.6094'; source = 'cim'; unit = $null; status = 'ok' }
    })

    $nv = Get-NvidiaInfo -Inventory $inv
    Assert-Equal $nv.complete $false 'complete false when nvidia-smi missing'
    Assert-Equal $nv.fields['name'].status 'skipped' 'fields marked skipped'
}

Invoke-TestCase 'remove_pii_strips_user_path_mac_ipv4' {
    $raw = 'File at C:\Users\NguyenVanA\Desktop\test.log mac 00:1A:2B:3C:4D:5E ip 192.168.10.22 uuid GPU-11111111-2222-3333-4444-555555555555'
    $clean = Remove-Pii -Text $raw
    Assert-True ($clean -notmatch 'NguyenVanA') 'user path stripped'
    Assert-True ($clean -notmatch '00:1A:2B:3C:4D:5E') 'mac stripped'
    Assert-True ($clean -notmatch '192\.168\.10\.22') 'ipv4 stripped'
    Assert-True ($clean -notmatch 'GPU-11111111') 'gpu uuid stripped'
}

Invoke-TestCase 'report_validates_against_schema' {
    function Find-NvidiaSmiExecutable { return 'mock-nvidia-smi.exe' }
    function Invoke-NvidiaSmiRaw {
        param([string[]]$Arguments)
        if ($Arguments -contains '--help-query-gpu') {
            return [pscustomobject]@{ ExitCode = 0; Output = ($expectedNvidia18 -join "`n") }
        }
        return [pscustomobject]@{
            ExitCode = 0
            Output = 'NVIDIA GeForce RTX 2070, 621.01, 90.06.18.80.06, 00000000:01:00.0, 0x1F0710DE, 0x86701043, 8192, 7.5, 3, 3, 16, 16, 35.7, 40.04, 300, 405, 2175, P8'
        }
    }
    $inv = @([pscustomobject]@{
        bdf = [pscustomobject]@{ value = '0000:01:00.0'; source = 'pnp'; unit = $null; status = 'ok' }
        vendor_id = [pscustomobject]@{ value = '10DE'; source = 'pnp'; unit = $null; status = 'ok' }
        device_id = [pscustomobject]@{ value = '1F07'; source = 'pnp'; unit = $null; status = 'ok' }
        subsystem_id = [pscustomobject]@{ value = '86701043'; source = 'pnp'; unit = $null; status = 'ok' }
        revision = [pscustomobject]@{ value = 'A1'; source = 'pnp'; unit = $null; status = 'ok' }
        name = [pscustomobject]@{ value = 'NVIDIA GeForce RTX 2070'; source = 'cim'; unit = $null; status = 'ok' }
        pnp_status = [pscustomobject]@{ value = 'OK'; source = 'pnp'; unit = $null; status = 'ok' }
        driver_version = [pscustomobject]@{ value = '32.0.16.2101'; source = 'cim'; unit = $null; status = 'ok' }
        pcie = [pscustomobject]@{
            max_gen = [pscustomobject]@{ value = 3; source = 'pnp'; unit = 'gen'; status = 'ok' }
            current_gen = [pscustomobject]@{ value = 3; source = 'pnp'; unit = 'gen'; status = 'ok' }
            max_width = [pscustomobject]@{ value = 16; source = 'pnp'; unit = 'lanes'; status = 'ok' }
            current_width = [pscustomobject]@{ value = 16; source = 'pnp'; unit = 'lanes'; status = 'ok' }
        }
    })
    $nv = Get-NvidiaInfo -Inventory $inv
    $ctx = [pscustomobject]@{ mod_state = 'stock'; riser = 'direct'; slot = 'cpu_x16'; stage = 'baseline'; notes = 'C:\Users\Secret\file.txt' }
    $rep = New-Report -Inventory $inv -Nvidia $nv -Context $ctx
    $json = $rep | ConvertTo-Json -Depth 12

    $tmp = Join-Path ([IO.Path]::GetTempPath()) ("vga-validate-" + [guid]::NewGuid() + ".json")
    try {
        [IO.File]::WriteAllText($tmp, $json, (New-Object Text.UTF8Encoding($false)))
        $nodeOut = & node -e "const fs=require('fs'), r=require(process.argv[1]), d=JSON.parse(fs.readFileSync(process.argv[2],'utf8')); const v=r.validateReport(d), p=r.findPii(d); if(!v.ok || p.length){ console.log(JSON.stringify({v,p})); process.exit(1); }" $reportCjsPath $tmp
        Assert-Equal $LASTEXITCODE 0 "Node schema validation failed: $nodeOut"
    } finally {
        Remove-Item -LiteralPath $tmp -Force -ErrorAction SilentlyContinue
    }
}

Invoke-TestCase 'path_with_spaces_accents_and_shell_chars_is_saved' {
    $baseTemp = Join-Path ([IO.Path]::GetTempPath()) ("vga-path-" + [guid]::NewGuid())
    $trickyDir = Join-Path $baseTemp "Báo cáo & thử (x16) 'vga'"
    try {
        $rep = [pscustomobject]@{
            schema_version = 1
            collector_version = '1.0.0'
            report_id = [guid]::NewGuid().ToString()
            created_utc = '2026-11-21T07:00:00Z'
            experiment_id = [guid]::NewGuid().ToString()
            consent = $true
            gpus = @()
            nvidia = [pscustomobject]@{ complete = $false; missing = @(); fields = @{} }
            pcie = [pscustomobject]@{}
            platform = [pscustomobject]@{}
            context = [pscustomobject]@{ mod_state = 'unknown'; riser = 'unknown'; slot = 'unknown'; stage = 'unknown'; notes = '' }
        }
        $saved = Save-LocalReport -Report $rep -Dir $trickyDir
        Assert-True (Test-Path -LiteralPath $saved.JsonPath) 'JsonPath created'
        Assert-True (Test-Path -LiteralPath $saved.SummaryPath) 'SummaryPath created'
        Assert-True (Test-Path -LiteralPath $saved.ZipPath) 'ZipPath created'
    } finally {
        Remove-Item -LiteralPath $baseTemp -Recurse -Force -ErrorAction SilentlyContinue
    }
}

# =========================================================================
# Task 5 Tests (12 cases)
# =========================================================================

function Start-MockHttpServer {
    param([scriptblock]$OnRequest)
    $listener = New-Object System.Net.Sockets.TcpListener([System.Net.IPAddress]::Loopback, 0)
    $listener.Start()
    $port = ([System.Net.IPEndPoint]$listener.LocalEndpoint).Port

    $state = [hashtable]::Synchronized(@{
        Listener = $listener
        Requests = [System.Collections.ArrayList]::Synchronized((New-Object System.Collections.ArrayList))
        Responses = [System.Collections.Queue]::Synchronized((New-Object System.Collections.Queue))
        Stop = $false
    })

    $ps = [powershell]::Create()
    [void]$ps.AddScript({
        param($State)
        while (-not $State.Stop) {
            try {
                if (-not $State.Listener.Pending()) {
                    Start-Sleep -Milliseconds 10
                    continue
                }
                $client = $State.Listener.AcceptTcpClient()
                try {
                    $stream = $client.GetStream()
                    $stream.ReadTimeout = 5000
                    $ms = New-Object System.IO.MemoryStream
                    $buf = New-Object byte[] 4096
                    $headerEnd = -1
                    $rawBytes = [byte[]]@()
                    while ($true) {
                        $read = $stream.Read($buf, 0, $buf.Length)
                        if ($read -le 0) { break }
                        $ms.Write($buf, 0, $read)
                        $rawBytes = $ms.ToArray()
                        $textSoFar = [System.Text.Encoding]::ASCII.GetString($rawBytes)
                        $idx = $textSoFar.IndexOf("`r`n`r`n")
                        if ($idx -ge 0) {
                            $headerEnd = $idx + 4
                            break
                        }
                    }
                    if ($headerEnd -lt 0) { continue }
                    $headerText = [System.Text.Encoding]::ASCII.GetString($rawBytes, 0, $headerEnd)
                    $headerLines = $headerText -split "`r`n"
                    $reqLine = $headerLines[0]
                    $headers = @{}
                    $contentLength = 0
                    for ($i = 1; $i -lt $headerLines.Length; $i += 1) {
                        $line = $headerLines[$i]
                        if ([string]::IsNullOrWhiteSpace($line)) { continue }
                        $colon = $line.IndexOf(':')
                        if ($colon -gt 0) {
                            $k = $line.Substring(0, $colon).Trim()
                            $v = $line.Substring($colon + 1).Trim()
                            $headers[$k] = $v
                            if ($k.Equals('Content-Length', [StringComparison]::OrdinalIgnoreCase)) {
                                $contentLength = [int]$v
                            }
                        }
                    }
                    while ($ms.Length -lt ($headerEnd + $contentLength)) {
                        $read = $stream.Read($buf, 0, $buf.Length)
                        if ($read -le 0) { break }
                        $ms.Write($buf, 0, $read)
                    }
                    $allBytes = $ms.ToArray()
                    $bodyLen = [Math]::Max(0, [Math]::Min($contentLength, $allBytes.Length - $headerEnd))
                    $bodyBytes = New-Object byte[] $bodyLen
                    if ($bodyLen -gt 0) {
                        [Array]::Copy($allBytes, $headerEnd, $bodyBytes, 0, $bodyLen)
                    }
                    $bodyText = [System.Text.Encoding]::UTF8.GetString($bodyBytes)
                    [void]$State.Requests.Add([pscustomobject]@{
                        RequestLine = $reqLine
                        Headers     = $headers
                        BodyBytes   = $bodyBytes
                        BodyText    = $bodyText
                        SecurityProtocolAtReceive = [System.Net.ServicePointManager]::SecurityProtocol
                    })

                    $resp = if ($State.Responses.Count -gt 0) { $State.Responses.Dequeue() } else { @{ StatusCode = 500; Body = '{}' } }
                    if ($resp.DelayMs -and $resp.DelayMs -gt 0) {
                        Start-Sleep -Milliseconds ([int]$resp.DelayMs)
                    }
                    $respBody = if ($resp.Body) { [string]$resp.Body } else { '{}' }
                    $respBytes = [System.Text.Encoding]::UTF8.GetBytes($respBody)
                    $code = [int]$resp.StatusCode
                    $extraHdrs = ''
                    if ($resp.Headers) {
                        foreach ($hk in $resp.Headers.Keys) {
                            $extraHdrs += "${hk}: $($resp.Headers[$hk])`r`n"
                        }
                    }
                    $headStr = "HTTP/1.1 $code OK`r`nContent-Type: application/json; charset=utf-8`r`nContent-Length: $($respBytes.Length)`r`nConnection: close`r`n$extraHdrs`r`n"
                    $headBytes = [System.Text.Encoding]::ASCII.GetBytes($headStr)
                    $stream.Write($headBytes, 0, $headBytes.Length)
                    $stream.Write($respBytes, 0, $respBytes.Length)
                    $stream.Flush()
                } finally {
                    $client.Close()
                }
            } catch {
                if ($State.Stop) { break }
            }
        }
    }).AddArgument($state)
    $async = $ps.BeginInvoke()

    return [pscustomobject]@{
        Url       = "http://127.0.0.1:$port/v1/reports"
        State     = $state
        PowerShell = $ps
        Async     = $async
    }
}

function Stop-MockHttpServer {
    param($Server)
    if (-not $Server) { return }
    $Server.State.Stop = $true
    try { $Server.State.Listener.Stop() } catch {}
    try { $Server.PowerShell.Stop() } catch {}
    try { $Server.PowerShell.Dispose() } catch {}
}

function New-SampleTestReport {
    return [ordered]@{
        schema_version = 1
        collector_version = '1.0.0'
        report_id = [guid]::NewGuid().ToString()
        created_utc = '2026-11-21T07:00:00Z'
        experiment_id = [guid]::NewGuid().ToString()
        consent = $true
        gpus = @()
        nvidia = [ordered]@{ complete = $false; missing = @(); fields = @{} }
        pcie = [ordered]@{}
        platform = [ordered]@{}
        context = [ordered]@{ mod_state = 'unknown'; riser = 'unknown'; slot = 'unknown'; stage = 'unknown'; notes = 'Tiếng Việt thử nghiệm' }
    }
}

$testSignKey = 'AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA='

Invoke-TestCase 'send_201_returns_sent_and_url' {
    $srv = Start-MockHttpServer
    $tmpDir = Join-Path ([IO.Path]::GetTempPath()) ("vga-send-" + [guid]::NewGuid())
    try {
        $rep = New-SampleTestReport
        $srv.State.Responses.Enqueue(@{
            StatusCode = 201
            Body = "{`"report_id`":`"$($rep.report_id)`",`"status`":`"issue_created`",`"issue_url`":`"https://github.com/ngthaihoc/vga-report-sandbox/issues/101`"}"
        })
        $res = Send-Report -Report $rep -Endpoint $srv.Url -KeyId 'k1' -Key $testSignKey -ReportDir $tmpDir -AllowLoopbackHttp
        Assert-Equal $res.Status 'sent' '201 returns sent'
        Assert-Equal $res.IssueUrl 'https://github.com/ngthaihoc/vga-report-sandbox/issues/101' 'returns issue_url'
        Assert-Equal (@(Get-ChildItem -LiteralPath $tmpDir -Filter '*.pending.json').Count) 0 'pending removed after 201'
    } finally {
        Stop-MockHttpServer $srv
        Remove-Item -LiteralPath $tmpDir -Recurse -Force -ErrorAction SilentlyContinue
    }
}

Invoke-TestCase 'send_200_returns_duplicate_same_url' {
    $srv = Start-MockHttpServer
    $tmpDir = Join-Path ([IO.Path]::GetTempPath()) ("vga-send-" + [guid]::NewGuid())
    try {
        $rep = New-SampleTestReport
        $srv.State.Responses.Enqueue(@{
            StatusCode = 200
            Body = "{`"report_id`":`"$($rep.report_id)`",`"status`":`"duplicate`",`"issue_url`":`"https://github.com/ngthaihoc/vga-report-sandbox/issues/101`"}"
        })
        $res = Send-Report -Report $rep -Endpoint $srv.Url -KeyId 'k1' -Key $testSignKey -ReportDir $tmpDir -AllowLoopbackHttp
        Assert-Equal $res.Status 'duplicate' '200 returns duplicate'
        Assert-Equal $res.IssueUrl 'https://github.com/ngthaihoc/vga-report-sandbox/issues/101' 'returns same issue_url'
        Assert-Equal (@(Get-ChildItem -LiteralPath $tmpDir -Filter '*.pending.json').Count) 0 'pending removed after 200'
    } finally {
        Stop-MockHttpServer $srv
        Remove-Item -LiteralPath $tmpDir -Recurse -Force -ErrorAction SilentlyContinue
    }
}

function New-SampleErrorTestReport {
    param([string]$Dir, [string]$Notes = 'Báo cáo tiếng Việt')
    function Get-RawPlatformInfo { return [pscustomobject]@{ Cpu = 'CPU mock'; Mainboard = 'Board mock'; Bios = 'BIOS mock'; OsBuild = '26100' } }
    $security = [ordered]@{}
    foreach ($name in @('boot_mode', 'secure_boot', 'hvci_running', 'test_signing')) {
        $security[$name] = New-ReportField -Value $null -Source 'test' -Status 'unsupported'
    }
    $errorReport = [ordered]@{
        session_id = '77777777-8888-4999-8aaa-bbbbbbbbbbbb'
        tool_name = '40HXInstaller'; tool_version = '3.3.0'; mode = 'cli'; lang = 'vi'
        occurred_utc = '2026-12-09T07:00:00Z'; failed_step = 'gen2_negotiate'
        status_code = 'GEN1_STUCK'; error_code = 'GEN1_STUCK'; exit_code = 1
        raw_error = 'Không đạt Gen2; GPU TLS=Gen1, Root TLS=Gen2'
        excerpts = @([ordered]@{ source = 'installer.log'; session_match = 'verified'; truncated = $false; content = 'GEN1_STUCK: giữ nguyên bằng chứng đầy đủ' })
        missing_sources = @()
    }
    $inventory = @([pscustomobject]@{
        bdf = New-ReportField -Value '0000:01:00.0' -Source 'test'
        vendor_id = New-ReportField -Value '10DE' -Source 'test'
        device_id = New-ReportField -Value '2189' -Source 'test'
        subsystem_id = New-ReportField -Value '8E951462' -Source 'test'
        revision = New-ReportField -Value 'A1' -Source 'test'
        name = New-ReportField -Value 'NVIDIA CMP 30HX' -Source 'test'
        pnp_status = New-ReportField -Value 'OK' -Source 'test'
        driver_version = New-ReportField -Value '32.0.15.6094' -Source 'test'
    })
    return (New-Report -Inventory $inventory -Nvidia (New-EmptyNvidiaBlock -Status 'skipped') -Context ([pscustomobject]@{ notes = $Notes }) -Security $security -ExperimentDir $Dir -LegacyStatusDir $Dir -ErrorReport $errorReport)
}

Invoke-TestCase 'Test-SendReport-ErrorReportSchemaFallback' {
    $unicodeNotes = ('N' * 444) + [char]::ConvertFromUtf32(0x1D11E) + ('N' * 54)
    foreach ($notes in @('', 'Ghi chú ngắn', ('N' * 500), (('N' * 480) + ' a@b.co'), $unicodeNotes)) {
        $srv = Start-MockHttpServer
        $tmpDir = Join-Path ([IO.Path]::GetTempPath()) ('vga-legacy-' + [guid]::NewGuid())
        try {
            $rep = New-SampleErrorTestReport -Dir $tmpDir -Notes $notes
            $expectedError = $rep.error_report | ConvertTo-Json -Depth 12 -Compress
            $srv.State.Responses.Enqueue(@{ StatusCode = 400; Body = '{"error":"invalid_schema","details":["unexpected property \"error_report\""]}' })
            $srv.State.Responses.Enqueue(@{ StatusCode = 201; Body = '{"report_id":"test","status":"issue_created","issue_url":"https://github.com/ngthaihoc/vga-report-sandbox/issues/202"}' })
            $res = Send-Report -Report $rep -Endpoint $srv.Url -KeyId 'k1' -Key $testSignKey -ReportDir $tmpDir -NowUnix 1700000000 -AllowLoopbackHttp
            Assert-Equal $res.Status 'sent' 'fallback gửi thành công'
            Assert-Equal $srv.State.Requests.Count 2 'chỉ thêm một lần gửi fallback'
            $first = $srv.State.Requests[0].BodyText | ConvertFrom-Json
            $second = $srv.State.Requests[1].BodyText | ConvertFrom-Json
            Assert-Equal ($first.error_report | ConvertTo-Json -Depth 12 -Compress) $expectedError 'request đầu giữ error_report đầy đủ'
            Assert-True ($null -eq $second.PSObject.Properties['error_report']) 'fallback bỏ đúng trường root'
            Assert-True ($second.context.notes.Contains('[err:GEN1_STUCK step:gen2_negotiate status:GEN1_STUCK]')) 'giữ mã lỗi, bước và trạng thái dù notes cũ đầy'
            Assert-True ($second.context.notes.Length -le 500) 'notes sau Remove-Pii không quá 500 ký tự'
            if ($notes -eq $unicodeNotes) {
                Assert-Equal $second.context.notes ('[err:GEN1_STUCK step:gen2_negotiate status:GEN1_STUCK] ' + ('N' * 444)) 'không cắt đôi surrogate pair ở giới hạn notes'
            }
            if ($notes -eq 'Ghi chú ngắn') { Assert-True ($second.context.notes.Contains($notes)) 'giữ notes cũ khi còn chỗ' }
            Assert-True (-not $second.context.notes.Contains('a@b.co')) 'fallback không lộ email'
            foreach ($prop in $first.PSObject.Properties) {
                if ($prop.Name -in @('error_report', 'context')) { continue }
                Assert-Equal (ConvertTo-Json -InputObject $second.($prop.Name) -Depth 12 -Compress) (ConvertTo-Json -InputObject $prop.Value -Depth 12 -Compress) ('giữ nguyên v2: ' + $prop.Name)
            }
            foreach ($name in @('mod_state', 'mod_type', 'riser', 'slot', 'stage')) {
                Assert-Equal $second.context.$name $first.context.$name ('giữ context.' + $name)
            }
            foreach ($request in $srv.State.Requests) {
                $sha = [Security.Cryptography.SHA256]::Create()
                $hmac = New-Object Security.Cryptography.HMACSHA256 (,[Convert]::FromBase64String($testSignKey))
                try {
                    $hash = -join ($sha.ComputeHash($request.BodyBytes) | ForEach-Object { $_.ToString('x2') })
                    $sig = -join ($hmac.ComputeHash([Text.Encoding]::UTF8.GetBytes("1700000000.$hash")) | ForEach-Object { $_.ToString('x2') })
                    Assert-Equal $request.Headers['X-Report-Signature'] $sig 'ký đúng UTF-8 bytes của từng request'
                } finally { $sha.Dispose(); $hmac.Dispose() }
            }
            Assert-True ($srv.State.Requests[0].Headers['X-Report-Signature'] -ne $srv.State.Requests[1].Headers['X-Report-Signature']) 'payload thay đổi được ký lại'
            $localText = [IO.File]::ReadAllText($res.SavedLocal.JsonPath, [Text.Encoding]::UTF8)
            $local = $localText | ConvertFrom-Json
            Assert-Equal ($local.error_report | ConvertTo-Json -Depth 12 -Compress) $expectedError 'JSON local giữ đầy đủ error_report'
            Assert-Equal ($rep.error_report | ConvertTo-Json -Depth 12 -Compress) $expectedError 'không sửa object gốc khi fallback'
            $zip = [IO.Compression.ZipFile]::OpenRead($res.SavedLocal.ZipPath)
            try {
                $reader = New-Object IO.StreamReader($zip.GetEntry('report.json').Open(), [Text.Encoding]::UTF8)
                try { Assert-Equal $reader.ReadToEnd() $localText 'ZIP report.json trùng nguyên bản local' } finally { $reader.Dispose() }
                Assert-True ($null -ne $zip.GetEntry('summary.txt') -and $null -ne $zip.GetEntry('manifest.json')) 'ZIP vẫn có summary và manifest'
            } finally { $zip.Dispose() }
            Assert-Equal (@(Get-ChildItem -LiteralPath $tmpDir -Filter '*.pending.json').Count) 0 'chỉ xóa pending khi gửi thành công'
            $fallbackPath = Join-Path $tmpDir 'fallback.json'
            [IO.File]::WriteAllText($fallbackPath, $srv.State.Requests[1].BodyText, (New-Object Text.UTF8Encoding($false)))
            $nodeOut = & node -e "const fs=require('fs'),r=require(process.argv[1]); for(const p of process.argv.slice(2)){const d=JSON.parse(fs.readFileSync(p,'utf8')),v=r.validateReport(d),pii=r.findPii(d); if(!v.ok||pii.length){console.log(JSON.stringify({v,pii}));process.exit(1)}}" $reportCjsPath $res.SavedLocal.JsonPath $fallbackPath
            Assert-Equal $LASTEXITCODE 0 "JSON gốc/fallback đúng schema v2 và không PII: $nodeOut"
        } finally {
            Stop-MockHttpServer $srv
            Remove-Item -LiteralPath $tmpDir -Recurse -Force -ErrorAction SilentlyContinue
        }
    }
}

Invoke-TestCase 'send_error_report_other_schema_errors_do_not_retry' {
    $cases = @(
        @{ StatusCode = 400; Body = '{"error":"invalid_schema","details":["unexpected property \"foo\""]}' },
        @{ StatusCode = 400; Body = '{"error":"invalid_schema","details":["root.context: unexpected property \"error_report\""]}' },
        @{ StatusCode = 400; Body = '{"error":"invalid_schema","details":["root.error_report: missing required property \"raw_error\""]}' },
        @{ StatusCode = 400; Body = '{"error":"invalid_schema","details":["unexpected property \"error_report_extra\""]}' },
        @{ StatusCode = 400; Body = '{"error":"invalid_schema","raw_error":"unexpected property \"error_report\"","details":["root: unexpected property \"foo\""]}' },
        @{ StatusCode = 400; Body = 'invalid_schema: unexpected property "error_report"' },
        @{ StatusCode = 400; Body = '{"error":"other_error","details":["unexpected property \"error_report\""]}' },
        @{ StatusCode = 400; Body = '[{"error":"invalid_schema","details":["root: unexpected property \"error_report\""]},{"error":"other_error","details":[]}]' },
        @{ StatusCode = 400; Body = '[{"error":"invalid_schema","details":["root: unexpected property \"error_report\"","root: unexpected property \"foo\""]}]' },
        @{ StatusCode = 400; Body = '{"error":["invalid_schema","other_error"],"details":["root: unexpected property \"error_report\""]}' },
        @{ StatusCode = 400; Body = '{"error":"invalid_schema","details":["root: unexpected property \"error_report\"","root: unexpected property \"foo\""]}' },
        @{ StatusCode = 400; Body = '{"error":"invalid_schema","details":[]}' },
        @{ StatusCode = 400; Body = '{"error":"invalid_schema","details":["unexpected property \"error_report\"",null]}' },
        @{ StatusCode = 400; Body = '{"error":"invalid_schema"}' },
        @{ StatusCode = 400; Body = '{"details":["unexpected property \"error_report\""]}' },
        @{ StatusCode = 400; Body = '{"error":"invalid_schema","details":"unexpected property \"error_report\""}' },
        @{ StatusCode = 422; Body = '{"error":"invalid_schema","details":["unexpected property \"error_report\""]}' }
    )
    foreach ($response in $cases) {
        $srv = Start-MockHttpServer
        $tmpDir = Join-Path ([IO.Path]::GetTempPath()) ('vga-legacy-' + [guid]::NewGuid())
        try {
            $rep = New-SampleErrorTestReport -Dir $tmpDir
            $srv.State.Responses.Enqueue($response)
            $res = Send-Report -Report $rep -Endpoint $srv.Url -KeyId 'k1' -Key $testSignKey -ReportDir $tmpDir -AllowLoopbackHttp
            Assert-Equal $res.Status 'rejected' ('lỗi khác không kích hoạt fallback, ca ' + ($cases.IndexOf($response) + 1) + ': ' + $response.Body)
            Assert-Equal $srv.State.Requests.Count 1 ('không retry: ' + $response.Body)
            Assert-True (Test-Path -LiteralPath $res.PendingPath) 'giữ pending khi bị từ chối'
        } finally {
            Stop-MockHttpServer $srv
            Remove-Item -LiteralPath $tmpDir -Recurse -Force -ErrorAction SilentlyContinue
        }
    }
}

foreach ($errorReportCase in @('string', 'number', 'array', 'object', 'null', 'missing')) {
    Invoke-TestCase "send_error_report_type_strictmode_$errorReportCase" {
        $srv = Start-MockHttpServer
        $tmpDir = Join-Path ([IO.Path]::GetTempPath()) ('vga-error-report-type-' + [guid]::NewGuid())
        try {
            $rep = New-SampleErrorTestReport -Dir $tmpDir | ConvertTo-Json -Depth 12 | ConvertFrom-Json
            switch ($errorReportCase) {
                'string' { $rep.error_report = 'invalid' }
                'number' { $rep.error_report = 42 }
                'array' { $rep.error_report = @('invalid') }
                'object' { }
                'null' { $rep.error_report = $null }
                'missing' { $rep.PSObject.Properties.Remove('error_report') }
            }
            $srv.State.Responses.Enqueue(@{ StatusCode = 400; Body = '{"error":"invalid_schema","details":["root: unexpected property \"error_report\""]}' })
            if ($errorReportCase -eq 'object') {
                $srv.State.Responses.Enqueue(@{ StatusCode = 201; Body = '{"issue_url":"https://example.invalid/issues/202"}' })
            }
            Set-StrictMode -Version Latest
            $res = Send-Report -Report $rep -Endpoint $srv.Url -KeyId 'k1' -Key $testSignKey -AllowLoopbackHttp
            if ($errorReportCase -eq 'object') {
                Assert-Equal $res.Status 'sent' 'error_report object hợp lệ vẫn fallback'
                Assert-Equal $srv.State.Requests.Count 2 'object hợp lệ retry fallback đúng một lần'
            } else {
                Assert-Equal $res.Status 'rejected' 'error_report không hợp lệ bị từ chối an toàn'
                Assert-Equal $srv.State.Requests.Count 1 'không retry fallback khi error_report không phải object'
            }
        } finally {
            Stop-MockHttpServer $srv
            Remove-Item -LiteralPath $tmpDir -Recurse -Force -ErrorAction SilentlyContinue
        }
    }
}

foreach ($contextCase in @('missing', 'null', 'string', 'missing_notes')) {
    Invoke-TestCase "send_error_report_context_$contextCase" {
        $srv = Start-MockHttpServer
        $tmpDir = Join-Path ([IO.Path]::GetTempPath()) ('vga-context-' + [guid]::NewGuid())
        try {
            $rep = New-SampleErrorTestReport -Dir $tmpDir | ConvertTo-Json -Depth 12 | ConvertFrom-Json
            switch ($contextCase) {
                'missing' { $rep.PSObject.Properties.Remove('context') }
                'null' { $rep.context = $null }
                'string' { $rep.context = 'invalid' }
                'missing_notes' { $rep.context.PSObject.Properties.Remove('notes') }
            }
            $pendingText = $rep | ConvertTo-Json -Depth 12
            [void][IO.Directory]::CreateDirectory($tmpDir)
            $pendingPath = Join-Path $tmpDir 'report.pending.json'
            [IO.File]::WriteAllText($pendingPath, $pendingText, (New-Object Text.UTF8Encoding($false)))
            $srv.State.Responses.Enqueue(@{ StatusCode = 400; Body = '{"error":"invalid_schema","details":["root: unexpected property \"error_report\""]}' })
            $srv.State.Responses.Enqueue(@{ StatusCode = 201; Body = '{"issue_url":"https://example.invalid/issues/202"}' })
            if ($contextCase -in @('missing', 'null')) {
                $local = Send-Report -Report $pendingText -ExistingPendingPath $pendingPath -Endpoint $srv.Url -KeyId 'k1' -Key $testSignKey -AllowLoopbackHttp
                Assert-Equal $local.Status 'rejected_local' 'JSON thiếu context bị từ chối trước khi gửi'
                Assert-Equal $srv.State.Requests.Count 0 'không gửi JSON không hợp lệ'
            }
            Set-StrictMode -Version Latest
            $res = Send-Report -Report $rep -ExistingPendingPath $pendingPath -Endpoint $srv.Url -KeyId 'k1' -Key $testSignKey -AllowLoopbackHttp
            if ($contextCase -eq 'missing_notes') {
                Assert-Equal $res.Status 'sent' 'thiếu notes vẫn fallback an toàn'
                Assert-Equal $srv.State.Requests.Count 2 'chỉ retry một lần khi context hợp lệ'
                $fallback = $srv.State.Requests[1].BodyText | ConvertFrom-Json
                Assert-Equal $fallback.context.notes '[err:GEN1_STUCK step:gen2_negotiate status:GEN1_STUCK]' 'thêm notes chứa tóm tắt lỗi'
                Assert-True ($null -eq $fallback.PSObject.Properties['error_report']) 'fallback bỏ trường error_report'
                Assert-True (-not (Test-Path -LiteralPath $pendingPath)) 'xóa pending sau thành công'
            } else {
                Assert-Equal $res.Status 'rejected' 'context không hợp lệ được từ chối an toàn'
                Assert-Equal $srv.State.Requests.Count 1 'không retry khi context không hợp lệ'
                Assert-Equal ([IO.File]::ReadAllText($pendingPath, [Text.Encoding]::UTF8)) $pendingText 'giữ nguyên pending bị từ chối'
            }
        } finally {
            Stop-MockHttpServer $srv
            Remove-Item -LiteralPath $tmpDir -Recurse -Force -ErrorAction SilentlyContinue
        }
    }
}

Invoke-TestCase 'send_error_report_fallback_rejected_preserves_pending_for_resend' {
    $srv = Start-MockHttpServer
    $tmpDir = Join-Path ([IO.Path]::GetTempPath()) ('vga-legacy-' + [guid]::NewGuid())
    try {
        $rep = New-SampleErrorTestReport -Dir $tmpDir
        $reject = @{ StatusCode = 400; Body = '{"error":"invalid_schema","details":["root: unexpected property \"error_report\""]}' }
        $srv.State.Responses.Enqueue($reject)
        $srv.State.Responses.Enqueue($reject)
        $res = Send-Report -Report $rep -Endpoint $srv.Url -KeyId 'k1' -Key $testSignKey -ReportDir $tmpDir -AllowLoopbackHttp
        Assert-Equal $res.Status 'rejected' 'fallback bị từ chối không loop'
        Assert-Equal $srv.State.Requests.Count 2 'fallback chỉ một lần'
        $pendingText = [IO.File]::ReadAllText($res.PendingPath, [Text.Encoding]::UTF8)
        Assert-Equal $pendingText ([IO.File]::ReadAllText($res.SavedLocal.JsonPath, [Text.Encoding]::UTF8)) 'pending giữ nguyên JSON đầy đủ, không lưu fallback'
        $srv.State.Responses.Enqueue($reject)
        $srv.State.Responses.Enqueue(@{ StatusCode = 503; Body = '{"error":"service_unavailable"}' })
        $retry = Send-Report -Report $pendingText -ExistingPendingPath $res.PendingPath -Endpoint $srv.Url -KeyId 'k1' -Key $testSignKey -AllowLoopbackHttp
        Assert-Equal $retry.Status 'retry_later' 'resend pending cũng hỗ trợ fallback'
        Assert-Equal $srv.State.Requests.Count 4 'resend thử đúng hai request'
        Assert-Equal ([IO.File]::ReadAllText($res.PendingPath, [Text.Encoding]::UTF8)) $pendingText 'resend thất bại không sửa pending'
        Assert-Equal (($srv.State.Requests[2].BodyText | ConvertFrom-Json).error_report.error_code) 'GEN1_STUCK' 'resend bắt đầu từ error_report gốc'
        Assert-True ($null -eq ($srv.State.Requests[3].BodyText | ConvertFrom-Json).PSObject.Properties['error_report']) 'resend fallback chỉ trên đường truyền'
        $srv.State.Responses.Enqueue($reject)
        $srv.State.Responses.Enqueue(@{ StatusCode = 201; Body = '{"issue_url":"https://github.com/ngthaihoc/vga-report-sandbox/issues/202"}' })
        $sent = Send-Report -Report $pendingText -ExistingPendingPath $res.PendingPath -Endpoint $srv.Url -KeyId 'k1' -Key $testSignKey -AllowLoopbackHttp
        Assert-Equal $sent.Status 'sent' 'gửi lại pending thành công'
        Assert-Equal $sent.ReportId $rep.report_id 'giữ report_id xuyên suốt resend'
        Assert-True (-not (Test-Path -LiteralPath $res.PendingPath)) 'chỉ xóa pending sau thành công'
    } finally {
        Stop-MockHttpServer $srv
        Remove-Item -LiteralPath $tmpDir -Recurse -Force -ErrorAction SilentlyContinue
    }
}

Invoke-TestCase 'send_error_report_fallback_and_clock_skew_have_independent_retry_limits' {
    foreach ($clockFirst in @($true, $false)) {
        $srv = Start-MockHttpServer
        $tmpDir = Join-Path ([IO.Path]::GetTempPath()) ('vga-legacy-' + [guid]::NewGuid())
        try {
            $rep = New-SampleErrorTestReport -Dir $tmpDir
            $skew = @{ StatusCode = 401; Body = '{"error":"unauthorized","reason":"clock_skew","server_time":1795245000}' }
            $schema = @{ StatusCode = 400; Body = '{"error":"invalid_schema","details":["root: unexpected property \"error_report\""]}' }
            if ($clockFirst) { $srv.State.Responses.Enqueue($skew); $srv.State.Responses.Enqueue($schema) }
            else { $srv.State.Responses.Enqueue($schema); $srv.State.Responses.Enqueue($skew) }
            $srv.State.Responses.Enqueue(@{ StatusCode = 201; Body = '{"issue_url":"https://github.com/ngthaihoc/vga-report-sandbox/issues/202"}' })
            $res = Send-Report -Report $rep -Endpoint $srv.Url -KeyId 'k1' -Key $testSignKey -ReportDir $tmpDir -NowUnix 1795244000 -AllowLoopbackHttp
            Assert-Equal $res.Status 'sent' 'clock skew và schema fallback không chiếm lượt của nhau'
            Assert-Equal $srv.State.Requests.Count 3 'tối đa một lượt clock skew và một lượt fallback'
            Assert-Equal $srv.State.Requests[2].Headers['X-Report-Timestamp'] '1795245000' 'request cuối dùng giờ máy chủ'
        } finally {
            Stop-MockHttpServer $srv
            Remove-Item -LiteralPath $tmpDir -Recurse -Force -ErrorAction SilentlyContinue
        }
    }
}

Invoke-TestCase 'send_422_returns_rejected_no_retry' {
    $srv = Start-MockHttpServer
    $tmpDir = Join-Path ([IO.Path]::GetTempPath()) ("vga-send-" + [guid]::NewGuid())
    try {
        $rep = New-SampleTestReport
        $srv.State.Responses.Enqueue(@{ StatusCode = 422; Body = '{"error":"pii_detected","categories":["mac"]}' })
        $res = Send-Report -Report $rep -Endpoint $srv.Url -KeyId 'k1' -Key $testSignKey -ReportDir $tmpDir -AllowLoopbackHttp
        Assert-Equal $res.Status 'rejected' '422 returns rejected'
        Assert-Equal $srv.State.Requests.Count 1 '422 must not retry'
    } finally {
        Stop-MockHttpServer $srv
        Remove-Item -LiteralPath $tmpDir -Recurse -Force -ErrorAction SilentlyContinue
    }
}

Invoke-TestCase 'send_429_honors_retry_after' {
    $srv = Start-MockHttpServer
    $tmpDir = Join-Path ([IO.Path]::GetTempPath()) ("vga-send-" + [guid]::NewGuid())
    try {
        $rep = New-SampleTestReport
        $srv.State.Responses.Enqueue(@{
            StatusCode = 429
            Headers = @{ 'Retry-After' = '120' }
            Body = '{"error":"rate_limited","reason":"ip"}'
        })
        $res = Send-Report -Report $rep -Endpoint $srv.Url -KeyId 'k1' -Key $testSignKey -ReportDir $tmpDir -AllowLoopbackHttp
        Assert-Equal $res.Status 'retry_later' '429 returns retry_later'
        Assert-Equal $res.RetryAfter 120 'RetryAfter parsed from header'
        Assert-Equal (@(Get-ChildItem -LiteralPath $tmpDir -Filter '*.pending.json').Count) 1 'pending kept on 429'
    } finally {
        Stop-MockHttpServer $srv
        Remove-Item -LiteralPath $tmpDir -Recurse -Force -ErrorAction SilentlyContinue
    }
}

Invoke-TestCase 'send_503_keeps_zip_and_returns_retry_later' {
    $srv = Start-MockHttpServer
    $tmpDir = Join-Path ([IO.Path]::GetTempPath()) ("vga-send-" + [guid]::NewGuid())
    try {
        $rep = New-SampleTestReport
        $srv.State.Responses.Enqueue(@{ StatusCode = 503; Body = '{"error":"service_unavailable"}' })
        $res = Send-Report -Report $rep -Endpoint $srv.Url -KeyId 'k1' -Key $testSignKey -ReportDir $tmpDir -AllowLoopbackHttp
        Assert-Equal $res.Status 'retry_later' '503 returns retry_later'
        Assert-Equal (@(Get-ChildItem -LiteralPath $tmpDir -Filter '*.zip').Count) 1 'zip kept on 503'
        Assert-Equal (@(Get-ChildItem -LiteralPath $tmpDir -Filter '*.pending.json').Count) 1 'pending kept on 503'
    } finally {
        Stop-MockHttpServer $srv
        Remove-Item -LiteralPath $tmpDir -Recurse -Force -ErrorAction SilentlyContinue
    }
}

Invoke-TestCase 'send_timeout_returns_offline' {
    $srv = Start-MockHttpServer
    $tmpDir = Join-Path ([IO.Path]::GetTempPath()) ("vga-send-" + [guid]::NewGuid())
    try {
        $rep = New-SampleTestReport
        $srv.State.Responses.Enqueue(@{ StatusCode = 201; DelayMs = 2500; Body = '{}' })
        $res = Send-Report -Report $rep -Endpoint $srv.Url -KeyId 'k1' -Key $testSignKey -ReportDir $tmpDir -TimeoutSec 1 -AllowLoopbackHttp
        Assert-Equal $res.Status 'offline' 'timeout returns offline'
        Assert-Equal (@(Get-ChildItem -LiteralPath $tmpDir -Filter '*.zip').Count) 1 'zip kept on timeout'
        Assert-Equal (@(Get-ChildItem -LiteralPath $tmpDir -Filter '*.pending.json').Count) 1 'pending kept on timeout'
    } finally {
        Stop-MockHttpServer $srv
        Remove-Item -LiteralPath $tmpDir -Recurse -Force -ErrorAction SilentlyContinue
    }
}

Invoke-TestCase 'endpoint_must_be_https_and_fixed_host' {
    $tmpDir = Join-Path ([IO.Path]::GetTempPath()) ("vga-send-" + [guid]::NewGuid())
    try {
        $rep = New-SampleTestReport
        $resHttp = Send-Report -Report $rep -Endpoint 'http://vga.example.workers.dev/v1/reports' -AllowedHost 'vga.example.workers.dev' -KeyId 'k1' -Key $testSignKey -ReportDir $tmpDir
        Assert-Equal $resHttp.Status 'rejected' 'http rejected without AllowLoopbackHttp'

        $resWrongHost = Send-Report -Report $rep -Endpoint 'https://evil.example.com/v1/reports' -AllowedHost 'vga.example.workers.dev' -KeyId 'k1' -Key $testSignKey -ReportDir $tmpDir
        Assert-Equal $resWrongHost.Status 'rejected' 'mismatched host rejected'
    } finally {
        Remove-Item -LiteralPath $tmpDir -Recurse -Force -ErrorAction SilentlyContinue
    }
}

Invoke-TestCase 'tls12_enabled_before_request' {
    $srv = Start-MockHttpServer
    $tmpDir = Join-Path ([IO.Path]::GetTempPath()) ("vga-send-" + [guid]::NewGuid())
    $origProto = [System.Net.ServicePointManager]::SecurityProtocol
    try {
        [System.Net.ServicePointManager]::SecurityProtocol = [System.Net.SecurityProtocolType]::Tls
        $rep = New-SampleTestReport
        $srv.State.Responses.Enqueue(@{ StatusCode = 201; Body = '{"issue_url":"https://github.com/ngthaihoc/vga-report-sandbox/issues/1"}' })
        $res = Send-Report -Report $rep -Endpoint $srv.Url -KeyId 'k1' -Key $testSignKey -ReportDir $tmpDir -AllowLoopbackHttp
        Assert-Equal $res.Status 'sent' 'request succeeded'
        Assert-True (([int]([System.Net.ServicePointManager]::SecurityProtocol) -band [int]([System.Net.SecurityProtocolType]::Tls12)) -ne 0) 'TLS 1.2 enabled'
    } finally {
        [System.Net.ServicePointManager]::SecurityProtocol = $origProto
        Stop-MockHttpServer $srv
        Remove-Item -LiteralPath $tmpDir -Recurse -Force -ErrorAction SilentlyContinue
    }
}

Invoke-TestCase 'signature_matches_worker_test_vector' {
    $body = '{"hello":"thế giới"}'
    $headers = New-RequestSignature -Body $body -KeyId 'k1' -Key 'AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA=' -Timestamp 1700000000
    Assert-Equal $headers['X-Report-Key-Id'] 'k1' 'key id header'
    Assert-Equal $headers['X-Report-Timestamp'] '1700000000' 'timestamp header'
    Assert-Equal $headers['X-Report-Signature'] 'a1ef303751bfa35a80ffba19567a172abfdd3047b0c9d36ffd4edd5847ddb9a7' 'matches worker vector'
}

Invoke-TestCase 'signature_covers_exact_utf8_body_bytes' {
    $srv = Start-MockHttpServer
    $tmpDir = Join-Path ([IO.Path]::GetTempPath()) ("vga-send-" + [guid]::NewGuid())
    try {
        $rep = New-SampleTestReport
        $rep.context.notes = 'Báo cáo tiếng Việt: Đủ 18/18 trường — không lỗi!'
        $srv.State.Responses.Enqueue(@{ StatusCode = 201; Body = '{"issue_url":"https://github.com/ngthaihoc/vga-report-sandbox/issues/5"}' })
        $res = Send-Report -Report $rep -Endpoint $srv.Url -KeyId 'k1' -Key $testSignKey -ReportDir $tmpDir -NowUnix 1700000000 -AllowLoopbackHttp
        Assert-Equal $res.Status 'sent' 'sent OK'
        $captured = $srv.State.Requests[0]
        $sha = [System.Security.Cryptography.SHA256]::Create()
        $bodyHashBytes = $sha.ComputeHash($captured.BodyBytes)
        $bodyHashHex = -join ($bodyHashBytes | ForEach-Object { $_.ToString('x2') })
        $hmac = New-Object System.Security.Cryptography.HMACSHA256 (,[Convert]::FromBase64String($testSignKey))
        $expectedSig = -join ($hmac.ComputeHash([System.Text.Encoding]::UTF8.GetBytes("1700000000.$bodyHashHex")) | ForEach-Object { $_.ToString('x2') })
        Assert-Equal $captured.Headers['X-Report-Signature'] $expectedSig 'signature matches exact transmitted UTF-8 bytes'
    } finally {
        Stop-MockHttpServer $srv
        Remove-Item -LiteralPath $tmpDir -Recurse -Force -ErrorAction SilentlyContinue
    }
}

Invoke-TestCase 'clock_skew_401_retries_once_with_server_time' {
    $srv = Start-MockHttpServer
    $tmpDir = Join-Path ([IO.Path]::GetTempPath()) ("vga-send-" + [guid]::NewGuid())
    try {
        $rep = New-SampleTestReport
        $srv.State.Responses.Enqueue(@{ StatusCode = 401; Body = '{"error":"unauthorized","reason":"clock_skew","server_time":1795245000}' })
        $srv.State.Responses.Enqueue(@{ StatusCode = 201; Body = '{"issue_url":"https://github.com/ngthaihoc/vga-report-sandbox/issues/77"}' })
        $res = Send-Report -Report $rep -Endpoint $srv.Url -KeyId 'k1' -Key $testSignKey -ReportDir $tmpDir -NowUnix 1795244000 -AllowLoopbackHttp
        Assert-Equal $res.Status 'sent' 'retried once and succeeded'
        Assert-Equal $res.IssueUrl 'https://github.com/ngthaihoc/vga-report-sandbox/issues/77' 'issue url returned'
        Assert-Equal $srv.State.Requests.Count 2 'exactly 2 requests sent'
        Assert-Equal $srv.State.Requests[1].Headers['X-Report-Timestamp'] '1795245000' 'retry used server_time'
    } finally {
        Stop-MockHttpServer $srv
        Remove-Item -LiteralPath $tmpDir -Recurse -Force -ErrorAction SilentlyContinue
    }
}

Invoke-TestCase 'second_401_returns_rejected_no_loop' {
    $srv = Start-MockHttpServer
    $tmpDir = Join-Path ([IO.Path]::GetTempPath()) ("vga-send-" + [guid]::NewGuid())
    try {
        $rep = New-SampleTestReport
        $srv.State.Responses.Enqueue(@{ StatusCode = 401; Body = '{"error":"unauthorized","reason":"clock_skew","server_time":1795245000}' })
        $srv.State.Responses.Enqueue(@{ StatusCode = 401; Body = '{"error":"unauthorized","reason":"clock_skew","server_time":1795246000}' })
        $srv.State.Responses.Enqueue(@{ StatusCode = 201; Body = '{"issue_url":"https://should.not.reach"}' })
        $res = Send-Report -Report $rep -Endpoint $srv.Url -KeyId 'k1' -Key $testSignKey -ReportDir $tmpDir -NowUnix 1795244000 -AllowLoopbackHttp
        Assert-Equal $res.Status 'rejected' 'second 401 rejected without looping'
        Assert-Equal $srv.State.Requests.Count 2 'stopped after 2 attempts'
    } finally {
        Stop-MockHttpServer $srv
        Remove-Item -LiteralPath $tmpDir -Recurse -Force -ErrorAction SilentlyContinue
    }
}

Invoke-TestCase 'remove_pii_strips_ipv6_without_changing_pci_bdf' {
    foreach ($ip in @('2001:db8:85a3:0:0:8a2e:370:7334', '2001:db8::1', '::', '::1', '::ffff:192.0.2.1', 'fe80::1%12', 'fe80::1%eth0')) {
        Assert-Equal (Remove-Pii -Text "adresse [$ip]") 'adresse [[IPV6]]' "IPv6 stripped: $ip"
    }
    Assert-Equal (Remove-Pii -Text 'PCI 0000:01:00.0 and 00000000:01:00.0') 'PCI 0000:01:00.0 and 00000000:01:00.0' 'PCI BDF unchanged'
    Assert-Equal (Remove-Pii -Text 'URL https://[2001:db8::1]/ and 2001:db8::2.') 'URL https://[[IPV6]]/ and [IPV6].' 'bracket URL and sentence punctuation redacted'
}

# =========================================================================
# P0 Reliability Tests (8 cases)
# =========================================================================

Invoke-TestCase 'profile_ids_match_40hxcore' {
    Assert-Equal (Get-GpuProfileName -VendorId '10DE' -DeviceId '1F0B') 'CMP 40HX (TU106)' '1F0B maps to CMP 40HX'
    Assert-Equal (Get-GpuProfileName -VendorId '10de' -DeviceId '2189') 'CMP 30HX (TU116)' '2189 case-insensitive maps to CMP 30HX'
    Assert-True ($null -eq (Get-GpuProfileName -VendorId '10DE' -DeviceId '1F06')) '1F06 must not map to CMP 40HX'
    Assert-True ($null -eq (Get-GpuProfileName -VendorId '10DE' -DeviceId '1F07')) '1F07 unknown profile returns null'
}

Invoke-TestCase 'cmp40hx_behind_rtx_is_target' {
    function Find-NvidiaSmiExecutable { return 'mock-nvidia-smi.exe' }
    function Invoke-NvidiaSmiRaw {
        param([string[]]$Arguments)
        if ($Arguments -contains '--help-query-gpu') {
            return [pscustomobject]@{ ExitCode = 0; Output = ($expectedNvidia18 -join "`n") }
        }
        $row1 = 'NVIDIA GeForce RTX 2070, 560.94, 90.06.18.80.06, 00000000:01:00.0, 0x1F0710DE, 0x86701043, 8192, 7.5, 3, 3, 16, 16, 35.0, 40.0, 300, 405, 2175, P8'
        $row2 = 'NVIDIA CMP 40HX, 560.94, 90.06.59.00.01, 00000000:02:00.0, 0x1F0B10DE, 0x000010DE, 8192, 7.5, 2, 2, 16, 16, 41.0, 28.0, 300, 405, 1710, P8'
        return [pscustomobject]@{ ExitCode = 0; Output = "$row1`n$row2" }
    }
    $inv = @(
        [pscustomobject]@{
            bdf = [pscustomobject]@{ value = '0000:01:00.0'; source = 'pnp'; unit = $null; status = 'ok' }
            vendor_id = [pscustomobject]@{ value = '10DE'; source = 'pnp'; unit = $null; status = 'ok' }
            device_id = [pscustomobject]@{ value = '1F07'; source = 'pnp'; unit = $null; status = 'ok' }
            subsystem_id = [pscustomobject]@{ value = '86701043'; source = 'pnp'; unit = $null; status = 'ok' }
            revision = [pscustomobject]@{ value = 'A1'; source = 'pnp'; unit = $null; status = 'ok' }
            name = [pscustomobject]@{ value = 'NVIDIA GeForce RTX 2070'; source = 'cim'; unit = $null; status = 'ok' }
            pnp_status = [pscustomobject]@{ value = 'OK'; source = 'pnp'; unit = $null; status = 'ok' }
            driver_version = [pscustomobject]@{ value = '32.0.15.6094'; source = 'cim'; unit = $null; status = 'ok' }
            pcie = [ordered]@{
                max_gen = [pscustomobject]@{ value = 3; source = 'pnp'; unit = 'gen'; status = 'ok' }
                current_gen = [pscustomobject]@{ value = 3; source = 'pnp'; unit = 'gen'; status = 'ok' }
                max_width = [pscustomobject]@{ value = 16; source = 'pnp'; unit = 'lanes'; status = 'ok' }
                current_width = [pscustomobject]@{ value = 16; source = 'pnp'; unit = 'lanes'; status = 'ok' }
            }
        },
        [pscustomobject]@{
            bdf = [pscustomobject]@{ value = '0000:02:00.0'; source = 'pnp'; unit = $null; status = 'ok' }
            vendor_id = [pscustomobject]@{ value = '10DE'; source = 'pnp'; unit = $null; status = 'ok' }
            device_id = [pscustomobject]@{ value = '1F0B'; source = 'pnp'; unit = $null; status = 'ok' }
            subsystem_id = [pscustomobject]@{ value = '000010DE'; source = 'pnp'; unit = $null; status = 'ok' }
            revision = [pscustomobject]@{ value = 'A1'; source = 'pnp'; unit = $null; status = 'ok' }
            name = [pscustomobject]@{ value = 'NVIDIA CMP 40HX'; source = 'cim'; unit = $null; status = 'ok' }
            pnp_status = [pscustomobject]@{ value = 'OK'; source = 'pnp'; unit = $null; status = 'ok' }
            driver_version = [pscustomobject]@{ value = '32.0.15.6094'; source = 'cim'; unit = $null; status = 'ok' }
            pcie = [ordered]@{
                max_gen = [pscustomobject]@{ value = 2; source = 'pnp'; unit = 'gen'; status = 'ok' }
                current_gen = [pscustomobject]@{ value = 2; source = 'pnp'; unit = 'gen'; status = 'ok' }
                max_width = [pscustomobject]@{ value = 16; source = 'pnp'; unit = 'lanes'; status = 'ok' }
                current_width = [pscustomobject]@{ value = 16; source = 'pnp'; unit = 'lanes'; status = 'ok' }
            }
        }
    )
    $nv = Get-NvidiaInfo -Inventory $inv
    Assert-Equal $nv.fields['pci.bus_id'].value '0000:02:00.0' 'CMP 40HX behind RTX selected as target'
    $ctx = [pscustomobject]@{ mod_state = 'stock'; riser = 'direct'; slot = 'cpu_x16'; stage = 'baseline'; notes = '' }
    $rep = New-Report -Inventory $inv -Nvidia $nv -Context $ctx
    Assert-Equal $rep.pcie.max_gen.value 2 'top-level pcie comes from target CMP 40HX'
}

Invoke-TestCase 'device_1f06_not_treated_as_cmp' {
    function Find-NvidiaSmiExecutable { return 'mock-nvidia-smi.exe' }
    function Invoke-NvidiaSmiRaw {
        param([string[]]$Arguments)
        if ($Arguments -contains '--help-query-gpu') {
            return [pscustomobject]@{ ExitCode = 0; Output = ($expectedNvidia18 -join "`n") }
        }
        $row1 = 'NVIDIA GeForce RTX 2070, 560.94, 90.06.18.80.06, 00000000:01:00.0, 0x1F0710DE, 0x86701043, 8192, 7.5, 3, 3, 16, 16, 35.0, 40.0, 300, 405, 2175, P8'
        $row2 = 'NVIDIA GeForce RTX 2060 SUPER, 560.94, 90.06.44.00.01, 00000000:02:00.0, 0x1F0610DE, 0x000010DE, 8192, 7.5, 3, 3, 16, 16, 39.0, 35.0, 300, 405, 1650, P8'
        return [pscustomobject]@{ ExitCode = 0; Output = "$row1`n$row2" }
    }
    $inv = @(
        [pscustomobject]@{
            bdf = [pscustomobject]@{ value = '0000:01:00.0'; source = 'pnp'; unit = $null; status = 'ok' }
            vendor_id = [pscustomobject]@{ value = '10DE'; source = 'pnp'; unit = $null; status = 'ok' }
            device_id = [pscustomobject]@{ value = '1F07'; source = 'pnp'; unit = $null; status = 'ok' }
            subsystem_id = [pscustomobject]@{ value = '86701043'; source = 'pnp'; unit = $null; status = 'ok' }
            revision = [pscustomobject]@{ value = 'A1'; source = 'pnp'; unit = $null; status = 'ok' }
            name = [pscustomobject]@{ value = 'NVIDIA GeForce RTX 2070'; source = 'cim'; unit = $null; status = 'ok' }
            pnp_status = [pscustomobject]@{ value = 'OK'; source = 'pnp'; unit = $null; status = 'ok' }
            driver_version = [pscustomobject]@{ value = '32.0.15.6094'; source = 'cim'; unit = $null; status = 'ok' }
        },
        [pscustomobject]@{
            bdf = [pscustomobject]@{ value = '0000:02:00.0'; source = 'pnp'; unit = $null; status = 'ok' }
            vendor_id = [pscustomobject]@{ value = '10DE'; source = 'pnp'; unit = $null; status = 'ok' }
            device_id = [pscustomobject]@{ value = '1F06'; source = 'pnp'; unit = $null; status = 'ok' }
            subsystem_id = [pscustomobject]@{ value = '000010DE'; source = 'pnp'; unit = $null; status = 'ok' }
            revision = [pscustomobject]@{ value = 'A1'; source = 'pnp'; unit = $null; status = 'ok' }
            name = [pscustomobject]@{ value = 'NVIDIA GeForce RTX 2060 SUPER'; source = 'cim'; unit = $null; status = 'ok' }
            pnp_status = [pscustomobject]@{ value = 'OK'; source = 'pnp'; unit = $null; status = 'ok' }
            driver_version = [pscustomobject]@{ value = '32.0.15.6094'; source = 'cim'; unit = $null; status = 'ok' }
        }
    )
    $nv = Get-NvidiaInfo -Inventory $inv
    Assert-Equal $nv.fields['pci.bus_id'].value '0000:01:00.0' '1F06 must not take priority over first 10DE'
}

Invoke-TestCase 'explicit_target_bdf_overrides_auto' {
    function Find-NvidiaSmiExecutable { return 'mock-nvidia-smi.exe' }
    function Invoke-NvidiaSmiRaw {
        param([string[]]$Arguments)
        if ($Arguments -contains '--help-query-gpu') {
            return [pscustomobject]@{ ExitCode = 0; Output = ($expectedNvidia18 -join "`n") }
        }
        $row1 = 'NVIDIA GeForce RTX 2070, 560.94, 90.06.18.80.06, 00000000:01:00.0, 0x1F0710DE, 0x86701043, 8192, 7.5, 3, 3, 16, 16, 35.0, 40.0, 300, 405, 2175, P8'
        $row2 = 'NVIDIA CMP 30HX, 560.94, 90.16.46.00.01, 00000000:08:00.0, 0x218910DE, 0x000010DE, 6144, 7.5, 2, 2, 16, 16, 44.0, 26.0, 300, 405, 1785, P8'
        return [pscustomobject]@{ ExitCode = 0; Output = "$row1`n$row2" }
    }
    $inv = @(
        [pscustomobject]@{
            bdf = [pscustomobject]@{ value = '0000:01:00.0'; source = 'pnp'; unit = $null; status = 'ok' }
            vendor_id = [pscustomobject]@{ value = '10DE'; source = 'pnp'; unit = $null; status = 'ok' }
            device_id = [pscustomobject]@{ value = '1F07'; source = 'pnp'; unit = $null; status = 'ok' }
            subsystem_id = [pscustomobject]@{ value = '86701043'; source = 'pnp'; unit = $null; status = 'ok' }
            revision = [pscustomobject]@{ value = 'A1'; source = 'pnp'; unit = $null; status = 'ok' }
            name = [pscustomobject]@{ value = 'NVIDIA GeForce RTX 2070'; source = 'cim'; unit = $null; status = 'ok' }
            pnp_status = [pscustomobject]@{ value = 'OK'; source = 'pnp'; unit = $null; status = 'ok' }
            driver_version = [pscustomobject]@{ value = '32.0.15.6094'; source = 'cim'; unit = $null; status = 'ok' }
            pcie = [ordered]@{
                max_gen = [pscustomobject]@{ value = 3; source = 'pnp'; unit = 'gen'; status = 'ok' }
                current_gen = [pscustomobject]@{ value = 3; source = 'pnp'; unit = 'gen'; status = 'ok' }
                max_width = [pscustomobject]@{ value = 16; source = 'pnp'; unit = 'lanes'; status = 'ok' }
                current_width = [pscustomobject]@{ value = 16; source = 'pnp'; unit = 'lanes'; status = 'ok' }
            }
        },
        [pscustomobject]@{
            bdf = [pscustomobject]@{ value = '0000:08:00.0'; source = 'pnp'; unit = $null; status = 'ok' }
            vendor_id = [pscustomobject]@{ value = '10DE'; source = 'pnp'; unit = $null; status = 'ok' }
            device_id = [pscustomobject]@{ value = '2189'; source = 'pnp'; unit = $null; status = 'ok' }
            subsystem_id = [pscustomobject]@{ value = '000010DE'; source = 'pnp'; unit = $null; status = 'ok' }
            revision = [pscustomobject]@{ value = 'A1'; source = 'pnp'; unit = $null; status = 'ok' }
            name = [pscustomobject]@{ value = 'NVIDIA CMP 30HX'; source = 'cim'; unit = $null; status = 'ok' }
            pnp_status = [pscustomobject]@{ value = 'OK'; source = 'pnp'; unit = $null; status = 'ok' }
            driver_version = [pscustomobject]@{ value = '32.0.15.6094'; source = 'cim'; unit = $null; status = 'ok' }
            pcie = [ordered]@{
                max_gen = [pscustomobject]@{ value = 2; source = 'pnp'; unit = 'gen'; status = 'ok' }
                current_gen = [pscustomobject]@{ value = 2; source = 'pnp'; unit = 'gen'; status = 'ok' }
                max_width = [pscustomobject]@{ value = 16; source = 'pnp'; unit = 'lanes'; status = 'ok' }
                current_width = [pscustomobject]@{ value = 16; source = 'pnp'; unit = 'lanes'; status = 'ok' }
            }
        }
    )
    $nv = Get-NvidiaInfo -Inventory $inv -TargetBdf '0000:01:00.0'
    Assert-Equal $nv.fields['pci.bus_id'].value '0000:01:00.0' 'explicit TargetBdf picks RTX over CMP'
    $ctx = [pscustomobject]@{ mod_state = 'stock'; riser = 'direct'; slot = 'cpu_x16'; stage = 'baseline'; notes = '' }
    $rep = New-Report -Inventory $inv -Nvidia $nv -Context $ctx -TargetBdf '0000:01:00.0'
    Assert-Equal $rep.pcie.max_gen.value 3 'top-level pcie matches explicit TargetBdf'
}

Invoke-TestCase 'unknown_target_bdf_falls_back_to_auto' {
    function Find-NvidiaSmiExecutable { return 'mock-nvidia-smi.exe' }
    function Invoke-NvidiaSmiRaw {
        param([string[]]$Arguments)
        if ($Arguments -contains '--help-query-gpu') {
            return [pscustomobject]@{ ExitCode = 0; Output = ($expectedNvidia18 -join "`n") }
        }
        $row1 = 'NVIDIA GeForce RTX 2070, 560.94, 90.06.18.80.06, 00000000:01:00.0, 0x1F0710DE, 0x86701043, 8192, 7.5, 3, 3, 16, 16, 35.0, 40.0, 300, 405, 2175, P8'
        $row2 = 'NVIDIA CMP 30HX, 560.94, 90.16.46.00.01, 00000000:08:00.0, 0x218910DE, 0x000010DE, 6144, 7.5, 2, 2, 16, 16, 44.0, 26.0, 300, 405, 1785, P8'
        return [pscustomobject]@{ ExitCode = 0; Output = "$row1`n$row2" }
    }
    $inv = @(
        [pscustomobject]@{
            bdf = [pscustomobject]@{ value = '0000:01:00.0'; source = 'pnp'; unit = $null; status = 'ok' }
            vendor_id = [pscustomobject]@{ value = '10DE'; source = 'pnp'; unit = $null; status = 'ok' }
            device_id = [pscustomobject]@{ value = '1F07'; source = 'pnp'; unit = $null; status = 'ok' }
            subsystem_id = [pscustomobject]@{ value = '86701043'; source = 'pnp'; unit = $null; status = 'ok' }
            revision = [pscustomobject]@{ value = 'A1'; source = 'pnp'; unit = $null; status = 'ok' }
            name = [pscustomobject]@{ value = 'NVIDIA GeForce RTX 2070'; source = 'cim'; unit = $null; status = 'ok' }
            pnp_status = [pscustomobject]@{ value = 'OK'; source = 'pnp'; unit = $null; status = 'ok' }
            driver_version = [pscustomobject]@{ value = '32.0.15.6094'; source = 'cim'; unit = $null; status = 'ok' }
        },
        [pscustomobject]@{
            bdf = [pscustomobject]@{ value = '0000:08:00.0'; source = 'pnp'; unit = $null; status = 'ok' }
            vendor_id = [pscustomobject]@{ value = '10DE'; source = 'pnp'; unit = $null; status = 'ok' }
            device_id = [pscustomobject]@{ value = '2189'; source = 'pnp'; unit = $null; status = 'ok' }
            subsystem_id = [pscustomobject]@{ value = '000010DE'; source = 'pnp'; unit = $null; status = 'ok' }
            revision = [pscustomobject]@{ value = 'A1'; source = 'pnp'; unit = $null; status = 'ok' }
            name = [pscustomobject]@{ value = 'NVIDIA CMP 30HX'; source = 'cim'; unit = $null; status = 'ok' }
            pnp_status = [pscustomobject]@{ value = 'OK'; source = 'pnp'; unit = $null; status = 'ok' }
            driver_version = [pscustomobject]@{ value = '32.0.15.6094'; source = 'cim'; unit = $null; status = 'ok' }
        }
    )
    $nv = Get-NvidiaInfo -Inventory $inv -TargetBdf '0000:09:00.0'
    Assert-Equal $nv.fields['pci.bus_id'].value '0000:08:00.0' 'unknown TargetBdf falls back to CMP auto-selection'
}

Invoke-TestCase 'target_without_nvidia_row_does_not_borrow_other_gpu' {
    function Find-NvidiaSmiExecutable { return 'mock-nvidia-smi.exe' }
    function Invoke-NvidiaSmiRaw {
        param([string[]]$Arguments)
        if ($Arguments -contains '--help-query-gpu') {
            return [pscustomobject]@{ ExitCode = 0; Output = ($expectedNvidia18 -join "`n") }
        }
        # Only RTX has an nvidia-smi row; CMP at 0000:02:00.0 is missing from nvidia-smi
        $row1 = 'NVIDIA GeForce RTX 2070, 560.94, 90.06.18.80.06, 00000000:01:00.0, 0x1F0710DE, 0x86701043, 8192, 7.5, 3, 3, 16, 16, 35.0, 40.0, 300, 405, 2175, P8'
        return [pscustomobject]@{ ExitCode = 0; Output = $row1 }
    }
    $inv = @(
        [pscustomobject]@{
            bdf = [pscustomobject]@{ value = '0000:01:00.0'; source = 'pnp'; unit = $null; status = 'ok' }
            vendor_id = [pscustomobject]@{ value = '10DE'; source = 'pnp'; unit = $null; status = 'ok' }
            device_id = [pscustomobject]@{ value = '1F07'; source = 'pnp'; unit = $null; status = 'ok' }
            subsystem_id = [pscustomobject]@{ value = '86701043'; source = 'pnp'; unit = $null; status = 'ok' }
            revision = [pscustomobject]@{ value = 'A1'; source = 'pnp'; unit = $null; status = 'ok' }
            name = [pscustomobject]@{ value = 'NVIDIA GeForce RTX 2070'; source = 'cim'; unit = $null; status = 'ok' }
            pnp_status = [pscustomobject]@{ value = 'OK'; source = 'pnp'; unit = $null; status = 'ok' }
            driver_version = [pscustomobject]@{ value = '32.0.15.6094'; source = 'cim'; unit = $null; status = 'ok' }
        },
        [pscustomobject]@{
            bdf = [pscustomobject]@{ value = '0000:02:00.0'; source = 'pnp'; unit = $null; status = 'ok' }
            vendor_id = [pscustomobject]@{ value = '10DE'; source = 'pnp'; unit = $null; status = 'ok' }
            device_id = [pscustomobject]@{ value = '1F0B'; source = 'pnp'; unit = $null; status = 'ok' }
            subsystem_id = [pscustomobject]@{ value = '000010DE'; source = 'pnp'; unit = $null; status = 'ok' }
            revision = [pscustomobject]@{ value = 'A1'; source = 'pnp'; unit = $null; status = 'ok' }
            name = [pscustomobject]@{ value = 'NVIDIA CMP 40HX'; source = 'cim'; unit = $null; status = 'ok' }
            pnp_status = [pscustomobject]@{ value = 'Error'; source = 'pnp'; unit = $null; status = 'ok' }
            driver_version = [pscustomobject]@{ value = $null; source = 'cim'; unit = $null; status = 'unsupported' }
        }
    )
    $nv = Get-NvidiaInfo -Inventory $inv
    Assert-Equal $nv.complete $false 'target without nvidia row is not complete'
    Assert-Equal $nv.fields['name'].status 'unsupported' 'missing target nvidia block marked unsupported'
    Assert-True ($nv.fields['pci.bus_id'].value -ne '0000:01:00.0') 'must not borrow RTX bus_id'
    $ctx = [pscustomobject]@{ mod_state = 'stock'; riser = 'direct'; slot = 'cpu_x16'; stage = 'baseline'; notes = '' }
    $rep = New-Report -Inventory $inv -Nvidia $nv -Context $ctx
    $json = $rep | ConvertTo-Json -Depth 12
    $tmp = Join-Path ([IO.Path]::GetTempPath()) ("vga-p0-validate-" + [guid]::NewGuid() + ".json")
    try {
        [IO.File]::WriteAllText($tmp, $json, (New-Object Text.UTF8Encoding($false)))
        $nodeOut = & node -e "const fs=require('fs'), r=require(process.argv[1]), d=JSON.parse(fs.readFileSync(process.argv[2],'utf8')); const v=r.validateReport(d), p=r.findPii(d); if(!v.ok || p.length){ console.log(JSON.stringify({v,p})); process.exit(1); }" $reportCjsPath $tmp
        Assert-Equal $LASTEXITCODE 0 "Node schema validation failed: $nodeOut"
    } finally {
        Remove-Item -LiteralPath $tmp -Force -ErrorAction SilentlyContinue
    }
}

Invoke-TestCase 'nvidia_current_gen_query_uses_advertised_gpu_alias' {
    function Find-NvidiaSmiExecutable { return 'mock-nvidia-smi.exe' }
    $script:QueriedFields = @()
    $script:SupportedFields = @('pci.bus_id', 'pcie.link.gen.max', 'pcie.link.gen.gpucurrent', 'pcie.link.width.max', 'pcie.link.width.current')
    function Invoke-NvidiaSmiRaw {
        param([string[]]$Arguments)
        if ($Arguments -contains '--help-query-gpu') {
            return [pscustomobject]@{ ExitCode = 0; Output = (($script:SupportedFields | ForEach-Object { '"' + $_ + '"' }) -join "`n") }
        }
        $queryArg = $Arguments | Where-Object { $_ -like '--query-gpu=*' } | Select-Object -First 1
        if ($queryArg) {
            $fields = ($queryArg -replace '^--query-gpu=', '') -split ','
            $script:QueriedFields += ,$fields
            if (@($fields | Where-Object { $script:SupportedFields -notcontains $_ }).Count -eq 0) {
                $values = foreach ($field in $fields) {
                    switch ($field) {
                        'pci.bus_id' { '00000000:03:00.0' }
                        'pcie.link.gen.max' { '2' }
                        'pcie.link.gen.gpucurrent' { '2' }
                        'pcie.link.width.max' { '16' }
                        'pcie.link.width.current' { '16' }
                        default { 'N/A' }
                    }
                }
                return [pscustomobject]@{ ExitCode = 0; Output = ($values -join ', ') }
            }
            return [pscustomobject]@{ ExitCode = 1; Output = 'Field not supported' }
        }
        return [pscustomobject]@{ ExitCode = 1; Output = '' }
    }
    $inv = @([pscustomobject]@{
        bdf = [pscustomobject]@{ value = '0000:03:00.0'; source = 'pnp'; unit = $null; status = 'ok' }
        vendor_id = [pscustomobject]@{ value = '10DE'; source = 'pnp'; unit = $null; status = 'ok' }
        device_id = [pscustomobject]@{ value = '2189'; source = 'pnp'; unit = $null; status = 'ok' }
    })
    $nv = Get-NvidiaInfo -Inventory $inv
    Assert-True ([bool](@($script:QueriedFields | Where-Object { $_ -contains 'pcie.link.gen.gpucurrent' }).Count)) 'advertised current-generation alias queried'
    Assert-Equal $nv.fields['pcie.link.gen.gpucurrent'].value 2 'current-generation alias parsed into schema field'
}

Invoke-TestCase 'pcie_diagnostics_keep_idle_gen1_and_explicit_driver_evidence_separate' {
    $inv = @([pscustomobject]@{
        bdf = [pscustomobject]@{ value = '0000:03:00.0'; source = 'pnp'; unit = $null; status = 'ok' }
        vendor_id = [pscustomobject]@{ value = '10DE'; source = 'pnp'; unit = $null; status = 'ok' }
        device_id = [pscustomobject]@{ value = '2189'; source = 'pnp'; unit = $null; status = 'ok' }
        subsystem_id = [pscustomobject]@{ value = '000010DE'; source = 'pnp'; unit = $null; status = 'ok' }
        revision = [pscustomobject]@{ value = 'A1'; source = 'pnp'; unit = $null; status = 'ok' }
        name = [pscustomobject]@{ value = 'NVIDIA CMP 30HX'; source = 'cim'; unit = $null; status = 'ok' }
        pnp_status = [pscustomobject]@{ value = 'Error'; source = 'pnp'; unit = $null; status = 'ok' }
        profile = (Get-GpuProfileDetails -VendorId '10DE' -DeviceId '2189')
        driver_version = [pscustomobject]@{ value = '32.0.15.6094'; source = 'cim'; unit = $null; status = 'ok' }
        driver = [ordered]@{ problem_code = [pscustomobject]@{ value = 43; source = 'pnp'; unit = $null; status = 'ok' } }
        pcie = [ordered]@{
            max_gen = [pscustomobject]@{ value = 1; source = 'pnp'; unit = 'gen'; status = 'ok' }
            current_gen = [pscustomobject]@{ value = 1; source = 'pnp'; unit = 'gen'; status = 'ok' }
            max_width = [pscustomobject]@{ value = 16; source = 'pnp'; unit = 'lanes'; status = 'ok' }
            current_width = [pscustomobject]@{ value = 16; source = 'pnp'; unit = 'lanes'; status = 'ok' }
        }
    })
    $nvFields = [ordered]@{
        'pcie.link.gen.max' = [pscustomobject]@{ value = 1; source = 'nvidia-smi'; unit = 'gen'; status = 'ok' }
        'pcie.link.gen.gpucurrent' = [pscustomobject]@{ value = 1; source = 'nvidia-smi'; unit = 'gen'; status = 'ok' }
        'pcie.link.width.max' = [pscustomobject]@{ value = 16; source = 'nvidia-smi'; unit = 'lanes'; status = 'ok' }
        'pcie.link.width.current' = [pscustomobject]@{ value = 16; source = 'nvidia-smi'; unit = 'lanes'; status = 'ok' }
    }
    $report = [pscustomobject]@{
        target_bdf = '0000:03:00.0'
        gpus = $inv
        pcie = $inv[0].pcie
        nvidia = [pscustomobject]@{ fields = $nvFields }
        legacy_status = [pscustomobject]@{ present = $false; status_code = 'NONE'; error_code = 'NONE' }
    }
    $idleSummary = @(Get-PcieSourceWarnings -Report $report -Lang 'vi') -join "`n"
    Assert-True ($idleSummary.Contains('Chẩn đoán PCIe: Driver: PnP problem code 43')) 'PnP driver problem is reported as evidence, not root cause'
    Assert-True ($idleSummary.Contains('Chẩn đoán PCIe: Capability: reported maximum is below target Gen2')) 'reported max below target is separated from current speed'
    Assert-True ($idleSummary.Contains('idle downclock is possible')) 'idle current link explicitly remains inconclusive'
    Assert-True (-not $idleSummary.Contains('all 0 recorded load samples')) 'idle-only report does not claim a load result'
    Assert-True (-not $idleSummary.Contains('DRV_FAIL')) 'PnP problem code does not imply explicit DRV_FAIL'

    $report.legacy_status = [pscustomobject]@{ present = $true; status_code = 'DRV_FAIL'; error_code = 'THROTTLESTOP_DRIVER_FAILED' }
    $explicitFailure = @(Get-PcieSourceWarnings -Report $report -Lang 'vi') -join "`n"
    Assert-True ($explicitFailure.Contains('explicitly reports DRV_FAIL')) 'explicit legacy status is surfaced as driver failure evidence'
}

Invoke-TestCase 'summary_warns_gen_conflict_and_basic_wording' {
    function Find-NvidiaSmiExecutable { return 'mock-nvidia-smi.exe' }
    function Invoke-NvidiaSmiRaw {
        param([string[]]$Arguments)
        if ($Arguments -contains '--help-query-gpu') {
            return [pscustomobject]@{ ExitCode = 0; Output = ($expectedNvidia18 -join "`n") }
        }
        return [pscustomobject]@{
            ExitCode = 0
            Output = 'NVIDIA GeForce RTX 2070, 621.01, 90.06.18.80.06, 00000000:01:00.0, 0x1F0710DE, 0x86701043, 8192, 7.5, 3, 3, 16, 16, 35.7, 40.04, 300, 405, 2175, P8'
        }
    }
    $invConflict = @([pscustomobject]@{
        bdf = [pscustomobject]@{ value = '0000:01:00.0'; source = 'pnp'; unit = $null; status = 'ok' }
        vendor_id = [pscustomobject]@{ value = '10DE'; source = 'pnp'; unit = $null; status = 'ok' }
        device_id = [pscustomobject]@{ value = '1F07'; source = 'pnp'; unit = $null; status = 'ok' }
        subsystem_id = [pscustomobject]@{ value = '86701043'; source = 'pnp'; unit = $null; status = 'ok' }
        revision = [pscustomobject]@{ value = 'A1'; source = 'pnp'; unit = $null; status = 'ok' }
        name = [pscustomobject]@{ value = 'NVIDIA GeForce RTX 2070'; source = 'cim'; unit = $null; status = 'ok' }
        pnp_status = [pscustomobject]@{ value = 'OK'; source = 'pnp'; unit = $null; status = 'ok' }
        driver_version = [pscustomobject]@{ value = '32.0.16.2101'; source = 'cim'; unit = $null; status = 'ok' }
        pcie = [ordered]@{
            max_gen = [pscustomobject]@{ value = 3; source = 'pnp'; unit = 'gen'; status = 'ok' }
            current_gen = [pscustomobject]@{ value = 1; source = 'pnp'; unit = 'gen'; status = 'ok' }
            max_width = [pscustomobject]@{ value = 16; source = 'pnp'; unit = 'lanes'; status = 'ok' }
            current_width = [pscustomobject]@{ value = 16; source = 'pnp'; unit = 'lanes'; status = 'ok' }
        }
    })
    $nv = Get-NvidiaInfo -Inventory $invConflict
    $ctx = [pscustomobject]@{ mod_state = 'stock'; riser = 'direct'; slot = 'cpu_x16'; stage = 'baseline'; notes = '' }
    $repConflict = New-Report -Inventory $invConflict -Nvidia $nv -Context $ctx
    $sumConflict = Format-VietnameseSummary -Report $repConflict
    Assert-True ($sumConflict.Contains('Gen1 ×16')) 'normalized Gen1 ×16 in summary'
    Assert-True ($sumConflict.Contains('Gen3 ×16')) 'normalized Gen3 ×16 in summary'
    Assert-True ($sumConflict.Contains('Cảnh báo: PnP')) 'conflict warning rendered'
    Assert-True ($sumConflict.Contains('NVIDIA cơ bản')) 'basic wording rendered'
    Assert-True ($sumConflict.Contains('18/18')) '18/18 count rendered'

    $invSame = @([pscustomobject]@{
        bdf = [pscustomobject]@{ value = '0000:01:00.0'; source = 'pnp'; unit = $null; status = 'ok' }
        vendor_id = [pscustomobject]@{ value = '10DE'; source = 'pnp'; unit = $null; status = 'ok' }
        device_id = [pscustomobject]@{ value = '1F07'; source = 'pnp'; unit = $null; status = 'ok' }
        subsystem_id = [pscustomobject]@{ value = '86701043'; source = 'pnp'; unit = $null; status = 'ok' }
        revision = [pscustomobject]@{ value = 'A1'; source = 'pnp'; unit = $null; status = 'ok' }
        name = [pscustomobject]@{ value = 'NVIDIA GeForce RTX 2070'; source = 'cim'; unit = $null; status = 'ok' }
        pnp_status = [pscustomobject]@{ value = 'OK'; source = 'pnp'; unit = $null; status = 'ok' }
        driver_version = [pscustomobject]@{ value = '32.0.16.2101'; source = 'cim'; unit = $null; status = 'ok' }
        pcie = [ordered]@{
            max_gen = [pscustomobject]@{ value = 3; source = 'pnp'; unit = 'gen'; status = 'ok' }
            current_gen = [pscustomobject]@{ value = 3; source = 'pnp'; unit = 'gen'; status = 'ok' }
            max_width = [pscustomobject]@{ value = 16; source = 'pnp'; unit = 'lanes'; status = 'ok' }
            current_width = [pscustomobject]@{ value = 16; source = 'pnp'; unit = 'lanes'; status = 'ok' }
        }
    })
    $repSame = New-Report -Inventory $invSame -Nvidia $nv -Context $ctx
    $sumSame = Format-VietnameseSummary -Report $repSame
    Assert-True (-not $sumSame.Contains('Cảnh báo: PnP')) 'no conflict warning when PnP matches nvidia-smi'
}

Invoke-TestCase 'summary_driver_missing_fields_shows_count' {
    function Find-NvidiaSmiExecutable { return 'mock-nvidia-smi.exe' }
    function Invoke-NvidiaSmiRaw {
        param([string[]]$Arguments)
        if ($Arguments -contains '--help-query-gpu') {
            return [pscustomobject]@{ ExitCode = 0; Output = ($expectedNvidia18 -join "`n") }
        }
        return [pscustomobject]@{
            ExitCode = 0
            Output = 'NVIDIA CMP 30HX, 560.94, 90.16.46.00.01, 00000000:07:00.0, 0x218910DE, 0x000010DE, 6144, [N/A], 2, 2, 16, 16, 42.0, 25.5, 300, 405, 1785, P8'
        }
    }
    $inv = @([pscustomobject]@{
        bdf = [pscustomobject]@{ value = '0000:07:00.0'; source = 'pnp'; unit = $null; status = 'ok' }
        vendor_id = [pscustomobject]@{ value = '10DE'; source = 'pnp'; unit = $null; status = 'ok' }
        device_id = [pscustomobject]@{ value = '2189'; source = 'pnp'; unit = $null; status = 'ok' }
        subsystem_id = [pscustomobject]@{ value = '000010DE'; source = 'pnp'; unit = $null; status = 'ok' }
        revision = [pscustomobject]@{ value = 'A1'; source = 'pnp'; unit = $null; status = 'ok' }
        name = [pscustomobject]@{ value = 'NVIDIA CMP 30HX'; source = 'cim'; unit = $null; status = 'ok' }
        pnp_status = [pscustomobject]@{ value = 'OK'; source = 'pnp'; unit = $null; status = 'ok' }
        driver_version = [pscustomobject]@{ value = '32.0.15.6094'; source = 'cim'; unit = $null; status = 'ok' }
    })
    $nv = Get-NvidiaInfo -Inventory $inv
    $ctx = [pscustomobject]@{ mod_state = 'stock'; riser = 'direct'; slot = 'cpu_x16'; stage = 'baseline'; notes = '' }
    $rep = New-Report -Inventory $inv -Nvidia $nv -Context $ctx
    $sum = Format-VietnameseSummary -Report $rep
    Assert-True ($sum.Contains('17/18')) 'summary shows 17/18 when 1 field is N/A'
}

# =========================================================================
# P1 Schema v2 & Basic Collector Tests (6 cases)
# =========================================================================

Invoke-TestCase 'p1_profiles_cover_p106_p100_and_flag_ambiguous_p100_name' {
    $p106 = Get-GpuProfileDetails -VendorId '10DE' -DeviceId '1C07' -Name 'NVIDIA P106-100'
    Assert-Equal $p106.name 'P106-100 (GP106)' '1C07 profile name'
    Assert-Equal $p106.category 'mining' '1C07 category'
    Assert-Equal $p106.tensor_applicable 'no' 'Pascal tensor not applicable'

    $p106090 = Get-GpuProfileDetails -VendorId '10DE' -DeviceId '1C09' -Name 'P106-090'
    Assert-Equal $p106090.name 'P106-090 (GP106)' '1C09 profile name'

    $p100 = Get-GpuProfileDetails -VendorId '10DE' -DeviceId '15F8' -Name 'Tesla P100-PCIE-16GB'
    Assert-Equal $p100.name 'Tesla P100 PCIe 16GB (GP100)' '15F8 profile name'
    Assert-Equal $p100.target_pcie_gen 3 'P100 target Gen3'
    Assert-Equal $p100.tensor_applicable 'no' 'P100 Pascal tensor not applicable'

    $p100sxm2 = Get-GpuProfileDetails -VendorId '10DE' -DeviceId '15F9' -Name 'Tesla P100-SXM2-16GB'
    Assert-Equal $p100sxm2.name 'Tesla P100 SXM2 (GP100)' '15F9 profile name'

    $ambig = Get-GpuProfileDetails -VendorId '10DE' -DeviceId '9999' -Name 'NVIDIA P100 Custom'
    Assert-True ($null -eq $ambig.name) 'unknown ID must not assume Tesla P100'
    Assert-True ($ambig.identity_note -match 'P100') 'ambiguous P100 name flagged'
}

Invoke-TestCase 'p1_faulty_gpu_property_does_not_drop_healthy_gpu' {
    function Get-RawCimDisplayDevices {
        return @(
            [pscustomobject]@{ Name = 'Healthy CMP 40HX'; PNPDeviceID = 'PCI\VEN_10DE&DEV_1F0B&SUBSYS_000010DE&REV_A1\4&2222&0&0009'; DriverVersion = '32.0.15.6094'; Status = 'OK'; ConfigManagerErrorCode = 0 }
        )
    }
    function Get-RawPnpDisplayDevices {
        return @(
            [pscustomobject]@{ InstanceId = 'PCI\VEN_1002&DEV_1638&SUBSYS_88091043&REV_C9\4&1111&0&0041'; FriendlyName = 'Faulty GPU'; Status = 'Error' },
            [pscustomobject]@{ InstanceId = 'PCI\VEN_10DE&DEV_1F0B&SUBSYS_000010DE&REV_A1\4&2222&0&0009'; FriendlyName = 'NVIDIA CMP 40HX'; Status = 'OK' }
        )
    }
    function Get-RawPnpDeviceProperties {
        param([string]$InstanceId)
        if ($InstanceId -like '*VEN_1002*') {
            throw 'Simulated PnP device property failure'
        }
        return @(
            [pscustomobject]@{ KeyName = 'DEVPKEY_Device_BusNumber'; Data = 2 },
            [pscustomobject]@{ KeyName = 'DEVPKEY_Device_Address'; Data = 0 },
            [pscustomobject]@{ KeyName = 'DEVPKEY_Device_DriverProvider'; Data = 'NVIDIA' },
            [pscustomobject]@{ KeyName = 'DEVPKEY_Device_DriverInfPath'; Data = 'C:\Windows\INF\oem99.inf' },
            [pscustomobject]@{ KeyName = 'DEVPKEY_Device_Service'; Data = 'nvlddmkm' },
            [pscustomobject]@{ KeyName = 'DEVPKEY_Device_ProblemCode'; Data = 0 },
            [pscustomobject]@{ KeyName = 'DEVPKEY_Device_LocationPaths'; Data = @('PCIROOT(0)#PCI(0101)#PCI(0000)') },
            [pscustomobject]@{ KeyName = 'DEVPKEY_PciDevice_MaxLinkSpeed'; Data = 2 },
            [pscustomobject]@{ KeyName = 'DEVPKEY_PciDevice_CurrentLinkSpeed'; Data = 2 },
            [pscustomobject]@{ KeyName = 'DEVPKEY_PciDevice_MaxLinkWidth'; Data = 16 },
            [pscustomobject]@{ KeyName = 'DEVPKEY_PciDevice_CurrentLinkWidth'; Data = 16 }
        )
    }

    $inv = @(Get-VgaInventory)
    Assert-Equal $inv.Count 2 'both GPUs retained even when one fails PnP property read'
    $faulty = $inv | Where-Object { $_.vendor_id.value -eq '1002' } | Select-Object -First 1
    $healthy = $inv | Where-Object { $_.vendor_id.value -eq '10DE' } | Select-Object -First 1
    Assert-Equal $faulty.bdf.status 'error' 'faulty GPU records error status'
    Assert-Equal $healthy.bdf.value '0000:02:00.0' 'healthy GPU still parsed'
    Assert-Equal $healthy.driver.inf_name.value 'oem99.inf' 'INF stripped to filename only'
    Assert-Equal $healthy.driver.provider.value 'NVIDIA' 'driver provider populated'
    Assert-Equal $healthy.driver.problem_code.value 0 'problem_code populated'
    Assert-Equal $healthy.profile.name 'CMP 40HX (TU106)' 'profile attached to GPU'
}

Invoke-TestCase 'p1_security_and_boot_fields_handle_supported_and_unsupported' {
    function Get-RawSecurityState {
        return [pscustomobject]@{
            BootMode        = 'Legacy'
            SecureBootState = $null
            HvciEnabled     = $null
            HvciStatus      = 'permission_denied'
            TestSigning     = $false
        }
    }
    $secLegacy = Get-SecurityAndBootInfo
    Assert-Equal $secLegacy.boot_mode.value 'Legacy' 'Legacy boot mode'
    Assert-Equal $secLegacy.secure_boot.status 'unsupported' 'Secure Boot unsupported on Legacy BIOS'
    Assert-True ($null -eq $secLegacy.secure_boot.value) 'Secure Boot null on unsupported'
    Assert-Equal $secLegacy.hvci_running.status 'permission_denied' 'HVCI permission_denied preserved'
    Assert-Equal $secLegacy.test_signing.value $false 'TestSigning false'

    function Get-RawSecurityState {
        return [pscustomobject]@{
            BootMode        = 'UEFI'
            SecureBootState = 1
            HvciEnabled     = $true
            HvciStatus      = 'ok'
            TestSigning     = $true
        }
    }
    $secUefi = Get-SecurityAndBootInfo
    Assert-Equal $secUefi.boot_mode.value 'UEFI' 'UEFI boot mode'
    Assert-Equal $secUefi.secure_boot.value $true 'Secure Boot enabled'
    Assert-Equal $secUefi.hvci_running.value $true 'HVCI running'
    Assert-Equal $secUefi.test_signing.value $true 'TestSigning true'
}

Invoke-TestCase 'p1_nvidia_extended_power_and_throttle_parsed_without_breaking_basic_18' {
    function Find-NvidiaSmiExecutable { return 'mock-nvidia-smi.exe' }
    function Invoke-NvidiaSmiRaw {
        param([string[]]$Arguments)
        if ($Arguments -contains '--help-query-gpu') {
            $allHelp = $expectedNvidia18 + @(
                'power.limit','enforced.power.limit','power.default_limit','power.min_limit','power.max_limit',
                'temperature.gpu.tlimit','temperature.memory','fan.speed','utilization.gpu','utilization.memory',
                'memory.used','memory.free','ecc.mode.current','clocks_event_reasons.active',
                'clocks_event_reasons.sw_power_cap','clocks_event_reasons.hw_slowdown',
                'clocks_event_reasons.hw_thermal_slowdown','clocks_event_reasons.hw_power_brake_slowdown'
            )
            return [pscustomobject]@{ ExitCode = 0; Output = ($allHelp -join "`n") }
        }
        $q = ($Arguments | Where-Object { $_ -like '--query-gpu=*' }) -replace '^--query-gpu=', ''
        if ($q -match 'enforced\.power\.limit') {
            return [pscustomobject]@{
                ExitCode = 0
                Output = '00000000:07:00.0, 125.00, 120.00, 125.00, 100.00, 130.00, 44, [N/A], 35, 10, 5, 256, 5888, [N/A], 0x0000000000000004, Active, Not Active, Not Active, Not Active'
            }
        }
        return [pscustomobject]@{
            ExitCode = 0
            Output = 'NVIDIA CMP 30HX, 560.94, 90.16.46.00.01, 00000000:07:00.0, 0x218910DE, 0x000010DE, 6144, 7.5, 2, 2, 16, 16, 42.0, 25.5, 300, 405, 1785, P8'
        }
    }
    $inv = @([pscustomobject]@{
        bdf = [pscustomobject]@{ value = '0000:07:00.0'; source = 'pnp'; unit = $null; status = 'ok' }
        vendor_id = [pscustomobject]@{ value = '10DE'; source = 'pnp'; unit = $null; status = 'ok' }
        device_id = [pscustomobject]@{ value = '2189'; source = 'pnp'; unit = $null; status = 'ok' }
        subsystem_id = [pscustomobject]@{ value = '000010DE'; source = 'pnp'; unit = $null; status = 'ok' }
        revision = [pscustomobject]@{ value = 'A1'; source = 'pnp'; unit = $null; status = 'ok' }
        name = [pscustomobject]@{ value = 'NVIDIA CMP 30HX'; source = 'cim'; unit = $null; status = 'ok' }
        pnp_status = [pscustomobject]@{ value = 'OK'; source = 'pnp'; unit = $null; status = 'ok' }
        driver_version = [pscustomobject]@{ value = '32.0.15.6094'; source = 'cim'; unit = $null; status = 'ok' }
    })

    $nv = Get-NvidiaInfo -Inventory $inv
    Assert-Equal $nv.complete $true 'basic 18 fields stay complete=true even with extended unsupported fields'
    Assert-Equal $nv.extended['enforced.power.limit'].value 120 'enforced.power.limit parsed'
    Assert-Equal $nv.extended['power.max_limit'].value 130 'power.max_limit parsed'
    Assert-Equal $nv.extended['clocks_throttle_reasons.sw_power_cap'].value 'Active' 'throttle reason mapped from clocks_event_reasons'
    Assert-True ($nv.extended_missing -contains 'ecc.mode.current') 'unsupported extended field listed in extended_missing'
}

Invoke-TestCase 'p1_legacy_status_allowlist_ignores_free_text_and_pii' {
    $tmpDir = Join-Path ([IO.Path]::GetTempPath()) ("vga-legacy-" + [guid]::NewGuid())
    try {
        [void][IO.Directory]::CreateDirectory($tmpDir)
        $statusContent = @"
STATUS_CODE=GEN1_STUCK
SPEED_CURRENT=1
WIDTH_CURRENT=16
TLS_TARGET=2
ERROR_CODE=WINRING0_BLOCKED
DEVICE_ID=2189
MRRS_BYTES=512
OBSERVED_AT=2026-11-21T15:00:00Z
EXTRA_BAD=should_be_ignored
==== 40HX Gen2 Ket qua 2026-11-21 15:00:00 ====
Free text log at C:\Users\SecretOwner\Desktop\installer.log ip 192.168.1.99 mac 00:11:22:33:44:55
"@
        [IO.File]::WriteAllText((Join-Path $tmpDir 'gen2_status.txt'), $statusContent, (New-Object Text.UTF8Encoding($false)))
        $leg = Get-LegacyUnlockStatus -StatusDir $tmpDir
        Assert-Equal $leg.present $true 'legacy status detected'
        Assert-Equal $leg.source 'gen2_status' 'source recorded'
        Assert-Equal $leg.status_code 'GEN1_STUCK' 'status_code parsed'
        Assert-Equal $leg.error_code 'WINRING0_BLOCKED' 'error_code parsed'
        Assert-Equal $leg.speed_current 1 'speed_current parsed'
        Assert-Equal $leg.device_id '2189' 'device_id parsed'
        $legJson = $leg | ConvertTo-Json -Depth 5
        Assert-True (-not $legJson.Contains('SecretOwner')) 'user path never included'
        Assert-True (-not $legJson.Contains('192.168.1.99')) 'IPv4 never included'
        Assert-True (-not $legJson.Contains('EXTRA_BAD')) 'unknown keys ignored'
    } finally {
        Remove-Item -LiteralPath $tmpDir -Recurse -Force -ErrorAction SilentlyContinue
    }
}

Invoke-TestCase 'legacy_status_uses_newest_observation_not_filename' {
    $tmpDir = Join-Path ([IO.Path]::GetTempPath()) ('vga-status-order-' + [guid]::NewGuid())
    try {
        [void][IO.Directory]::CreateDirectory($tmpDir)
        $shared = Join-Path $tmpDir 'gen2_status.txt'
        $batch = Join-Path $tmpDir 'cmp30hx_batch_status.txt'
        [IO.File]::WriteAllText($shared, "STATUS_CODE=GEN2_SUCCESS`nOBSERVED_AT=2026-12-12T02:03:40Z")
        [IO.File]::WriteAllText($batch, "STATUS_CODE=GEN1_STUCK`nERROR_CODE=GEN1_STUCK`nOBSERVED_AT=2026-12-13T06:30:28Z")
        [IO.File]::SetLastWriteTimeUtc($shared, [datetime]'2026-12-14T00:00:00Z')
        [IO.File]::SetLastWriteTimeUtc($batch, [datetime]'2026-12-13T06:30:28Z')
        $leg = Get-LegacyUnlockStatus -StatusDir $tmpDir
        Assert-Equal $leg.source 'batch_status' 'new batch failure wins over copied historical success'
        Assert-Equal $leg.status_code 'GEN1_STUCK' 'summary keeps the latest failure'
        [IO.File]::WriteAllText($shared, "STATUS_CODE=GEN2_SUCCESS`nOBSERVED_AT=2026-12-13T06:30:28.1000000Z")
        [IO.File]::WriteAllText($batch, "STATUS_CODE=GEN1_STUCK`nOBSERVED_AT=2026-12-13T06:30:28.9000000Z")
        Assert-Equal (Get-LegacyUnlockStatus -StatusDir $tmpDir).source 'batch_status' 'subsecond observations retain ordering'
        [IO.File]::WriteAllText($shared, "STATUS_CODE=GEN2_SUCCESS`nOBSERVED_AT=2026-12-13T06:30:29Z")
        Assert-Equal (Get-LegacyUnlockStatus -StatusDir $tmpDir).source 'gen2_status' 'newer shared observation wins'
        foreach ($timestamp in @('', 'OBSERVED_AT=invalid')) {
            [IO.File]::WriteAllText($batch, "STATUS_CODE=GEN1_STUCK`n$timestamp")
            [IO.File]::SetLastWriteTimeUtc($batch, [datetime]'2026-12-13T06:30:30Z')
            $leg = Get-LegacyUnlockStatus -StatusDir $tmpDir
            Assert-Equal $leg.source 'batch_status' 'missing or invalid observation falls back to file time'
            Assert-True ($null -eq $leg.observed_utc) 'file time is not presented as a measured observation'
        }
        [IO.File]::WriteAllText($batch, 'STATUS_CODE=INVALID')
        [IO.File]::SetLastWriteTimeUtc($batch, [datetime]'2026-12-13T06:30:31Z')
        Assert-Equal (Get-LegacyUnlockStatus -StatusDir $tmpDir).status_code 'UNKNOWN' 'new malformed status must not revive old success'
        Remove-Item -LiteralPath $shared
        Assert-Equal (Get-LegacyUnlockStatus -StatusDir $tmpDir).source 'batch_status' 'single remaining source is readable'
    } finally {
        Remove-Item -LiteralPath $tmpDir -Recurse -Force -ErrorAction SilentlyContinue
    }
}

Invoke-TestCase 'diagnostic_sources_require_bounded_session_time' {
    $tmpDir = Join-Path ([IO.Path]::GetTempPath()) ('vga-session-time-' + [guid]::NewGuid())
    try {
        [void][IO.Directory]::CreateDirectory($tmpDir)
        $log = Join-Path $tmpDir 'session-time.log'
        [IO.File]::WriteAllText($log, 'GEN1_STUCK')
        [IO.File]::SetLastWriteTimeUtc($log, [datetime]'2026-12-13T06:30:28Z')
        foreach ($case in @(
            @{ Start = ''; End = '2026-12-13T06:30:29Z'; Expected = 'historical' },
            @{ Start = 'invalid'; End = '2026-12-13T06:30:29Z'; Expected = 'historical' },
            @{ Start = '2026-12-13T06:30:00Z'; End = ''; Expected = 'historical' },
            @{ Start = '2026-12-13T07:00:00Z'; End = '2026-12-13T07:01:00Z'; Expected = 'historical' },
            @{ Start = '2026-12-13T06:30:00Z'; End = 'invalid'; Expected = 'historical' },
            @{ Start = '2026-12-13T06:30:00Z'; End = '2026-12-13T06:30:29Z'; Expected = 'verified' }
        )) {
            $session = [pscustomobject]@{
                StartedUtc = $case.Start; FinishedUtc = $case.End
                LogPaths = [ordered]@{ test_log = $log }
                ErrorCode = 'GEN1_STUCK'; FailedStep = 'gen2_negotiate'
                SessionId = 'test-session'; DeviceId = '2189'
            }
            $sources = Collect-DiagnosticSources -FailureSession $session -TargetDeviceId '2189'
            $excerpt = @($sources.Excerpts | Where-Object { $_.source -eq 'session-time.log' })
            Assert-Equal $excerpt.Count 1 'session log collected once'
            Assert-Equal $excerpt[0].session_match $case.Expected 'unbounded or old logs cannot be verified'
        }
    } finally {
        Remove-Item -LiteralPath $tmpDir -Recurse -Force -ErrorAction SilentlyContinue
    }
}

Invoke-TestCase 'p1_v2_report_validates_in_node_and_links_previous_report_id' {
    function Find-NvidiaSmiExecutable { return 'mock-nvidia-smi.exe' }
    function Invoke-NvidiaSmiRaw {
        param([string[]]$Arguments)
        if ($Arguments -contains '--help-query-gpu') {
            return [pscustomobject]@{ ExitCode = 0; Output = ($expectedNvidia18 -join "`n") }
        }
        return [pscustomobject]@{
            ExitCode = 0
            Output = 'NVIDIA CMP 40HX, 560.94, 90.06.59.00.01, 00000000:02:00.0, 0x1F0B10DE, 0x000010DE, 8192, 7.5, 2, 2, 16, 16, 41.0, 28.0, 300, 405, 1710, P8'
        }
    }
    function Get-RawSecurityState {
        return [pscustomobject]@{
            BootMode        = 'UEFI'
            SecureBootState = 0
            HvciEnabled     = $false
            HvciStatus      = 'ok'
            TestSigning     = $false
        }
    }
    $expDir = Join-Path ([IO.Path]::GetTempPath()) ("vga-exp-" + [guid]::NewGuid())
    try {
        [void][IO.Directory]::CreateDirectory($expDir)
        $inv = @([pscustomobject]@{
            bdf = [pscustomobject]@{ value = '0000:02:00.0'; source = 'pnp'; unit = $null; status = 'ok' }
            vendor_id = [pscustomobject]@{ value = '10DE'; source = 'pnp'; unit = $null; status = 'ok' }
            device_id = [pscustomobject]@{ value = '1F0B'; source = 'pnp'; unit = $null; status = 'ok' }
            subsystem_id = [pscustomobject]@{ value = '000010DE'; source = 'pnp'; unit = $null; status = 'ok' }
            revision = [pscustomobject]@{ value = 'A1'; source = 'pnp'; unit = $null; status = 'ok' }
            name = [pscustomobject]@{ value = 'NVIDIA CMP 40HX'; source = 'cim'; unit = $null; status = 'ok' }
            pnp_status = [pscustomobject]@{ value = 'OK'; source = 'pnp'; unit = $null; status = 'ok' }
            driver_version = [pscustomobject]@{ value = '32.0.15.6094'; source = 'cim'; unit = $null; status = 'ok' }
            profile = (Get-GpuProfileDetails -VendorId '10DE' -DeviceId '1F0B' -Name 'NVIDIA CMP 40HX')
            driver = [ordered]@{
                provider      = [pscustomobject]@{ value = 'NVIDIA'; source = 'pnp'; unit = $null; status = 'ok' }
                date          = [pscustomobject]@{ value = '2026-10-19'; source = 'pnp'; unit = $null; status = 'ok' }
                inf_name      = [pscustomobject]@{ value = 'oem2.inf'; source = 'pnp'; unit = $null; status = 'ok' }
                service       = [pscustomobject]@{ value = 'nvlddmkm'; source = 'pnp'; unit = $null; status = 'ok' }
                problem_code  = [pscustomobject]@{ value = 0; source = 'pnp'; unit = $null; status = 'ok' }
                location_path = [pscustomobject]@{ value = 'PCIROOT(0)#PCI(0101)#PCI(0000)'; source = 'pnp'; unit = $null; status = 'ok' }
            }
            pcie = [ordered]@{
                max_gen = [pscustomobject]@{ value = 2; source = 'pnp'; unit = 'gen'; status = 'ok' }
                current_gen = [pscustomobject]@{ value = 2; source = 'pnp'; unit = 'gen'; status = 'ok' }
                max_width = [pscustomobject]@{ value = 16; source = 'pnp'; unit = 'lanes'; status = 'ok' }
                current_width = [pscustomobject]@{ value = 16; source = 'pnp'; unit = 'lanes'; status = 'ok' }
            }
        })
        $ctx = [pscustomobject]@{ mod_state = 'modded'; mod_type = 'efi'; riser = 'direct'; slot = 'cpu_x16'; stage = 'after_unlock'; notes = '' }
        $nv1 = Get-NvidiaInfo -Inventory $inv
        $rep1 = New-Report -Inventory $inv -Nvidia $nv1 -Context $ctx -ExperimentDir $expDir -LegacyStatusDir $expDir -KeepHistory
        Assert-Equal $rep1.schema_version 2 'v2 schema emitted'
        Assert-True ($null -eq $rep1.previous_report_id) 'first report has null previous_report_id'
        [void](Save-LocalReport -Report $rep1 -Dir $expDir -KeepHistory)

        $nv2 = Get-NvidiaInfo -Inventory $inv
        $rep2 = New-Report -Inventory $inv -Nvidia $nv2 -Context $ctx -ExperimentDir $expDir -LegacyStatusDir $expDir -KeepHistory
        Assert-Equal $rep2.experiment_id $rep1.experiment_id 'same experiment_id across runs'
        Assert-Equal $rep2.previous_report_id $rep1.report_id 'second report links previous_report_id'

        $json = $rep2 | ConvertTo-Json -Depth 12
        $tmp = Join-Path $expDir 'validate-v2.json'
        [IO.File]::WriteAllText($tmp, $json, (New-Object Text.UTF8Encoding($false)))
        $nodeOut = & node -e "const fs=require('fs'), r=require(process.argv[1]), d=JSON.parse(fs.readFileSync(process.argv[2],'utf8')); const v=r.validateReport(d), p=r.findPii(d); if(!v.ok || p.length){ console.log(JSON.stringify({v,p})); process.exit(1); }" $reportCjsPath $tmp
        Assert-Equal $LASTEXITCODE 0 "Node v2 schema validation failed: $nodeOut"

        $sum1 = Format-VietnameseSummary -Report $rep1
        Assert-True ($sum1.Contains('Mã thử nghiệm:')) 'summary includes experiment_id'
        Assert-True ($sum1.Contains('báo cáo đầu tiên trong chuỗi thử nghiệm')) 'summary marks first report in chain'
        Assert-True ($sum1.Contains('Cửa sổ đo UTC:')) 'summary includes collection window'
        Assert-True ($sum1.Contains('target_pcie_gen=Gen2')) 'summary includes target_pcie_gen'
        Assert-True ($sum1.Contains('tensor_applicable=unverified')) 'summary includes tensor_applicable'
        Assert-True ($sum1.Contains('PCIe(PnP):')) 'summary includes per-GPU PnP PCIe'
        Assert-True ($sum1.Contains('Liên kết PCIe (nvidia-smi):')) 'summary includes nvidia-smi PCIe link'
        Assert-True ($sum1.Contains('Trường NVIDIA mở rộng (power/thermal/throttle):')) 'summary includes extended field count'
        Assert-True ($sum1.Contains('present=false')) 'summary explicitly reports absent legacy status'

        $gen2Txt = @"
STATUS_CODE=GEN2_SUCCESS
ERROR_CODE=NONE
SPEED_CURRENT=2
WIDTH_CURRENT=16
TLS_TARGET=2
DEVICE_ID=1F0B
MRRS_BYTES=512
OBSERVED_AT=2026-11-22T00:00:00Z
"@
        [IO.File]::WriteAllText((Join-Path $expDir 'gen2_status.txt'), $gen2Txt, (New-Object Text.UTF8Encoding($false)))
        $rep3 = New-Report -Inventory $inv -Nvidia $nv2 -Context $ctx -ExperimentDir $expDir -LegacyStatusDir $expDir
        $sum3 = Format-VietnameseSummary -Report $rep3
        Assert-True ($sum3.Contains('device_id=1F0B')) 'summary includes legacy device_id'
        Assert-True ($sum3.Contains('mrrs=512')) 'summary includes legacy mrrs_bytes'
    } finally {
        Remove-Item -LiteralPath $expDir -Recurse -Force -ErrorAction SilentlyContinue
    }
}

Invoke-TestCase 'privacy_default_no_history_does_not_write_tracking_files' {
    $expDir = Join-Path ([IO.Path]::GetTempPath()) ("vga-nohist-" + [guid]::NewGuid())
    try {
        [void][IO.Directory]::CreateDirectory($expDir)
        $origKeep = $env:VGA_KEEP_HISTORY
        $env:VGA_KEEP_HISTORY = $null
        $inv = @([pscustomobject]@{
            bdf = [pscustomobject]@{ value = '0000:01:00.0'; source = 'pnp'; unit = $null; status = 'ok' }
            vendor_id = [pscustomobject]@{ value = '10DE'; source = 'pnp'; unit = $null; status = 'ok' }
            device_id = [pscustomobject]@{ value = '1F07'; source = 'pnp'; unit = $null; status = 'ok' }
            subsystem_id = [pscustomobject]@{ value = '000010DE'; source = 'pnp'; unit = $null; status = 'ok' }
            revision = [pscustomobject]@{ value = 'A1'; source = 'pnp'; unit = $null; status = 'ok' }
            name = [pscustomobject]@{ value = 'NVIDIA GeForce RTX 2070'; source = 'cim'; unit = $null; status = 'ok' }
            pnp_status = [pscustomobject]@{ value = 'OK'; source = 'pnp'; unit = $null; status = 'ok' }
            driver_version = [pscustomobject]@{ value = '32.0.16.2101'; source = 'cim'; unit = $null; status = 'ok' }
        })
        $ctx = [pscustomobject]@{ mod_state = 'unknown'; mod_type = 'unknown'; riser = 'unknown'; slot = 'unknown'; stage = 'unknown'; notes = '' }
        $rep1 = New-Report -Inventory $inv -Nvidia (New-EmptyNvidiaBlock -Status 'skipped') -Context $ctx -ExperimentDir $expDir -LegacyStatusDir $expDir
        [void](Save-LocalReport -Report $rep1 -Dir $expDir)
        $rep2 = New-Report -Inventory $inv -Nvidia (New-EmptyNvidiaBlock -Status 'skipped') -Context $ctx -ExperimentDir $expDir -LegacyStatusDir $expDir

        Assert-True (-not (Test-Path -LiteralPath (Join-Path $expDir 'experiment_id.txt'))) 'experiment_id.txt must not exist by default'
        Assert-True (-not (Test-Path -LiteralPath (Join-Path $expDir 'last_report_id.txt'))) 'last_report_id.txt must not exist by default'
        Assert-True ($null -eq $rep2.previous_report_id) 'previous_report_id stays null without KeepHistory'
        Assert-True ($rep1.experiment_id -ne $rep2.experiment_id) 'each run gets an ephemeral experiment_id without KeepHistory'
    } finally {
        $env:VGA_KEEP_HISTORY = $origKeep
        Remove-Item -LiteralPath $expDir -Recurse -Force -ErrorAction SilentlyContinue
    }
}

Invoke-TestCase 'privacy_redact_report_object_scrubs_mutated_pii_before_save_and_send' {
    $expDir = Join-Path ([IO.Path]::GetTempPath()) ("vga-redact-" + [guid]::NewGuid())
    $srv = Start-MockHttpServer
    try {
        [void][IO.Directory]::CreateDirectory($expDir)
        $rep = New-SampleTestReport
        $rep.context.notes = 'Path C:\Users\Alice\secret.txt IP 192.168.1.50'
        $saved = Save-LocalReport -Report $rep -Dir $expDir
        $savedJson = [IO.File]::ReadAllText($saved.JsonPath, (New-Object Text.UTF8Encoding($false)))
        Assert-True (-not $savedJson.Contains('Alice')) 'user path scrubbed before Save-LocalReport'
        Assert-True (-not $savedJson.Contains('192.168.1.50')) 'IPv4 scrubbed before Save-LocalReport'
        Assert-True ($savedJson.Contains('[PATH_USER]') -and $savedJson.Contains('[IPV4]')) 'PII placeholders stored'

        $v2Inv = @([pscustomobject]@{
            bdf = [pscustomobject]@{ value = '0000:01:00.0'; source = 'pnp'; unit = $null; status = 'ok' }
            vendor_id = [pscustomobject]@{ value = '10DE'; source = 'pnp'; unit = $null; status = 'ok' }
            device_id = [pscustomobject]@{ value = '1F07'; source = 'pnp'; unit = $null; status = 'ok' }
            subsystem_id = [pscustomobject]@{ value = '000010DE'; source = 'pnp'; unit = $null; status = 'ok' }
            revision = [pscustomobject]@{ value = 'A1'; source = 'pnp'; unit = $null; status = 'ok' }
            name = [pscustomobject]@{ value = 'NVIDIA GeForce RTX 2070'; source = 'cim'; unit = $null; status = 'ok' }
            pnp_status = [pscustomobject]@{ value = 'OK'; source = 'pnp'; unit = $null; status = 'ok' }
            driver_version = [pscustomobject]@{ value = '32.0.16.2101'; source = 'cim'; unit = $null; status = 'ok' }
        })
        $v2Rep = New-Report -Inventory $v2Inv -Nvidia (New-EmptyNvidiaBlock -Status 'skipped') -Context ([pscustomobject]@{ mod_state = 'unknown'; mod_type = 'unknown'; riser = 'unknown'; slot = 'unknown'; stage = 'unknown'; notes = '' }) -ExperimentDir $expDir
        $v2Saved = Save-LocalReport -Report $v2Rep -Dir $expDir
        $nodeValOut = & node -e "const fs=require('fs'), r=require(process.argv[1]), d=JSON.parse(fs.readFileSync(process.argv[2],'utf8')); const v=r.validateReport(d), p=r.findPii(d); if(!v.ok || p.length){ console.log(JSON.stringify({v,p})); process.exit(1); }" $reportCjsPath $v2Saved.JsonPath
        Assert-Equal $LASTEXITCODE 0 "Saved v2 report stays schema-valid after Redact-ReportObject: $nodeValOut"

        $repSend = New-SampleTestReport
        $repSend.context.notes = 'MAC 00:11:22:33:44:55 and C:\Users\Bob\test.log'
        $srv.State.Responses.Enqueue(@{ StatusCode = 201; Body = '{"issue_url":"https://github.com/ngthaihoc/vga-report-sandbox/issues/88"}' })
        $res = Send-Report -Report $repSend -Endpoint $srv.Url -KeyId 'k1' -Key $testSignKey -AllowLoopbackHttp
        Assert-Equal $res.Status 'sent' 'send succeeds with redacted payload'
        $sentBody = $srv.State.Requests[0].BodyText
        Assert-True (-not $sentBody.Contains('Bob')) 'user path scrubbed before Send-Report'
        Assert-True (-not $sentBody.Contains('00:11:22:33:44:55')) 'MAC scrubbed before Send-Report'
    } finally {
        Stop-MockHttpServer $srv
        Remove-Item -LiteralPath $expDir -Recurse -Force -ErrorAction SilentlyContinue
    }
}

Invoke-TestCase 'p2_load_bench_updates_completeness_and_evidence_level' {
    function Invoke-VgaBenchRaw {
        param([string]$TargetBdf)
        return '{"status":"ok","bdf":"0000:02:00.0","device_name":"NVIDIA CMP 40HX","compute_capability":"7.5","driver_version":13050,"transfer_size_mb":64,"iterations":5,"pinned_host":true,"h2d_bandwidth_gbps":5.82,"d2h_bandwidth_gbps":6.14,"fp32_kernel_ok":true,"fp32_gflops":75.5,"duration_ms":320}'
    }
    $expDir = Join-Path ([IO.Path]::GetTempPath()) ("vga-p2-" + [guid]::NewGuid())
    try {
        [void][IO.Directory]::CreateDirectory($expDir)
        $inv = @([pscustomobject]@{
            bdf = [pscustomobject]@{ value = '0000:02:00.0'; source = 'pnp'; unit = $null; status = 'ok' }
            vendor_id = [pscustomobject]@{ value = '10DE'; source = 'pnp'; unit = $null; status = 'ok' }
            device_id = [pscustomobject]@{ value = '1F0B'; source = 'pnp'; unit = $null; status = 'ok' }
            subsystem_id = [pscustomobject]@{ value = '000010DE'; source = 'pnp'; unit = $null; status = 'ok' }
            revision = [pscustomobject]@{ value = 'A1'; source = 'pnp'; unit = $null; status = 'ok' }
            name = [pscustomobject]@{ value = 'NVIDIA CMP 40HX'; source = 'cim'; unit = $null; status = 'ok' }
            pnp_status = [pscustomobject]@{ value = 'OK'; source = 'pnp'; unit = $null; status = 'ok' }
            driver_version = [pscustomobject]@{ value = '32.0.15.6094'; source = 'cim'; unit = $null; status = 'ok' }
        })
        $ctx = [pscustomobject]@{ mod_state = 'modded'; mod_type = 'efi'; riser = 'direct'; slot = 'cpu_x16'; stage = 'after_unlock'; notes = '' }
        $benchOk = Get-VgaBenchInfo -TargetBdf '0000:02:00.0'
        $repOk = New-Report -Inventory $inv -Nvidia (New-EmptyNvidiaBlock -Status 'skipped') -Context $ctx -ExperimentDir $expDir -LoadBench $benchOk
        Assert-Equal $repOk.evidence_level 'observed' 'P2 ok upgrades evidence_level to observed'
        Assert-Equal $repOk.completeness.link_load.status 'partial' 'link_load stays partial without timeseries'
        Assert-True ($repOk.completeness.link_load.missing -contains 'load_timeseries') 'link_load keeps load_timeseries in missing'
        Assert-Equal $repOk.completeness.compute.status 'partial' 'compute on 40HX stays partial without tensor_check'
        Assert-True ($repOk.completeness.compute.missing -contains 'tensor_check') 'compute keeps tensor_check in missing on unverified Tensor GPU'
        Assert-True ($repOk.completeness.link_load.reason.Contains('5.82 GB/s')) 'H2D bandwidth recorded in link_load reason'
        Assert-True ($repOk.completeness.compute.reason.Contains('75.5 GFLOPS')) 'FP32 GFLOPS recorded in compute reason'

        # On 30HX (tensor_applicable='no') with timeseries present, both link_load and compute achieve ok
        $inv30 = @([pscustomobject]@{
            bdf = [pscustomobject]@{ value = '0000:03:00.0'; source = 'pnp'; unit = $null; status = 'ok' }
            vendor_id = [pscustomobject]@{ value = '10DE'; source = 'pnp'; unit = $null; status = 'ok' }
            device_id = [pscustomobject]@{ value = '2189'; source = 'pnp'; unit = $null; status = 'ok' }
            subsystem_id = [pscustomobject]@{ value = '000010DE'; source = 'pnp'; unit = $null; status = 'ok' }
            revision = [pscustomobject]@{ value = 'A1'; source = 'pnp'; unit = $null; status = 'ok' }
            name = [pscustomobject]@{ value = 'NVIDIA CMP 30HX'; source = 'cim'; unit = $null; status = 'ok' }
            pnp_status = [pscustomobject]@{ value = 'OK'; source = 'pnp'; unit = $null; status = 'ok' }
            driver_version = [pscustomobject]@{ value = '32.0.15.6094'; source = 'cim'; unit = $null; status = 'ok' }
        })
        $benchFull = [pscustomobject]@{
            status = 'ok'; bdf = '0000:03:00.0'; compute_capability = '7.5'; transfer_size_mb = 64
            pinned_host = $true; h2d_bandwidth_gbps = 5.9; d2h_bandwidth_gbps = 6.0
            fp32_kernel_ok = $true; fp32_gflops = 60.0
            has_timeseries = $true
        }
        $rep30 = New-Report -Inventory $inv30 -Nvidia (New-EmptyNvidiaBlock -Status 'skipped') -Context $ctx -ExperimentDir $expDir -LoadBench $benchFull
        Assert-Equal $rep30.completeness.link_load.status 'ok' 'link_load ok when timeseries collected'
        Assert-Equal $rep30.completeness.compute.status 'ok' 'compute ok on CMP 30HX (Tensor N/A)'

        $savedOk = Save-LocalReport -Report $repOk -Dir $expDir
        $nodeOut = & node -e "const fs=require('fs'), r=require(process.argv[1]), d=JSON.parse(fs.readFileSync(process.argv[2],'utf8')); const v=r.validateReport(d), p=r.findPii(d); if(!v.ok || p.length){ console.log(JSON.stringify({v,p})); process.exit(1); }" $reportCjsPath $savedOk.JsonPath
        Assert-Equal $LASTEXITCODE 0 "P2 ok report passes schema validation: $nodeOut"

        function Invoke-VgaBenchRaw {
            param([string]$TargetBdf)
            return '{"status":"timeout","bdf":"0000:02:00.0","reason":"watchdog_timeout_during_pcie_copy"}'
        }
        $benchTo = Get-VgaBenchInfo -TargetBdf '0000:02:00.0'
        $repTo = New-Report -Inventory $inv -Nvidia (New-EmptyNvidiaBlock -Status 'skipped') -Context $ctx -ExperimentDir $expDir -LoadBench $benchTo
        Assert-Equal $repTo.evidence_level 'reported' 'P2 timeout keeps evidence_level=reported'
        Assert-Equal $repTo.completeness.link_load.status 'error' 'timeout mapped to schema-valid error status'
        Assert-Equal $repTo.completeness.link_load.reason 'watchdog_timeout_during_pcie_copy' 'timeout reason recorded'
    } finally {
        Remove-Item -LiteralPath $expDir -Recurse -Force -ErrorAction SilentlyContinue
    }
}

# =========================================================================
# Step 0A RED Tests: PII spaced/JSON-escaped paths, fallback clipboard, pending parse, offline 0-network
# =========================================================================

Invoke-TestCase 'remove_pii_handles_spaced_paths_unc_and_json_escaped' {
    $s1 = Remove-Pii -Text 'Error at C:\Users\Nguyen Van A\My Docs\secret log.txt while testing'
    Assert-True ($s1 -notmatch 'Nguyen|Van|My Docs|secret|log\.txt') "spaced Windows user path leaked: $s1"
    Assert-True ($s1 -match 'while testing') "non-PII trailing prose preserved: $s1"

    $s2 = Remove-Pii -Text 'Share \\file server\shared logs\vga debug\out.txt done'
    Assert-True ($s2 -notmatch 'file server|shared logs|vga debug|out\.txt') "spaced UNC path leaked: $s2"

    $s3 = Remove-Pii -Text 'Linux /home/john doe/my folder/test file.txt ok'
    Assert-True ($s3 -notmatch 'john|doe|my folder|test file\.txt') "spaced Unix path leaked: $s3"

    $jsonEscaped = '{"notes":"Seen at C:\\Users\\Nguyen Van A\\Desktop\\a b.txt","unc":"\\\\srv name\\share name\\f.txt"}'
    $s4 = Remove-Pii -Text $jsonEscaped
    Assert-True ($s4 -notmatch 'Nguyen|Van|Desktop|srv name|share name') "JSON-escaped path leaked: $s4"
}

Invoke-TestCase 'redact_preserves_empty_and_single_element_arrays_and_nested_notes' {
    $expDir = Join-Path ([IO.Path]::GetTempPath()) ("vga-arr-" + [guid]::NewGuid())
    try {
        [void][IO.Directory]::CreateDirectory($expDir)
        $inv = @([pscustomobject]@{
            bdf = [pscustomobject]@{ value = '0000:01:00.0'; source = 'pnp'; unit = $null; status = 'ok' }
            vendor_id = [pscustomobject]@{ value = '10DE'; source = 'pnp'; unit = $null; status = 'ok' }
            device_id = [pscustomobject]@{ value = '1F07'; source = 'pnp'; unit = $null; status = 'ok' }
            subsystem_id = [pscustomobject]@{ value = '86701043'; source = 'pnp'; unit = $null; status = 'ok' }
            revision = [pscustomobject]@{ value = 'A1'; source = 'pnp'; unit = $null; status = 'ok' }
            name = [pscustomobject]@{ value = 'NVIDIA GeForce RTX 2070'; source = 'cim'; unit = $null; status = 'ok' }
            pnp_status = [pscustomobject]@{ value = 'OK'; source = 'pnp'; unit = $null; status = 'ok' }
            driver_version = [pscustomobject]@{ value = '32.0.16.2101'; source = 'cim'; unit = $null; status = 'ok' }
        })
        $ctx = [pscustomobject]@{ mod_state = 'stock'; mod_type = 'none'; riser = 'direct'; slot = 'cpu_x16'; stage = 'baseline'; notes = 'C:\Users\Van A\My Folder\n.txt' }
        $rep = New-Report -Inventory $inv -Nvidia (New-EmptyNvidiaBlock -Status 'skipped') -Context $ctx -ExperimentDir $expDir
        $saved = Save-LocalReport -Report $rep -Dir $expDir
        $nodeOut = & node -e "const fs=require('fs'), r=require(process.argv[1]), d=JSON.parse(fs.readFileSync(process.argv[2],'utf8')); if(!Array.isArray(d.gpus) || d.gpus.length!==1 || !Array.isArray(d.completeness.inventory.missing)){ console.log('ARRAY_UNWRAPPED'); process.exit(2); } const v=r.validateReport(d), p=r.findPii(d); if(!v.ok || p.length){ console.log(JSON.stringify({v,p})); process.exit(1); }" $reportCjsPath $saved.JsonPath
        Assert-Equal $LASTEXITCODE 0 "Arrays preserved & validated: $nodeOut"
    } finally {
        Remove-Item -LiteralPath $expDir -Recurse -Force -ErrorAction SilentlyContinue
    }
}

Invoke-TestCase 'open_fallback_form_sanitizes_before_clipboard' {
    $script:CapturedClipboard = $null
    function Set-Clipboard { param([string]$Value) $script:CapturedClipboard = $Value }
    function Start-Process { param([string]$FilePath) }

    $rep = New-SampleTestReport
    $rep.context.notes = 'Path C:\Users\Alice User\Desktop\dump file.txt IP 192.168.1.99'
    Open-FallbackForm -Report $rep
    Assert-True ($null -ne $script:CapturedClipboard) 'clipboard populated from object'
    Assert-True (-not $script:CapturedClipboard.Contains('Alice User')) 'user path scrubbed from clipboard object'
    Assert-True (-not $script:CapturedClipboard.Contains('192.168.1.99')) 'IPv4 scrubbed from clipboard object'

    $rawJson = $rep | ConvertTo-Json -Depth 12
    $rawJson = $rawJson.Replace('[PATH_USER]', 'C:\\Users\\Second User\\x.log')
    $script:CapturedClipboard = $null
    Open-FallbackForm -Report $rawJson
    Assert-True (-not $script:CapturedClipboard.Contains('Second User')) 'user path scrubbed from clipboard string'
}

Invoke-TestCase 'send_report_pending_string_parses_validates_and_sanitizes_and_keeps_corrupt_local' {
    $expDir = Join-Path ([IO.Path]::GetTempPath()) ("vga-pend-" + [guid]::NewGuid())
    $srv = Start-MockHttpServer
    try {
        [void][IO.Directory]::CreateDirectory($expDir)
        $badJsonPath = Join-Path $expDir 'corrupt.pending.json'
        [IO.File]::WriteAllText($badJsonPath, '{bad json', (New-Object Text.UTF8Encoding($false)))
        $resBad = Send-Report -Report '{bad json' -Endpoint $srv.Url -KeyId 'k1' -Key $testSignKey -AllowLoopbackHttp -ExistingPendingPath $badJsonPath
        Assert-Equal $resBad.Status 'rejected_local' 'corrupt pending JSON rejected locally'
        Assert-Equal $srv.State.Requests.Count 0 'zero HTTP requests on corrupt pending JSON'
        Assert-True (Test-Path -LiteralPath $badJsonPath) 'corrupt pending file kept on disk'

        $badSchemaPath = Join-Path $expDir 'badschema.pending.json'
        $badSchemaText = '{"schema_version":2,"report_id":"not-a-uuid"}'
        [IO.File]::WriteAllText($badSchemaPath, $badSchemaText, (New-Object Text.UTF8Encoding($false)))
        $resSchema = Send-Report -Report $badSchemaText -Endpoint $srv.Url -KeyId 'k1' -Key $testSignKey -AllowLoopbackHttp -ExistingPendingPath $badSchemaPath
        Assert-Equal $resSchema.Status 'rejected_local' 'invalid schema pending JSON rejected locally'
        Assert-Equal $srv.State.Requests.Count 0 'zero HTTP requests on invalid schema pending JSON'
        Assert-True (Test-Path -LiteralPath $badSchemaPath) 'invalid schema pending file kept on disk'

        $rep = New-SampleTestReport
        $rep.context.notes = 'Pending C:\Users\Pending User\a b.log and 10.0.0.55'
        $rawPending = $rep | ConvertTo-Json -Depth 12
        $goodPendingPath = Join-Path $expDir 'good.pending.json'
        [IO.File]::WriteAllText($goodPendingPath, $rawPending, (New-Object Text.UTF8Encoding($false)))
        $srv.State.Responses.Enqueue(@{ StatusCode = 201; Body = '{"issue_url":"https://github.com/ngthaihoc/vga-report-sandbox/issues/91"}' })
        $resOk = Send-Report -Report $rawPending -Endpoint $srv.Url -KeyId 'k1' -Key $testSignKey -AllowLoopbackHttp -ExistingPendingPath $goodPendingPath
        Assert-Equal $resOk.Status 'sent' 'valid pending sent after structured sanitize'
        Assert-Equal $srv.State.Requests.Count 1 'one HTTP request made for valid pending'
        $sentBody = $srv.State.Requests[0].BodyText
        Assert-True (-not $sentBody.Contains('Pending User')) 'pending spaced path redacted'
        Assert-True (-not $sentBody.Contains('10.0.0.55')) 'pending IPv4 redacted'
        Assert-True (-not (Test-Path -LiteralPath $goodPendingPath)) 'valid pending cleaned up after 201'
    } finally {
        Stop-MockHttpServer $srv
        Remove-Item -LiteralPath $expDir -Recurse -Force -ErrorAction SilentlyContinue
    }
}

Invoke-TestCase 'save_only_and_choice_1_zero_network_even_with_pending' {
    $expDir = Join-Path ([IO.Path]::GetTempPath()) ("vga-offline-" + [guid]::NewGuid())
    $outSub = Join-Path $expDir 'vga-reports-out'
    $origDir = $env:VGA_BAT_DIR
    $script:NetworkCalls = 0
    try {
        [void][IO.Directory]::CreateDirectory($outSub)
        $pendFile = Join-Path $outSub 'old.pending.json'
        $samplePend = (New-SampleTestReport) | ConvertTo-Json -Depth 12
        [IO.File]::WriteAllText($pendFile, $samplePend, (New-Object Text.UTF8Encoding($false)))

        $env:VGA_BAT_DIR = $expDir
        function Get-VgaInventory {
            return @([pscustomobject]@{
                bdf = [pscustomobject]@{ value = '0000:01:00.0'; source = 'pnp'; unit = $null; status = 'ok' }
                vendor_id = [pscustomobject]@{ value = '10DE'; source = 'pnp'; unit = $null; status = 'ok' }
                device_id = [pscustomobject]@{ value = '1F07'; source = 'pnp'; unit = $null; status = 'ok' }
                subsystem_id = [pscustomobject]@{ value = '86701043'; source = 'pnp'; unit = $null; status = 'ok' }
                revision = [pscustomobject]@{ value = 'A1'; source = 'pnp'; unit = $null; status = 'ok' }
                name = [pscustomobject]@{ value = 'NVIDIA GeForce RTX 2070'; source = 'cim'; unit = $null; status = 'ok' }
                pnp_status = [pscustomobject]@{ value = 'OK'; source = 'pnp'; unit = $null; status = 'ok' }
                driver_version = [pscustomobject]@{ value = '32.0.16.2101'; source = 'cim'; unit = $null; status = 'ok' }
            })
        }
        function Get-NvidiaInfo { param($Inventory, $TargetBdf) return (New-EmptyNvidiaBlock -Status 'skipped') }
        function Invoke-HttpPostBytes { $script:NetworkCalls += 1; throw 'MUST_NOT_CALL_NETWORK_OFFLINE' }
        function Read-Host { param($Prompt) $script:Prompts += $Prompt; return '1' }

        $script:Prompts = @()
        Start-CollectorInteractive -SaveOnly
        Assert-Equal $script:NetworkCalls 0 '-SaveOnly makes 0 network calls even with pending.json'
        Assert-Equal $script:Prompts.Count 0 '-SaveOnly makes 0 Read-Host prompts even with pending.json'

        $script:Prompts = @()
        Start-CollectorInteractive
        Assert-Equal $script:NetworkCalls 0 'Choice [1] makes 0 network calls even with pending.json'
        Assert-Equal $script:Prompts.Count 1 'Interactive choice [1] has only 1 prompt even with pending.json'
    } finally {
        $env:VGA_BAT_DIR = $origDir
        Remove-Item -LiteralPath $expDir -Recurse -Force -ErrorAction SilentlyContinue
    }
}

# =========================================================================
# Step 0B RED Tests: helper errors, timeout tree kill, normalized auto BDF
# =========================================================================

Invoke-TestCase 'p2_helper_missing_invalid_json_bad_bdf_and_process_tree_timeout' {
    function Invoke-VgaBenchRaw { param([string]$TargetBdf) return $null }
    $missingRes = Get-VgaBenchInfo -TargetBdf '0000:01:00.0'
    Assert-Equal $missingRes.status 'unsupported' 'missing helper maps to unsupported'
    Assert-Equal $missingRes.reason 'vgabench_helper_not_found' 'missing helper reason preserved'

    function Invoke-VgaBenchRaw { param([string]$TargetBdf) return '{bad json output' }
    $badJsonRes = Get-VgaBenchInfo -TargetBdf '0000:01:00.0'
    Assert-Equal $badJsonRes.status 'error' 'invalid json helper output maps to error'
    Assert-Equal $badJsonRes.reason 'invalid_vgabench_json' 'invalid json reason preserved'

    $badBdfRes = Get-VgaBenchInfo -TargetBdf 'not-a-bdf'
    Assert-Equal $badBdfRes.status 'error' 'bad BDF rejected cleanly'
    Assert-True ($badBdfRes.reason -match 'invalid_target_bdf|missing_target_bdf') "unexpected bad BDF reason: $($badBdfRes.reason)"

    # Real hung child process tree killed by collector ProcessTimeoutMs
    $sw = [Diagnostics.Stopwatch]::StartNew()
    $procRes = Invoke-ExternalCommandWithTimeout -FilePath 'powershell.exe' -Arguments @('-NoProfile', '-Command', 'Start-Sleep -Seconds 30') -TimeoutMs 500
    $sw.Stop()
    Assert-True $procRes.TimedOut 'hung child process triggered collector timeout'
    Assert-True ($sw.ElapsedMilliseconds -lt 5000) "timeout killed hung process quickly (elapsed=$($sw.ElapsedMilliseconds)ms)"

    # Auto mode normalizes target BDF passed to benchmark helper
    $expDir = Join-Path ([IO.Path]::GetTempPath()) ("vga-autobdf-" + [guid]::NewGuid())
    $origDir = $env:VGA_BAT_DIR
    $origBdf = $env:VGA_TARGET_BDF
    $script:BenchCapturedBdf = $null
    try {
        [void][IO.Directory]::CreateDirectory($expDir)
        $env:VGA_BAT_DIR = $expDir
        $env:VGA_TARGET_BDF = 'auto'
        function Get-VgaInventory {
            return @(
                [pscustomobject]@{
                    bdf = [pscustomobject]@{ value = '0000:01:00.0'; source = 'pnp'; unit = $null; status = 'ok' }
                    vendor_id = [pscustomobject]@{ value = '10DE'; source = 'pnp'; unit = $null; status = 'ok' }
                    device_id = [pscustomobject]@{ value = '1F07'; source = 'pnp'; unit = $null; status = 'ok' }
                    subsystem_id = [pscustomobject]@{ value = '86701043'; source = 'pnp'; unit = $null; status = 'ok' }
                    revision = [pscustomobject]@{ value = 'A1'; source = 'pnp'; unit = $null; status = 'ok' }
                    name = [pscustomobject]@{ value = 'RTX 2070'; source = 'cim'; unit = $null; status = 'ok' }
                    pnp_status = [pscustomobject]@{ value = 'OK'; source = 'pnp'; unit = $null; status = 'ok' }
                    driver_version = [pscustomobject]@{ value = '32.0.16.2101'; source = 'cim'; unit = $null; status = 'ok' }
                },
                [pscustomobject]@{
                    bdf = [pscustomobject]@{ value = '05:00.0'; source = 'pnp'; unit = $null; status = 'ok' }
                    vendor_id = [pscustomobject]@{ value = '10DE'; source = 'pnp'; unit = $null; status = 'ok' }
                    device_id = [pscustomobject]@{ value = '1F0B'; source = 'pnp'; unit = $null; status = 'ok' }
                    subsystem_id = [pscustomobject]@{ value = '000010DE'; source = 'pnp'; unit = $null; status = 'ok' }
                    revision = [pscustomobject]@{ value = 'A1'; source = 'pnp'; unit = $null; status = 'ok' }
                    name = [pscustomobject]@{ value = 'CMP 40HX'; source = 'cim'; unit = $null; status = 'ok' }
                    pnp_status = [pscustomobject]@{ value = 'OK'; source = 'pnp'; unit = $null; status = 'ok' }
                    driver_version = [pscustomobject]@{ value = '32.0.15.6094'; source = 'cim'; unit = $null; status = 'ok' }
                }
            )
        }
        function Get-NvidiaInfo { param($Inventory, $TargetBdf) return (New-EmptyNvidiaBlock -Status 'skipped') }
        function Get-VgaBenchInfo {
            param([AllowNull()][string]$TargetBdf)
            $script:BenchCapturedBdf = $TargetBdf
            return [pscustomobject]@{ status = 'timeout'; bdf = $TargetBdf; reason = 'collector_process_timeout_killed' }
        }
        Start-CollectorInteractive -SaveOnly -RunLoadTest
        Assert-Equal $script:BenchCapturedBdf '0000:05:00.0' 'auto target resolved to normalized CMP 40HX BDF'
    } finally {
        $env:VGA_BAT_DIR = $origDir
        $env:VGA_TARGET_BDF = $origBdf
        Remove-Item -LiteralPath $expDir -Recurse -Force -ErrorAction SilentlyContinue
    }
}

# =========================================================================
# Phase 2 Task 2 RED Tests: Topology chain, Switch/Bridge, ASPM, MPS/MRRS, BAR1/ReBAR
# =========================================================================

Invoke-TestCase 'p2_topology_collects_switch_chain_root_port_aspm_caps_and_bar1_unknown_rebar' {
    $gpuId = 'PCI\VEN_10DE&DEV_1F0B&SUBSYS_000010DE&REV_A1\5&AAAA&0&0008'
    $swDownId = 'PCI\VEN_10B5&DEV_8747&REV_CA\4&BBBB&0&0808'
    $rpId = 'PCI\VEN_8086&DEV_1901&SUBSYS_86941043&REV_07\3&11583659&0&08'
    $otherGpuId = 'PCI\VEN_1002&DEV_1638&REV_C9\4&CCCC&0&0041'

    function Get-RawPnpDeviceByInstanceId {
        param([string]$InstanceId)
        switch ($InstanceId) {
            $gpuId { return [pscustomobject]@{ InstanceId = $gpuId; FriendlyName = 'NVIDIA CMP 40HX'; Status = 'OK' } }
            $swDownId { return [pscustomobject]@{ InstanceId = $swDownId; FriendlyName = 'PLX PEX8747 Downstream Port'; Status = 'OK' } }
            $rpId { return [pscustomobject]@{ InstanceId = $rpId; FriendlyName = 'Intel PCIe Root Port'; Status = 'OK' } }
            default { return $null }
        }
    }
    function Get-RawPnpDeviceProperties {
        param([string]$InstanceId)
        switch ($InstanceId) {
            $gpuId {
                return @(
                    [pscustomobject]@{ KeyName = 'DEVPKEY_Device_Parent'; Data = $swDownId },
                    [pscustomobject]@{ KeyName = 'DEVPKEY_PciDevice_DeviceType'; Data = 2 },
                    [pscustomobject]@{ KeyName = 'DEVPKEY_PciDevice_MaxPayloadSize'; Data = 1 },
                    [pscustomobject]@{ KeyName = 'DEVPKEY_PciDevice_CurrentPayloadSize'; Data = 0 },
                    [pscustomobject]@{ KeyName = 'DEVPKEY_PciDevice_MaxReadRequestSize'; Data = 2 },
                    [pscustomobject]@{ KeyName = 'DEVPKEY_PciDevice_AERCapabilityPresent'; Data = $true },
                    [pscustomobject]@{ KeyName = 'DEVPKEY_PciDevice_MaxLinkSpeed'; Data = 3 },
                    [pscustomobject]@{ KeyName = 'DEVPKEY_PciDevice_CurrentLinkSpeed'; Data = 2 },
                    [pscustomobject]@{ KeyName = 'DEVPKEY_PciDevice_MaxLinkWidth'; Data = 16 },
                    [pscustomobject]@{ KeyName = 'DEVPKEY_PciDevice_CurrentLinkWidth'; Data = 16 },
                    [pscustomobject]@{ KeyName = 'DEVPKEY_Device_BusNumber'; Data = 5 },
                    [pscustomobject]@{ KeyName = 'DEVPKEY_Device_Address'; Data = 0 }
                )
            }
            $swDownId {
                return @(
                    [pscustomobject]@{ KeyName = 'DEVPKEY_Device_Parent'; Data = $rpId },
                    [pscustomobject]@{ KeyName = 'DEVPKEY_PciDevice_DeviceType'; Data = 10 },
                    [pscustomobject]@{ KeyName = 'DEVPKEY_Device_BusNumber'; Data = 3 },
                    [pscustomobject]@{ KeyName = 'DEVPKEY_Device_Address'; Data = 524288 }
                )
            }
            $rpId {
                return @(
                    [pscustomobject]@{ KeyName = 'DEVPKEY_Device_Parent'; Data = 'ACPI\PNP0A08\0' },
                    [pscustomobject]@{ KeyName = 'DEVPKEY_PciDevice_DeviceType'; Data = 8 },
                    [pscustomobject]@{ KeyName = 'DEVPKEY_Device_BusNumber'; Data = 0 },
                    [pscustomobject]@{ KeyName = 'DEVPKEY_Device_Address'; Data = 65536 }
                )
            }
            default { return @() }
        }
    }
    function Get-RawPowerCfgAspm {
        return @"
Power Scheme GUID: 381b4222-f694-41f0-9685-ff5bb260df2e  (Balanced)
  Subgroup GUID: 501a4d13-42af-4429-9fd1-a8218c268e20  (PCI Express)
    Power Setting GUID: ee12f906-d277-404b-b6da-e5fa1a576df5  (Link State Power Management)
    Current AC Power Setting Index: 0x00000002
    Current DC Power Setting Index: 0x00000001
"@
    }
    function Get-RawNvidiaXml {
        return @"
<?xml version="1.0" ?>
<nvidia_smi_log>
  <gpu id="00000000:05:00.0">
    <pci>
      <pci_bus_id>00000000:05:00.0</pci_bus_id>
      <pci_gpu_link_info>
        <pcie_gen><max_host_link_gen>3</max_host_link_gen></pcie_gen>
      </pci_gpu_link_info>
      <replay_counter>0</replay_counter>
      <replay_rollover_counter>0</replay_rollover_counter>
    </pci>
    <bar1_memory_usage>
      <total>8192 MiB</total>
      <used>2 MiB</used>
      <free>8190 MiB</free>
    </bar1_memory_usage>
  </gpu>
</nvidia_smi_log>
"@
    }
    function Get-RawCimDeviceMemoryRanges {
        param([string]$PnpDeviceId)
        return @(
            [pscustomobject]@{ StartingAddress = 3758096384; EndingAddress = 4026531839 },
            [pscustomobject]@{ StartingAddress = 8589934592; EndingAddress = 17179869183 }
        )
    }

    $inv = @(
        [pscustomobject]@{
            instance_id = $otherGpuId
            bdf = [pscustomobject]@{ value = '0000:00:02.0'; source = 'pnp'; unit = $null; status = 'ok' }
            vendor_id = [pscustomobject]@{ value = '1002'; source = 'pnp'; unit = $null; status = 'ok' }
            device_id = [pscustomobject]@{ value = '1638'; source = 'pnp'; unit = $null; status = 'ok' }
            subsystem_id = [pscustomobject]@{ value = '88091043'; source = 'pnp'; unit = $null; status = 'ok' }
            revision = [pscustomobject]@{ value = 'C9'; source = 'pnp'; unit = $null; status = 'ok' }
            name = [pscustomobject]@{ value = 'AMD Radeon Graphics'; source = 'cim'; unit = $null; status = 'ok' }
            pnp_status = [pscustomobject]@{ value = 'OK'; source = 'pnp'; unit = $null; status = 'ok' }
            driver_version = [pscustomobject]@{ value = '31.0.21921.1000'; source = 'cim'; unit = $null; status = 'ok' }
        },
        [pscustomobject]@{
            instance_id = $gpuId
            bdf = [pscustomobject]@{ value = '0000:05:00.0'; source = 'pnp'; unit = $null; status = 'ok' }
            vendor_id = [pscustomobject]@{ value = '10DE'; source = 'pnp'; unit = $null; status = 'ok' }
            device_id = [pscustomobject]@{ value = '1F0B'; source = 'pnp'; unit = $null; status = 'ok' }
            subsystem_id = [pscustomobject]@{ value = '000010DE'; source = 'pnp'; unit = $null; status = 'ok' }
            revision = [pscustomobject]@{ value = 'A1'; source = 'pnp'; unit = $null; status = 'ok' }
            name = [pscustomobject]@{ value = 'NVIDIA CMP 40HX'; source = 'cim'; unit = $null; status = 'ok' }
            pnp_status = [pscustomobject]@{ value = 'OK'; source = 'pnp'; unit = $null; status = 'ok' }
            driver_version = [pscustomobject]@{ value = '32.0.15.6094'; source = 'cim'; unit = $null; status = 'ok' }
        }
    )

    $topo = Get-PcieTopologyInfo -TargetGpu $inv[1]
    Assert-Equal $topo.root_port.identified $true 'root port identified behind switch'
    Assert-Equal $topo.root_port.vendor_id '8086' 'root port VID 8086'
    Assert-Equal $topo.root_port.device_id '1901' 'root port DID 1901'
    Assert-True ($topo.upstream_chain.Count -ge 3) 'chain contains endpoint, switch, and root port'
    Assert-Equal $topo.aspm.policy_ac.value 'maximum_power_savings' 'AC ASPM index 2'
    Assert-Equal $topo.aspm.policy_dc.value 'moderate_power_savings' 'DC ASPM index 1'
    Assert-Equal $topo.pcie_caps.mps_supported_bytes.value 256 'MPS max 256B'
    Assert-Equal $topo.pcie_caps.mps_current_bytes.value 128 'MPS current 128B'
    Assert-Equal $topo.pcie_caps.mrrs_current_bytes.value 512 'MRRS current 512B'
    Assert-Equal $topo.pcie_caps.aer_capable.value $true 'AER capability parsed'
    Assert-Equal $topo.pcie_caps.replay_counter.value 0 'replay_counter 0'
    Assert-Equal $topo.rebar.bar1_total_mib.value 8192 'BAR1 8192 MiB parsed'
    Assert-Equal $topo.rebar.rebar_capability_status 'unknown' 'BAR1 alone MUST keep ReBAR status unknown'
    Assert-Equal $topo.rebar.allocated_memory_bars.Count 2 'WMI memory bars recorded'
    Assert-True ($topo.rebar.allocated_memory_bars[1].above_4g) 'above_4g flag detected'

    # Full report integrates topology cleanly and passes Node schema validator without leaking InstanceIds
    $ctx = [pscustomobject]@{ mod_state = 'stock'; mod_type = 'none'; riser = 'direct'; slot = 'cpu_x16'; stage = 'baseline'; notes = '' }
    $rep = New-Report -Inventory $inv -Nvidia (New-EmptyNvidiaBlock -Status 'skipped') -Context $ctx -Topology $topo
    Assert-Equal $rep.completeness.topology.status 'partial' 'topology remains partial without user-mode ReBAR ext cap/TLS'
    Assert-True ($rep.completeness.topology.missing -contains 'rebar_capability') 'rebar_capability listed missing'
    $json = $rep | ConvertTo-Json -Depth 12
    Assert-True (-not $json.Contains('AAAA')) 'raw PnP InstanceId segment must not leak into payload'
    $tmp = Join-Path ([IO.Path]::GetTempPath()) ("vga-topo-" + [guid]::NewGuid() + ".json")
    try {
        [IO.File]::WriteAllText($tmp, $json, (New-Object Text.UTF8Encoding($false)))
        $nodeOut = & node -e "const fs=require('fs'), r=require(process.argv[1]), d=JSON.parse(fs.readFileSync(process.argv[2],'utf8')); const v=r.validateReport(d), p=r.findPii(d); if(!v.ok || p.length){ console.log(JSON.stringify({v,p})); process.exit(1); }" $reportCjsPath $tmp
        Assert-Equal $LASTEXITCODE 0 "Topology v2 report failed Node schema check: $nodeOut"
    } finally {
        Remove-Item -LiteralPath $tmp -Force -ErrorAction SilentlyContinue
    }

    # Missing parent chain case
    function Get-RawPnpDeviceProperties { param([string]$InstanceId) return @() }
    $topoMiss = Get-PcieTopologyInfo -TargetGpu $inv[1]
    Assert-Equal $topoMiss.root_port.identified $false 'missing parent chain -> root_port.identified false'
}

# =========================================================================
# Phase 2 Task 3 RED Tests: EventLog WHEA/TDR window + Load workflow & thermal stop
# =========================================================================

Invoke-TestCase 'p2_stability_events_distinguishes_empty_denied_out_of_window_other_gpu_non_pcie_and_unattributed' {
    $winStart = [DateTime]::Parse('2026-11-22T02:00:00Z').ToUniversalTime()
    $winEnd   = [DateTime]::Parse('2026-11-22T02:01:00Z').ToUniversalTime()

    # Case A: Clean empty Event Log (NoMatchingEventsFound semantics)
    function Get-RawSystemWinEvents { param($StartTime, $EndTime) return @() }
    $stEmpty = Get-StabilityEvents -WindowStartedUtc $winStart -WindowFinishedUtc $winEnd -TargetBdf '0000:01:00.0'
    Assert-Equal $stEmpty.query_status 'ok' 'empty event log is query_status=ok'
    Assert-Equal $stEmpty.whea.total_in_window 0 '0 WHEA in window'
    Assert-Equal $stEmpty.tdr.total_in_window 0 '0 TDR in window'

    $inv = @([pscustomobject]@{
        bdf = [pscustomobject]@{ value = '0000:01:00.0'; source = 'pnp'; unit = $null; status = 'ok' }
        vendor_id = [pscustomobject]@{ value = '10DE'; source = 'pnp'; unit = $null; status = 'ok' }
        device_id = [pscustomobject]@{ value = '2189'; source = 'pnp'; unit = $null; status = 'ok' }
        subsystem_id = [pscustomobject]@{ value = '000010DE'; source = 'pnp'; unit = $null; status = 'ok' }
        revision = [pscustomobject]@{ value = 'A1'; source = 'pnp'; unit = $null; status = 'ok' }
        name = [pscustomobject]@{ value = 'CMP 30HX'; source = 'cim'; unit = $null; status = 'ok' }
        pnp_status = [pscustomobject]@{ value = 'OK'; source = 'pnp'; unit = $null; status = 'ok' }
        driver_version = [pscustomobject]@{ value = '32.0.15.6094'; source = 'cim'; unit = $null; status = 'ok' }
    })
    $ctx = [pscustomobject]@{ mod_state = 'stock'; mod_type = 'none'; riser = 'direct'; slot = 'cpu_x16'; stage = 'baseline'; notes = '' }
    $benchFull = [pscustomobject]@{ status = 'ok'; bdf = '0000:01:00.0'; compute_capability = '7.5'; transfer_size_mb = 64; pinned_host = $true; h2d_bandwidth_gbps = 5.9; d2h_bandwidth_gbps = 6.0; fp32_kernel_ok = $true; fp32_gflops = 60.0; has_timeseries = $true }
    $repLoadOk = New-Report -Inventory $inv -Nvidia (New-EmptyNvidiaBlock -Status 'skipped') -Context $ctx -LoadBench $benchFull -Stability $stEmpty
    Assert-Equal $repLoadOk.completeness.stability.status 'ok' 'stability ok when load ran and 0 events matched'
    Assert-True ($repLoadOk.completeness.stability.reason.Contains('không thấy sự kiện')) 'empty ok reason stated explicitly'

    # Case B: Permission denied never claims clean window
    function Get-RawSystemWinEvents { param($StartTime, $EndTime) throw [System.UnauthorizedAccessException]::new('Attempted to perform an unauthorized operation at C:\Users\SecretAdmin\log.evtx') }
    $stDenied = Get-StabilityEvents -WindowStartedUtc $winStart -WindowFinishedUtc $winEnd -TargetBdf '0000:01:00.0'
    Assert-Equal $stDenied.query_status 'permission_denied' 'permission_denied surfaced'
    Assert-True (-not $stDenied.query_error.Contains('SecretAdmin')) 'PII redacted from query_error'
    $repDenied = New-Report -Inventory $inv -Nvidia (New-EmptyNvidiaBlock -Status 'skipped') -Context $ctx -LoadBench $benchFull -Stability $stDenied
    Assert-True ($repDenied.completeness.stability.status -ne 'ok') 'permission_denied must not mark stability ok'
    Assert-True (-not $repDenied.completeness.stability.reason.Contains('không thấy sự kiện')) 'permission_denied must NOT say no matching events'

    # Case C/D/E: Out-of-window, WHEA non-PCIe, WHEA other GPU, WHEA target GPU, TDR unattributed + Display 4101
    function Get-RawSystemWinEvents {
        param($StartTime, $EndTime)
        return @(
            [pscustomobject]@{ ProviderName = 'Microsoft-Windows-WHEA-Logger'; Id = 17; LevelDisplayName = 'Warning'; TimeCreated = $winStart.AddMinutes(-5); Message = 'PCI Express Error Bus:0 Device:1 Function:0'; Xml = '' },
            [pscustomobject]@{ ProviderName = 'Microsoft-Windows-WHEA-Logger'; Id = 18; LevelDisplayName = 'Error'; TimeCreated = $winStart.AddSeconds(10); Message = 'Machine Check Exception Processor Cache Error'; Xml = '' },
            [pscustomobject]@{ ProviderName = 'Microsoft-Windows-WHEA-Logger'; Id = 17; LevelDisplayName = 'Warning'; TimeCreated = $winStart.AddSeconds(15); Message = 'PCI Express Error 0000:08:00.0 C:\Users\OwnerSecret\dump'; Xml = '' },
            [pscustomobject]@{ ProviderName = 'Microsoft-Windows-WHEA-Logger'; Id = 17; LevelDisplayName = 'Warning'; TimeCreated = $winStart.AddSeconds(20); Message = 'PCI Express Root/Endpoint Error 0000:01:00.0 AER'; Xml = '' },
            [pscustomobject]@{ ProviderName = 'nvlddmkm'; Id = 13; LevelDisplayName = 'Error'; TimeCreated = $winStart.AddSeconds(25); Message = 'Graphics Exception on engine'; Xml = '' },
            [pscustomobject]@{ ProviderName = 'Display'; Id = 4101; LevelDisplayName = 'Warning'; TimeCreated = $winStart.AddSeconds(26); Message = 'Display driver nvlddmkm stopped responding'; Xml = '' }
        )
    }
    $stMixed = Get-StabilityEvents -WindowStartedUtc $winStart -WindowFinishedUtc $winEnd -TargetBdf '0000:01:00.0'
    Assert-Equal $stMixed.whea.out_of_window_count 1 'out-of-window WHEA counted separately'
    Assert-Equal $stMixed.whea.total_in_window 3 '3 WHEA in window'
    Assert-Equal $stMixed.whea.other_whea_count 2 'non-PCIe (ID 18) + other-GPU (0000:08:00.0) placed in other_whea_count'
    Assert-Equal $stMixed.whea.pcie_matched_count 1 'only target GPU 0000:01:00.0 matched pcie_matched_count'
    Assert-Equal $stMixed.tdr.candidate_tdr_count 2 'nvlddmkm 13 + Display 4101 candidates counted'
    Assert-Equal $stMixed.tdr.display_reset_count 1 'Display 4101 counted'
    Assert-Equal $stMixed.tdr.unattributed_count 2 'events without explicit BDF marked unattributed'

    $repMixed = New-Report -Inventory $inv -Nvidia (New-EmptyNvidiaBlock -Status 'skipped') -Context $ctx -LoadBench $benchFull -Stability $stMixed
    $jsonMixed = $repMixed | ConvertTo-Json -Depth 12
    Assert-True (-not $jsonMixed.Contains('OwnerSecret')) 'raw log PII never enters stability payload'
    $tmp = Join-Path ([IO.Path]::GetTempPath()) ("vga-stab-" + [guid]::NewGuid() + ".json")
    try {
        [IO.File]::WriteAllText($tmp, $jsonMixed, (New-Object Text.UTF8Encoding($false)))
        $nodeOut = & node -e "const fs=require('fs'), r=require(process.argv[1]), d=JSON.parse(fs.readFileSync(process.argv[2],'utf8')); const v=r.validateReport(d), p=r.findPii(d); if(!v.ok || p.length){ console.log(JSON.stringify({v,p})); process.exit(1); }" $reportCjsPath $tmp
        Assert-Equal $LASTEXITCODE 0 "Stability v2 report failed Node validation: $nodeOut"
    } finally {
        Remove-Item -LiteralPath $tmp -Force -ErrorAction SilentlyContinue
    }
}

Invoke-TestCase 'p2_load_test_workflow_samples_idle_load_recovery_and_stops_on_thermal_limit' {
    $inv = @([pscustomobject]@{
        bdf = [pscustomobject]@{ value = '0000:01:00.0'; source = 'pnp'; unit = $null; status = 'ok' }
        vendor_id = [pscustomobject]@{ value = '10DE'; source = 'pnp'; unit = $null; status = 'ok' }
        device_id = [pscustomobject]@{ value = '2189'; source = 'pnp'; unit = $null; status = 'ok' }
        subsystem_id = [pscustomobject]@{ value = '000010DE'; source = 'pnp'; unit = $null; status = 'ok' }
        revision = [pscustomobject]@{ value = 'A1'; source = 'pnp'; unit = $null; status = 'ok' }
        name = [pscustomobject]@{ value = 'CMP 30HX'; source = 'cim'; unit = $null; status = 'ok' }
        pnp_status = [pscustomobject]@{ value = 'OK'; source = 'pnp'; unit = $null; status = 'ok' }
        driver_version = [pscustomobject]@{ value = '32.0.15.6094'; source = 'cim'; unit = $null; status = 'ok' }
        profile = (Get-GpuProfileDetails -VendorId '10DE' -DeviceId '2189')
    })
    $script:SampleCall = 0
    function Get-GpuTelemetrySample {
        param([string]$TargetBdf)
        $script:SampleCall += 1
        $gen = if ($script:BenchStarted) { 2 } else { 1 }
        return [pscustomobject]@{ pcie_gen = $gen; pcie_width = 16; temp_c = 42.5; power_w = 55.0; clocks_sm_mhz = 1200; clocks_mem_mhz = 7000; util_gpu_pct = 50; pstate = 'P0' }
    }
    function Invoke-VgaBenchRaw {
        param([string]$TargetBdf, [int]$SizeMB, [int]$Iterations, [int]$TimeoutMs, [int]$DurationMs)
        $script:BenchStarted = $true
        return '{"status":"ok","bdf":"0000:01:00.0","driver_version":13050,"compute_capability":"7.5","benchmark_method":"nvcuda_pinned_host","warmup_included":true,"transfer_size_mb":64,"iterations":5,"pinned_host":true,"h2d_bandwidth_gbps":5.9,"h2d_min_gbps":5.7,"h2d_max_gbps":6.1,"d2h_bandwidth_gbps":6.0,"d2h_min_gbps":5.8,"d2h_max_gbps":6.2,"fp32_kernel_ok":true,"fp32_gflops":60.0,"duration_ms":320}'
    }
    $script:BenchStarted = $false

    $wf = Invoke-LoadTestWorkflow -TargetGpu $inv[0] -Nvidia (New-EmptyNvidiaBlock -Status 'skipped') -IdleSec 1 -LoadSec 1 -RecoverySec 1 -SampleIntervalMs 150
    Assert-Equal $wf.LoadTest.status 'ok' 'load workflow succeeds'
    Assert-Equal $wf.LoadTest.stop_reason 'completed' 'completed stop reason'
    Assert-True ($wf.LoadTest.timeseries.total_samples -ge 3) 'idle + load + recovery samples captured'
    $phases = @($wf.LoadTest.timeseries.samples | ForEach-Object { $_.phase })
    Assert-True ($phases -contains 'idle' -and $phases -contains 'load' -and $phases -contains 'recovery') 'all 3 phases present in timeseries'
    $idleGen = @($wf.LoadTest.timeseries.samples | Where-Object phase -eq 'idle' | Select-Object -First 1)[0].pcie_gen
    $loadGen = @($wf.LoadTest.timeseries.samples | Where-Object phase -eq 'load' | Select-Object -First 1)[0].pcie_gen
    $recoveryGen = @($wf.LoadTest.timeseries.samples | Where-Object phase -eq 'recovery' | Select-Object -First 1)[0].pcie_gen
    Assert-Equal $idleGen 1 'idle generation remains an idle-only observation'
    Assert-Equal $loadGen 2 'load generation is reported separately from idle'
    Assert-Equal $recoveryGen 2 'recovery observation remains distinct from load'

    # Thermal limit watchdog stops workflow cleanly and retains samples collected before trip
    $script:BenchStarted = $false
    function Get-GpuTelemetrySample {
        param([string]$TargetBdf)
        return [pscustomobject]@{ pcie_gen = 2; pcie_width = 16; temp_c = 92.0; power_w = 55.0; clocks_sm_mhz = 1200; clocks_mem_mhz = 7000; util_gpu_pct = 90; pstate = 'P0' }
    }
    $wfHot = Invoke-LoadTestWorkflow -TargetGpu $inv[0] -Nvidia (New-EmptyNvidiaBlock -Status 'skipped') -IdleSec 0 -LoadSec 2 -RecoverySec 0 -SampleIntervalMs 150 -MaxTempC 85
    Assert-Equal $wfHot.LoadTest.stop_reason 'thermal_limit' 'thermal limit stopped workflow'
    Assert-True ($wfHot.LoadTest.timeseries.total_samples -ge 1) 'partial samples retained on thermal stop'

    $ctx = [pscustomobject]@{ mod_state = 'stock'; mod_type = 'none'; riser = 'direct'; slot = 'cpu_x16'; stage = 'baseline'; notes = '' }
    $rep = New-Report -Inventory $inv -Nvidia (New-EmptyNvidiaBlock -Status 'skipped') -Context $ctx -LoadBench $wf.BenchResult -LoadTest $wf.LoadTest
    Assert-Equal $rep.completeness.link_load.status 'ok' 'link_load becomes ok with full timeseries'
    $json = $rep | ConvertTo-Json -Depth 12
    $tmp = Join-Path ([IO.Path]::GetTempPath()) ("vga-load-" + [guid]::NewGuid() + ".json")
    try {
        [IO.File]::WriteAllText($tmp, $json, (New-Object Text.UTF8Encoding($false)))
        $nodeOut = & node -e "const fs=require('fs'), r=require(process.argv[1]), d=JSON.parse(fs.readFileSync(process.argv[2],'utf8')); const v=r.validateReport(d), p=r.findPii(d); if(!v.ok || p.length){ console.log(JSON.stringify({v,p})); process.exit(1); }" $reportCjsPath $tmp
        Assert-Equal $LASTEXITCODE 0 "LoadTest v2 report failed Node validation: $nodeOut"
    } finally {
        Remove-Item -LiteralPath $tmp -Force -ErrorAction SilentlyContinue
    }
}

# =========================================================================
# Phase 3 Task 4 RED Tests: Local Report Comparison, Deltas, Confounders, Atomic Pointer
# =========================================================================

Invoke-TestCase 'p3_comparison_pairs_valid_experiment_detects_confounders_rejects_bad_order_or_gpu_and_updates_pointer_atomically' {
    $expDir = Join-Path ([IO.Path]::GetTempPath()) ("vga-cmp-" + [guid]::NewGuid())
    try {
        [void][IO.Directory]::CreateDirectory($expDir)
        $origKeep = $env:VGA_KEEP_HISTORY
        $env:VGA_KEEP_HISTORY = '1'

        $inv = @([pscustomobject]@{
            bdf = [pscustomobject]@{ value = '0000:02:00.0'; source = 'pnp'; unit = $null; status = 'ok' }
            vendor_id = [pscustomobject]@{ value = '10DE'; source = 'pnp'; unit = $null; status = 'ok' }
            device_id = [pscustomobject]@{ value = '1F0B'; source = 'pnp'; unit = $null; status = 'ok' }
            subsystem_id = [pscustomobject]@{ value = '000010DE'; source = 'pnp'; unit = $null; status = 'ok' }
            revision = [pscustomobject]@{ value = 'A1'; source = 'pnp'; unit = $null; status = 'ok' }
            name = [pscustomobject]@{ value = 'NVIDIA CMP 40HX'; source = 'cim'; unit = $null; status = 'ok' }
            pnp_status = [pscustomobject]@{ value = 'OK'; source = 'pnp'; unit = $null; status = 'ok' }
            driver_version = [pscustomobject]@{ value = '32.0.15.6094'; source = 'cim'; unit = $null; status = 'ok' }
            pcie = [ordered]@{
                max_gen = [pscustomobject]@{ value = 3; source = 'pnp'; unit = 'gen'; status = 'ok' }
                current_gen = [pscustomobject]@{ value = 1; source = 'pnp'; unit = 'gen'; status = 'ok' }
                max_width = [pscustomobject]@{ value = 16; source = 'pnp'; unit = 'lanes'; status = 'ok' }
                current_width = [pscustomobject]@{ value = 16; source = 'pnp'; unit = 'lanes'; status = 'ok' }
            }
        })

        $mkLt = {
            param([double]$h2d, [double]$d2h, [double]$gf, [bool]$pinned = $true, [int]$sz = 64)
            return [ordered]@{
                status = 'ok'; reason = 'ok'; helper_name = 'vgabench'; helper_version = '1.0.0'; target_bdf = '0000:02:00.0'
                started_utc = '2026-11-22T02:00:00Z'; finished_utc = '2026-11-22T02:00:10Z'; stop_reason = 'completed'
                schedule = [ordered]@{ idle_sec = 1; load_sec = 2; recovery_sec = 1; sample_interval_ms = 1000; warmup_included = $true }
                actual_duration_ms = 4000; thresholds = [ordered]@{ max_temp_c = 85; max_power_w = 250; timeout_ms = 15000 }
                pcie_bandwidth = [ordered]@{
                    method = $(if ($pinned) { 'nvcuda_pinned_host' } else { 'nvcuda_pageable_host' }); pinned_host = $pinned; transfer_size_mb = $sz; iterations = 5
                    h2d_median_gbps = New-ReportField $h2d 'vgabench' 'GB/s'; h2d_min_gbps = New-ReportField $h2d 'vgabench' 'GB/s'; h2d_max_gbps = New-ReportField $h2d 'vgabench' 'GB/s'
                    d2h_median_gbps = New-ReportField $d2h 'vgabench' 'GB/s'; d2h_min_gbps = New-ReportField $d2h 'vgabench' 'GB/s'; d2h_max_gbps = New-ReportField $d2h 'vgabench' 'GB/s'
                }
                compute_test = [ordered]@{
                    driver_api_version = 13050; compute_capability = '7.5'; fp32_kernel_name = 'fp32_saxpy'; fp32_kernel_ok = $true
                    fp32_gflops = New-ReportField $gf 'vgabench' 'GFLOPS'; tensor_check_status = 'skipped'; tensor_reason = 'Chưa thử Tensor'
                }
                timeseries = [ordered]@{ total_samples = 1; included_samples = 1; truncated_to_local = $false; samples = @([ordered]@{ phase = 'load'; rel_ms = 0; utc = '2026-11-22T02:00:01Z'; pcie_gen = 1; pcie_width = 16; temp_c = 40.0; power_w = 50.0; clocks_sm_mhz = 1200; clocks_mem_mhz = 7000; util_gpu_pct = 50; pstate = 'P0' }) }
            }
        }
        $benchBase = [pscustomobject]@{ status = 'ok'; bdf = '0000:02:00.0'; compute_capability = '7.5'; transfer_size_mb = 64; pinned_host = $true; h2d_bandwidth_gbps = 3.1; d2h_bandwidth_gbps = 3.2; fp32_kernel_ok = $true; fp32_gflops = 50.0; has_timeseries = $true }
        $ctxBefore = [pscustomobject]@{ mod_state = 'stock'; mod_type = 'none'; riser = 'direct'; slot = 'cpu_x16'; stage = 'before_unlock'; notes = '' }
        $rep1 = New-Report -Inventory $inv -Nvidia (New-EmptyNvidiaBlock -Status 'skipped') -Context $ctxBefore -ExperimentDir $expDir -KeepHistory -LoadBench $benchBase -LoadTest (& $mkLt 3.1 3.2 50.0 $true 64)
        [void](Save-LocalReport -Report $rep1 -Dir $expDir -KeepHistory)

        # Case 1: Valid forward after_unlock with BDF shift 0000:02:00.0 -> 0000:03:00.0
        $inv2 = @([pscustomobject]@{
            bdf = [pscustomobject]@{ value = '0000:03:00.0'; source = 'pnp'; unit = $null; status = 'ok' }
            vendor_id = $inv[0].vendor_id; device_id = $inv[0].device_id; subsystem_id = $inv[0].subsystem_id; revision = $inv[0].revision
            name = $inv[0].name; pnp_status = $inv[0].pnp_status; driver_version = $inv[0].driver_version
            pcie = [ordered]@{ max_gen = New-ReportField 3 'pnp' 'gen'; current_gen = New-ReportField 2 'pnp' 'gen'; max_width = New-ReportField 16 'pnp' 'lanes'; current_width = New-ReportField 16 'pnp' 'lanes' }
        })
        $benchAfter = [pscustomobject]@{ status = 'ok'; bdf = '0000:03:00.0'; compute_capability = '7.5'; transfer_size_mb = 64; pinned_host = $true; h2d_bandwidth_gbps = 6.1; d2h_bandwidth_gbps = 6.2; fp32_kernel_ok = $true; fp32_gflops = 55.0; has_timeseries = $true }
        $ctxAfter = [pscustomobject]@{ mod_state = 'modded'; mod_type = 'efi'; riser = 'direct'; slot = 'cpu_x16'; stage = 'after_unlock'; notes = '' }
        $rep2 = New-Report -Inventory $inv2 -Nvidia (New-EmptyNvidiaBlock -Status 'skipped') -Context $ctxAfter -ExperimentDir $expDir -KeepHistory -LoadBench $benchAfter -LoadTest (& $mkLt 6.1 6.2 55.0 $true 64)
        Assert-Equal $rep2.evidence_level 'compared' 'valid paired load comparison elevates evidence_level to compared'
        Assert-Equal $rep2.completeness.comparison.status 'ok' 'comparison completeness ok'
        Assert-Equal $rep2.comparison.status 'ok' 'comparison object status ok'
        Assert-True ($rep2.comparison.gpu_identity_matched) 'BDF shift matched via PCI IDs and slot'
        $h2dDelta = $rep2.comparison.deltas | Where-Object { $_.metric -eq 'h2d_median_gbps' } | Select-Object -First 1
        Assert-Equal $h2dDelta.delta 3.0 'H2D delta 6.1 - 3.1 = 3.0 GB/s'
        $tmp2 = Join-Path $expDir 'validate-cmp.json'
        [IO.File]::WriteAllText($tmp2, ($rep2 | ConvertTo-Json -Depth 12), (New-Object Text.UTF8Encoding($false)))
        $nodeOut = & node -e "const fs=require('fs'), r=require(process.argv[1]), d=JSON.parse(fs.readFileSync(process.argv[2],'utf8')); const v=r.validateReport(d), p=r.findPii(d); if(!v.ok || p.length){ console.log(JSON.stringify({v,p})); process.exit(1); }" $reportCjsPath $tmp2
        Assert-Equal $LASTEXITCODE 0 "Compared v2 report passes Node validation: $nodeOut"

        # Case 2: Wrong stage order (after_unlock -> before_unlock) stays partial
        [void](Save-LocalReport -Report $rep2 -Dir $expDir -KeepHistory)
        $repRev = New-Report -Inventory $inv2 -Nvidia (New-EmptyNvidiaBlock -Status 'skipped') -Context $ctxBefore -ExperimentDir $expDir -KeepHistory -LoadBench $benchAfter -LoadTest (& $mkLt 6.1 6.2 55.0 $true 64)
        Assert-True ($repRev.completeness.comparison.status -ne 'ok') 'reverse stage order keeps comparison partial'
        Assert-Equal $repRev.comparison.stage_order_valid $false 'stage_order_valid=false on reverse transition'

        # Case 3: Method/size mismatch marks bandwidth delta incompatible and confounder
        $repMismatch = New-Report -Inventory $inv2 -Nvidia (New-EmptyNvidiaBlock -Status 'skipped') -Context $ctxAfter -ExperimentDir $expDir -KeepHistory -LoadBench $benchAfter -LoadTest (& $mkLt 6.1 6.2 55.0 $false 16)
        Assert-True ($repMismatch.completeness.comparison.status -ne 'ok') 'incompatible transfer size/method cannot complete comparison'
        Assert-True ($repMismatch.comparison.confounders.Count -ge 1) 'method/size difference flagged as confounder'

        # Case 4: Ambiguous two identical GPUs when BDF shifted (previous was 0000:03:00.0)
        $invTwoSame = @(
            [pscustomobject]@{
                bdf = [pscustomobject]@{ value = '0000:04:00.0'; source = 'pnp'; unit = $null; status = 'ok' }
                vendor_id = $inv[0].vendor_id; device_id = $inv[0].device_id; subsystem_id = $inv[0].subsystem_id; revision = $inv[0].revision
                name = $inv[0].name; pnp_status = $inv[0].pnp_status; driver_version = $inv[0].driver_version
            },
            [pscustomobject]@{
                bdf = [pscustomobject]@{ value = '0000:05:00.0'; source = 'pnp'; unit = $null; status = 'ok' }
                vendor_id = $inv[0].vendor_id; device_id = $inv[0].device_id; subsystem_id = $inv[0].subsystem_id; revision = $inv[0].revision
                name = $inv[0].name; pnp_status = $inv[0].pnp_status; driver_version = $inv[0].driver_version
            }
        )
        $repAmb = New-Report -Inventory $invTwoSame -Nvidia (New-EmptyNvidiaBlock -Status 'skipped') -Context $ctxAfter -ExperimentDir $expDir -KeepHistory -LoadBench $benchAfter -LoadTest (& $mkLt 6.1 6.2 55.0 $true 64)
        Assert-Equal $repAmb.comparison.gpu_identity_matched $false 'two identical GPUs with shifted BDF require explicit confirmation'

        # Case 5: Atomic pointer points to last successfully saved report and leaves no tmp files
        $ptrPath = Join-Path $expDir 'last_report_id.txt'
        Assert-True (Test-Path -LiteralPath $ptrPath) 'last_report_id.txt exists after Save-LocalReport'
        Assert-Equal ([IO.File]::ReadAllText($ptrPath, [Text.Encoding]::UTF8).Trim()) $rep2.report_id 'pointer updated to rep2 after ZIP succeeded'
        $tmpPtrs = @(Get-ChildItem -LiteralPath $expDir -Filter 'last_report_id.tmp.*' -File -ErrorAction SilentlyContinue)
        Assert-Equal $tmpPtrs.Count 0 'no leftover atomic temp pointer files'
    } finally {
        $env:VGA_KEEP_HISTORY = $origKeep
        Remove-Item -LiteralPath $expDir -Recurse -Force -ErrorAction SilentlyContinue
    }
}

# =========================================================================
# Phase 4 Task 10 RED Tests: PII IPv6/UserPath, JSON Escaping & CLI Bounds
# =========================================================================

Invoke-TestCase 'p4_t10_remove_pii_and_json_preserve_registry_paths' {
    foreach ($ipv6Text in @('IPv6:2001:db8::1', 'ip:fe80::1234', 'addr:::1', 'host:::1')) {
        $red = Remove-Pii -Text $ipv6Text
        Assert-True ($red.Contains('[IPV6]')) "expected [IPV6] in '$red' from '$ipv6Text'"
    }
    Assert-Equal (Remove-Pii -Text '0000:01:00.0') '0000:01:00.0' 'PCI BDF preserved'
    Assert-Equal (Remove-Pii -Text 'std::bad') 'std::bad' 'C++ std::bad preserved'

    $spacedNoExt = Remove-Pii -Text 'C:\Users\Nguyen Van A today'
    Assert-Equal $spacedNoExt '[PATH_USER]' "spaced user path without extension stripped completely, got '$spacedNoExt'"

    $rep = New-SampleTestReport
    $rep.context.notes = 'Path D:\CMP\tools\vgabench.exe and HKLM\SYSTEM\CurrentControlSet\Control'
    $san = ConvertTo-SanitizedReportJson -Report $rep
    Assert-True $san.Ok 'ConvertTo-SanitizedReportJson ok'
    $parsedBack = $san.JsonText | ConvertFrom-Json
    Assert-Equal $parsedBack.context.notes 'Path D:\CMP\tools\vgabench.exe and HKLM\SYSTEM\CurrentControlSet\Control' 'escaped backslashes in technical paths must not trigger UNC redaction'
}

Invoke-TestCase 'p4_t10_cli_target_bdf_and_duration_bounds' {
    $batRaw = [IO.File]::ReadAllText($batPath, (New-Object Text.UTF8Encoding($false)))
    Assert-True ($batRaw -match '(?i)if /i "%~1"=="-TargetBdf"') 'BAT :parse_args supports -TargetBdf'

    $expDir = Join-Path ([IO.Path]::GetTempPath()) ("vga-bounds-" + [guid]::NewGuid())
    $origDir = $env:VGA_BAT_DIR
    $origIdle = $env:VGA_IDLE_SEC
    $origLoad = $env:VGA_LOAD_SEC
    $origRec = $env:VGA_RECOVERY_SEC
    $script:CapturedLoadArgs = $null
    try {
        [void][IO.Directory]::CreateDirectory($expDir)
        $env:VGA_BAT_DIR = $expDir
        $env:VGA_IDLE_SEC = '999999999999'
        $env:VGA_LOAD_SEC = '-5'
        $env:VGA_RECOVERY_SEC = '120'
        function Get-VgaInventory {
            return @([pscustomobject]@{
                bdf = [pscustomobject]@{ value = '0000:01:00.0'; source = 'pnp'; unit = $null; status = 'ok' }
                vendor_id = [pscustomobject]@{ value = '10DE'; source = 'pnp'; unit = $null; status = 'ok' }
                device_id = [pscustomobject]@{ value = '1F07'; source = 'pnp'; unit = $null; status = 'ok' }
                subsystem_id = [pscustomobject]@{ value = '86701043'; source = 'pnp'; unit = $null; status = 'ok' }
                revision = [pscustomobject]@{ value = 'A1'; source = 'pnp'; unit = $null; status = 'ok' }
                name = [pscustomobject]@{ value = 'RTX 2070'; source = 'cim'; unit = $null; status = 'ok' }
                pnp_status = [pscustomobject]@{ value = 'OK'; source = 'pnp'; unit = $null; status = 'ok' }
                driver_version = [pscustomobject]@{ value = '32.0.16.2101'; source = 'cim'; unit = $null; status = 'ok' }
            })
        }
        function Get-NvidiaInfo { param($Inventory, $TargetBdf) return (New-EmptyNvidiaBlock -Status 'skipped') }
        function Invoke-LoadTestWorkflow {
            param($TargetGpu, $Nvidia, [int]$IdleSec, [int]$LoadSec, [int]$RecoverySec)
            $script:CapturedLoadArgs = @{ Idle = $IdleSec; Load = $LoadSec; Rec = $RecoverySec }
            return [pscustomobject]@{ BenchResult = $null; LoadTest = $null; FullSamples = @() }
        }
        Start-CollectorInteractive -SaveOnly -RunLoadTest
        Assert-True ($null -ne $script:CapturedLoadArgs) 'Invoke-LoadTestWorkflow called'
        Assert-Equal $script:CapturedLoadArgs.Idle 60 'oversized IdleSec clamped to 60'
        Assert-Equal $script:CapturedLoadArgs.Load 0 'negative LoadSec clamped to 0'
        Assert-Equal $script:CapturedLoadArgs.Rec 60 'RecoverySec > 60 clamped to 60'
    } finally {
        $env:VGA_BAT_DIR = $origDir
        $env:VGA_IDLE_SEC = $origIdle
        $env:VGA_LOAD_SEC = $origLoad
        $env:VGA_RECOVERY_SEC = $origRec
        Remove-Item -LiteralPath $expDir -Recurse -Force -ErrorAction SilentlyContinue
    }
}

Invoke-TestCase 'p4_t11_topology_pciprop_codes_multi_gpu_xml_isolation_and_localized_powercfg' {
    # 1. Verify Get-RawPowerCfgAspm passes all 4 arguments including ASPM setting GUID
    $script:CapturedPowerCfgArgs = $null
    function Invoke-ExternalCommandWithTimeout {
        param([string]$FilePath, [string[]]$Arguments)
        $script:CapturedPowerCfgArgs = $Arguments
        return [pscustomobject]@{ ExitCode = 0; Output = 'ok'; TimedOut = $false }
    }
    [void](Get-RawPowerCfgAspm)
    Assert-Equal $script:CapturedPowerCfgArgs.Count 4 'powercfg /query takes 4 args'
    Assert-Equal $script:CapturedPowerCfgArgs[3] 'ee12f906-d277-404b-b6da-e5fa1a576df5' 'ASPM setting GUID passed'

    # 2. Verify pciprop.h codes (2=endpoint, 9=upstream_switch, 10=downstream_switch, 8=root_port, 5=endpoint, 13=bridge)
    #    + 2 NVIDIA GPUs where target 0000:02:00.0 (Code 43) is absent from XML containing only 0000:01:00.0
    #    + localized powercfg output without English labels
    $gpuId = 'PCI\VEN_10DE&DEV_1F0B&SUBSYS_000010DE&REV_A1\5&AAAA&0&0008'
    $swDownId = 'PCI\VEN_10B5&DEV_8747&REV_CA\4&BBBB&0&0808'
    $swUpId = 'PCI\VEN_10B5&DEV_8747&REV_CA\4&CCCC&0&0008'
    $rpId = 'PCI\VEN_8086&DEV_1901&REV_07\3&11583659&0&08'
    function Get-RawPnpDeviceByInstanceId {
        param([string]$InstanceId)
        return [pscustomobject]@{ InstanceId = $InstanceId; FriendlyName = 'Generic PCI Device'; Status = 'OK' }
    }
    function Get-RawPnpDeviceProperties {
        param([string]$InstanceId)
        switch ($InstanceId) {
            $gpuId { return @(
                [pscustomobject]@{ KeyName = 'DEVPKEY_Device_Parent'; Data = $swDownId },
                [pscustomobject]@{ KeyName = 'DEVPKEY_PciDevice_DeviceType'; Data = 2 },
                [pscustomobject]@{ KeyName = 'DEVPKEY_Device_BusNumber'; Data = 2 },
                [pscustomobject]@{ KeyName = 'DEVPKEY_Device_Address'; Data = 0 }
            ) }
            $swDownId { return @(
                [pscustomobject]@{ KeyName = 'DEVPKEY_Device_Parent'; Data = $swUpId },
                [pscustomobject]@{ KeyName = 'DEVPKEY_PciDevice_DeviceType'; Data = 10 }
            ) }
            $swUpId { return @(
                [pscustomobject]@{ KeyName = 'DEVPKEY_Device_Parent'; Data = $rpId },
                [pscustomobject]@{ KeyName = 'DEVPKEY_PciDevice_DeviceType'; Data = 9 }
            ) }
            $rpId { return @(
                [pscustomobject]@{ KeyName = 'DEVPKEY_Device_Parent'; Data = 'ACPI\PNP0A08\0' },
                [pscustomobject]@{ KeyName = 'DEVPKEY_PciDevice_DeviceType'; Data = 8 }
            ) }
            default { return @() }
        }
    }
    function Get-RawPowerCfgAspm {
        return @"
GUID của sơ đồ nguồn: 381b4222-f694-41f0-9685-ff5bb260df2e  (Cân bằng)
  GUID nhóm con: 501a4d13-42af-4429-9fd1-a8218c268e20  (PCI Express)
    GUID thiết đặt nguồn: ee12f906-d277-404b-b6da-e5fa1a576df5  (ASPM)
    Chỉ số thiết đặt nguồn AC hiện tại: 0x00000000
    Chỉ số thiết đặt nguồn DC hiện tại: 0x00000002
"@
    }
    function Get-RawNvidiaXml {
        return @"
<?xml version="1.0" ?>
<nvidia_smi_log>
  <gpu id="00000000:01:00.0">
    <pci>
      <pci_bus_id>00000000:01:00.0</pci_bus_id>
      <pci_gpu_link_info><pcie_gen><max_host_link_gen>3</max_host_link_gen></pcie_gen></pci_gpu_link_info>
      <replay_counter>7</replay_counter>
      <replay_rollover_counter>1</replay_rollover_counter>
    </pci>
    <bar1_memory_usage><total>256 MiB</total><used>2 MiB</used><free>254 MiB</free></bar1_memory_usage>
  </gpu>
</nvidia_smi_log>
"@
    }
    function Get-RawCimDeviceMemoryRanges { param([string]$PnpDeviceId) return @() }

    $targetGpu = [pscustomobject]@{
        instance_id = $gpuId
        bdf = [pscustomobject]@{ value = '0000:02:00.0'; source = 'pnp'; unit = $null; status = 'ok' }
        vendor_id = [pscustomobject]@{ value = '10DE'; source = 'pnp'; unit = $null; status = 'ok' }
        device_id = [pscustomobject]@{ value = '1F0B'; source = 'pnp'; unit = $null; status = 'ok' }
    }
    $topo = Get-PcieTopologyInfo -TargetGpu $targetGpu
    Assert-Equal $topo.upstream_chain[0].device_type 'endpoint' 'code 2 -> endpoint'
    Assert-Equal $topo.upstream_chain[1].device_type 'downstream_switch' 'code 10 -> downstream_switch'
    Assert-Equal $topo.upstream_chain[2].device_type 'upstream_switch' 'code 9 -> upstream_switch'
    Assert-Equal $topo.upstream_chain[3].device_type 'root_port' 'code 8 -> root_port'
    Assert-Equal $topo.aspm.policy_scheme_guid '381b4222-f694-41f0-9685-ff5bb260df2e' 'localized scheme GUID parsed'
    Assert-Equal $topo.aspm.policy_ac.value 'off' 'localized AC ASPM parsed'
    Assert-Equal $topo.aspm.policy_dc.value 'maximum_power_savings' 'localized DC ASPM parsed'
    Assert-Equal $topo.rebar.bar1_total_mib.status 'unsupported' 'must NOT borrow 0000:01:00.0 BAR1 for Code 43 0000:02:00.0'
    Assert-True ($null -eq $topo.rebar.bar1_total_mib.value) 'bar1_total_mib null when XML does not match targetBdf'
    Assert-Equal $topo.pcie_caps.replay_counter.status 'unsupported' 'must NOT borrow 0000:01:00.0 replay_counter'

    # 3. Verify legacy codes 5 -> endpoint and 13 -> bridge when parent is PCI (not ACPI)
    function Get-RawPnpDeviceProperties {
        param([string]$InstanceId)
        switch ($InstanceId) {
            $gpuId { return @(
                [pscustomobject]@{ KeyName = 'DEVPKEY_Device_Parent'; Data = $swDownId },
                [pscustomobject]@{ KeyName = 'DEVPKEY_PciDevice_DeviceType'; Data = 5 }
            ) }
            $swDownId { return @(
                [pscustomobject]@{ KeyName = 'DEVPKEY_Device_Parent'; Data = $rpId },
                [pscustomobject]@{ KeyName = 'DEVPKEY_PciDevice_DeviceType'; Data = 13 }
            ) }
            $rpId { return @(
                [pscustomobject]@{ KeyName = 'DEVPKEY_Device_Parent'; Data = 'ACPI\PNP0A08\0' },
                [pscustomobject]@{ KeyName = 'DEVPKEY_PciDevice_DeviceType'; Data = 8 }
            ) }
            default { return @() }
        }
    }
    $topoLeg = Get-PcieTopologyInfo -TargetGpu $targetGpu
    Assert-Equal $topoLeg.upstream_chain[0].device_type 'endpoint' 'legacy code 5 -> endpoint'
    Assert-Equal $topoLeg.upstream_chain[1].device_type 'bridge' 'code 13 with PCI parent -> bridge'
    Assert-Equal $topoLeg.upstream_chain[2].device_type 'root_port' 'code 8 -> root_port'
}

Invoke-TestCase 'p4_t12_winevents_per_provider_localized_empty_toxml_and_bad_timecreated' {
    $winStart = [DateTime]::Parse('2026-11-22T02:00:00Z').ToUniversalTime()
    $winEnd   = [DateTime]::Parse('2026-11-22T02:01:00Z').ToUniversalTime()

    # 1. Localized NoMatchingEventsFound + missing nvlddmkm provider must still read Display/WHEA
    function Get-WinEvent {
        param([hashtable]$FilterHashtable)
        $provList = @($FilterHashtable.ProviderName)
        if ($provList -contains 'nvlddmkm') {
            throw [System.Diagnostics.Eventing.Reader.EventLogNotFoundException]::new('Publisher nvlddmkm missing')
        }
        if ($provList -contains 'Microsoft-Windows-WHEA-Logger') {
            $ex = [System.Exception]::new('Không tìm thấy sự kiện phù hợp')
            $errRec = New-Object System.Management.Automation.ErrorRecord($ex, 'NoMatchingEventsFound', [System.Management.Automation.ErrorCategory]::ObjectNotFound, $null)
            throw $errRec
        }
        return @([pscustomobject]@{
            ProviderName = 'Display'; Id = 4101; LevelDisplayName = 'Warning'
            TimeCreated = $winStart.AddSeconds(5); Message = 'Display driver stopped responding'
        })
    }
    $rawEv = @(Get-RawSystemWinEvents -StartTime $winStart -EndTime $winEnd)
    Assert-Equal $rawEv.Count 1 'Display event preserved when WHEA localized-empty and nvlddmkm missing'
    Assert-Equal $rawEv[0].ProviderName 'Display' 'Display event returned'

    # 2. EventLogRecord style with ScriptMethod ToXml() (no .Xml property), PrimaryBus XML, Primary Bus:Device:Function message, and invalid TimeCreated
    $evXmlObj = [pscustomobject]@{
        ProviderName = 'Microsoft-Windows-WHEA-Logger'; Id = 17; LevelDisplayName = 'Warning'
        TimeCreated = $winStart.AddSeconds(10); Message = 'WHEA PCIe error'
    }
    $evXmlObj | Add-Member -MemberType ScriptMethod -Name 'ToXml' -Value {
        return '<Event><EventData><Data Name="PrimaryBus">1</Data><Data Name="PrimaryDevice">0</Data><Data Name="PrimaryFunction">0</Data></EventData></Event>'
    }
    $evMsgObj = [pscustomobject]@{
        ProviderName = 'Microsoft-Windows-WHEA-Logger'; Id = 17; LevelDisplayName = 'Warning'
        TimeCreated = $winStart.AddSeconds(15); Message = 'A corrected hardware error has occurred. Component: PCI Express Root Port. Primary Bus:Device:Function: 0x01:0x00:0x00'
    }
    $evBadTime = [pscustomobject]@{
        ProviderName = 'Microsoft-Windows-WHEA-Logger'; Id = 17; LevelDisplayName = 'Warning'
        TimeCreated = ''; Message = '0000:01:00.0'
    }
    function Get-RawSystemWinEvents {
        param($StartTime, $EndTime)
        return @($evXmlObj, $evMsgObj, $evBadTime)
    }
    $st = Get-StabilityEvents -WindowStartedUtc $winStart -WindowFinishedUtc $winEnd -TargetBdf '0000:01:00.0'
    Assert-Equal $st.query_status 'ok' 'stability query succeeded despite malformed TimeCreated event'
    Assert-Equal $st.whea.total_in_window 2 '2 valid WHEA events parsed'
    Assert-Equal $st.whea.pcie_matched_count 2 'both ToXml() PrimaryBus and Primary Bus:Device:Function matched 0000:01:00.0'
}

Invoke-TestCase 'p4_t13_load_workflow_phase_and_comparison_enforced_power_limit' {
    # 1. Pre-load thermal trip must record phase='idle' (not 'load' before helper starts)
    $invPre = @([pscustomobject]@{
        bdf = [pscustomobject]@{ value = '0000:01:00.0'; source = 'pnp'; unit = $null; status = 'ok' }
        vendor_id = [pscustomobject]@{ value = '10DE'; source = 'pnp'; unit = $null; status = 'ok' }
        device_id = [pscustomobject]@{ value = '2189'; source = 'pnp'; unit = $null; status = 'ok' }
        subsystem_id = [pscustomobject]@{ value = '000010DE'; source = 'pnp'; unit = $null; status = 'ok' }
        revision = [pscustomobject]@{ value = 'A1'; source = 'pnp'; unit = $null; status = 'ok' }
        name = [pscustomobject]@{ value = 'CMP 30HX'; source = 'cim'; unit = $null; status = 'ok' }
        pnp_status = [pscustomobject]@{ value = 'OK'; source = 'pnp'; unit = $null; status = 'ok' }
        driver_version = [pscustomobject]@{ value = '32.0.15.6094'; source = 'cim'; unit = $null; status = 'ok' }
    })
    function Get-GpuTelemetrySample {
        param([string]$TargetBdf)
        return [pscustomobject]@{ pcie_gen = 1; pcie_width = 16; temp_c = 91.0; power_w = 50.0; clocks_sm_mhz = 300; clocks_mem_mhz = 405; util_gpu_pct = 0; pstate = 'P8' }
    }
    $wfPre = Invoke-LoadTestWorkflow -TargetGpu $invPre[0] -Nvidia (New-EmptyNvidiaBlock -Status 'skipped') -IdleSec 0 -LoadSec 2 -RecoverySec 0 -MaxTempC 85
    Assert-Equal $wfPre.LoadTest.stop_reason 'thermal_limit' 'pre-load thermal trip stops workflow'
    Assert-True ($wfPre.LoadTest.timeseries.samples.Count -ge 1) 'pre-load sample captured'
    Assert-Equal $wfPre.LoadTest.timeseries.samples[0].phase 'idle' 'pre-load threshold sample labeled idle, never load'

    # 2. Heavy stderr (> 16 KB) does not deadlock child process runner
    $heavyOut = Invoke-ExternalCommandWithTimeout -FilePath 'powershell.exe' -Arguments @('-NoProfile', '-Command', '[Console]::Error.WriteLine(("E" * 16384)); Write-Output "OK_STDERR_NO_DEADLOCK"') -TimeoutMs 8000
    Assert-Equal $heavyOut.TimedOut $false 'heavy stderr process must not deadlock'
    Assert-True ($heavyOut.Output.Contains('OK_STDERR_NO_DEADLOCK')) 'stdout captured alongside heavy stderr'

    # 3. Get-ExperimentComparison reads enforced.power.limit from nvidia.extended, verifies pcie_gen_idle source, and checks prev.gpus ambiguity
    $expDir = Join-Path ([IO.Path]::GetTempPath()) ("vga-cmp13-" + [guid]::NewGuid())
    $origKeep = $env:VGA_KEEP_HISTORY
    try {
        [void][IO.Directory]::CreateDirectory($expDir)
        $env:VGA_KEEP_HISTORY = '1'
        $nvPrev = New-EmptyNvidiaBlock -Status 'ok'
        $nvPrev.extended['enforced.power.limit'] = New-ReportField 125 'nvidia-smi' 'W'
        $invSingle = @([pscustomobject]@{
            bdf = New-ReportField '0000:02:00.0' 'pnp'
            vendor_id = New-ReportField '10DE' 'pnp'
            device_id = New-ReportField '1F0B' 'pnp'
            subsystem_id = New-ReportField '000010DE' 'pnp'
            revision = New-ReportField 'A1' 'pnp'
            name = New-ReportField 'CMP 40HX' 'cim'
            pnp_status = New-ReportField 'OK' 'pnp'
            driver_version = New-ReportField '32.0.15.6094' 'cim'
            pcie = [ordered]@{ max_gen = New-ReportField 3 'pnp' 'gen'; current_gen = New-ReportField 1 'pnp' 'gen'; max_width = New-ReportField 16 'pnp' 'lanes'; current_width = New-ReportField 16 'pnp' 'lanes' }
        })
        $ctx1 = [pscustomobject]@{ mod_state = 'stock'; mod_type = 'none'; riser = 'direct'; slot = 'cpu_x16'; stage = 'before_unlock'; notes = '' }
        $rep1 = New-Report -Inventory $invSingle -Nvidia $nvPrev -Context $ctx1 -ExperimentDir $expDir -KeepHistory
        [void](Save-LocalReport -Report $rep1 -Dir $expDir -KeepHistory)

        $nvCur = New-EmptyNvidiaBlock -Status 'ok'
        $nvCur.extended['enforced.power.limit'] = New-ReportField 150 'nvidia-smi' 'W'
        $invCur = @([pscustomobject]@{
            bdf = New-ReportField '0000:02:00.0' 'pnp'
            vendor_id = New-ReportField '10DE' 'pnp'
            device_id = New-ReportField '1F0B' 'pnp'
            subsystem_id = New-ReportField '000010DE' 'pnp'
            revision = New-ReportField 'A1' 'pnp'
            name = New-ReportField 'CMP 40HX' 'cim'
            pnp_status = New-ReportField 'OK' 'pnp'
            driver_version = New-ReportField '32.0.15.6094' 'cim'
            pcie = [ordered]@{ max_gen = New-ReportField 3 'pnp' 'gen'; current_gen = New-ReportField 2 'nvidia-smi' 'gen'; max_width = New-ReportField 16 'pnp' 'lanes'; current_width = New-ReportField 16 'pnp' 'lanes' }
        })
        $ctx2 = [pscustomobject]@{ mod_state = 'modded'; mod_type = 'vbios'; riser = 'direct'; slot = 'cpu_x16'; stage = 'after_unlock'; notes = '' }
        $rep2 = New-Report -Inventory $invCur -Nvidia $nvCur -Context $ctx2 -ExperimentDir $expDir -KeepHistory
        $pwrDelta = $rep2.comparison.deltas | Where-Object { $_.metric -eq 'enforced_power_limit_w' } | Select-Object -First 1
        Assert-True ($null -ne $pwrDelta) 'enforced_power_limit_w delta emitted from nvidia.extended'
        Assert-Equal $pwrDelta.delta 25 'enforced_power_limit_w delta 150 - 125 = 25 W'
        $genDelta = $rep2.comparison.deltas | Where-Object { $_.metric -eq 'pcie_gen_idle' } | Select-Object -First 1
        Assert-Equal $genDelta.compatible $false 'pcie_gen_idle incompatible when source differs (pnp vs nvidia-smi)'

        # Ambiguous check also looks at $prev.gpus when current inventory has 1 GPU and BDF shifted
        $repPrevTwo = New-Report -Inventory ($invSingle + @([pscustomobject]@{
            bdf = New-ReportField '0000:05:00.0' 'pnp'; vendor_id = New-ReportField '10DE' 'pnp'; device_id = New-ReportField '1F0B' 'pnp'
            subsystem_id = New-ReportField '000010DE' 'pnp'; revision = New-ReportField 'A1' 'pnp'; name = New-ReportField 'CMP 40HX' 'cim'
            pnp_status = New-ReportField 'OK' 'pnp'; driver_version = New-ReportField '32.0.15.6094' 'cim'
        })) -Nvidia $nvPrev -Context $ctx1 -ExperimentDir $expDir -KeepHistory -TargetBdf '0000:02:00.0'
        [void](Save-LocalReport -Report $repPrevTwo -Dir $expDir -KeepHistory)
        $invShifted = @([pscustomobject]@{
            bdf = New-ReportField '0000:07:00.0' 'pnp'; vendor_id = New-ReportField '10DE' 'pnp'; device_id = New-ReportField '1F0B' 'pnp'
            subsystem_id = New-ReportField '000010DE' 'pnp'; revision = New-ReportField 'A1' 'pnp'; name = New-ReportField 'CMP 40HX' 'cim'
            pnp_status = New-ReportField 'OK' 'pnp'; driver_version = New-ReportField '32.0.15.6094' 'cim'
        })
        $repShift = New-Report -Inventory $invShifted -Nvidia $nvCur -Context $ctx2 -ExperimentDir $expDir -KeepHistory
        Assert-Equal $repShift.comparison.gpu_identity_matched $false 'prev.gpus with 2 identical GPUs makes BDF shift ambiguous'
    } finally {
        $env:VGA_KEEP_HISTORY = $origKeep
        Remove-Item -LiteralPath $expDir -Recurse -Force -ErrorAction SilentlyContinue
    }
}

Invoke-TestCase 'p4_t14_deferred_dir_single_sample_array_no_planmd_and_parity' {
    # 1. Deferred creation of vga-reports-out & experiment_id.txt until Save-LocalReport (exit [3] creates nothing)
    $expRoot = Join-Path ([IO.Path]::GetTempPath()) ("vga-defer-" + [guid]::NewGuid())
    $outSub = Join-Path $expRoot 'vga-reports-out'
    $origDir = $env:VGA_BAT_DIR
    $origKeep = $env:VGA_KEEP_HISTORY
    try {
        [void][IO.Directory]::CreateDirectory($expRoot)
        $env:VGA_BAT_DIR = $expRoot
        $env:VGA_KEEP_HISTORY = '1'
        function Get-VgaInventory {
            return @([pscustomobject]@{
                bdf = New-ReportField '0000:01:00.0' 'pnp'; vendor_id = New-ReportField '10DE' 'pnp'; device_id = New-ReportField '1F07' 'pnp'
                subsystem_id = New-ReportField '86701043' 'pnp'; revision = New-ReportField 'A1' 'pnp'; name = New-ReportField 'RTX 2070' 'cim'
                pnp_status = New-ReportField 'OK' 'pnp'; driver_version = New-ReportField '32.0.16.2101' 'cim'
            })
        }
        function Get-NvidiaInfo { param($Inventory, $TargetBdf) return (New-EmptyNvidiaBlock -Status 'skipped') }
        function Get-RawSecurityState {
            return [pscustomobject]@{ BootMode = 'UEFI'; SecureBootState = 0; SecureBootStatus = 'ok'; HvciEnabled = $false; HvciStatus = 'ok'; HvciSource = 'registry'; TestSigning = $false; TestSigningStatus = 'ok' }
        }
        function Get-RawSystemWinEvents { param($StartTime, $EndTime) return @() }
        function Read-Host { param($Prompt) return '3' }

        Start-CollectorInteractive -KeepHistory
        Assert-True (-not (Test-Path -LiteralPath $outSub)) 'choice [3] with -KeepHistory must not create vga-reports-out or experiment_id.txt'

        # 2. Save-LocalReport with 1 FullSample emits JSON array [...] (not scalar object {...})
        $rep1 = New-SampleTestReport
        $oneSample = @([ordered]@{
            phase = 'idle'; rel_ms = 0; utc = '2026-11-24T00:00:00Z'; pcie_gen = 1; pcie_width = 16
            temp_c = 40.0; power_w = 35.0; clocks_sm_mhz = 300; clocks_mem_mhz = 405; util_gpu_pct = 0; pstate = 'P8'
        })
        $saved1 = Save-LocalReport -Report $rep1 -Dir $outSub -KeepHistory -FullSamples $oneSample
        $tsPath = Join-Path $outSub ($saved1.BaseName + '-timeseries.json')
        Assert-True (Test-Path -LiteralPath $tsPath) 'timeseries JSON written'
        $tsText = ([IO.File]::ReadAllText($tsPath, (New-Object Text.UTF8Encoding($false)))).TrimStart()
        Assert-True ($tsText.StartsWith('[')) "single-sample timeseries.json must be JSON array, got: $($tsText.Substring(0, [Math]::Min(40, $tsText.Length)))"
        Assert-True (Test-Path -LiteralPath (Join-Path $outSub 'experiment_id.txt')) 'Save-LocalReport -KeepHistory persists experiment_id.txt'
    } finally {
        $env:VGA_BAT_DIR = $origDir
        $env:VGA_KEEP_HISTORY = $origKeep
        Remove-Item -LiteralPath $expRoot -Recurse -Force -ErrorAction SilentlyContinue
    }

    # 3. No Plan.MD reference left in Collect_VGA_Report.bat user strings
    $batText = [IO.File]::ReadAllText($batPath, (New-Object Text.UTF8Encoding($false)))
    Assert-True ($batText -notmatch 'Plan\.MD') 'Collect_VGA_Report.bat must not reference Plan.MD'

    # 4. Parity test: GpuProfileDetails and PII/non-PII vectors match scripts/vga-report/report.cjs 100%
    $batProfilesJson = $script:GpuProfileDetails | ConvertTo-Json -Depth 5 -Compress
    $piiVectors = @(
        @{ text = 'IPv6:2001:db8::1'; expectPii = $true },
        @{ text = 'ip:fe80::1234'; expectPii = $true },
        @{ text = 'addr:::1'; expectPii = $true },
        @{ text = 'host:::1'; expectPii = $true },
        @{ text = 'a1:::1'; expectPii = $true },
        @{ text = 'bad:::1'; expectPii = $true },
        @{ text = 'abc:::1'; expectPii = $true },
        @{ text = 'cafe:2001:db8:1:2:3:4:5:6'; expectPii = $true },
        @{ text = 'dead:beef:2001:db8:1:2:3:4:5:6'; expectPii = $true },
        @{ text = 'cafe:1:2:3:4:5:6:7::'; expectPii = $true },
        @{ text = '2001:db8::'; expectPii = $true },
        @{ text = '0000:01:00.0'; expectPii = $false },
        @{ text = 'std::bad'; expectPii = $false },
        @{ text = 'foo:::bar'; expectPii = $false },
        @{ text = 'std::bar'; expectPii = $false },
        @{ text = '10DE:2189'; expectPii = $false },
        @{ text = 'C:\Users\Alice\a.txt'; expectPii = $true },
        @{ text = '00:1A:2B:3C:4D:5E'; expectPii = $true },
        @{ text = '192.168.1.45'; expectPii = $true },
        @{ text = 'GPU-11111111-2222-3333-4444-555555555555'; expectPii = $true }
    )
    $batPiiResults = @()
    foreach ($pv in $piiVectors) {
        $red = Remove-Pii -Text $pv.text
        $batPiiResults += [ordered]@{ text = $pv.text; expectPii = $pv.expectPii; batChanged = ($red -ne $pv.text) }
    }
    $parityPayload = @{ profiles = $script:GpuProfileDetails; pii = $batPiiResults } | ConvertTo-Json -Depth 6 -Compress
    $parityTmp = Join-Path ([IO.Path]::GetTempPath()) ("vga-parity-" + [guid]::NewGuid() + ".json")
    try {
        [IO.File]::WriteAllText($parityTmp, $parityPayload, (New-Object Text.UTF8Encoding($false)))
        $nodeParity = & node -e "
            const fs = require('fs');
            const r = require(process.argv[1]);
            const d = JSON.parse(fs.readFileSync(process.argv[2], 'utf8'));
            const jsKeys = Object.keys(r.KNOWN_GPU_PROFILE_DETAILS).sort();
            const batKeys = Object.keys(d.profiles).sort();
            if (JSON.stringify(jsKeys) !== JSON.stringify(batKeys)) {
                console.error('PROFILE_KEYS_MISMATCH', jsKeys, batKeys);
                process.exit(1);
            }
            for (const k of jsKeys) {
                if (JSON.stringify(r.KNOWN_GPU_PROFILE_DETAILS[k]) !== JSON.stringify(d.profiles[k])) {
                    console.error('PROFILE_VALUE_MISMATCH', k, r.KNOWN_GPU_PROFILE_DETAILS[k], d.profiles[k]);
                    process.exit(2);
                }
            }
            for (const v of d.pii) {
                const jsPii = r.findPii({ s: v.text }).length > 0;
                if (jsPii !== v.expectPii || v.batChanged !== v.expectPii) {
                    console.error('PII_PARITY_MISMATCH', v, 'jsPii=', jsPii);
                    process.exit(3);
                }
            }
        " $reportCjsPath $parityTmp 2>&1
        Assert-Equal $LASTEXITCODE 0 "Parity check between BAT and report.cjs failed: $nodeParity"
    } finally {
        Remove-Item -LiteralPath $parityTmp -Force -ErrorAction SilentlyContinue
    }
}

Invoke-TestCase 'p4_review_fixes_ipv6_prefixes_unsupported_stop_reason_and_real_async_vgabench' {
    # 1. Exact Remove-Pii output checks for prefixed/9-group IPv6 and safe colons
    Assert-Equal (Remove-Pii -Text 'a1:::1') 'a1:[IPV6]' 'hex prefix before :::1 preserves prefix and redacts ::1'
    Assert-Equal (Remove-Pii -Text 'bad:::1') 'bad:[IPV6]' 'bad:::1 redacts ::1'
    Assert-Equal (Remove-Pii -Text 'abc:::1') 'abc:[IPV6]' 'abc:::1 redacts ::1'
    Assert-Equal (Remove-Pii -Text 'cafe:2001:db8:1:2:3:4:5:6') 'cafe:[IPV6]' '9-group hex prefix still redacts inner 8-group IPv6'
    Assert-Equal (Remove-Pii -Text 'foo:::bar') 'foo:::bar' 'foo:::bar must not trigger false IPv6'
    Assert-Equal (Remove-Pii -Text '2001:db8::') '[IPV6]' 'trailing :: IPv6 still detected'
    Assert-Equal (Remove-Pii -Text 'cafe:1:2:3:4:5:6:7::') 'cafe:[IPV6]' 'prefixed IPv6 with seven groups and trailing :: redacted'

    # 2. Unsupported/skipped vgabench must map stop_reason='not_run' and keep underlying reason (never gpu_error)
    $invGpu = [pscustomobject]@{
        bdf = New-ReportField '0000:01:00.0' 'pnp'
        vendor_id = New-ReportField '10DE' 'pnp'
        device_id = New-ReportField '2189' 'pnp'
        subsystem_id = New-ReportField '000010DE' 'pnp'
        revision = New-ReportField 'A1' 'pnp'
        name = New-ReportField 'CMP 30HX' 'cim'
        pnp_status = New-ReportField 'OK' 'pnp'
        driver_version = New-ReportField '32.0.15.6094' 'cim'
    }
    function Get-GpuTelemetrySample {
        param([string]$TargetBdf)
        return [pscustomobject]@{ pcie_gen = 1; pcie_width = 16; temp_c = 45.0; power_w = 35.0; clocks_sm_mhz = 300; clocks_mem_mhz = 405; util_gpu_pct = 0; pstate = 'P8' }
    }
    & {
        function Invoke-VgaBenchRaw {
            param($TargetBdf, $SizeMB, $Iterations, $TimeoutMs, $ProcessTimeoutMs, $DurationMs)
            return (@{ status = 'unsupported'; bdf = $TargetBdf; reason = 'cuda_unavailable' } | ConvertTo-Json -Compress)
        }
        $wfUnsup = Invoke-LoadTestWorkflow -TargetGpu $invGpu -Nvidia (New-EmptyNvidiaBlock -Status 'skipped') -IdleSec 0 -LoadSec 1 -RecoverySec 0 -SampleIntervalMs 100
        Assert-Equal $wfUnsup.LoadTest.status 'unsupported' 'unsupported helper preserves status'
        Assert-Equal $wfUnsup.LoadTest.stop_reason 'not_run' 'unsupported helper must use stop_reason=not_run not gpu_error'
        Assert-Equal $wfUnsup.LoadTest.reason 'cuda_unavailable' 'unsupported helper preserves original reason'
    }

    # 3. Exercise real async ProcessStartInfo/ReadToEndAsync/Kill branch (-not $hasMockRaw) using temporary vgabench.exe
    $asyncDir = Join-Path ([IO.Path]::GetTempPath()) ("vga-async-" + [guid]::NewGuid())
    $origDir = $env:VGA_BAT_DIR
    $origMode = $env:VGABENCH_TEST_MODE
    try {
        [void][IO.Directory]::CreateDirectory($asyncDir)
        $exeOut = Join-Path $asyncDir 'vgabench.exe'
        $csCode = @'
using System;
using System.Threading;
public class FakeVgaBench {
    public static int Main(string[] args) {
        string mode = Environment.GetEnvironmentVariable("VGABENCH_TEST_MODE") ?? "ok";
        if (mode == "hang") {
            Console.Error.WriteLine(new string('E', 4096));
            Console.Error.Flush();
            Thread.Sleep(30000);
            return 0;
        }
        Console.Error.WriteLine(new string('E', 24576));
        Console.Error.Flush();
        Thread.Sleep(250);
        Console.WriteLine("{\"status\":\"ok\",\"bdf\":\"0000:01:00.0\",\"pinned_host\":true,\"h2d_bandwidth_gbps\":12.34,\"h2d_min_gbps\":12.10,\"h2d_max_gbps\":12.50,\"d2h_bandwidth_gbps\":11.88,\"d2h_min_gbps\":11.50,\"d2h_max_gbps\":12.05,\"fp32_gflops\":77.7,\"duration_ms\":250,\"iterations\":5,\"transfer_size_mb\":64,\"reason\":\"ok\"}");
        return 0;
    }
}
'@
        Add-Type -TypeDefinition $csCode -OutputAssembly $exeOut -OutputType ConsoleApplication
        $env:VGA_BAT_DIR = $asyncDir

        $env:VGABENCH_TEST_MODE = 'heavy_stderr'
        $wfAsyncOk = Invoke-LoadTestWorkflow -TargetGpu $invGpu -Nvidia (New-EmptyNvidiaBlock -Status 'skipped') -IdleSec 0 -LoadSec 1 -RecoverySec 0 -SampleIntervalMs 100
        Assert-Equal $wfAsyncOk.LoadTest.status 'ok' 'real async vgabench heavy_stderr completes cleanly without deadlock'
        Assert-Equal $wfAsyncOk.LoadTest.stop_reason 'completed' 'real async heavy_stderr stop_reason=completed'
        Assert-Equal ([double]$wfAsyncOk.LoadTest.pcie_bandwidth.h2d_median_gbps.value) 12.34 'real async stdout JSON parsed alongside heavy stderr'

        # Hang + thermal limit watchdog kills child quickly
        function Get-GpuTelemetrySample {
            param([string]$TargetBdf)
            $script:asyncSampleSeq = [int]$script:asyncSampleSeq + 1
            if ($script:asyncSampleSeq -le 1) {
                return [pscustomobject]@{ pcie_gen = 1; pcie_width = 16; temp_c = 45.0; power_w = 35.0; clocks_sm_mhz = 300; clocks_mem_mhz = 405; util_gpu_pct = 0; pstate = 'P8' }
            }
            return [pscustomobject]@{ pcie_gen = 1; pcie_width = 16; temp_c = 92.0; power_w = 35.0; clocks_sm_mhz = 300; clocks_mem_mhz = 405; util_gpu_pct = 0; pstate = 'P8' }
        }
        $script:asyncSampleSeq = 0
        $env:VGABENCH_TEST_MODE = 'hang'
        $sw = [System.Diagnostics.Stopwatch]::StartNew()
        $wfHung = Invoke-LoadTestWorkflow -TargetGpu $invGpu -Nvidia (New-EmptyNvidiaBlock -Status 'skipped') -IdleSec 0 -LoadSec 2 -RecoverySec 0 -SampleIntervalMs 100 -MaxTempC 85
        $sw.Stop()
        Assert-Equal $wfHung.LoadTest.stop_reason 'thermal_limit' 'thermal watchdog terminates hung real async process'
        Assert-True ($sw.ElapsedMilliseconds -lt 10000) "hung child must be killed promptly (<10s), took $($sw.ElapsedMilliseconds)ms"
    } finally {
        $env:VGA_BAT_DIR = $origDir
        $env:VGABENCH_TEST_MODE = $origMode
        Start-Sleep -Milliseconds 150
        Remove-Item -LiteralPath $asyncDir -Recurse -Force -ErrorAction SilentlyContinue
    }
}

Invoke-TestCase 'error_bundle_30hx_multigpu_send_save_skip_pii_truncation_locked_zipfail_resend' {
    $tmp = Join-Path ([IO.Path]::GetTempPath()) ('vga-err-bundle-' + [guid]::NewGuid())
    $outDir = Join-Path $tmp 'out'
    $logDir = Join-Path $tmp 'logs'
    $efiDir = Join-Path $tmp 'efi'
    $pdDir = Join-Path $tmp 'pd\40HXUnlock'
    [void][IO.Directory]::CreateDirectory($outDir)
    [void][IO.Directory]::CreateDirectory($logDir)
    [void][IO.Directory]::CreateDirectory($efiDir)
    [void][IO.Directory]::CreateDirectory($pdDir)

    $origPd = $env:ProgramData
    $origLogsRoot = $env:CMP_LOGS_ROOT
    $origEfiRoot = $env:VGA_EFI_ROOT
    $origAllowLoop = $env:VGA_ALLOW_LOOPBACK_HTTP
    $origEndpoint = $env:VGA_ENDPOINT_OVERRIDE
    $origFailZip = $env:VGA_TEST_FAIL_ZIP
    $origBatDir = $env:VGA_BAT_DIR
    $srv = Start-MockHttpServer
    $lockedStream = $null

    try {
        $env:ProgramData = Join-Path $tmp 'pd'
        $env:CMP_LOGS_ROOT = $logDir
        $env:VGA_EFI_ROOT = $efiDir
        $env:VGA_BAT_DIR = $tmp

        # Multi-GPU 30HX + HD7750 mock inventory
        function Get-RawCimDisplayDevices {
            return @(
                [pscustomobject]@{ Name = 'AMD Radeon HD 7700 Series'; PNPDeviceID = 'PCI\VEN_1002&DEV_683F&SUBSYS_00001002&REV_00\4&1111&0&0008'; DriverVersion = '27.20.1000.1'; Status = 'OK'; ConfigManagerErrorCode = 0 },
                [pscustomobject]@{ Name = 'NVIDIA CMP 30HX'; PNPDeviceID = 'PCI\VEN_10DE&DEV_2189&SUBSYS_404B1458&REV_A1\4&2222&0&0009'; DriverVersion = '32.0.15.6094'; Status = 'OK'; ConfigManagerErrorCode = 0 }
            )
        }
        function Get-RawPnpDisplayDevices {
            return @(
                [pscustomobject]@{ InstanceId = 'PCI\VEN_10DE&DEV_2189&SUBSYS_404B1458&REV_A1\4&2222&0&0009'; FriendlyName = 'NVIDIA CMP 30HX'; Status = 'OK' },
                [pscustomobject]@{ InstanceId = 'PCI\VEN_1002&DEV_683F&SUBSYS_00001002&REV_00\4&1111&0&0008'; FriendlyName = 'AMD Radeon HD 7700 Series'; Status = 'OK' }
            )
        }
        function Get-RawPnpDeviceProperties {
            param([string]$InstanceId)
            if ($InstanceId -like '*VEN_10DE*') {
                return @(
                    [pscustomobject]@{ KeyName = 'DEVPKEY_Device_BusNumber'; Data = 4 },
                    [pscustomobject]@{ KeyName = 'DEVPKEY_Device_Address'; Data = 0 },
                    [pscustomobject]@{ KeyName = 'DEVPKEY_PciDevice_MaxLinkSpeed'; Data = 3 },
                    [pscustomobject]@{ KeyName = 'DEVPKEY_PciDevice_CurrentLinkSpeed'; Data = 1 },
                    [pscustomobject]@{ KeyName = 'DEVPKEY_PciDevice_MaxLinkWidth'; Data = 16 },
                    [pscustomobject]@{ KeyName = 'DEVPKEY_PciDevice_CurrentLinkWidth'; Data = 16 },
                    [pscustomobject]@{ KeyName = 'DEVPKEY_Device_DriverVersion'; Data = '32.0.15.6094' }
                )
            }
            return @([pscustomobject]@{ KeyName = 'DEVPKEY_Device_BusNumber'; Data = 0 }, [pscustomobject]@{ KeyName = 'DEVPKEY_Device_Address'; Data = 0 })
        }

        $utf8NoBom = New-Object Text.UTF8Encoding($false)
        $customLog = Join-Path $tmp 'custom_installer.log'
        $longBody = ('[INFO] normal line ' + ('A' * 120) + "`n") * 60
        $longLogText = "Path C:\Users\SecretUser\Desktop\custom.log IP 192.168.1.55 MAC 00:11:22:33:44:55`n" +
            $longBody +
            "ERROR_CODE=LNKCTL2_WRITE_FAILED failed_step=gen2_negotiate DiagnosticReport: GPU TLS=Gen1 Root TLS=Gen2`n"
        [IO.File]::WriteAllText($customLog, $longLogText, $utf8NoBom)

        $prevLog = Join-Path $tmp 'custom_installer.log.prev'
        [IO.File]::WriteAllText($prevLog, "PREV_SESSION_LINE C:\Users\OldUser\x.txt`n", $utf8NoBom)

        $lockedLog = Join-Path $logDir '40HXCheck.log'
        [IO.File]::WriteAllText($lockedLog, "locked content", $utf8NoBom)
        $lockedStream = [IO.File]::Open($lockedLog, [IO.FileMode]::Open, [IO.FileAccess]::ReadWrite, [IO.FileShare]::None)

        # Leftover 40hx_log.txt on 30HX -> must be marked remnant_detected, never active 30HX session log
        [IO.File]::WriteAllText((Join-Path $efiDir '40hx_log.txt'), "*** UNLOCKED ***", $utf8NoBom)

        [IO.File]::WriteAllText((Join-Path $pdDir 'gen2_status.txt'), "STATUS_CODE=GEN1_STUCK`r`nERROR_CODE=LNKCTL2_WRITE_FAILED`r`nSPEED_CURRENT=1`r`nWIDTH_CURRENT=16`r`nTLS_TARGET=1`r`nDEVICE_ID=2189`r`n", $utf8NoBom)

        $sessionObj = [ordered]@{
            session_id   = '77777777-8888-4999-8aaa-bbbbbbbbbbbb'
            started_utc  = (Get-Date).AddMinutes(-1).ToUniversalTime().ToString('yyyy-MM-ddTHH:mm:ssZ')
            finished_utc = (Get-Date).ToUniversalTime().ToString('yyyy-MM-ddTHH:mm:ssZ')
            tool_name    = '40HXInstaller'
            tool_version = 'v3.0.0'
            run_mode     = 'gui'
            device_id    = '2189'
            last_step    = 'gen2_negotiate'
            exit_code    = 1
            status_code  = 'GEN1_STUCK'
            error_code   = 'LNKCTL2_WRITE_FAILED'
            raw_error    = 'C:\Users\SecretUser\Desktop\40HXInstaller.exe failed at LNKCTL2'
            log_paths    = [ordered]@{
                installer_log      = $customLog
                installer_prev_log = $prevLog
                check_log          = $lockedLog
                missing_diag       = (Join-Path $logDir 'missing_diagnose.txt')
            }
        }
        $sessionPath = Join-Path $tmp 'session.json'
        [IO.File]::WriteAllText($sessionPath, ($sessionObj | ConvertTo-Json -Depth 6), $utf8NoBom)

        # 1. SAVE ONLY -> 0 network requests, ZIP contains report.json, summary.txt, manifest.json, sanitized logs/*
        $env:VGA_ALLOW_LOOPBACK_HTTP = '1'
        $env:VGA_ENDPOINT_OVERRIDE = $srv.Url
        $saveResFile = Join-Path $tmp 'save_res.json'
        $saveRes = Invoke-FailureCollectorFlow -FailureSession $sessionPath -ActionChoice 'save' -Lang 'vi' -JsonResultOut $saveResFile -OutputDir $outDir
        Assert-Equal $srv.State.Requests.Count 0 'save choice must send 0 network requests'
        Assert-Equal $saveRes.status 'saved' 'save status'
        Assert-True $saveRes.zip_ok 'save zip_ok'
        Assert-True (Test-Path -LiteralPath $saveRes.zip_path) 'save zip exists'

        Add-Type -AssemblyName System.IO.Compression.FileSystem
        $zip = [IO.Compression.ZipFile]::OpenRead($saveRes.zip_path)
        try {
            $entryNames = @($zip.Entries | ForEach-Object { $_.FullName })
            Assert-True ($entryNames -contains 'report.json' -and $entryNames -contains 'summary.txt' -and $entryNames -contains 'manifest.json') 'ZIP has report, summary, manifest'
            $manifestEntry = $zip.GetEntry('manifest.json')
            $srM = New-Object IO.StreamReader($manifestEntry.Open(), $utf8NoBom)
            $manifestJson = $srM.ReadToEnd(); $srM.Close()
            Assert-True (-not $manifestJson.Contains('SecretUser') -and -not $manifestJson.Contains('OldUser')) 'manifest scrubbed of user PII'
            $manifestObj = $manifestJson | ConvertFrom-Json
            $remnantEntry = $manifestObj.sources | Where-Object { $_.source -eq '40hx_log.txt' } | Select-Object -First 1
            Assert-Equal $remnantEntry.status 'remnant_detected' '30HX flags leftover 40hx_log.txt as remnant_detected'
            $lockedEntry = $manifestObj.sources | Where-Object { $_.source -eq '40HXCheck.log' } | Select-Object -First 1
            Assert-Equal $lockedEntry.status 'locked' 'locked file recorded in manifest'
        } finally { $zip.Dispose() }

        # 2. SKIP -> 0 network requests
        $skipRes = Invoke-FailureCollectorFlow -FailureSession $sessionPath -ActionChoice 'skip' -Lang 'zh' -JsonResultOut (Join-Path $tmp 'skip_res.json') -OutputDir $outDir
        Assert-Equal $skipRes.status 'skipped' 'skip status'
        Assert-Equal $srv.State.Requests.Count 0 'skip choice must send 0 network requests'

        # 3. SEND -> 1 request, schema-valid error_report + PII scrubbed + truncated long log preserving error_code
        $srv.State.Responses.Enqueue(@{ StatusCode = 201; Body = '{"issue_url":"https://github.com/ngthaihoc/CMP30HXmodtoGEN2/issues/1801"}' })
        $sendRes = Invoke-FailureCollectorFlow -FailureSession $sessionPath -ActionChoice 'send' -Lang 'en' -JsonResultOut (Join-Path $tmp 'send_res.json') -OutputDir $outDir
        Assert-Equal $srv.State.Requests.Count 1 'send choice sends exactly 1 request'
        Assert-Equal $sendRes.status 'sent' 'send status=sent'
        Assert-Equal $sendRes.issue_url 'https://github.com/ngthaihoc/CMP30HXmodtoGEN2/issues/1801' 'issue_url returned'

        $sentJsonPath = Join-Path $tmp 'sent_payload.json'
        [IO.File]::WriteAllText($sentJsonPath, $srv.State.Requests[0].BodyText, $utf8NoBom)
        $nodeCheck = & node -e "const fs=require('fs'), r=require(process.argv[1]), d=JSON.parse(fs.readFileSync(process.argv[2],'utf8')); const v=r.validateReport(d), p=r.findPii(d), s=r.renderSummary(d); if(!v.ok||p.length||!d.error_report||!s.includes('LNKCTL2_WRITE_FAILED')||!s.includes('Chi tiết lỗi đính kèm')){ console.log(JSON.stringify({v,p,hasErr:!!d.error_report})); process.exit(1); }" $reportCjsPath $sentJsonPath
        Assert-Equal $LASTEXITCODE 0 "Sent report with error_report passes schema/PII/summary check: $nodeCheck"
        $sentObj = $srv.State.Requests[0].BodyText | ConvertFrom-Json
        $instExcerpt = $sentObj.error_report.excerpts | Where-Object { $_.source -eq 'custom_installer.log' } | Select-Object -First 1
        Assert-True ($null -ne $instExcerpt -and $instExcerpt.truncated -eq $true -and $instExcerpt.content.Length -le 4000) 'long log excerpt truncated <= 4000'
        Assert-True ($instExcerpt.content.Contains('LNKCTL2_WRITE_FAILED')) 'truncated excerpt preserves error_code'
        Assert-True (-not $instExcerpt.content.Contains('SecretUser')) 'truncated excerpt scrubbed PII'

        # 4. Offline failure -> keeps pending + resend with exact same report_id succeeds
        $srv.State.Responses.Enqueue(@{ StatusCode = 503; Body = '{"error":"service_unavailable"}' })
        $failSend = Invoke-FailureCollectorFlow -FailureSession $sessionPath -ActionChoice 'send' -Lang 'vi' -OutputDir $outDir
        Assert-Equal $failSend.status 'retry_later' '503 produces retry_later'
        Assert-True (-not [string]::IsNullOrWhiteSpace($failSend.pending_path) -and (Test-Path -LiteralPath $failSend.pending_path)) 'pending file kept'

        $srv.State.Responses.Enqueue(@{ StatusCode = 201; Body = '{"issue_url":"https://github.com/ngthaihoc/CMP30HXmodtoGEN2/issues/1802"}' })
        $resendRes = Invoke-FailureCollectorFlow -ResendPending $failSend.pending_path -Lang 'vi' -OutputDir $outDir
        Assert-Equal $resendRes.status 'sent' 'resend succeeds'
        Assert-Equal $resendRes.report_id $failSend.report_id 'resend uses exact same report_id'
        Assert-True (-not (Test-Path -LiteralPath $failSend.pending_path)) 'pending file removed after resend'

        # 5. ZIP failure -> returns zip_failed + lists real saved files
        $env:VGA_TEST_FAIL_ZIP = '1'
        $zipFailRes = Invoke-FailureCollectorFlow -FailureSession $sessionPath -ActionChoice 'save' -Lang 'vi' -OutputDir $outDir
        Assert-Equal $zipFailRes.status 'zip_failed' 'simulated zip failure returns zip_failed'
        Assert-Equal $zipFailRes.zip_ok $false 'zip_ok is false'
        Assert-True ($zipFailRes.saved_files.Count -ge 3) 'lists real saved json/summary/manifest files'
        foreach ($sf in $zipFailRes.saved_files) { Assert-True (Test-Path -LiteralPath $sf) "saved file exists: $sf" }

        # 6. Language precedence: -Lang -> VGA_LANG -> CMP_UI_LANG -> lang.txt, invalid fallthrough, non-mutation
        $origLocal = $env:LOCALAPPDATA
        $origVgaLang = $env:VGA_LANG
        $origCmpLang = $env:CMP_UI_LANG
        try {
            $env:LOCALAPPDATA = Join-Path $tmp 'local-lang'
            $langTxt = Join-Path $env:LOCALAPPDATA '40HXUnlock\lang.txt'
            New-Item -ItemType Directory -Force -Path (Split-Path $langTxt) | Out-Null
            [IO.File]::WriteAllText($langTxt, "vi`n", $utf8NoBom)
            $env:VGA_LANG = 'en'
            $env:CMP_UI_LANG = 'zh'
            Assert-Equal (Normalize-CollectorLang -Lang 'zh-Hans') 'zh' '-Lang wins over VGA_LANG and CMP_UI_LANG'
            Assert-Equal (Normalize-CollectorLang -Lang 'invalid') 'en' 'invalid -Lang falls through to VGA_LANG'
            $env:VGA_LANG = 'bogus'
            Assert-Equal (Normalize-CollectorLang -Lang '') 'zh' 'invalid VGA_LANG falls through to CMP_UI_LANG'
            $env:CMP_UI_LANG = ''
            Assert-Equal (Normalize-CollectorLang -Lang '') 'vi' 'missing env falls through to lang.txt'
            Assert-Equal ([IO.File]::ReadAllText($langTxt, $utf8NoBom)) "vi`n" 'Normalize-CollectorLang must not mutate lang.txt'
        } finally {
            $env:LOCALAPPDATA = $origLocal
            $env:VGA_LANG = $origVgaLang
            $env:CMP_UI_LANG = $origCmpLang
        }

        # 7. Truncation of raw_error preserves token boundaries (no mid-hex cut) and null topology metrics say unknown.
        $longDiag = 'Kết luận: Gen1 stuck | pre-write: ' + (('MMIO PRIV_MISC_1(0x08841C)=0xE0B42D00 ' * 18))
        $longSessPath = Join-Path $tmp 'long_raw_session.json'
        $longSessObj = [ordered]@{
            session_id = '99999999-1111-4222-8333-444444444444'
            started_utc = '2026-12-19T10:00:00Z'
            finished_utc = '2026-12-19T10:00:05Z'
            tool_name = 'UnlockAIO'
            tool_version = 'v3.0.0'
            run_mode = 'gui'
            device_id = '2189'
            last_step = 'gen2_negotiate'
            exit_code = 1
            status_code = 'GEN1_STUCK'
            error_code = 'XVE_PLM_LOCKED'
            raw_error = $longDiag
            log_paths = @{}
        }
        [IO.File]::WriteAllText($longSessPath, ($longSessObj | ConvertTo-Json -Depth 5), $utf8NoBom)
        $parsedLong = Read-FailureSession -SessionPath $longSessPath
        Assert-True ($parsedLong.RawError.Length -le 500) 'truncated raw_error respects 500 char cap'
        Assert-True ($parsedLong.RawError.EndsWith('...')) 'truncated raw_error ends with ellipsis'
        Assert-True ($parsedLong.RawError -notmatch '0x[0-9A-Fa-f]{1,7}\.\.\.$') 'truncated raw_error must not cut mid-hex'

        $nullTopo = [pscustomobject]@{
            target_bdf = '0000:00:03.0'
            collected_utc = '2026-12-19T10:00:00Z'
            upstream_chain = @()
            root_port = [pscustomobject]@{ identified = $false; bdf = $null; vendor_id = $null; device_id = $null; name = $null; slot_type = 'unknown'; source = 'pnp'; reason = 'none' }
            aspm = [pscustomobject]@{ policy_scheme_guid = $null; policy_ac = (New-ReportField -Value $null -Source 'powercfg' -Status 'unsupported'); policy_dc = (New-ReportField -Value $null -Source 'powercfg' -Status 'unsupported'); endpoint_link_control = (New-ReportField -Value $null -Source 'pnp' -Status 'unsupported'); upstream_link_control = (New-ReportField -Value $null -Source 'pnp' -Status 'unsupported'); policy_note = '' }
            pcie_caps = [pscustomobject]@{ mps_supported_bytes = (New-ReportField -Value $null -Source 'pnp' -Status 'unsupported'); mps_current_bytes = (New-ReportField -Value $null -Source 'pnp' -Status 'unsupported'); mrrs_current_bytes = (New-ReportField -Value $null -Source 'pnp' -Status 'unsupported'); aer_capable = (New-ReportField -Value $null -Source 'pnp' -Status 'unsupported'); replay_counter = (New-ReportField -Value $null -Source 'pnp' -Status 'unsupported'); replay_rollover_counter = (New-ReportField -Value $null -Source 'pnp' -Status 'unsupported'); link_gen_host_max = (New-ReportField -Value $null -Source 'pnp' -Status 'unsupported'); tls_target = (New-ReportField -Value $null -Source 'pnp' -Status 'unsupported') }
            rebar = [pscustomobject]@{ bar1_total_mib = (New-ReportField -Value $null -Source 'nvidia-smi' -Status 'unsupported'); bar1_used_mib = (New-ReportField -Value $null -Source 'nvidia-smi' -Status 'unsupported'); bar1_free_mib = (New-ReportField -Value $null -Source 'nvidia-smi' -Status 'unsupported'); allocated_memory_bars = @(); rebar_capability_status = 'unknown'; rebar_status_reason = '' }
        }
        $nullTopoInv = @(Get-VgaInventory)
        $nullTopoCtx = [pscustomobject]@{ mod_state = 'unknown'; mod_type = 'unknown'; riser = 'unknown'; slot = 'unknown'; stage = 'troubleshooting'; notes = '' }
        $repNullTopo = New-Report -Inventory $nullTopoInv -Nvidia $null -Context $nullTopoCtx -Topology $nullTopo
        Assert-True ($repNullTopo.completeness.topology.reason -notmatch 'MRRS=B|BAR1=MiB') "null topology reason must not emit empty units: $($repNullTopo.completeness.topology.reason)"
        Assert-True ($repNullTopo.completeness.topology.reason -match 'MRRS=unknown' -and $repNullTopo.completeness.topology.reason -match 'BAR1=unknown') "null topology reason must say unknown: $($repNullTopo.completeness.topology.reason)"
    } finally {
        if ($lockedStream) { $lockedStream.Dispose() }
        Stop-MockHttpServer $srv
        $env:ProgramData = $origPd
        $env:CMP_LOGS_ROOT = $origLogsRoot
        $env:VGA_EFI_ROOT = $origEfiRoot
        $env:VGA_ALLOW_LOOPBACK_HTTP = $origAllowLoop
        $env:VGA_ENDPOINT_OVERRIDE = $origEndpoint
        $env:VGA_TEST_FAIL_ZIP = $origFailZip
        $env:VGA_BAT_DIR = $origBatDir
        Remove-Item -LiteralPath $tmp -Recurse -Force -ErrorAction SilentlyContinue
    }
}

Write-Host "Summary: Passed=$script:Passed Failed=$script:Failed"
if ($script:Failed -gt 0) { exit 1 }
exit 0
