[CmdletBinding(SupportsShouldProcess = $true)]
param([string]$TargetDir = "")
$ErrorActionPreference = "Stop"
$ProjectRoot = Split-Path -Parent $PSScriptRoot
if (-not $TargetDir) { $TargetDir = Join-Path $ProjectRoot "target" }
$TargetDir = [IO.Path]::GetFullPath($TargetDir)
$rootPath = [IO.Path]::GetPathRoot($TargetDir)
$projectPath = [IO.Path]::GetFullPath($ProjectRoot).TrimEnd([char]92)
if ($TargetDir.TrimEnd([char]92) -eq $projectPath -or $TargetDir -eq $rootPath) { throw "Refusing to clean project root or drive root: $TargetDir" }
if ($PSCmdlet.ShouldProcess($TargetDir, "cargo clean")) {
    Push-Location $ProjectRoot
    try {
        & cargo clean --manifest-path (Join-Path $ProjectRoot "Cargo.toml") --target-dir $TargetDir
        if ($LASTEXITCODE -ne 0) { throw "cargo clean failed with exit code $LASTEXITCODE" }
    } finally { Pop-Location }
}
