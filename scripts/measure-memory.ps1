[CmdletBinding()]
param(
    [string]$RootProcessName = "litechrome",
    [int]$RootPid = 0,
    [int]$DurationSeconds = 10,
    [int]$SampleIntervalSeconds = 1,
    [string]$CsvPath = ""
)

$ErrorActionPreference = "Stop"
if ($DurationSeconds -lt 0) { throw "DurationSeconds must be >= 0." }
if ($SampleIntervalSeconds -lt 1) { throw "SampleIntervalSeconds must be >= 1." }

function Get-LiteChromeProcessTree {
    param([int]$SelectedRootPid, [string]$SelectedRootName)

    $all = @(Get-CimInstance Win32_Process)
    if ($SelectedRootPid -gt 0) {
        $roots = @($all | Where-Object { [int]$_.ProcessId -eq $SelectedRootPid })
    } else {
        $wanted = if ($SelectedRootName.EndsWith(".exe", [System.StringComparison]::OrdinalIgnoreCase)) {
            $SelectedRootName
        } else {
            "$SelectedRootName.exe"
        }
        $roots = @($all | Where-Object { $_.Name -ieq $wanted })
    }
    if ($roots.Count -eq 0) {
        throw "Không tìm thấy tiến trình gốc '$SelectedRootName'. Hãy mở LiteChrome hoặc truyền -RootPid."
    }

    $children = @{}
    foreach ($item in $all) {
        $parent = [int]$item.ParentProcessId
        if (-not $children.ContainsKey($parent)) { $children[$parent] = New-Object System.Collections.Generic.List[int] }
        $children[$parent].Add([int]$item.ProcessId)
    }

    $ids = New-Object 'System.Collections.Generic.HashSet[int]'
    $queue = New-Object 'System.Collections.Generic.Queue[int]'
    foreach ($root in $roots) {
        $rootId = [int]$root.ProcessId
        if ($ids.Add($rootId)) { $queue.Enqueue($rootId) }
    }
    while ($queue.Count -gt 0) {
        $parentId = $queue.Dequeue()
        if ($children.ContainsKey($parentId)) {
            foreach ($childId in $children[$parentId]) {
                if ($ids.Add($childId)) { $queue.Enqueue($childId) }
            }
        }
    }

    $rows = @()
    foreach ($id in $ids) {
        try {
            $proc = Get-Process -Id $id -ErrorAction Stop
            $rows += [pscustomobject]@{
                PID = $proc.Id
                Name = $proc.ProcessName
                WorkingSetMB = [math]::Round($proc.WorkingSet64 / 1MB, 1)
                PrivateMB = [math]::Round($proc.PrivateMemorySize64 / 1MB, 1)
                CPUSeconds = [math]::Round($proc.CPU, 2)
            }
        } catch {
            # A short-lived renderer can exit between the WMI snapshot and Get-Process.
        }
    }
    return $rows
}

$sampleCount = [math]::Max(1, [math]::Ceiling($DurationSeconds / $SampleIntervalSeconds) + 1)
$allSamples = @()
$previousCpuByPid = @{}
$previousSampleTime = $null
for ($sample = 0; $sample -lt $sampleCount; $sample++) {
    $rows = @(Get-LiteChromeProcessTree -SelectedRootPid $RootPid -SelectedRootName $RootProcessName)
    $now = [DateTimeOffset]::UtcNow
    $working = [math]::Round((($rows | Measure-Object WorkingSetMB -Sum).Sum), 1)
    $private = [math]::Round((($rows | Measure-Object PrivateMB -Sum).Sum), 1)
    $cpuDelta = 0.0
    if ($previousSampleTime) {
        foreach ($row in $rows) {
            if ($previousCpuByPid.ContainsKey([int]$row.PID)) {
                $delta = [double]$row.CPUSeconds - [double]$previousCpuByPid[[int]$row.PID]
                if ($delta -gt 0) { $cpuDelta += $delta }
            }
        }
    }
    $elapsed = if ($previousSampleTime) { ($now - $previousSampleTime).TotalSeconds } else { 0.0 }
    $cpuPercent = if ($elapsed -gt 0) {
        [math]::Round(($cpuDelta / $elapsed / [math]::Max(1, [Environment]::ProcessorCount)) * 100, 1)
    } else { 0.0 }
    $previousCpuByPid = @{}
    foreach ($row in $rows) { $previousCpuByPid[[int]$row.PID] = [double]$row.CPUSeconds }
    $previousSampleTime = $now

    $allSamples += [pscustomobject]@{
        Timestamp = $now.ToString("o")
        Sample = $sample
        ProcessCount = $rows.Count
        TotalWorkingSetMB = $working
        TotalPrivateMB = $private
        TotalCpuPercent = $cpuPercent
    }
    Write-Host ("[{0}] Processes={1} | WS={2} MB | Private={3} MB | CPU={4}%" -f (Get-Date -Format "HH:mm:ss"), $rows.Count, $working, $private, $cpuPercent)
    if ($DurationSeconds -gt 0 -and $sample -lt ($sampleCount - 1)) {
        Start-Sleep -Seconds $SampleIntervalSeconds
    }
}

if ($allSamples.Count -gt 0) {
    $workingStats = $allSamples | Measure-Object -Property TotalWorkingSetMB -Average -Minimum -Maximum
    $privateStats = $allSamples | Measure-Object -Property TotalPrivateMB -Average -Minimum -Maximum
    $cpuStats = $allSamples | Measure-Object -Property TotalCpuPercent -Average -Maximum
    Write-Host ("Working Set MB: avg={0:N1}, min={1:N1}, max={2:N1}" -f $workingStats.Average, $workingStats.Minimum, $workingStats.Maximum) -ForegroundColor Cyan
    Write-Host ("Private MB:     avg={0:N1}, min={1:N1}, max={2:N1}" -f $privateStats.Average, $privateStats.Minimum, $privateStats.Maximum) -ForegroundColor Cyan
    Write-Host ("CPU total:      avg={0:N1}%, max={1:N1}% (normalized across logical processors)" -f $cpuStats.Average, $cpuStats.Maximum) -ForegroundColor Cyan
}

if ($CsvPath) {
    $fullPath = [IO.Path]::GetFullPath($CsvPath)
    $parent = Split-Path -Parent $fullPath
    if ($parent) { New-Item -ItemType Directory -Force -Path $parent | Out-Null }
    $allSamples | Export-Csv -NoTypeInformation -Encoding UTF8 -Path $fullPath
    Write-Host "CSV: $fullPath" -ForegroundColor Green
}

if ($DurationSeconds -eq 0) {
    Get-LiteChromeProcessTree -SelectedRootPid $RootPid -SelectedRootName $RootProcessName |
        Sort-Object WorkingSetMB -Descending |
        Format-Table -AutoSize
}
