$ErrorActionPreference = 'Stop'
$root = (Resolve-Path -LiteralPath (Join-Path $PSScriptRoot '..')).Path
Push-Location $root
try {
    New-Item -ItemType Directory -Force -Path 'docs/media','dist' | Out-Null
    $inputFile = 'target/showcase/pipeline.webm'
    $timing = Get-Content -LiteralPath 'target/showcase/timing.json' -Raw | ConvertFrom-Json
    $hero = 'docs/media/receiver.gif'
    ffmpeg.exe -hide_banner -loglevel error -y -i $inputFile -filter_complex "[0:v]fps=12,scale=900:-1:flags=lanczos,split[a][b];[a]palettegen=max_colors=112[p];[b][p]paletteuse=dither=bayer:bayer_scale=4" -loop 0 $hero
    if ($LASTEXITCODE) { throw 'Could not encode hero GIF' }
    if ((Get-Item -LiteralPath $hero).Length -gt 8000000) { throw 'Hero GIF exceeds 8 MB' }
    ffmpeg.exe -hide_banner -loglevel error -y -i $inputFile -c:v libx264 -pix_fmt yuv420p -crf 20 -movflags +faststart 'dist/pseudorange-demo.mp4'
    if ($LASTEXITCODE) { throw 'Could not encode release MP4' }
    $stages = @(
        @{name='acquisition'; begin=$timing.acquisition; end=$timing.tracking}
        @{name='tracking'; begin=$timing.tracking; end=$timing.navigation}
        @{name='navigation'; begin=$timing.navigation; end=$timing.position}
        @{name='position'; begin=$timing.position; end=$timing.end}
    )
    foreach ($stage in $stages) {
        $begin = $stage.begin.ToString([Globalization.CultureInfo]::InvariantCulture)
        $duration = ($stage.end - $stage.begin).ToString([Globalization.CultureInfo]::InvariantCulture)
        $file = "docs/media/$($stage.name).gif"
        ffmpeg.exe -hide_banner -loglevel error -y -ss $begin -t $duration -i $inputFile -filter_complex "[0:v]fps=9,scale=680:-1:flags=lanczos,split[a][b];[a]palettegen=max_colors=88[p];[b][p]paletteuse=dither=bayer:bayer_scale=4" -loop 0 $file
        if ($LASTEXITCODE) { throw "Could not encode $($stage.name) GIF" }
    }
    Get-ChildItem -LiteralPath 'docs/media','dist' -File | Select-Object Name,Length
} finally { Pop-Location }
