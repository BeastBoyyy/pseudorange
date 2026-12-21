$ErrorActionPreference = 'Stop'
$project = (Resolve-Path -LiteralPath (Join-Path $PSScriptRoot '..')).Path
$results = New-Item -ItemType Directory -Force -Path (Join-Path $PSScriptRoot 'results')
Push-Location $project
try {
    cargo build --release --locked -p pseudorange-sim --example tracking_speed
    if ($LASTEXITCODE) { throw 'Tracking throughput build failed' }
    $exe = Join-Path $project 'target/release/examples/tracking_speed.exe'
    $cpu = (Get-CimInstance Win32_Processor | Select-Object -First 1).Name
    $mask = [Diagnostics.Process]::GetCurrentProcess().ProcessorAffinity.ToInt64()
    $pinned = $mask -band (-$mask)
    $runs = @(
        'sample_rate_hz,channels,signal_seconds,median_elapsed_seconds,realtime_factor,tracked_epochs,locked_epochs,cpu,logical_processor_mask'
    )
    foreach ($rate in @(4000000, 8000000)) {
        foreach ($channels in @(8, 12)) {
            $name = "tracking-speed-$rate-$channels"
            $stdout = Join-Path $project "target/$name.log"
            $stderr = Join-Path $project "target/$name.err"
            $job = Start-Process -FilePath $exe -ArgumentList @($rate, $channels) -WindowStyle Hidden -PassThru -RedirectStandardOutput $stdout -RedirectStandardError $stderr
            $job.ProcessorAffinity = [IntPtr]$pinned
            $job.Refresh()
            if ($job.ProcessorAffinity.ToInt64() -ne $pinned) { throw 'Benchmark CPU affinity was not set' }
            $job.WaitForExit()
            if ($job.ExitCode -ne 0) { throw (Get-Content -LiteralPath $stderr -Raw) }
            $row = (Get-Content -LiteralPath $stdout -Raw).Trim()
            $runs += "$row,`"$cpu`",$pinned"
        }
    }
    $runs | Set-Content -LiteralPath (Join-Path $results.FullName 'tracking-speed.csv') -Encoding utf8NoBOM
    $runs
} finally {
    Pop-Location
}
