$ErrorActionPreference = 'Stop'
$root = (Resolve-Path -LiteralPath (Join-Path $PSScriptRoot '..')).Path
$results = New-Item -ItemType Directory -Path (Join-Path $PSScriptRoot 'results') -Force
Push-Location $root
try {
    $orbitNav = & (Join-Path $PSScriptRoot 'fetch-ephemeris.ps1')
    $fixtures = New-Item -ItemType Directory -Path 'target/fixtures' -Force
    $external = Join-Path $root 'target/external/gps-sdr-sim'
    if (-not (Test-Path -LiteralPath (Join-Path $external 'gpssim.c'))) {
        git clone --depth 1 'https://github.com/osqzss/gps-sdr-sim.git' $external
        if ($LASTEXITCODE) { throw 'Could not fetch independent simulator' }
    }
    $head = git -C $external rev-parse HEAD
    if ($head -ne '28ca29a6719475195e3aabd5930c4ed02d67190f') {
        throw 'Unexpected independent simulator revision'
    }
    $gpssim = Join-Path $external 'gpssim.exe'
    if (-not (Test-Path -LiteralPath $gpssim)) {
        $vswhere = 'C:/Program Files (x86)/Microsoft Visual Studio/Installer/vswhere.exe'
        $install = & $vswhere -latest -products '*' -property installationPath
        Import-Module (Join-Path $install 'Common7/Tools/Microsoft.VisualStudio.DevShell.dll')
        Enter-VsDevShell -VsInstallPath $install -SkipAutomaticLocation -DevCmdArguments '-arch=x64'
        Push-Location $external
        try {
            cl.exe /nologo /O2 /D_CRT_SECURE_NO_WARNINGS gpssim.c getopt.c /Fe:gpssim.exe
            if ($LASTEXITCODE) { throw 'Independent simulator build failed' }
        } finally { Pop-Location }
    }

    $independent = Join-Path $fixtures.FullName 'independent-static.iq'
    $independentNav = Join-Path $external 'brdc0010.22n'
    if (-not (Test-Path -LiteralPath $independent)) {
        & $gpssim -e $independentNav -l '0,0,0' -t '2022/01/01,00:00:28' -d 38 -s 4000000 -b 8 -o $independent *> 'target/fixtures/independent-static.log'
        if ($LASTEXITCODE) { throw 'Independent fixture generation failed' }
    }
    $motion = Join-Path $fixtures.FullName 'orbit-motion.iq'
    if (-not (Test-Path -LiteralPath $motion)) {
        cargo run --release --locked -p pseudorange-sim -- --orbit $orbitNav $motion 2203 41548 24 '4840402,-312932,4128949' '17,-22,5' 4000000
        if ($LASTEXITCODE) { throw 'Orbit fixture generation failed' }
    }

    cargo build --release --locked -p pseudorange-sim --example capture_metrics
    if ($LASTEXITCODE) { throw 'Capture metrics build failed' }

    $metrics = Join-Path $root 'target/release/examples/capture_metrics.exe'
    $staticRows = & $metrics $independent iq-i8 $independentNav 2190 4000000 '6378137,0,0' '0,0,0' false
    if ($LASTEXITCODE) { throw 'Independent simulator solve failed' }
    $motionRows = & $metrics $motion iq-f32 $orbitNav 2203 4000000 '4840402,-312932,4128949' '17,-22,5' true
    if ($LASTEXITCODE) { throw 'Orbit fixture solve failed' }
    foreach ($row in ($motionRows | ConvertFrom-Csv)) {
        if ([int]$row.ephemeris_count -lt 4 -or [double]$row.max_broadcast_state_delta_m -ge 0.01 -or [double]$row.max_broadcast_clock_delta_s -ge 1.0e-12) {
            throw 'In-house LNAV-to-RINEX ephemeris comparison failed'
        }
    }
    $staticRows | Set-Content -LiteralPath (Join-Path $results.FullName 'independent-static.csv') -Encoding utf8NoBOM
    $motionRows | Set-Content -LiteralPath (Join-Path $results.FullName 'orbit-motion.csv') -Encoding utf8NoBOM

    function Get-Percentile($values, [double]$p) {
        $sorted = @($values | Sort-Object)
        $index = ($sorted.Count - 1) * $p
        $left = [int][Math]::Floor($index)
        $right = [int][Math]::Ceiling($index)
        $sorted[$left] + ($sorted[$right] - $sorted[$left]) * ($index - $left)
    }

    $summary = foreach ($scenario in @('independent-static', 'orbit-motion')) {
        $rows = @(Import-Csv -LiteralPath (Join-Path $results.FullName "$scenario.csv"))
        $positions = $rows | ForEach-Object { [double]$_.position_error_m }
        $speeds = $rows | ForEach-Object { [double]$_.velocity_error_mps }
        [pscustomobject][ordered]@{
            scenario = $scenario
            fixes = $rows.Count
            median_position_m = [Math]::Round((Get-Percentile $positions 0.50), 6)
            p95_position_m = [Math]::Round((Get-Percentile $positions 0.95), 6)
            median_velocity_mps = [Math]::Round((Get-Percentile $speeds 0.50), 6)
            p95_velocity_mps = [Math]::Round((Get-Percentile $speeds 0.95), 6)
        }
    }
    $summary | Export-Csv -LiteralPath (Join-Path $results.FullName 'simulation-summary.csv')
    $summary
} finally {
    Pop-Location
}
