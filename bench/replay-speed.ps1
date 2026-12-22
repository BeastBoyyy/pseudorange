# Wall-clock comparison of the two CLI workflows on a warm filesystem.
param([string]$Executable)
$ErrorActionPreference = 'Stop'
if ($Executable) { $Executable = (Resolve-Path -LiteralPath $Executable).Path }
Push-Location (Resolve-Path (Join-Path $PSScriptRoot '..'))
try {
    $iq = & ./bench/fetch-recording.ps1 | Where-Object { $_.EndsWith('.sigmf-data') }
    $nav = & ./bench/fetch-ephemeris.ps1
    if (!$Executable) {
        cargo build --locked --release -p pseudorange --features native-gpu
        if ($LASTEXITCODE) { throw 'CLI build failed' }
        $Executable = (Resolve-Path target/release/pseudorange.exe).Path
    }
    $rows = foreach ($mode in @('solve','bursts','bursts','solve','solve','bursts')) {
        $flags = @($mode,$iq,'--format','iq-i16','--sample-rate','4000000','--nav',$nav,'--gps-week','2203','--doppler-step','250')
        if ($mode -eq 'bursts') { $flags += @('--gps-tow','41542.2') }
        $timer = [Diagnostics.Stopwatch]::StartNew()
        $lines = & $Executable @flags
        $timer.Stop()
        if ($LASTEXITCODE) { throw "Execution failed in $mode" }
        if ($mode -eq 'bursts') {
            $fixes = @($lines | ConvertFrom-Csv | Where-Object { $_.x_m -and $_.clock_status -eq 'anchored' })
            if ($fixes.Count -ne 15) { throw 'Expected 15 anchored fixes' }
        } elseif (!($lines -match '4840401\.257')) {
            throw 'Continuous solution changed'
        }
        [pscustomobject]@{mode=$mode;elapsed_ms=$timer.Elapsed.TotalMilliseconds}
    }
    $rows | Export-Csv bench/results/replay-speed.csv
    foreach ($mode in @('solve','bursts')) {
        $times = @($rows | Where-Object mode -EQ $mode | Sort-Object elapsed_ms)
        "$mode median $($times[1].elapsed_ms) ms"
    }
} finally { Pop-Location }
