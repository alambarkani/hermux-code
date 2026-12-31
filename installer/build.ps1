<#
Builds everything that belongs to a release into target/release-files:
the installer, the compressed program for updates and latest.json, which announces the version.
Installed copies only accept the update after latest.json was signed, see installer/signer.
Needs the WiX Toolset: dotnet tool install --global wix --version 5.0.2
#>
$ErrorActionPreference = 'Stop'

function Assert-Success([string]$step) {
    if ($LASTEXITCODE -ne 0) { throw "$step failed." }
}

function Compress-Program([string]$source, [string]$target) {
    $reader = [IO.File]::OpenRead($source)
    $writer = [IO.File]::Create($target)
    $gzip = New-Object IO.Compression.GZipStream $writer, ([IO.Compression.CompressionLevel]::Optimal)
    try { $reader.CopyTo($gzip) } finally { $gzip.Dispose(); $writer.Dispose(); $reader.Dispose() }
}

$root = Split-Path $PSScriptRoot
Push-Location $root
try {
    $metadata = cargo metadata --no-deps --format-version 1 | ConvertFrom-Json
    Assert-Success 'Reading Cargo.toml'
    $version = ($metadata.packages | Where-Object name -eq 'hermux-code').version
    cargo build --release --locked
    Assert-Success 'The build'

    $program = Join-Path $metadata.target_directory 'release\hermux-code.exe'
    $output = Join-Path $metadata.target_directory 'release-files'
    if (Test-Path $output) { Remove-Item $output -Recurse -Force }
    New-Item $output -ItemType Directory | Out-Null

    $package = "hermux-code-$version-x64.exe.gz"
    $packagePath = Join-Path $output $package
    Compress-Program $program $packagePath
    $manifest = [ordered]@{
        version = $version
        package = $package
        size    = (Get-Item $packagePath).Length
        sha256  = (Get-FileHash $packagePath -Algorithm SHA256).Hash.ToLower()
    }
    # Without a byte order mark, which JSON parsers reject.
    [IO.File]::WriteAllText((Join-Path $output 'latest.json'), ($manifest | ConvertTo-Json))

    wix build installer/HermuxCode.wxs -arch x64 -pdbtype none `
        -d "Version=$version" -d "Program=$program" -d "Assets=$root\assets\branding" -d "Root=$root" `
        -out (Join-Path $output "HermuxCode-$version-x64.msi")
    Assert-Success 'Building the installer'
    Get-ChildItem $output | Select-Object Name, Length
}
finally {
    Pop-Location
}
