param(
    [string]$Tag = 'v0.2.0',
    [switch]$PushOnly,
    [switch]$Public,
    [switch]$PrepareOnly
)

$ErrorActionPreference = 'Stop'
$root = $PSScriptRoot
function Assert-Native([string]$Step) {
    if ($LASTEXITCODE) { throw "$Step failed with exit status $LASTEXITCODE" }
}

function New-ReleaseArchives {
    $distribution = New-Item -ItemType Directory -Path 'dist' -Force
    $staging = New-Item -ItemType Directory -Path ('target/package-' + [Guid]::NewGuid()) -Force
    $notice = New-Item -ItemType Directory -Path (Join-Path $staging.FullName 'notices') -Force
    cargo build --locked --release -p pseudorange --features native-gpu
    Assert-Native 'Native receiver build'
    cargo build --locked --release -p pseudorange-sim
    Assert-Native 'Simulator build'
    $metadata = cargo metadata --locked --all-features --filter-platform x86_64-pc-windows-msvc --format-version 1 | ConvertFrom-Json
    Assert-Native 'Rust license inventory'
    $dependencies = $metadata.packages | Where-Object source | Sort-Object name,version
    foreach ($package in $dependencies) {
        $packageDir = Split-Path -Parent $package.manifest_path
        $files = Get-ChildItem -LiteralPath $packageDir -File | Where-Object { $_.Name -match '^(licen[cs]e|copying|notice|unlicense|copyright)' }
        if ($files) {
            $folder = New-Item -ItemType Directory -Path (Join-Path $notice.FullName "$($package.name)-$($package.version)") -Force
            foreach ($file in $files) { Copy-Item -LiteralPath $file.FullName -Destination $folder.FullName }
        }
    }
    $dependencies | Select-Object name,version,license,repository | Export-Csv -LiteralPath (Join-Path $notice.FullName 'rust-registry.csv')
    $docs = @((Join-Path $root 'LICENSE'), (Join-Path $root 'THIRD_PARTY.md'), (Join-Path $root 'docs/technical-report.md'), (Join-Path $root 'docs/sparse-timing.md'))

    $cliInputs = @((Join-Path $root 'target/release/pseudorange.exe'), (Join-Path $root 'target/release/pseudorange-sim.exe'), $notice.FullName) + $docs
    Compress-Archive -LiteralPath $cliInputs -DestinationPath (Join-Path $distribution.FullName 'pseudorange-windows-x64.zip') -Force

    & (Join-Path $root 'build-web.ps1') | Out-Host
    $webLicense = Join-Path $staging.FullName 'Vite-LICENSE.md'
    Copy-Item -LiteralPath 'web/node_modules/vite/LICENSE.md' -Destination $webLicense
    Compress-Archive -LiteralPath (@((Join-Path $root 'web/dist'), $notice.FullName, $webLicense) + $docs) -DestinationPath (Join-Path $distribution.FullName 'pseudorange-web.zip') -Force

    $data = & (Join-Path $root 'bench/fetch-recording.ps1')
    $ephemeris = & (Join-Path $root 'bench/fetch-ephemeris.ps1')
    Compress-Archive -LiteralPath (@($data) + @($ephemeris, (Join-Path $root 'THIRD_PARTY.md'))) -DestinationPath (Join-Path $distribution.FullName 'sample-gps-l1-2022-03-27.zip') -CompressionLevel Fastest -Force

    $demo = Join-Path $distribution.FullName 'pseudorange-demo.mp4'
    if (-not (Test-Path -LiteralPath $demo)) { throw 'Capture and encode the documented browser demo before packaging the release' }
    $assetNames = @('pseudorange-windows-x64.zip', 'pseudorange-web.zip', 'sample-gps-l1-2022-03-27.zip', 'pseudorange-demo.mp4')
    $files = $assetNames | ForEach-Object { Join-Path $distribution.FullName $_ }
    $hashPath = Join-Path $distribution.FullName 'SHA256SUMS.txt'
    $files | ForEach-Object {
        $checksum = Get-FileHash -LiteralPath $_
        "$($checksum.Hash.ToLowerInvariant())  $(Split-Path -Leaf $_)"
    } | Set-Content -LiteralPath $hashPath -Encoding ascii
    return @($files) + @($hashPath)
}

Push-Location $root
try {
    if ($PrepareOnly) {
        New-ReleaseArchives | Write-Output
        return
    }
    gh auth status
    Assert-Native 'GitHub authentication'
    $owner = (gh api user --jq '.login').Trim()
    Assert-Native 'GitHub owner lookup'
    $repo = "$owner/pseudorange"
    if ('origin' -notin (git remote)) {
        gh repo create $repo --private --source . --remote origin --push --description 'File-based GPS L1 C/A receiver in Rust with WASM and GPU acquisition'
        Assert-Native 'Private repository creation'
    }
    $visibility = gh repo view $repo --json visibility --jq '.visibility'
    Assert-Native 'Repository visibility check'
    # Publication never changes visibility. A public destination must be explicit.
    $expected = if ($Public) { 'PUBLIC' } else { 'PRIVATE' }
    if ($visibility -ne $expected) { throw "Expected a $expected repository, got $visibility" }
    $origin = (git remote get-url origin).Trim()
    Assert-Native 'Git remote lookup'
    if ($origin -notin @("https://github.com/$repo", "https://github.com/$repo.git", "git@github.com:${repo}.git")) {
        throw 'Unexpected origin repository'
    }
    git push -u origin main
    Assert-Native 'Source push'
    gh repo edit $repo --add-topic gps,gnss,software-defined-radio,rust,wasm,webgpu
    Assert-Native 'Repository topics'
    if ($PushOnly) { return }

    $assets = @(New-ReleaseArchives | Where-Object { $_ -is [string] -and (Test-Path -LiteralPath $_ -PathType Leaf) })
    if ($assets.Count -ne 5) { throw 'Release packaging produced an incomplete asset set' }
    $release = gh release view $Tag --repo $repo --json isDraft,assets 2>$null
    if ($LASTEXITCODE) {
        gh release create $Tag --repo $repo --target main --draft --title "Pseudorange $Tag" --notes "Sparse GPS replay in Rust and WASM, trajectory export, and faster continuous tracking. Includes Windows executables, the web app, sample IQ with ephemerides and the continuous receiver demo. See docs/sparse-timing.md for the paired timing study and limitations."
        Assert-Native 'Draft release creation'
        $release = gh release view $Tag --repo $repo --json isDraft,assets
        Assert-Native 'Draft release lookup'
    }
    $current = $release | ConvertFrom-Json
    $names = @($current.assets.name)
    foreach ($asset in $assets) {
        if ((Split-Path -Leaf $asset) -notin $names) {
            gh release upload $Tag $asset --repo $repo
            Assert-Native "Asset upload $(Split-Path -Leaf $asset)"
        }
    }
    if ($current.isDraft) {
        gh release edit $Tag --repo $repo --draft=false
        Assert-Native 'Release publication'
    }
    gh release view $Tag --repo $repo --json url,isDraft,assets --jq '{url,isDraft,assets:[.assets[].name]}'
    Assert-Native 'Release verification'
} finally { Pop-Location }
