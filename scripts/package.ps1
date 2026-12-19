param([string]$Tag, [string]$OutputRoot = "artifacts")
$ErrorActionPreference = 'Stop'
Set-Location (Split-Path $PSScriptRoot)
$version = (Get-Content package.json -Raw | ConvertFrom-Json).version
$locked = node -p "require('./package-lock.json').version"
$rootVersion = node -p "require('./package-lock.json').packages[''].version"
$config = Get-Content src-tauri/tauri.conf.json -Raw | ConvertFrom-Json
$cargo = (Select-String -Path src-tauri/Cargo.toml -Pattern '^version = "([^"]+)"').Matches[0].Groups[1].Value
if ($version -notmatch '^\d+\.\d+\.\d+(-[a-z0-9.]+)?$' -or
    $cargo -cne $version -or $locked -cne $version -or $rootVersion -cne $version -or $config.version -cne $version -or
    ($Tag -and $Tag -cne "v$version")) { throw 'Version mismatch.' }

$stage = New-Item -ItemType Directory -Path (Join-Path $env:TEMP ([guid]::NewGuid().ToString()))
$out = New-Item -ItemType Directory -Path "$OutputRoot/v$version" -Force
$stem = "Pumice-v$version-windows-x64"
$zip = Join-Path $out "$stem-portable.zip"
$setup = Join-Path $out "$stem-setup.exe"
$release = 'src-tauri/target/release'
Copy-Item "$release/pumice.exe", 'LICENSE', 'THIRD_PARTY_NOTICES.md', 'src-tauri/THIRD_PARTY_LICENSES.txt', 'docs/installation.md' -Destination $stage
Set-Content (Join-Path $stage 'portable.txt') 'Keep this file beside pumice.exe to store data here.' -Encoding Ascii
Copy-Item "$release/bundle/nsis/Pumice_${version}_x64-setup.exe" $setup
Compress-Archive -Path "$stage/*" -DestinationPath $zip -Force
$check = Join-Path $stage 'verify'
Expand-Archive $zip $check
$expected = @(Get-ChildItem $stage -File)
if (@(Get-ChildItem $check -Recurse -File).Count -ne $expected.Count) { throw 'Unexpected archive contents.' }
foreach ($file in $expected) {
    if ((Get-FileHash $file.FullName).Hash -ne (Get-FileHash (Join-Path $check $file.Name)).Hash) { throw 'Archive verification failed.' }
}
@($zip,$setup) | ForEach-Object {
    (Get-FileHash $_ -Algorithm SHA256).Hash.ToLowerInvariant() + '  ' + (Split-Path $_ -Leaf)
} | Set-Content (Join-Path $out 'SHA256SUMS.txt') -Encoding Ascii
Get-Content (Join-Path $out 'SHA256SUMS.txt')
