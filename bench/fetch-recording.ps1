param(
    [string]$Destination = (Join-Path $PSScriptRoot '../target/datasets/gps-l1-2022-03-27')
)

$ErrorActionPreference = 'Stop'
$folder = New-Item -ItemType Directory -Path $Destination -Force
$record = 'https://zenodo.org/api/records/6394603/files'
$files = [ordered]@{
    'GPS-L1-2022-03-27.sigmf-meta' = 'eef9d947a23a80442a2619eb8c484100'
    'GPS-L1-2022-03-27.sigmf-data' = '6b7f4676dacc0a39752dd6b4be9779d0'
}
foreach ($entry in $files.GetEnumerator()) {
    $path = Join-Path $folder.FullName $entry.Key
    if ((Test-Path -LiteralPath $path) -and (Get-FileHash -LiteralPath $path -Algorithm MD5).Hash -eq $entry.Value) {
        Write-Output $path
        continue
    }

    $partial = $path + '.part'
    curl.exe --fail --location --silent --show-error --retry 2 --output $partial "$record/$($entry.Key)/content"
    if ($LASTEXITCODE) {
        throw "Download failed for $($entry.Key)"
    }
    if ((Get-FileHash -LiteralPath $partial -Algorithm MD5).Hash -ne $entry.Value) {
        throw "Checksum failed for $($entry.Key)"
    }
    Move-Item -LiteralPath $partial -Destination $path -Force
    Write-Output $path
}
