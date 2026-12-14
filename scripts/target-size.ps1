[CmdletBinding()]
param([string]$TargetDir = "")
$ErrorActionPreference = "Stop"
$ProjectRoot = Split-Path -Parent $PSScriptRoot
if (-not $TargetDir) { $TargetDir = Join-Path $ProjectRoot "target" }
$TargetDir = [IO.Path]::GetFullPath($TargetDir)
if (-not (Test-Path $TargetDir)) { Write-Host "No Cargo target at $TargetDir"; exit 0 }
function Get-DirectoryBytes([string]$Path) {
    $sum = (Get-ChildItem -LiteralPath $Path -File -Recurse -Force -ErrorAction SilentlyContinue | Measure-Object -Property Length -Sum).Sum
    if ($null -eq $sum) { return [int64]0 }
    return [int64]$sum
}
$total = Get-DirectoryBytes $TargetDir
Write-Host ("Total target size: {0:N2} GB" -f ($total / 1GB)) -ForegroundColor Cyan
Get-ChildItem -LiteralPath $TargetDir -Directory -Force | ForEach-Object {
    $bytes = Get-DirectoryBytes $_.FullName
    [pscustomobject]@{ Directory = $_.Name; SizeGB = [math]::Round($bytes / 1GB, 3); SizeMB = [math]::Round($bytes / 1MB, 1) }
} | Sort-Object SizeGB -Descending | Format-Table -AutoSize
