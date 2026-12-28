param([string]$Dir = '')

if ($Dir -eq '') { exit 0 }

$cur = [Environment]::GetEnvironmentVariable('Path', 'User')
if (-not $cur) { exit 0 }

$parts = @()
foreach ($p in ($cur -split ';')) {
    if ($p -eq '' -or $p -eq $Dir) { continue }
    $parts += $p
}

[Environment]::SetEnvironmentVariable('Path', ($parts -join ';'), 'User')
exit 0
