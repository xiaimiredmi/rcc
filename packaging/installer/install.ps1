# rcc installer (English)
# Lets the user pick the install directory, copies the files, and adds the
# directory to the per-user PATH.
$ErrorActionPreference = 'Stop'

Add-Type -AssemblyName System.Windows.Forms
Add-Type -AssemblyName System.Drawing

$src = $PSScriptRoot
$exe = Join-Path $src 'rcc.exe'
if (-not (Test-Path $exe)) {
    [System.Windows.Forms.MessageBox]::Show(
        "rcc.exe was not found next to the installer.`nPlease re-run the installer from the unpacked folder.",
        'rcc installer', [System.Windows.Forms.MessageBoxButtons]::OK,
        [System.Windows.Forms.MessageBoxIcon]::Error) | Out-Null
    exit 1
}

$default = Join-Path $env:LOCALAPPDATA 'rcc\1.4.10'

$dlg = New-Object System.Windows.Forms.FolderBrowserDialog
$dlg.Description = 'Choose the installation directory for rcc'
$dlg.SelectedPath = $default
$dlg.ShowNewFolderButton = $true

if ($dlg.ShowDialog() -ne [System.Windows.Forms.DialogResult]::OK) {
    [System.Windows.Forms.MessageBox]::Show(
        'Installation cancelled.', 'rcc installer',
        [System.Windows.Forms.MessageBoxButtons]::OK,
        [System.Windows.Forms.MessageBoxIcon]::Information) | Out-Null
    exit 1
}
$dest = $dlg.SelectedPath

try {
    New-Item -ItemType Directory -Path $dest -Force | Out-Null

    Copy-Item $exe (Join-Path $dest 'rcc.exe') -Force

    $inc = Join-Path $src 'include'
    if (Test-Path $inc) {
        Copy-Item (Join-Path $inc '*') (Join-Path $dest 'include') -Recurse -Force
    }

    $ex = Join-Path $src 'examples'
    if (Test-Path $ex) {
        Copy-Item (Join-Path $ex '*') (Join-Path $dest 'examples') -Recurse -Force
    }

    foreach ($f in @('README.md','HOWTO.txt','VERSION','hello.c')) {
        $p = Join-Path $src $f
        if (Test-Path $p) { Copy-Item $p (Join-Path $dest $f) -Force }
    }
}
catch {
    [System.Windows.Forms.MessageBox]::Show(
        "Installation failed:`n$($_.Exception.Message)", 'rcc installer',
        [System.Windows.Forms.MessageBoxButtons]::OK,
        [System.Windows.Forms.MessageBoxIcon]::Error) | Out-Null
    exit 1
}

# Add to the per-user PATH unless already present.
try {
    $p = [Environment]::GetEnvironmentVariable('Path', 'User')
    $entries = @($p -split ';' | Where-Object { $_ -and $_ -ne $dest })
    if ($entries -notcontains $dest) {
        $newPath = ($entries + $dest) -join ';'
        [Environment]::SetEnvironmentVariable('Path', $newPath, 'User')
    }
}
catch { }

[System.Windows.Forms.MessageBox]::Show(
    "rcc was installed to:`n$dest`n`nOpen a new Command Prompt and run:`n    rcc --version`n    rcc hello.c -o hello.exe`n    hello.exe",
    'rcc installer - done', [System.Windows.Forms.MessageBoxButtons]::OK,
    [System.Windows.Forms.MessageBoxIcon]::Information) | Out-Null

exit 0
