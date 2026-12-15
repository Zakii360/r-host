$ErrorActionPreference = "Stop"

$repository = "Zakii360/r-host"
$assetName = "r-host-Windows-X64.zip"
$releaseUrl = "https://api.github.com/repos/$repository/releases/latest"
$release = Invoke-RestMethod -Uri $releaseUrl -Headers @{ "User-Agent" = "r-host-installer" }
$asset = $release.assets | Where-Object { $_.name -eq $assetName } | Select-Object -First 1

if ($null -eq $asset) {
    throw "The latest release does not contain $assetName. Check https://github.com/$repository/releases."
}

$tempDirectory = Join-Path ([System.IO.Path]::GetTempPath()) ("r-host-" + [guid]::NewGuid().ToString("N"))
$installDirectory = Join-Path $HOME ".local\bin"

try {
    New-Item -ItemType Directory -Force -Path $tempDirectory, $installDirectory | Out-Null
    $archivePath = Join-Path $tempDirectory $assetName
    Invoke-WebRequest -Uri $asset.browser_download_url -OutFile $archivePath
    Expand-Archive -Path $archivePath -DestinationPath $tempDirectory -Force
    Copy-Item (Join-Path $tempDirectory "r-host.exe") (Join-Path $installDirectory "r-host.exe") -Force

    $userPath = [Environment]::GetEnvironmentVariable("Path", "User")
    $pathEntries = @($userPath -split ";" | Where-Object { $_ })
    if ($pathEntries -notcontains $installDirectory) {
        $newUserPath = if ([string]::IsNullOrWhiteSpace($userPath)) {
            $installDirectory
        } else {
            "$userPath;$installDirectory"
        }
        [Environment]::SetEnvironmentVariable("Path", $newUserPath, "User")
    }

    Write-Host "Installed r-host to $installDirectory"
    Write-Host "Open a new PowerShell window, then run: r-host"
}
finally {
    Remove-Item $tempDirectory -Recurse -Force -ErrorAction SilentlyContinue
}
