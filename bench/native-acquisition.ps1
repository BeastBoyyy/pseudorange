$ErrorActionPreference = 'Stop'
$project = (Resolve-Path -LiteralPath (Join-Path $PSScriptRoot '..')).Path
$results = New-Item -ItemType Directory -Path (Join-Path $PSScriptRoot 'results') -Force
$inputPath = & (Join-Path $PSScriptRoot 'fetch-recording.ps1') | Where-Object { $_.EndsWith('.sigmf-data') }
Push-Location $project
try {
    cargo build --locked --release -p pseudorange --features native-gpu
    if ($LASTEXITCODE) { throw 'Native GPU build failed' }
    $pending = @()
    $columns = @{}
    foreach ($backend in @('cpu', 'gpu')) {
        for ($run = 1; $run -le 3; $run++) {
            $log = "target/native-acquisition-$backend-$run.txt"
            $table = & target/release/pseudorange.exe acquire $inputPath --format iq-i16 --sample-rate 4000000 --doppler-step 250 --backend $backend 2> $log
            if ($LASTEXITCODE) { throw (Get-Content -LiteralPath $log -Raw) }
            $text = Get-Content -LiteralPath $log -Raw
            $total = [regex]::Match($text, 'Acquisition elapsed: ([0-9.]+) ms').Groups[1].Value
            $dispatch = [regex]::Match($text, 'dispatch and power readback: ([0-9.]+) ms').Groups[1].Value
            $adapter = [regex]::Match($text, 'Native GPU adapter: ([^\r\n]+)').Groups[1].Value
            if (-not $total) { throw 'Missing reported acquisition time' }
            $columns[$backend] = $table | Select-String '^\s*\d+\s+[-.\d]+\s+-?\d+' | ForEach-Object { $_.Line.Trim() }
            $pending += [PSCustomObject][ordered]@{
                backend = $backend; run = $run; elapsed_ms = $total; dispatch_readback_ms = $dispatch
                adapter = $adapter
            }
        }
    }
    if (Compare-Object $columns.cpu $columns.gpu) {
        throw 'CPU and GPU acquisition peak tables differ at printed precision'
    }
    $pending | Export-Csv -LiteralPath (Join-Path $results.FullName 'native-acquisition.csv')
    $pending
} finally { Pop-Location }
