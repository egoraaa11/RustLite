# SPDX-License-Identifier: MPL-2.0
# Offline tests: intercept all HTTP calls; do not download or execute any programs.
param([Parameter(Mandatory=$true)][string]$Updater)
$ErrorActionPreference = 'Stop'
$script:Payload = [byte[]](1..255) * 8
$script:Tag = 'v0.3.1'
$script:Digest = $null
$script:Downloads = 0
$script:Missing = $false
$originalLocal = $env:LOCALAPPDATA
$originalVersion = $env:RUSTLITE_CURRENT_VERSION
$originalForce = $env:RUSTLITE_FORCE_CHECK
$testRoot = Join-Path ([IO.Path]::GetTempPath()) ('rustlite-update-test-' + [guid]::NewGuid().ToString())
function Assert-True([bool]$condition, [string]$message) {
    if (-not $condition) { throw $message }
}
function Invoke-RestMethod {
    param($Uri, $Headers, $TimeoutSec)
    Assert-True ($Uri -ceq 'https://api.github.com/repos/egoraaa11/RustLite/releases/latest') 'Unexpected metadata URL'
    @{
        draft = $false
        prerelease = $false
        tag_name = $script:Tag
        assets = @(@{
            name = 'RustLite_Install.exe'
            browser_download_url = "https://github.com/egoraaa11/RustLite/releases/download/$script:Tag/RustLite_Install.exe"
            state = 'uploaded'
            size = $script:Payload.Length
            digest = $script:Digest
        })
    }
}
function Invoke-WebRequest {
    param([switch]$UseBasicParsing, $Uri, $Headers, $OutFile, $TimeoutSec, $MaximumRedirection)
    Assert-True ($Uri -ceq "https://github.com/egoraaa11/RustLite/releases/download/$script:Tag/RustLite_Install.exe") 'Unexpected asset URL'
    $script:Downloads++
    [IO.File]::WriteAllBytes($OutFile, $script:Payload)
}
try {
    New-Item -ItemType Directory -Force -Path $testRoot | Out-Null
    $env:LOCALAPPDATA = $testRoot
    $env:RUSTLITE_CURRENT_VERSION = '0.3.0'
    $env:RUSTLITE_FORCE_CHECK = '1'
    $sha = [Security.Cryptography.SHA256]::Create()
    try { $hash = [BitConverter]::ToString($sha.ComputeHash($script:Payload)).Replace('-','').ToLowerInvariant() } finally { $sha.Dispose() }
    $script:Digest = "sha256:$hash"
    $run = [ScriptBlock]::Create([IO.File]::ReadAllText((Resolve-Path $Updater)))
    $directory = Join-Path $testRoot 'RustLite\Updates'
    $dest = Join-Path $directory 'RustLite-0.3.1-Install.exe'

    # A same-version release must not download.
    $script:Tag = 'v0.3.0'
    & $run
    Assert-True ($script:Downloads -eq 0) 'Current version downloaded'

    # Missing digest must fail closed.
    $script:Tag = 'v0.3.1'
    $script:Digest = $null
    & $run
    Assert-True ($script:Downloads -eq 0) 'Downloaded an asset without digest'

    # Invalid digest downloads into a temporary file only and then removes it.
    $script:Digest = 'sha256:' + ('0' * 64)
    & $run
    Assert-True ($script:Downloads -eq 1) 'Expected test download'
    Assert-True (-not (Test-Path -LiteralPath $dest)) 'Corrupt installer accepted'
    Assert-True (-not (Test-Path -LiteralPath "$dest.part")) 'Partial download not cleaned up'

    # Valid digest stages the file without execution.
    $script:Digest = "sha256:$hash"
    & $run
    Assert-True ($script:Downloads -eq 2) 'Expected verified download'
    Assert-True (Test-Path -LiteralPath $dest) 'Verified update missing'
    Assert-True ((Get-FileHash -LiteralPath $dest -Algorithm SHA256).Hash -ieq $hash) 'Verified payload differs'
    & $run
    Assert-True ($script:Downloads -eq 2) 'Existing verified installer was downloaded twice'

    # A normal startup within six hours must not contact the asset again.
    Remove-Item -LiteralPath $dest -Force
    $env:RUSTLITE_FORCE_CHECK = '0'
    & $run
    Assert-True ($script:Downloads -eq 2) 'Startup rate limit ignored'
    Write-Output 'All offline update tests passed.'
} finally {
    $env:LOCALAPPDATA = $originalLocal
    $env:RUSTLITE_CURRENT_VERSION = $originalVersion
    $env:RUSTLITE_FORCE_CHECK = $originalForce
    Remove-Item -LiteralPath $testRoot -Recurse -Force -ErrorAction SilentlyContinue
}
