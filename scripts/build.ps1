[CmdletBinding()]
param(
    [switch]$Release,
    [switch]$Test,
    [int]$Jobs = 1,
    [string]$TargetDir = "",
    [string]$CargoHome = "",
    [string]$RustupHome = "",
    [double]$MinFreeGB = 4,
    [switch]$ForceLowDisk
)

$ErrorActionPreference = "Stop"
$ProjectRoot = Split-Path -Parent $PSScriptRoot
Push-Location $ProjectRoot
$names = @("CARGO_BUILD_JOBS", "CARGO_INCREMENTAL", "CARGO_TARGET_DIR", "CARGO_HOME", "RUSTUP_HOME", "CARGO_PROFILE_DEV_DEBUG", "CARGO_PROFILE_RELEASE_DEBUG")
$old = @{}
foreach ($name in $names) { $old[$name] = [Environment]::GetEnvironmentVariable($name, "Process") }
try {
    if (-not (Get-Command cargo -ErrorAction SilentlyContinue)) { throw "Không tìm thấy cargo." }
    if ($Jobs -lt 1) { throw "Jobs phải >= 1." }
    if ($Release -and $Test) { throw "Không kết hợp -Release và -Test trong cùng một lần chạy." }
    if (-not $TargetDir) { $TargetDir = Join-Path $ProjectRoot "target" }
    $TargetDir = [IO.Path]::GetFullPath($TargetDir)
    New-Item -ItemType Directory -Force -Path $TargetDir | Out-Null

    $effectiveCargoHome = if ($CargoHome) { $CargoHome } elseif ($env:CARGO_HOME) { $env:CARGO_HOME } else { Join-Path $HOME ".cargo" }
    $effectiveRustupHome = if ($RustupHome) { $RustupHome } elseif ($env:RUSTUP_HOME) { $env:RUSTUP_HOME } else { Join-Path $HOME ".rustup" }
    $storagePaths = @(
        @{ Label = "Cargo target"; Path = $TargetDir },
        @{ Label = "Cargo home"; Path = [IO.Path]::GetFullPath($effectiveCargoHome) },
        @{ Label = "Rustup home"; Path = [IO.Path]::GetFullPath($effectiveRustupHome) }
    )
    foreach ($storage in $storagePaths) {
        $driveRoot = [IO.Path]::GetPathRoot($storage.Path)
        if ($driveRoot -match '^([A-Za-z]):\\') {
            $drive = Get-PSDrive -Name $Matches[1] -ErrorAction SilentlyContinue
            if ($drive) {
                $freeGb = [math]::Round($drive.Free / 1GB, 2)
                Write-Host ("{0}: {1} | Free space: {2} GB" -f $storage.Label, $storage.Path, $freeGb)
                if ($freeGb -lt $MinFreeGB) {
                    $message = "$($storage.Label) is on a drive with less than $MinFreeGB GB free."
                    if (-not $ForceLowDisk) { throw "$message Move build/cache data or free disk space first." }
                    Write-Warning $message
                }
            }
        }
    }

    $env:CARGO_BUILD_JOBS = [string]$Jobs
    $env:CARGO_INCREMENTAL = "0"
    $env:CARGO_TARGET_DIR = $TargetDir
    $env:CARGO_PROFILE_DEV_DEBUG = "0"
    $env:CARGO_PROFILE_RELEASE_DEBUG = "0"
    if ($CargoHome) { $CargoHome = [IO.Path]::GetFullPath($CargoHome); New-Item -ItemType Directory -Force -Path $CargoHome | Out-Null; $env:CARGO_HOME = $CargoHome }
    if ($RustupHome) { $RustupHome = [IO.Path]::GetFullPath($RustupHome); New-Item -ItemType Directory -Force -Path $RustupHome | Out-Null; $env:RUSTUP_HOME = $RustupHome }

    $cargoArgs = if ($Test) { @("test") } else { @("build") }
    if ($Release) { $cargoArgs += "--release" }
    $operation = if ($Test) { "testing" } else { "building" }
    Write-Host "${operation} LiteChrome WebView2 optimized with $Jobs Cargo job(s)..." -ForegroundColor Cyan
    & cargo @cargoArgs
    if ($LASTEXITCODE -ne 0) { throw "cargo build failed with exit code $LASTEXITCODE" }
    Write-Host ("Build output: {0}" -f (Join-Path $TargetDir $(if ($Release) { "release" } else { "debug" }))) -ForegroundColor Green
} finally {
    foreach ($name in $names) {
        if ($null -eq $old[$name]) { [Environment]::SetEnvironmentVariable($name, $null, "Process") }
        else { [Environment]::SetEnvironmentVariable($name, $old[$name], "Process") }
    }
    Pop-Location
}
