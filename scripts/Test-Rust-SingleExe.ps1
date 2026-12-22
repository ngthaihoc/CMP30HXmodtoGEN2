param(
    [string]$ExePath = 'windows-rust/target/release/CMPUnlock.exe'
)

Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'

function Resolve-TargetExe {
    param([string]$InputPath)
    if ([System.IO.Path]::IsPathRooted($InputPath)) {
        return $InputPath
    }
    $cwdCandidate = Join-Path (Get-Location).Path $InputPath
    if (Test-Path -LiteralPath $cwdCandidate -PathType Leaf) {
        return (Resolve-Path -LiteralPath $cwdCandidate).Path
    }
    $repoRoot = (Resolve-Path -LiteralPath (Join-Path $PSScriptRoot '..')).Path
    $rootCandidate = Join-Path $repoRoot $InputPath
    if (Test-Path -LiteralPath $rootCandidate -PathType Leaf) {
        return (Resolve-Path -LiteralPath $rootCandidate).Path
    }
    return $rootCandidate
}

function Assert-Pe64Amd64 {
    param([byte[]]$Bytes)
    if ($Bytes.Length -lt 0x40) {
        throw "PE check failed: file too small ($($Bytes.Length) bytes)."
    }
    if ($Bytes[0] -ne 0x4D -or $Bytes[1] -ne 0x5A) {
        throw 'PE check failed: missing MZ signature.'
    }
    $peOffset = [System.BitConverter]::ToInt32($Bytes, 0x3C)
    if ($peOffset -lt 0x40 -or ($peOffset + 26) -gt $Bytes.Length) {
        throw "PE check failed: invalid e_lfanew offset ($peOffset)."
    }
    if ($Bytes[$peOffset] -ne 0x50 -or $Bytes[$peOffset + 1] -ne 0x45 -or $Bytes[$peOffset + 2] -ne 0x00 -or $Bytes[$peOffset + 3] -ne 0x00) {
        throw 'PE check failed: missing PE\0\0 signature.'
    }
    $machine = [System.BitConverter]::ToUInt16($Bytes, $peOffset + 4)
    if ($machine -ne 0x8664) {
        throw ('PE check failed: expected machine 0x8664 (x64), got 0x{0:X4}.' -f $machine)
    }
    $optMagic = [System.BitConverter]::ToUInt16($Bytes, $peOffset + 24)
    if ($optMagic -ne 0x020B) {
        throw ('PE check failed: expected PE32+ magic 0x020B, got 0x{0:X4}.' -f $optMagic)
    }
}

function Invoke-IsolatedExe {
    param(
        [string]$FilePath,
        [string]$Arguments,
        [string]$WorkingDir,
        [int]$TimeoutMs = 30000
    )
    $psi = New-Object System.Diagnostics.ProcessStartInfo
    $psi.FileName = $FilePath
    $psi.Arguments = $Arguments
    $psi.WorkingDirectory = $WorkingDir
    $psi.UseShellExecute = $false
    $psi.CreateNoWindow = $true
    $psi.RedirectStandardOutput = $true
    $psi.RedirectStandardError = $true
    $psi.StandardOutputEncoding = [System.Text.Encoding]::UTF8
    $psi.StandardErrorEncoding = [System.Text.Encoding]::UTF8

    $proc = New-Object System.Diagnostics.Process
    $proc.StartInfo = $psi
    if (-not $proc.Start()) {
        throw "Failed to start '$FilePath $Arguments'."
    }
    $stdoutTask = $proc.StandardOutput.ReadToEndAsync()
    $stderrTask = $proc.StandardError.ReadToEndAsync()
    if (-not $proc.WaitForExit($TimeoutMs)) {
        try { $proc.Kill() } catch { }
        throw "Command timed out after ${TimeoutMs}ms: $Arguments"
    }
    $proc.WaitForExit()
    $stdout = $stdoutTask.GetAwaiter().GetResult()
    $stderr = $stderrTask.GetAwaiter().GetResult()
    $exitCode = $proc.ExitCode
    $proc.Dispose()

    return [pscustomobject]@{
        ExitCode = $exitCode
        StdOut   = $stdout
        StdErr   = $stderr
    }
}

function Test-ForbiddenBinaryStrings {
    param([byte[]]$Bytes)
    $sep = [char]92
    # Construct patterns dynamically so this script does not contain literal workstation paths.
    $forbidden = @(
        ('I' + ':' + $sep),
        ('C:' + $sep + 'Users' + $sep + 'Admin'),
        ('D:' + $sep + 'Clode' + 'Github')
    )

    $latin1 = [System.Text.Encoding]::GetEncoding(28591).GetString($Bytes)
    $utf16Even = [System.Text.Encoding]::Unicode.GetString($Bytes, 0, $Bytes.Length - ($Bytes.Length % 2))
    $utf16OddLen = ($Bytes.Length - 1) - (($Bytes.Length - 1) % 2)
    $utf16Odd = if ($utf16OddLen -gt 0) {
        [System.Text.Encoding]::Unicode.GetString($Bytes, 1, $utf16OddLen)
    } else {
        ''
    }

    $hits = New-Object System.Collections.Generic.List[string]
    $driveRegex = '(?<![A-Za-z0-9])' + [regex]::Escape($forbidden[0]) + '(?![nrt"''\\])'
    if ([regex]::IsMatch($latin1, $driveRegex, [System.Text.RegularExpressions.RegexOptions]::IgnoreCase)) {
        $hits.Add("ASCII/UTF-8:$($forbidden[0])")
    }
    if ([regex]::IsMatch($utf16Even, $driveRegex, [System.Text.RegularExpressions.RegexOptions]::IgnoreCase) -or
        [regex]::IsMatch($utf16Odd, $driveRegex, [System.Text.RegularExpressions.RegexOptions]::IgnoreCase)) {
        $hits.Add("UTF-16LE:$($forbidden[0])")
    }
    foreach ($pattern in $forbidden[1..($forbidden.Length - 1)]) {
        if ($latin1.IndexOf($pattern, [System.StringComparison]::OrdinalIgnoreCase) -ge 0) {
            $hits.Add("ASCII/UTF-8:$pattern")
        }
        if ($utf16Even.IndexOf($pattern, [System.StringComparison]::OrdinalIgnoreCase) -ge 0 -or
            $utf16Odd.IndexOf($pattern, [System.StringComparison]::OrdinalIgnoreCase) -ge 0) {
            $hits.Add("UTF-16LE:$pattern")
        }
    }
    return $hits
}

$legacyExes = @(
    'UnlockAIO.exe',
    '40HXInstaller.exe',
    '40HXUninstaller.exe',
    '40HXCheck.exe',
    'FixCMP30HX_CSM.exe',
    'UnlockRiotGame.exe',
    'vgabench.exe',
    'OpenCL.exe'
)
$legacyProcNames = @($legacyExes | ForEach-Object { [System.IO.Path]::GetFileNameWithoutExtension($_) })

$resolvedExe = Resolve-TargetExe -InputPath $ExePath
if (-not (Test-Path -LiteralPath $resolvedExe -PathType Leaf)) {
    throw "Executable not found: $resolvedExe"
}

$tempDir = Join-Path ([System.IO.Path]::GetTempPath()) ('cmp-rust-single-' + [guid]::NewGuid().ToString('N'))
New-Item -ItemType Directory -Path $tempDir -Force | Out-Null

try {
    $isolatedExe = Join-Path $tempDir 'CMPUnlock.exe'
    Copy-Item -LiteralPath $resolvedExe -Destination $isolatedExe -Force

    $initialEntries = @(Get-ChildItem -LiteralPath $tempDir -Force)
    if ($initialEntries.Count -ne 1 -or $initialEntries[0].Name -ne 'CMPUnlock.exe') {
        throw "Isolated directory must contain only CMPUnlock.exe; found: $($initialEntries.Name -join ', ')"
    }

    $bytes = [System.IO.File]::ReadAllBytes($isolatedExe)
    Assert-Pe64Amd64 -Bytes $bytes
    Write-Host '[PASS] PE64 x64 header verified (MZ, PE\0\0, machine 0x8664, PE32+ 0x020B).'

    $pathHits = @(Test-ForbiddenBinaryStrings -Bytes $bytes)
    if ($pathHits.Count -gt 0) {
        throw "Forbidden workstation path string(s) found in binary: $($pathHits -join ', ')"
    }
    Write-Host '[PASS] Binary string scan found no workstation paths.'

    $beforePids = @{}
    foreach ($p in (Get-Process -ErrorAction SilentlyContinue)) {
        if ($legacyProcNames -contains $p.ProcessName) {
            $beforePids[$p.Id] = $p.ProcessName
        }
    }

    $cases = @(
        @{ Name = '--help'; Args = '--help'; ExpectJson = $false; MustContain = @('status', 'diagnose') },
        @{ Name = 'status --json --offline'; Args = 'status --json --offline'; ExpectJson = $true; MustContain = @() },
        @{ Name = 'diagnose --offline'; Args = 'diagnose --offline'; ExpectJson = $false; MustContain = @() },
        @{ Name = '--lang vi'; Args = '--lang vi status --json --offline'; ExpectJson = $true; MustContain = @() },
        @{ Name = '--lang en'; Args = '--lang en status --json --offline'; ExpectJson = $true; MustContain = @() },
        @{ Name = '--lang zh'; Args = '--lang zh status --json --offline'; ExpectJson = $true; MustContain = @() }
    )

    foreach ($case in $cases) {
        $res = Invoke-IsolatedExe -FilePath $isolatedExe -Arguments $case.Args -WorkingDir $tempDir
        if ($res.ExitCode -ne 0) {
            throw "Command '$($case.Args)' exited with $($res.ExitCode). StdErr: $($res.StdErr) StdOut: $($res.StdOut)"
        }
        if ([string]::IsNullOrWhiteSpace($res.StdOut)) {
            throw "Command '$($case.Args)' produced empty stdout."
        }
        if ($case.ExpectJson) {
            try {
                $parsed = $res.StdOut | ConvertFrom-Json -ErrorAction Stop
            } catch {
                throw "Command '$($case.Args)' did not return valid JSON: $($_.Exception.Message). Output: $($res.StdOut)"
            }
            if ($null -eq $parsed) {
                throw "Command '$($case.Args)' returned null JSON."
            }
        }
        foreach ($token in $case.MustContain) {
            if ($res.StdOut -notmatch [regex]::Escape($token)) {
                throw "Command '$($case.Args)' stdout missing expected token '$token'."
            }
        }
        Write-Host "[PASS] $($case.Name) exited 0 with valid output."
    }

    $afterEntries = @(Get-ChildItem -LiteralPath $tempDir -Recurse -Force)
    $unexpected = @($afterEntries | Where-Object { $_.Name -ne 'CMPUnlock.exe' })
    if ($unexpected.Count -gt 0) {
        throw "Isolated directory had unexpected extracted/created files: $($unexpected.Name -join ', ')"
    }
    foreach ($legacy in $legacyExes) {
        if (Test-Path -LiteralPath (Join-Path $tempDir $legacy)) {
            throw "Legacy EXE unexpectedly present in isolated folder: $legacy"
        }
    }

    $spawnedLegacy = @()
    foreach ($p in (Get-Process -ErrorAction SilentlyContinue)) {
        if (($legacyProcNames -contains $p.ProcessName) -and (-not $beforePids.ContainsKey($p.Id))) {
            $spawnedLegacy += "$($p.ProcessName) (PID $($p.Id))"
        }
    }
    if ($spawnedLegacy.Count -gt 0) {
        throw "Legacy EXE process(es) spawned during verification: $($spawnedLegacy -join ', ')"
    }
    Write-Host '[PASS] Isolated directory remained single-EXE clean; none of the 8 legacy EXEs existed or spawned.'
    Write-Host 'ALL SINGLE-EXE CHECKS PASSED.'
}
finally {
    if (Test-Path -LiteralPath $tempDir) {
        for ($attempt = 1; $attempt -le 5; $attempt++) {
            try {
                Remove-Item -LiteralPath $tempDir -Recurse -Force -ErrorAction Stop
                break
            } catch {
                if ($attempt -eq 5) {
                    Write-Warning "Failed to remove temp directory '$tempDir': $($_.Exception.Message)"
                } else {
                    Start-Sleep -Milliseconds 200
                }
            }
        }
    }
}
