param(
    [string]$Exe = "E:\Minecraft launcher\target\release\mcl.exe",
    [int]$IdleSeconds = 4
)

$before = @(Get-Process msedgewebview2 -ErrorAction SilentlyContinue |
    Select-Object -ExpandProperty Id)

$sw = [System.Diagnostics.Stopwatch]::StartNew()
$proc = Start-Process -FilePath $Exe -PassThru

$deadline = [DateTime]::Now.AddSeconds(20)
$windowMs = -1
while ([DateTime]::Now -lt $deadline) {
    Start-Sleep -Milliseconds(100)
    $proc.Refresh()
    if ($proc.MainWindowHandle -ne 0) {
        $windowMs = $sw.ElapsedMilliseconds
        break
    }
}

Start-Sleep -Seconds $IdleSeconds

$perf = Get-CimInstance Win32_PerfFormattedData_PerfProc_Process
$self = $perf | Where-Object { $_.IDProcess -eq $proc.Id }
$webviews = @(Get-Process msedgewebview2 -ErrorAction SilentlyContinue |
    Where-Object { $before -notcontains $_.Id })
$webIds = @($webviews | Select-Object -ExpandProperty Id)
$webPerf = @($perf | Where-Object { $webIds -contains [int]$_.IDProcess })

$mainPrivate = [int64]$self.WorkingSetPrivate
$webPrivate = ($webPerf | Measure-Object -Property WorkingSetPrivate -Sum).Sum
if (-not $webPrivate) { $webPrivate = 0 }
$mainWs = [int64]$self.WorkingSet
$webWs = ($perf | Where-Object { $webIds -contains [int]$_.IDProcess } |
    Measure-Object -Property WorkingSet -Sum).Sum
if (-not $webWs) { $webWs = 0 }

Write-Output ("startup_ms=" + $windowMs)
Write-Output ("mcl_ws_mb=" + [math]::Round($mainWs / 1MB, 1))
Write-Output ("webview_count=" + $webIds.Count)
Write-Output ("webview_ws_mb=" + [math]::Round($webWs / 1MB, 1))
Write-Output ("ws_total_mb=" + [math]::Round(($mainWs + $webWs) / 1MB, 1))
Write-Output ("mcl_private_mb=" + [math]::Round($mainPrivate / 1MB, 1))
Write-Output ("webview_private_mb=" + [math]::Round($webPrivate / 1MB, 1))
Write-Output ("private_total_mb=" + [math]::Round(($mainPrivate + $webPrivate) / 1MB, 1))

Stop-Process -Id $proc.Id -Force -ErrorAction SilentlyContinue
