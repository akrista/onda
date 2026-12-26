#!/usr/bin/env bash
# Polyglot installer for onda: Bash (Linux) and PowerShell (Windows).
# Installs the prebuilt GitHub Release GUI binary. Upgrades will be delegated to `onda update` once available.
#
#   Linux:   curl -fsSL https://raw.githubusercontent.com/akrista/onda/main/install.ps1 | bash
#   Windows: irm https://raw.githubusercontent.com/akrista/onda/main/install.ps1 | iex
#
# Flags: --force | -f (reinstall even if onda exists), --version vX.Y.Z (pin a release)
# Env:   ONDA_VERSION, ONDA_INSTALL_DIR (default: ~/.local/bin or %LOCALAPPDATA%\onda)

function REM() { return; }
REM @'
REM '; : << "BASH"
BASH

set -eu

REPO="akrista/onda"
FORCE=false
VERSION="${ONDA_VERSION:-}"
INSTALL_DIR="${ONDA_INSTALL_DIR:-$HOME/.local/bin}"

info() { printf '\033[0;34m[INFO]\033[0m %s\n' "$1"; }
ok()   { printf '\033[0;32m[SUCCESS]\033[0m %s\n' "$1"; }
warn() { printf '\033[0;33m[WARNING]\033[0m %s\n' "$1"; }
die()  { printf '\033[0;31m[ERROR]\033[0m %s\n' "$1" >&2; exit 1; }

while [ $# -gt 0 ]; do
    case "$1" in
        --force|-f) FORCE=true ;;
        --version) VERSION="${2:-}"; shift ;;
        *) die "Unknown flag: $1" ;;
    esac
    shift
done

# Already installed: report it; upgrades will be handled by `onda update` once available.
if [ "$FORCE" = false ] && [ -z "$VERSION" ]; then
    if command -v onda-app >/dev/null 2>&1 || [ -x "$INSTALL_DIR/onda-app" ]; then
        APP="$(command -v onda-app 2>/dev/null || printf '%s' "$INSTALL_DIR/onda-app")"
        if VER="$("$APP" --version 2>/dev/null)" && [ -n "$VER" ]; then
            info "${VER} found; use --force to reinstall."
        else
            info "onda found at $APP; use --force to reinstall."
        fi
        info "Upgrades will be handled by \`onda update\` once available."
        exit 0
    fi
fi

case "$(uname -s)-$(uname -m)" in
    Linux-x86_64) TARGET="linux-x64" ;;
    Linux-aarch64|Linux-arm64) die "aarch64 Linux is not supported by this installer yet. Use: cargo install --git https://github.com/$REPO --locked" ;;
    *) die "Unsupported platform: $(uname -s)-$(uname -m). This installer ships Linux x86_64 and Windows x64 only." ;;
esac

command -v curl >/dev/null 2>&1 || die "curl is required."

if [ -z "$VERSION" ]; then
    # /releases/latest redirects to /releases/tag/<tag>: no API quota, no JSON parsing.
    # It only resolves full releases though — onda is in beta (prereleases only), so it
    # returns /releases itself; fall back to the releases.atom feed for the newest tag.
    VERSION="$(curl -fsSL -o /dev/null -w '%{url_effective}' "https://github.com/$REPO/releases/latest")"
    VERSION="${VERSION##*/}"
    if [ -z "$VERSION" ] || [ "$VERSION" = "latest" ] || [ "$VERSION" = "releases" ]; then
        VERSION="$(curl -fsSL "https://github.com/$REPO/releases.atom" | grep -oE 'releases/tag/v[^<"]+' | head -n1 | sed 's|^releases/tag/||')" || true
    fi
    [ -n "$VERSION" ] || die "Could not resolve the latest release."
fi
case "$VERSION" in v*) ;; *) VERSION="v$VERSION" ;; esac

ARCHIVE="onda-$VERSION-$TARGET.tar.gz"
BASE="https://github.com/$REPO/releases/download/$VERSION"
TMP="$(mktemp -d)"
trap 'rm -rf "$TMP"' EXIT

info "Downloading $ARCHIVE..."
curl -fsSL -o "$TMP/$ARCHIVE" "$BASE/$ARCHIVE" || die "Download failed: $BASE/$ARCHIVE"
curl -fsSL -o "$TMP/SHA256SUMS" "$BASE/SHA256SUMS" || die "Could not download SHA256SUMS."

EXPECTED="$(awk -v f="$ARCHIVE" '$2 == f {print $1}' "$TMP/SHA256SUMS")"
[ -n "$EXPECTED" ] || die "No checksum listed for $ARCHIVE."
ACTUAL="$(sha256sum "$TMP/$ARCHIVE" | awk '{print $1}')"
[ "$EXPECTED" = "$ACTUAL" ] || die "SHA-256 mismatch for $ARCHIVE (expected $EXPECTED, got $ACTUAL)."
ok "Checksum verified."

tar -xzf "$TMP/$ARCHIVE" -C "$TMP"
mkdir -p "$INSTALL_DIR"
# Atomic replace: safe even if onda is running the old binary.
install -m 755 "$TMP/onda-app" "$INSTALL_DIR/onda-app.new"
mv -f "$INSTALL_DIR/onda-app.new" "$INSTALL_DIR/onda-app"
ln -sf onda-app "$INSTALL_DIR/onda"
ok "onda $VERSION installed to $INSTALL_DIR/onda-app (also available as $INSTALL_DIR/onda)"

# Optional logo from the release archive (tolerated absent in older releases).
if [ -f "$TMP/onda.png" ]; then
    install -m 644 "$TMP/onda.png" "$INSTALL_DIR/onda.png"
fi

DESKTOP_DIR="$HOME/.local/share/applications"
mkdir -p "$DESKTOP_DIR"
printf '[Desktop Entry]\nType=Application\nName=onda\nExec=%s/onda-app\nIcon=%s/onda.png\nTerminal=false\nCategories=AudioVideo;Audio;Network;\n' "$INSTALL_DIR" "$INSTALL_DIR" > "$DESKTOP_DIR/onda.desktop"
ok "Desktop entry written to $DESKTOP_DIR/onda.desktop"
command -v update-desktop-database >/dev/null 2>&1 && update-desktop-database "$DESKTOP_DIR" 2>/dev/null || true

case ":$PATH:" in
    *":$INSTALL_DIR:"*) ;;
    *) warn "$INSTALL_DIR is not in PATH. Add: export PATH=\"$INSTALL_DIR:\$PATH\"" ;;
esac
info "Future upgrades: onda update"
exit
'@
# '

# PowerShell installer for Windows

function Write-LogInfo ($message)    { Write-Host "[INFO] $message" -ForegroundColor Blue }
function Write-LogSuccess ($message) { Write-Host "[SUCCESS] $message" -ForegroundColor Green }
function Write-LogWarning ($message) { Write-Host "[WARNING] $message" -ForegroundColor Yellow }
function Write-LogError ($message)   { Write-Host "[ERROR] $message" -ForegroundColor Red }

$ErrorActionPreference = "Stop"
[Net.ServicePointManager]::SecurityProtocol = [Net.SecurityProtocolType]::Tls12
$ProgressPreference = "SilentlyContinue"   # Invoke-WebRequest is very slow with the progress bar

$Repo = "akrista/onda"
$Force = $args -contains "--force" -or $args -contains "-f"
$Version = $env:ONDA_VERSION
$versionIndex = [array]::IndexOf($args, "--version")
if ($versionIndex -ge 0 -and $versionIndex + 1 -lt $args.Count) { $Version = $args[$versionIndex + 1] }
$InstallDir = if ($env:ONDA_INSTALL_DIR) { $env:ONDA_INSTALL_DIR } else { Join-Path $env:LOCALAPPDATA "onda" }
$dest = Join-Path $InstallDir "onda-app.exe"

# Already installed: report it; upgrades will be handled by `onda update` once available.
$existing = Get-Command onda-app -ErrorAction SilentlyContinue
if (-not $existing -and (Test-Path -LiteralPath $dest)) { $existing = $dest }
if ($existing -and -not $Force -and -not $Version) {
    $existingPath = if ($existing.Source) { $existing.Source } else { $existing }
    $out = & $existingPath --version 2>$null
    if ($LASTEXITCODE -eq 0 -and $out) {
        Write-LogInfo "$out found; use --force to reinstall."
    } else {
        Write-LogInfo "onda found at $existingPath; use --force to reinstall."
    }
    Write-LogInfo "Upgrades will be handled by 'onda update' once available."
    return
}

if ($env:PROCESSOR_ARCHITECTURE -ne "AMD64") {
    Write-LogError "Unsupported architecture: $($env:PROCESSOR_ARCHITECTURE). Only x86_64 has a prebuilt Windows binary."
    return
}

if (-not $Version) {
    # /releases/latest redirects to /releases/tag/<tag>: no API quota (the REST API answers HTTP 403 once spent).
    # It only resolves full releases though — onda is in beta (prereleases only), so it returns /releases
    # itself; fall back to the releases.atom feed for the newest tag.
    $request = [Net.HttpWebRequest]::Create("https://github.com/$Repo/releases/latest")
    $request.AllowAutoRedirect = $false   # Invoke-WebRequest -MaximumRedirection 0 throws on Windows PowerShell 5.1
    $request.UserAgent = "onda-install"
    $response = $request.GetResponse()
    $location = $response.Headers["Location"]
    $response.Close()
    $Version = ("$location" -split "/")[-1]
    if (-not $Version -or $Version -eq "latest" -or $Version -eq "releases") {
        $feed = Invoke-WebRequest -UseBasicParsing -Uri "https://github.com/$Repo/releases.atom"
        if ($feed.Content -match 'releases/tag/(v[^<"]+)') { $Version = $Matches[1] }
    }
    if (-not $Version -or $Version -eq "latest") { throw "Could not resolve the latest release." }
}
if (-not $Version.StartsWith("v")) { $Version = "v$Version" }

$Archive = "onda-$Version-windows-x64.zip"
$Base = "https://github.com/$Repo/releases/download/$Version"
$Tmp = Join-Path ([IO.Path]::GetTempPath()) ("onda-install-" + [guid]::NewGuid().ToString("N"))
New-Item -ItemType Directory -Path $Tmp -Force | Out-Null

try {
    Write-LogInfo "Downloading $Archive..."
    Invoke-WebRequest -UseBasicParsing -Uri "$Base/$Archive" -OutFile (Join-Path $Tmp $Archive)
    Invoke-WebRequest -UseBasicParsing -Uri "$Base/SHA256SUMS" -OutFile (Join-Path $Tmp "SHA256SUMS")

    $expected = ((Get-Content (Join-Path $Tmp "SHA256SUMS")) |
        Where-Object { $_ -match "\s$([regex]::Escape($Archive))$" } |
        Select-Object -First 1) -split "\s+" | Select-Object -First 1
    if (-not $expected) { throw "No checksum listed for $Archive." }
    $actual = (Get-FileHash -Algorithm SHA256 (Join-Path $Tmp $Archive)).Hash.ToLower()
    if ($expected.ToLower() -ne $actual) { throw "SHA-256 mismatch for $Archive (expected $expected, got $actual)." }
    Write-LogSuccess "Checksum verified."

    Expand-Archive -Path (Join-Path $Tmp $Archive) -DestinationPath $Tmp -Force
    New-Item -ItemType Directory -Path $InstallDir -Force | Out-Null

    # A running exe (e.g. the onda GUI) cannot be overwritten, but it can be renamed.
    if (Test-Path -LiteralPath $dest) {
        $old = "$dest.old"
        Remove-Item -LiteralPath $old -Force -ErrorAction SilentlyContinue
        Move-Item -LiteralPath $dest -Destination $old -Force
    }
    Copy-Item -LiteralPath (Join-Path $Tmp "onda-app.exe") -Destination $dest -Force
    Remove-Item -LiteralPath "$dest.old" -Force -ErrorAction SilentlyContinue   # best effort: still locked if running
    Write-LogSuccess "onda $Version installed to $dest"

    # Optional logo from the release archive (tolerated absent in older releases).
    if (Test-Path -LiteralPath (Join-Path $Tmp "onda.png")) {
        Copy-Item -LiteralPath (Join-Path $Tmp "onda.png") -Destination (Join-Path $InstallDir "onda.png") -Force
    }

    # .lnk IconLocation must point at a resource container (exe/ico/dll); PNGs render blank tiles.
    $iconLocation = "$dest,0"

    $shortcut = Join-Path ([Environment]::GetFolderPath("Programs")) "onda.lnk"
    $shell = New-Object -ComObject WScript.Shell
    $lnk = $shell.CreateShortcut($shortcut)
    $lnk.TargetPath = $dest
    $lnk.IconLocation = $iconLocation
    $lnk.Description = "onda - LAN audio routing"
    $lnk.Save()
    Write-LogSuccess "Start Menu shortcut created: $shortcut"

    # CLI: copy the binary as onda.exe and put the install dir on the user PATH.
    Copy-Item -LiteralPath $dest -Destination (Join-Path $InstallDir "onda.exe") -Force
    $userPath = [Environment]::GetEnvironmentVariable("Path", "User")
    if ($userPath -notlike "*$InstallDir*") {
        [Environment]::SetEnvironmentVariable("Path", "$userPath;$InstallDir", "User")
        Write-LogInfo "Added $InstallDir to the user PATH (reopen the terminal to use 'onda')."
    }

    Write-LogInfo "Future upgrades: onda update"
}
catch {
    Write-LogError $_.Exception.Message
}
finally {
    Remove-Item -LiteralPath $Tmp -Recurse -Force -ErrorAction SilentlyContinue
}