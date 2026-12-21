$ErrorActionPreference = 'Stop'
$project = (Resolve-Path -LiteralPath (Join-Path $PSScriptRoot '..')).Path
$results = New-Item -ItemType Directory -Force -Path (Join-Path $PSScriptRoot 'results')
$fixture = & (Join-Path $PSScriptRoot 'fetch-recording.ps1')
$ephemeris = & (Join-Path $PSScriptRoot 'fetch-ephemeris.ps1')
$inputPath = $fixture | Where-Object { $_.EndsWith('.sigmf-data') }
Push-Location $project
try {
    $data = cargo run --locked --release -p pseudorange -- solve $inputPath --format iq-i16 --sample-rate 4000000 --doppler-step 250 --nav $ephemeris
    if ($LASTEXITCODE) { throw 'Receiver failed to solve the recording' }
} finally {
    Pop-Location
}
$data
$coordinates = ($data | Where-Object { $_ -like 'ECEF (m): *' }) -replace '^ECEF \(m\): ',''
if (-not $coordinates) { throw 'Receiver output lacks an ECEF fix' }
$estimate = $coordinates.Split(',') | ForEach-Object { [double]$_.Trim() }

# Daniel Estévez's integer-metre ECEF reference for this antenna.
# https://destevez.net/2022/03/timing-sdr-recordings-with-gps/
$truth = @(4840402, -312932, 4128949)
$sum = 0.0
for ($axis = 0; $axis -lt 3; $axis++) {
    $sum += [Math]::Pow($estimate[$axis] - $truth[$axis], 2)
}
$row = [ordered]@{
    dataset = 'Zenodo 6394603'
    x_m = $estimate[0]
    y_m = $estimate[1]
    z_m = $estimate[2]
    truth_x_m = $truth[0]
    truth_y_m = $truth[1]
    truth_z_m = $truth[2]
    error_3d_m = [Math]::Round([Math]::Sqrt($sum), 3)
}
[PSCustomObject]$row | Export-Csv -LiteralPath (Join-Path $results.FullName 'real-fix.csv') -NoTypeInformation
[PSCustomObject]$row
