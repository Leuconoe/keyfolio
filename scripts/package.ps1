#Requires -Version 7.0
$ErrorActionPreference = "Stop"
Push-Location (Split-Path -Parent $PSScriptRoot)
try {
    $metadata = cargo metadata --no-deps --format-version 1 --locked | ConvertFrom-Json
    if ($LASTEXITCODE -ne 0) { throw "Cargo metadata failed" }
    $version = $metadata.packages[0].version
    $platform = 'x86_64-pc-windows-msvc'
    if (-not (rustc -vV | Select-String "^host: $platform$")) { throw "Expected $platform" }
    cargo build --release --locked
    if ($LASTEXITCODE -ne 0) { throw "Release build failed" }
    $name = "Keyfolio-v$version-windows-x64"
    $dest = New-Item -ItemType Directory -Force -Path "target/dist"
    $dir = New-Item -ItemType Directory -Force -Path "target/package/$name"
    $zip = Join-Path $dest.FullName "$name.zip"
    Copy-Item -LiteralPath 'target/release/keyfolio.exe','assets/Pretendard-LICENSE.txt','scripts/README.txt' -Destination $dir.FullName -Force
    $allowed = @('keyfolio.exe','README.txt','Pretendard-LICENSE.txt')
    $files = Get-ChildItem -LiteralPath $dir.FullName -File -Force -Recurse | ForEach-Object { [IO.Path]::GetRelativePath($dir.FullName,$_.FullName).Replace('\','/') }
    if (Compare-Object $allowed $files) {throw "Unexpected package files"}
    Compress-Archive -LiteralPath $dir.FullName -DestinationPath $zip -Force
    $archive = [IO.Compression.ZipFile]::OpenRead($zip)
    try {
        foreach ($filename in $allowed) {
            $stream=$archive.GetEntry("$name/$filename").Open()
            try {
                if ((Get-FileHash -InputStream $stream).Hash -ne (Get-FileHash -LiteralPath "$dir/$filename").Hash) {throw "Archive verification failed"}
            } finally { $stream.Dispose() }
        }
    } finally { $archive.Dispose() }
    Get-FileHash -LiteralPath $zip | Format-List
} finally {
    Pop-Location
}
