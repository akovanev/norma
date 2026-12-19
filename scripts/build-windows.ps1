# Builds Norma on Windows: dist\Norma\norma.exe (and dist\Norma.zip).
#
#   powershell -ExecutionPolicy Bypass -File scripts\build-windows.ps1
#   powershell -ExecutionPolicy Bypass -File scripts\build-windows.ps1 -NoZip
#
# Needs (see README.md, "Build on Windows"):
#   - Rust through rustup (the version in rust-toolchain.toml is fetched
#     by the first cargo command)
#   - Visual Studio Build Tools with "Desktop development with C++" and a
#     Windows 10/11 SDK (the linker, rc.exe for the icon, and fxc.exe,
#     which GPUI compiles its shaders with)
#   - Git
# Windows only.

param(
    [switch]$NoZip
)

$ErrorActionPreference = 'Stop'

if ($env:OS -ne 'Windows_NT') {
    throw 'build-windows.ps1 is for Windows. On macOS use scripts/bundle.sh.'
}

$repo = Resolve-Path (Join-Path $PSScriptRoot '..')

function Need($what, $how) {
    Write-Host "missing: $what" -ForegroundColor Red
    Write-Host "         $how"
    $script:missing = $true
}

$missing = $false

# Rust.
if (-not (Get-Command cargo -ErrorAction SilentlyContinue)) {
    Need 'Rust (cargo)' 'install rustup from https://rustup.rs, then open a new terminal'
}
if (-not (Get-Command git -ErrorAction SilentlyContinue)) {
    Need 'Git' 'winget install Git.Git'
}

# The C++ tools: ask Visual Studio's own locator for an install that has them.
$vswhere = Join-Path ${env:ProgramFiles(x86)} 'Microsoft Visual Studio\Installer\vswhere.exe'
$hasCpp = $false
if (Test-Path $vswhere) {
    $found = & $vswhere -latest -products * `
        -requires Microsoft.VisualStudio.Component.VC.Tools.x86.x64 `
        -property installationPath
    $hasCpp = [bool]$found
}
if (-not $hasCpp) {
    Need 'Visual Studio Build Tools with the C++ tools' `
        'winget install Microsoft.VisualStudio.2022.BuildTools --override "--passive --wait --add Microsoft.VisualStudio.Workload.VCTools --includeRecommended"'
}

# The Windows SDK's fxc.exe: GPUI's build script compiles its shaders with it.
$sdkBin = Join-Path ${env:ProgramFiles(x86)} 'Windows Kits\10\bin'
$fxc = $null
if ($env:GPUI_FXC_PATH -and (Test-Path $env:GPUI_FXC_PATH)) {
    $fxc = $env:GPUI_FXC_PATH
} elseif (Test-Path $sdkBin) {
    $fxc = Get-ChildItem $sdkBin -Recurse -Filter fxc.exe -ErrorAction SilentlyContinue |
        Where-Object { $_.FullName -match '\\x64\\' } |
        Sort-Object FullName -Descending |
        Select-Object -First 1 -ExpandProperty FullName
}
if (-not $fxc) {
    Need 'Windows 10/11 SDK (fxc.exe)' `
        'add "Windows 11 SDK" in the Visual Studio Installer, or: winget install Microsoft.WindowsSDK.10.0.26100'
} else {
    # GPUI looks in the SDK itself; naming the one found helps when it is
    # in a place its search does not reach.
    $env:GPUI_FXC_PATH = $fxc
}

if ($missing) {
    exit 1
}

Write-Host 'build: cargo build --release (the first build takes a while)…'
Push-Location $repo
try {
    cargo build --release
    if ($LASTEXITCODE -ne 0) { throw "cargo build failed ($LASTEXITCODE)" }

    $exe = Join-Path $repo 'target\release\norma.exe'
    if (-not (Test-Path $exe)) { throw "$exe was not made" }

    $dist = Join-Path $repo 'dist'
    $out = Join-Path $dist 'Norma'
    if (Test-Path $out) { Remove-Item $out -Recurse -Force }
    New-Item -ItemType Directory -Path $out | Out-Null
    Copy-Item $exe (Join-Path $out 'norma.exe')

    if (-not $NoZip) {
        $zip = Join-Path $dist 'Norma.zip'
        if (Test-Path $zip) { Remove-Item $zip -Force }
        Compress-Archive -Path $out -DestinationPath $zip
        Write-Host "built: $zip"
    }
    Write-Host "built: $(Join-Path $out 'norma.exe')"
} finally {
    Pop-Location
}
