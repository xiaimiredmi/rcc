# rcc-path.ps1 - keep exactly one rcc on PATH, and make it the newest one.
#
# Why this file exists: the early installers appended "...\rcc\<version>" to
# the user PATH every time and never removed the entry that belonged to the
# previous version. After an upgrade PATH held both directories, the older one
# came first, and "where rcc" kept resolving to the stale binary. The old
# version folder was never deleted either.
#
# What it does, in order:
#   1. reads PATH straight from the registry, so %VARS% stay unexpanded
#   2. drops every entry that ends in \rcc\<version>, and every entry whose
#      directory holds an rcc.exe, except the one being installed
#   3. puts the install directory being used first
#   4. drops machine-wide leftovers when the shell is elevated, else warns
#   5. deletes version folders older than the one being kept
#
# Usage:
#   rcc-path.ps1 -InstallDir C:\ProgramData\rcc\1.2.1    install or upgrade
#   rcc-path.ps1 -PruneOnly                              repair, keep newest
#   rcc-path.ps1 -InstallDir <dir> -KeepOld              keep old folders
#
# Exit codes: 0 ok, 1 the user PATH could not be written, 2 bad arguments.

param(
    [string]$InstallDir = "",
    [switch]$PruneOnly,
    [switch]$KeepOld
)

$ErrorActionPreference = "Continue"
$VersionDirPattern = '(?i)\\rcc\\v?\d+(\.\d+)+$'
$UserKey = 'HKCU:\Environment'
$MachineKey = 'HKLM:\SYSTEM\CurrentControlSet\Control\Session Manager\Environment'
$script:Failed = $false

function Normalize([string]$p) {
    if (-not $p) { return "" }
    return $p.Trim().TrimEnd([char]'\', [char]'/')
}

function IsVersionDir([string]$p) {
    return (Normalize $p) -match $VersionDirPattern
}

# An entry is stale when it looks like \rcc\<version> or when the directory
# itself still holds an rcc.exe. The second test catches unpacked copies such as
# D:\rcc, C:\rcc or %LOCALAPPDATA%\rcc, which carry no version number in the
# path yet would still answer "where rcc" before the new install.
function IsStale([string]$p) {
    $n = Normalize $p
    if (-not $n) { return $false }
    if ($n -match $VersionDirPattern) { return $true }
    try {
        return (Test-Path -LiteralPath (Join-Path $n 'rcc.exe') -PathType Leaf)
    } catch {
        return $false
    }
}

function To-Version([string]$name) {
    $t = $name -replace '^v', ''
    $parts = @($t.Split('.') | Where-Object { $_ -ne '' })
    while ($parts.Count -lt 3) { $parts += '0' }
    try { return [version]($parts[0..2] -join '.') } catch { return [version]'0.0.0' }
}

# Reading through the registry keeps REG_EXPAND_SZ values like %USERPROFILE%
# intact; [Environment]::GetEnvironmentVariable would hand back the expanded
# form and we would then write the expanded text back.
function Get-RawPath([string]$scope) {
    $key = if ($scope -eq 'Machine') { $MachineKey } else { $UserKey }
    try {
        $item = Get-Item -LiteralPath $key -ErrorAction Stop
        if ($item.GetValueNames() -notcontains 'Path') { return "" }
        return [string]$item.GetValue('Path', '', 'DoNotExpandEnvironmentNames')
    } catch {
        return $null
    }
}

function Set-RawPath([string]$scope, [string]$value) {
    $key = if ($scope -eq 'Machine') { $MachineKey } else { $UserKey }
    $kind = 'ExpandString'
    try {
        $item = Get-Item -LiteralPath $key -ErrorAction Stop
        if ($item.GetValueNames() -contains 'Path') {
            if ($item.GetValueKind('Path') -eq 'String') { $kind = 'String' }
        }
    } catch { }
    try {
        New-ItemProperty -LiteralPath $key -Name 'Path' -Value $value -PropertyType $kind -Force -ErrorAction Stop | Out-Null
        return $true
    } catch {
        return $false
    }
}

# Tell running Explorer that the environment changed, so new shells pick it up
# without a sign out.
function Send-Change() {
    try {
        $sig = '[DllImport("user32.dll", SetLastError=true, CharSet=CharSet.Auto)] public static extern IntPtr SendMessageTimeout(IntPtr hWnd, uint Msg, UIntPtr wParam, string lParam, uint fuFlags, uint uTimeout, out UIntPtr lpdwResult);'
        $t = Add-Type -MemberDefinition $sig -Name 'RccEnv' -Namespace 'Rcc' -PassThru -ErrorAction Stop
        $out = [UIntPtr]::Zero
        [void]$t::SendMessageTimeout([IntPtr]0xffff, 0x1A, [UIntPtr]::Zero, 'Environment', 2, 2000, [ref]$out)
    } catch { }
}

function Get-Entries([string]$scope) {
    $raw = Get-RawPath $scope
    if ($null -eq $raw) { return $null }
    return @($raw -split ';' | Where-Object { $_ -and $_.Trim() -ne '' })
}

function Rewrite([string]$scope, [string]$keep, [bool]$prepend) {
    $entries = Get-Entries $scope
    if ($null -eq $entries) { return $null }
    $result = @()
    $dropped = @()
    foreach ($e in $entries) {
        $n = Normalize $e
        if ($n -ieq $keep) { continue }
        if (IsStale $n) { $dropped += $e; continue }
        $result += $e
    }
    if ($prepend -and $keep) { $result = @($keep) + $result }
    $newValue = $result -join ';'
    $oldValue = $entries -join ';'
    if ($newValue -eq $oldValue) { return @{ Dropped = $dropped; Written = $false; Ok = $true } }
    $ok = Set-RawPath $scope $newValue
    if ($ok) { Send-Change }
    return @{ Dropped = $dropped; Written = $ok; Ok = $ok }
}

function Show-Scope([string]$scope, [string]$label) {
    $entries = Get-Entries $scope
    if ($null -eq $entries) {
        Write-Host ("       {0,-8}: <unreadable>" -f $label)
        return @()
    }
    $hits = @($entries | Where-Object { IsStale $_ })
    foreach ($h in $hits) { Write-Host ("       {0,-8}: {1}" -f $label, $h) }
    return $hits
}

if (-not $PruneOnly -and -not $InstallDir) {
    Write-Host "[PATH] ERROR: -InstallDir is required unless -PruneOnly is given"
    exit 2
}

$keep = ""
if (-not $PruneOnly) { $keep = Normalize $InstallDir }

Write-Host ""
Write-Host "[PATH] rcc entries before:"
$userHits = @(Show-Scope 'User' 'user')
$machHits = @(Show-Scope 'Machine' 'machine')
if ($userHits.Count -eq 0 -and $machHits.Count -eq 0) { Write-Host "       none" }

if (-not $PruneOnly) {
    $r = Rewrite 'User' $keep $true
    if ($null -eq $r) {
        Write-Host "[PATH] WARN: the user PATH could not be read"
        $script:Failed = $true
    } elseif ($r.Written) {
        Write-Host "[PATH] user PATH rewritten, $keep is now first"
    } elseif (-not $r.Ok) {
        Write-Host "[PATH] WARN: the user PATH could not be written"
        $script:Failed = $true
    } else {
        Write-Host "[PATH] user PATH already correct"
    }
    if ($r) { foreach ($d in $r.Dropped) { Write-Host "[PATH] removed stale entry: $d" } }
}

# A machine-wide entry is searched before the user entry, so it has to go too.
# That needs an elevated shell; say so instead of pretending it is fixed.
if ($machHits.Count -gt 0) {
    $isAdmin = $false
    try {
        $isAdmin = ([Security.Principal.WindowsPrincipal][Security.Principal.WindowsIdentity]::GetCurrent()).IsInRole(
            [Security.Principal.WindowsBuiltInRole]::Administrator)
    } catch { $isAdmin = $false }
    if ($isAdmin) {
        $r = Rewrite 'Machine' '' $false
        if ($r) { foreach ($d in $r.Dropped) { Write-Host "[PATH] removed machine entry: $d" } }
    } else {
        foreach ($h in $machHits) {
            Write-Host "[PATH] WARN: the machine PATH still lists $h"
            Write-Host "       machine entries are searched first, so this one wins."
            Write-Host "       rerun from an elevated PowerShell, or remove it under"
            Write-Host "       System properties > Environment variables > Path (system)"
        }
    }
}

# Delete version folders left behind by earlier installs.
if (-not $KeepOld) {
    $roots = @()
    if ($env:ProgramData) { $roots += (Join-Path $env:ProgramData 'rcc') }
    if ($env:LOCALAPPDATA) { $roots += (Join-Path $env:LOCALAPPDATA 'rcc') }
    foreach ($root in $roots) {
        if (-not (Test-Path -LiteralPath $root)) { continue }
        $dirs = @(Get-ChildItem -LiteralPath $root -Directory -ErrorAction SilentlyContinue |
                  Where-Object { $_.Name -match '^v?\d+(\.\d+)+$' })
        if ($dirs.Count -eq 0) { continue }
        $newest = $dirs | Sort-Object { To-Version $_.Name } | Select-Object -Last 1
        foreach ($d in $dirs) {
            $full = Normalize $d.FullName
            if ($keep -and $full -ieq $keep) { continue }
            if (-not $keep -and $newest -and $full -ieq (Normalize $newest.FullName)) { continue }
            try {
                Remove-Item -LiteralPath $d.FullName -Recurse -Force -ErrorAction Stop
                Write-Host "[PATH] removed old install: $($d.FullName)"
            } catch {
                Write-Host "[PATH] WARN: cannot remove $($d.FullName)"
                Write-Host "       left over from an elevated install: its files grant only"
                Write-Host "       read access to this account. Delete it from an elevated"
                Write-Host "       shell, or right click the folder and choose Delete."
            }
        }
    }
}

Write-Host "[PATH] rcc entries after:"
$userHits = @(Show-Scope 'User' 'user')
$machHits = @(Show-Scope 'Machine' 'machine')
if ($userHits.Count -eq 0 -and $machHits.Count -eq 0) { Write-Host "       none" }
Write-Host ""
if ($script:Failed) { exit 1 }
exit 0