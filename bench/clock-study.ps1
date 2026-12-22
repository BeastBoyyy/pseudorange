$ErrorActionPreference='Stop'
Push-Location (Resolve-Path (Join-Path $PSScriptRoot '..'))
try {
    $real= & ./bench/fetch-recording.ps1 | Where-Object { $_.EndsWith('.sigmf-data') }
    $nav= & ./bench/fetch-ephemeris.ps1
    if (!(Test-Path target/fixtures/independent-static.iq) -or !(Test-Path target/fixtures/orbit-motion.iq)) {
        ./bench/simulation-validation.ps1
    }
    cargo build --locked --release -p pseudorange-sim --example clock_study
    if ($LASTEXITCODE) {throw 'Failed to build experiment'}
    $cases=@(@('recorded',$real,$nav), @('motion','target/fixtures/orbit-motion.iq',$nav), @('static','target/fixtures/independent-static.iq','target/external/gps-sdr-sim/brdc0010.22n'))
    $sim = 'target/external/gps-sdr-sim'
    if ((git -C $sim rev-parse HEAD) -ne '28ca29a6719475195e3aabd5930c4ed02d67190f') { throw 'Unexpected independent simulator revision' }
    $validation = @(@('tokyo','35.68,139.76,50','02:30:00','-3959341.1,3350643.6,3699437.8'),@('sydney','-33.86,151.21,50','13:00:00','-4646595.5,2553431.5,-3533589.7'))
    foreach ($v in $validation) {
        $iq="target/fixtures/validation-$($v[0]).iq"
        & "$sim/gpssim.exe" -e "$sim/brdc0010.22n" -l $v[1] -t "2022/01/01,$($v[2])" -d 16 -s 4000000 -b 8 -o $iq *> "$iq.log"
        if ($LASTEXITCODE) {throw 'Failed to generate validation recording'}
        $xyz = (Get-Content -LiteralPath "$iq.log" -TotalCount 2)[1] -replace 'xyz =|\s',''
        if ($xyz -ne $v[3]) { throw "Simulator location mismatch at $($v[0])" }
        $cases+=,@($v[0],$iq,"$sim/brdc0010.22n")
    }
    $rows = foreach($c in $cases) {
        $data=& target/release/examples/clock_study.exe @c
        if ($LASTEXITCODE) {throw "Clock study failed on $($c[0])"}
        $data | ConvertFrom-Csv
    }
    $rows | Export-Csv bench/results/clock-trials.csv
    node bench/burst-metrics.mjs
    if ($LASTEXITCODE) {throw 'Metrics failed'}
    $rows | Group-Object dataset,plan,decision | Select-Object Count,Name
} finally {Pop-Location}
