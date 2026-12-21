param(
    [string]$Destination = (Join-Path $PSScriptRoot '../target/datasets/gps-l1-2022-03-27')
)

$ErrorActionPreference = 'Stop'
$folder = New-Item -ItemType Directory -Path $Destination -Force
$name = 'BRDC00IGS_R_20220860000_01D_MN.rnx'
$archive = Join-Path $folder.FullName ($name + '.gz')
$url = "https://igs.bkg.bund.de/root_ftp/IGS/BRDC/2022/086/$name.gz"
$checksum = '07BDCAC5D07905B04A7B07E1BA11F0C75BC5E1F039C6787213A7B64856467F66'
if (-not (Test-Path -LiteralPath $archive) -or (Get-FileHash -LiteralPath $archive).Hash -ne $checksum) {
    $partial = $archive + '.part'
    curl.exe --fail --location --silent --show-error --retry 2 --output $partial $url
    if ($LASTEXITCODE) { throw 'RINEX download failed' }
    if ((Get-FileHash -LiteralPath $partial).Hash -ne $checksum) {
        throw 'RINEX download differs from the archived file verified for this experiment'
    }
    Move-Item -Force -LiteralPath $partial -Destination $archive
}
$output = Join-Path $folder.FullName $name
$inputStream = [IO.File]::OpenRead($archive)
try {
    $gzipStream = [IO.Compression.GZipStream]::new($inputStream, [IO.Compression.CompressionMode]::Decompress)
    try {
        $outputStream = [IO.File]::Create($output)
        try { $gzipStream.CopyTo($outputStream) } finally { $outputStream.Dispose() }
    } finally { $gzipStream.Dispose() }
} finally { $inputStream.Dispose() }
Write-Output $output
