$ErrorActionPreference = 'Stop'
Push-Location (Resolve-Path (Join-Path $PSScriptRoot '..'))
try {
    $real = & ./bench/fetch-recording.ps1 | Where-Object { $_.EndsWith('.sigmf-data') }
    $nav = & ./bench/fetch-ephemeris.ps1
    if (!(Test-Path target/fixtures/independent-static.iq) -or !(Test-Path target/fixtures/orbit-motion.iq)) {
        ./bench/simulation-validation.ps1
    }
    cargo build --locked --release -p pseudorange
    if ($LASTEXITCODE) {throw 'Receiver build failed'}
    $cases = @(
        @('recorded',$real,'iq-i16',$nav,2203,'41542.2','on'),
        @('motion','target/fixtures/orbit-motion.iq','iq-f32',$nav,2203,'41548','on'),
        @('static','target/fixtures/independent-static.iq','iq-i8','target/external/gps-sdr-sim/brdc0010.22n',2190,'518428','off')
    )
    $rows = foreach($c in $cases) {
        $name,$file,$format,$rinex,$week,$tow,$tropo = $c
        $result = & target/release/pseudorange.exe bursts $file --format $format --sample-rate 4000000 --gps-week $week --gps-tow $tow --nav $rinex --periods 8 --interval-ms 1000 --doppler-step 250 --tropo $tropo
        if ($LASTEXITCODE) {throw "Failed on $name"}
        $size=(Get-Item -LiteralPath $file).Length
        foreach ($row in ($result | ConvertFrom-Csv)) {
            $row | Select-Object @{name='dataset';expression={$name}},@{name='file_bytes';expression={$size}},*
        }
    }
    $rows | Export-Csv bench/results/bursts.csv
    node bench/burst-metrics.mjs
    if ($LASTEXITCODE) {throw 'Validation failed'}
} finally {Pop-Location}
