# Install Tersh on Windows with one command (PowerShell):
#   irm https://raw.githubusercontent.com/yo-le-zz/Tersh/main/scripts/install.ps1 | iex
# A specific version:  $env:TERSH_VERSION = "v1.0.2"; irm <url> | iex
# The download is verified against the SHA256SUMS published with the release.
$ErrorActionPreference = "Stop"
$Repo = "yo-le-zz/Tersh"

$arch = switch ($env:PROCESSOR_ARCHITECTURE) {
    "AMD64" { "amd64" }
    "ARM64" { "arm64" }
    default { throw "Unsupported architecture $($env:PROCESSOR_ARCHITECTURE)" }
}

$version = $env:TERSH_VERSION
if (-not $version) {
    $version = (Invoke-RestMethod "https://api.github.com/repos/$Repo/releases/latest").tag_name
}
if (-not $version.StartsWith("v")) { $version = "v$version" }

$name = "tersh-$version-windows-$arch"
$base = "https://github.com/$Repo/releases/download/$version"
$tmp = Join-Path ([System.IO.Path]::GetTempPath()) ("tersh-" + [guid]::NewGuid())
New-Item -ItemType Directory -Path $tmp | Out-Null
try {
    Write-Host "Downloading Tersh $version for Windows $arch..."
    Invoke-WebRequest "$base/$name.zip" -OutFile "$tmp\$name.zip"
    Invoke-WebRequest "$base/SHA256SUMS" -OutFile "$tmp\SHA256SUMS"

    $line = Get-Content "$tmp\SHA256SUMS" | Where-Object { $_ -match "\s\*?$([regex]::Escape("$name.zip"))$" } | Select-Object -First 1
    if (-not $line) { throw "$name.zip is not listed in SHA256SUMS" }
    $want = ($line -split "\s+")[0].ToLower()
    $got = (Get-FileHash "$tmp\$name.zip" -Algorithm SHA256).Hash.ToLower()
    if ($got -ne $want) { throw "Checksum mismatch: the download is corrupted or has been tampered with" }
    Write-Host "Checksum verified."

    if ((Get-Command gh -ErrorAction SilentlyContinue) -and $(gh auth status *> $null; $LASTEXITCODE -eq 0)) {
        gh attestation verify "$tmp\$name.zip" --repo $Repo *> $null
        if ($LASTEXITCODE -eq 0) { Write-Host "Signature verified." }
        elseif ($env:TERSH_SKIP_ATTESTATION -ne "1") { throw "The signed provenance cannot be verified (set TERSH_SKIP_ATTESTATION=1 for releases older than 1.0.2)" }
    } else {
        Write-Host "Note: install the GitHub CLI and sign in to also verify the release signature."
    }

    $dest = Join-Path $env:LOCALAPPDATA "Programs\Tersh"
    New-Item -ItemType Directory -Force -Path $dest | Out-Null
    Expand-Archive "$tmp\$name.zip" -DestinationPath "$tmp\x" -Force
    $exe = Get-ChildItem "$tmp\x" -Recurse -Filter "tersh.exe" | Select-Object -First 1
    if (-not $exe) { throw "The archive does not contain tersh.exe" }
    Copy-Item $exe.FullName (Join-Path $dest "tersh.exe") -Force

    $userPath = [Environment]::GetEnvironmentVariable("Path", "User")
    if (($userPath -split ";") -notcontains $dest) {
        [Environment]::SetEnvironmentVariable("Path", "$userPath;$dest", "User")
        Write-Host "Added $dest to your PATH: open a new terminal to use 'tersh'."
    }
    Write-Host "Installed $dest\tersh.exe"
} finally {
    Remove-Item -Recurse -Force $tmp -ErrorAction SilentlyContinue
}
