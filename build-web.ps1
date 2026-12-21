param([switch]$SkipNpm)

$ErrorActionPreference = 'Stop'
$root = $PSScriptRoot
$bindgenVersion = '0.2.130'
$assetName = "wasm-bindgen-$bindgenVersion-x86_64-pc-windows-msvc.tar.gz"
$tools = New-Item -ItemType Directory -Force -Path (Join-Path $root 'target/tools')
$installed = Join-Path $tools.FullName "wasm-bindgen-$bindgenVersion-x86_64-pc-windows-msvc/wasm-bindgen.exe"
if (-not (Test-Path -LiteralPath $installed)) {
    $release = Invoke-RestMethod -Uri "https://api.github.com/repos/wasm-bindgen/wasm-bindgen/releases/tags/$bindgenVersion"
    $asset = $release.assets | Where-Object name -EQ $assetName
    if (-not $asset.digest -or -not $asset.digest.StartsWith('sha256:')) {
        throw 'Missing published wasm-bindgen release checksum'
    }
    $archive = Join-Path $tools.FullName $assetName
    Invoke-WebRequest -Uri $asset.browser_download_url -OutFile $archive
    if ((Get-FileHash -LiteralPath $archive).Hash -ne $asset.digest.Substring(7)) {
        throw 'wasm-bindgen release checksum failed'
    }
    tar -xf $archive -C $tools.FullName
    if ($LASTEXITCODE) { throw 'Could not extract wasm-bindgen' }
}

Push-Location $root
try {
    rustup target add wasm32-unknown-unknown
    if ($LASTEXITCODE) { throw 'Could not install the Rust wasm32 target' }
    cargo build -p pseudorange-wasm --target wasm32-unknown-unknown --release --locked
    if ($LASTEXITCODE) { throw 'Rust WASM build failed' }
    & $installed --target web --out-dir web/pkg target/wasm32-unknown-unknown/release/pseudorange_wasm.wasm
    if ($LASTEXITCODE) { throw 'wasm-bindgen generation failed' }
    $testDir = New-Item -ItemType Directory -Force -Path 'target/wasm-web'
    foreach ($file in (Get-ChildItem -LiteralPath 'web/pkg' -File)) {
        Copy-Item -LiteralPath $file.FullName -Destination $testDir.FullName -Force
    }

    if (-not $SkipNpm) {
        Push-Location web
        try {
            $node = (Get-Command node.exe).Source
            $npmCli = Join-Path (Split-Path $node) 'node_modules/npm/bin/npm-cli.js'
            if (Test-Path -LiteralPath $npmCli) {
                & $node $npmCli ci --no-audit --no-fund
            } else {
                npm.cmd ci --no-audit --no-fund
            }
            if ($LASTEXITCODE) { throw 'npm dependency install failed' }
            & $node node_modules/typescript/bin/tsc --noEmit
            if ($LASTEXITCODE) { throw 'Web type check failed' }
            & $node node_modules/vite/bin/vite.js build
            if ($LASTEXITCODE) { throw 'Vite build failed' }
        } finally { Pop-Location }
    }
} finally { Pop-Location }
