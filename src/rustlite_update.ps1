# SPDX-License-Identifier: MPL-2.0
# Downloads stable RustLite releases only. Never executes downloaded files.
$ErrorActionPreference = 'Stop'
$ProgressPreference = 'SilentlyContinue'
[Net.ServicePointManager]::SecurityProtocol = [Net.SecurityProtocolType]::Tls12
$root = Join-Path $env:LOCALAPPDATA 'RustLite\Updates'
New-Item -ItemType Directory -Force -Path $root | Out-Null
$lock = $null
$partial = $null
function Set-Status([string]$message) {
    $tmp = Join-Path $root 'status.tmp'
    [IO.File]::WriteAllText($tmp, $message, (New-Object Text.UTF8Encoding($false)))
    Move-Item -LiteralPath $tmp -Destination (Join-Path $root 'status.txt') -Force
}
try {
    try {
        $lock = [IO.File]::Open((Join-Path $root 'check.lock'), 'OpenOrCreate', 'ReadWrite', 'None')
    } catch [IO.IOException] { return }
    $stamp = Join-Path $root 'last-check.txt'
    if ($env:RUSTLITE_FORCE_CHECK -ne '1' -and (Test-Path -LiteralPath $stamp)) {
        if (([DateTime]::UtcNow - (Get-Item -LiteralPath $stamp).LastWriteTimeUtc).TotalHours -lt 6) { return }
    }
    [IO.File]::WriteAllText($stamp, [DateTime]::UtcNow.ToString('o'))
    Set-Status 'Проверяем обновления…'
    $repo = 'egoraaa11/RustLite'
    $headers = @{ 'User-Agent' = 'RustLite-Updater'; 'Accept' = 'application/vnd.github+json' }
    try {
        $release = Invoke-RestMethod -Uri "https://api.github.com/repos/$repo/releases/latest" -Headers $headers -TimeoutSec 30
    } catch {
        if ($_.Exception.Response -and [int]$_.Exception.Response.StatusCode -eq 404) {
            Set-Status 'Стабильные обновления пока не опубликованы.'
            return
        }
        throw
    }
    if ($release.draft -or $release.prerelease -or $release.tag_name -cnotmatch '^v(0|[1-9][0-9]{0,3})\.(0|[1-9][0-9]{0,3})\.(0|[1-9][0-9]{0,3})$') {
        throw 'Unsupported release tag'
    }
    $tag = [string]$release.tag_name
    $version = [version]$tag.Substring(1)
    if ($version -le [version]$env:RUSTLITE_CURRENT_VERSION) {
        Set-Status 'Установлена актуальная версия.'
        return
    }
    $assets = @($release.assets | Where-Object { $_.name -ceq 'RustLite_Install.exe' })
    if ($assets.Count -ne 1) { throw 'Expected exactly one installer asset' }
    $asset = $assets[0]
    $url = "https://github.com/$repo/releases/download/$tag/RustLite_Install.exe"
    if ($asset.browser_download_url -cne $url -or $asset.state -ne 'uploaded') { throw 'Unexpected release asset' }
    if ([long]$asset.size -lt 1024 -or [long]$asset.size -gt 1073741824) { throw 'Unexpected download size' }
    if ([string]$asset.digest -cnotmatch '^sha256:[0-9a-f]{64}$') { throw 'GitHub SHA-256 digest missing' }
    $expected = $asset.digest.Substring(7)
    $dest = Join-Path $root "RustLite-$version-Install.exe"
    $partial = "$dest.part"
    if (Test-Path -LiteralPath $dest) {
        if ((Get-Item -LiteralPath $dest).Length -eq [long]$asset.size -and
            (Get-FileHash -LiteralPath $dest -Algorithm SHA256).Hash -ieq $expected) {
            Set-Status "Версия $version скачана и проверена по SHA-256. Установка вручную."
            return
        }
        Remove-Item -LiteralPath $dest -Force
    }
    Set-Status "Скачиваем RustLite $version…"
    Invoke-WebRequest -UseBasicParsing -Uri $url -Headers @{'User-Agent'='RustLite-Updater'} -OutFile $partial -TimeoutSec 600 -MaximumRedirection 5
    if ((Get-Item -LiteralPath $partial).Length -ne [long]$asset.size) { throw 'Downloaded size mismatch' }
    if ((Get-FileHash -LiteralPath $partial -Algorithm SHA256).Hash -ine $expected) { throw 'SHA-256 mismatch' }
    Move-Item -LiteralPath $partial -Destination $dest -Force
    Set-Status "Версия $version скачана и проверена по SHA-256. Установка вручную."
} catch {
    Set-Status 'Не удалось безопасно скачать обновление. Повторите проверку позже.'
} finally {
    if ($partial -and (Test-Path -LiteralPath $partial)) { Remove-Item -LiteralPath $partial -Force -ErrorAction SilentlyContinue }
    if ($lock) { $lock.Dispose() }
}
