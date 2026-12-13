#requires -Version 5.1
# Run from a Windows x64 MSVC Rust toolchain. Packaging never signs or publishes.
[CmdletBinding()]
param([switch] $Offline)

$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
$previousFlags = $env:CARGO_ENCODED_RUSTFLAGS
Push-Location -LiteralPath $root
try {
    # Release diagnostics should not contain a builder's Windows account name.
    # An environment override supersedes the static CRT flag in .cargo/config.toml.
    $env:CARGO_ENCODED_RUSTFLAGS = @(
        '-Ctarget-feature=+crt-static'
        "--remap-path-prefix=$env:USERPROFILE=/home"
        "--remap-path-prefix=$PWD=/switchboard"
    ) -join [char]31
    $options = @('--locked', '--release', '--target-dir', 'target')
    if ($Offline) { $options += '--offline' }
    cargo build @options
    if ($LASTEXITCODE -ne 0) { throw 'Release build failed.' }
    cargo test @options --all-targets
    if ($LASTEXITCODE -ne 0) { throw 'Release tests failed.' }

    $binary = Join-Path $root 'target\release\switchboard.exe'
    $bytes = [IO.File]::ReadAllBytes($binary)
    $pe = [BitConverter]::ToInt32($bytes, 60)
    if ([BitConverter]::ToUInt16($bytes, $pe + 4) -ne 0x8664 -or
        [BitConverter]::ToUInt16($bytes, $pe + 92) -ne 2) {
        throw 'Expected an x64 Windows GUI executable.'
    }
    foreach ($encoder in @([Text.Encoding]::UTF8, [Text.Encoding]::Unicode)) {
        $contents = $encoder.GetString($bytes)
        if ($contents.IndexOf($env:USERPROFILE, [StringComparison]::OrdinalIgnoreCase) -ge 0) {
            throw 'The executable still contains a local profile path.'
        }
    }

    $dist = Join-Path $root 'dist'
    [IO.Directory]::CreateDirectory($dist) | Out-Null
    $app = Join-Path $dist 'switchboard.exe'
    $zip = Join-Path $dist 'switchboard-windows-x64.zip'
    [IO.File]::Copy($binary, $app, $true)
    # Use an allowlist so old build products or local profiles never enter the ZIP.
    $files = @($app, "$root\docs\getting-started.md", "$root\LICENSE", "$root\THIRD_PARTY_NOTICES.md")
    Compress-Archive -LiteralPath $files -DestinationPath $zip -Force
    $hashes = foreach ($file in @($app, $zip)) {
        $digest = (Get-FileHash -LiteralPath $file -Algorithm SHA256).Hash.ToLowerInvariant()
        "$digest  $([IO.Path]::GetFileName($file))"
    }
    $hashes | Set-Content -LiteralPath "$dist\SHA256SUMS.txt" -Encoding ASCII
    $hashes
} finally {
    $env:CARGO_ENCODED_RUSTFLAGS = $previousFlags
    Pop-Location
}
