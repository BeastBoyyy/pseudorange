$ErrorActionPreference = 'Stop'
$root = (Resolve-Path -LiteralPath (Join-Path $PSScriptRoot '..')).Path
$results = New-Item -ItemType Directory -Path (Join-Path $PSScriptRoot 'results') -Force
Push-Location $root
try {
    $latest = & (Join-Path $PSScriptRoot 'fetch-recording.ps1')
    $real = $latest | Where-Object { $_.EndsWith('.sigmf-data') }
    $nav = & (Join-Path $PSScriptRoot 'fetch-ephemeris.ps1')
    $motion = Join-Path $root 'target/fixtures/orbit-motion.iq'
    if (-not (Test-Path -LiteralPath $motion)) {
        New-Item -ItemType Directory -Path 'target/fixtures' -Force | Out-Null
        cargo run --release --locked -p pseudorange-sim -- --orbit $nav $motion 2203 41548 24 '4840402,-312932,4128949' '17,-22,5' 4000000
        if ($LASTEXITCODE) { throw 'Orbit fixture generation failed' }
    }
    cargo build --release --locked -p pseudorange
    if ($LASTEXITCODE) { throw 'Receiver build failed' }

    $cases = @(
        @{ name = 'recorded'; file = $real; format = 'iq-i16'; tow = '41542.2' },
        @{ name = 'synthetic-motion'; file = $motion; format = 'iq-f32'; tow = '41548' }
    )
    $truth = @(4840402, -312932, 4128949)
    $observations = foreach ($case in $cases) {
        foreach ($length in @(2, 4, 8, 12, 20)) {
            $log = "target/fixtures/snapshot-$($case.name)-$length.err"
            $response = & target/release/pseudorange.exe snapshot $case.file --format $case.format --sample-rate 4000000 --nav $nav --gps-week 2203 --gps-tow $case.tow --doppler-step 250 --periods $length 2> $log
            $errorM = $null
            $status = 'no fix'
            if ($LASTEXITCODE -eq 0) {
                $line = ($response | Where-Object { $_ -like 'ECEF (m):*' }) -replace '^ECEF \(m\): ',''
                $axes = @($line.Split(',') | ForEach-Object { [double]$_.Trim() })
                $sum = 0.0
                for ($i = 0; $i -lt 3; $i++) {
                    $sum += [Math]::Pow($axes[$i] - $truth[$i], 2)
                }
                $errorM = [Math]::Round([Math]::Sqrt($sum), 3)
                $status = 'fix'
            }
            [PSCustomObject][ordered]@{ case = $case.name; snapshot_ms = $length; status = $status; error_3d_m = $errorM }
        }
    }
    $observations | Export-Csv -LiteralPath (Join-Path $results.FullName 'snapshot.csv')
    $observations | Format-Table
} finally { Pop-Location }
