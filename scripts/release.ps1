param([Parameter(Mandatory)][string]$Tag, [string]$OutputRoot = 'artifacts')
$ErrorActionPreference = 'Stop'
Set-Location (Split-Path $PSScriptRoot)
$version = (Get-Content package.json -Raw | ConvertFrom-Json).version
if ($Tag -cne "v$version") { throw 'Tag and application version differ.' }
$notes = [IO.File]::ReadAllText((Join-Path $PWD "docs/releases/$Tag.md"))
$repo = $env:PUMICE_UPDATER_REPOSITORY
$publicKey = ([string]$env:TAURI_SIGNING_PUBLIC_KEY).Trim()
$signed = $repo -and $publicKey -and $env:TAURI_SIGNING_PRIVATE_KEY
if ($signed) {
    if ($repo -notmatch '^[a-z0-9_.-]+/[a-z0-9_.-]+$' -or $repo -ne $env:GITHUB_REPOSITORY) {
        throw 'PUMICE_UPDATER_REPOSITORY must match GITHUB_REPOSITORY.'
    }
    # GitHub ignores case in names. Use its own spelling in the update feed.
    $repo = $env:GITHUB_REPOSITORY
    $config = @{
        bundle = @{ createUpdaterArtifacts = $true }
        plugins = @{ updater = @{
            endpoints = @("https://github.com/$repo/releases/latest/download/latest.json")
            pubkey = $publicKey
            requireSignedVersion = $true
            windows = @{ installMode = 'passive' }
        } }
    }
    $json = $config | ConvertTo-Json -Depth 6
    [IO.File]::WriteAllText((Join-Path $PWD 'src-tauri/updater.generated.json'), $json, [Text.UTF8Encoding]::new($false))
    .\build.cmd installer signed
} else {
    Write-Host 'Signing is not configured. Building without an update feed.'
    .\build.cmd installer
}
if ($LASTEXITCODE) { throw 'Installer build failed.' }
$env:TAURI_SIGNING_PRIVATE_KEY = $null
$env:TAURI_SIGNING_PRIVATE_KEY_PASSWORD = $null
$out = Join-Path $OutputRoot $Tag
if (Test-Path "$out/latest.json") { throw 'Use a fresh output directory to avoid mixing signed releases.' }
.\scripts\package.ps1 -Tag $Tag -OutputRoot $OutputRoot
if (!$signed) { return }

$asset = "Pumice-$Tag-windows-x64-setup.exe"
$sigFile = "src-tauri/target/release/bundle/nsis/Pumice_${version}_x64-setup.exe.sig"
$signature = (Get-Content -LiteralPath $sigFile -Raw -Encoding ASCII).Trim()
$decoded = [Text.Encoding]::UTF8.GetString([Convert]::FromBase64String($signature))
$comment = ($decoded -split "\r?\n")[2]
if (($comment -split "\t") -cnotcontains "version:$version") { throw 'Missing or incorrect signed version.' }
$manifest = @{
    version = $version
    notes = $notes
    pub_date = [DateTime]::UtcNow.ToString('yyyy-MM-ddTHH:mm:ssZ')
    platforms = @{ 'windows-x86_64' = @{
        url = "https://github.com/$repo/releases/download/$Tag/$asset"
        signature = $signature
    } }
}
$manifestJson = $manifest | ConvertTo-Json -Depth 5
$feed = $manifestJson | ConvertFrom-Json
if ($feed.notes -isnot [string] -or $feed.notes -cne $notes -or $feed.platforms.'windows-x86_64'.signature -cne $signature) {
    throw 'Invalid serialized update manifest.'
}
Copy-Item -LiteralPath $sigFile -Destination "$out/$asset.sig"
[IO.File]::WriteAllText((Join-Path (Resolve-Path $out) 'latest.json'), $manifestJson, [Text.UTF8Encoding]::new($false))
foreach ($file in @("$asset.sig", 'latest.json')) {
    $hash = (Get-FileHash "$out/$file" -Algorithm SHA256).Hash.ToLowerInvariant()
    Add-Content -Path "$out/SHA256SUMS.txt" -Value "$hash  $file" -Encoding Ascii
}
