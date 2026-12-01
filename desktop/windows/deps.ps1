# What Tether's Windows build needs besides Rust and Visual Studio's C++
# tools: GTK 4 and libadwaita (built with MSVC by gvsbuild), GStreamer, and
# LiveKit's prebuilt WebRTC. Safe to run again.
#
#   . desktop\windows\deps.ps1              # set up, and set this shell's environment
#   desktop\windows\deps.ps1 -GithubEnv     # set up, and pass the environment to later CI steps
param([string]$Downloads = "C:\downloads", [switch]$GithubEnv)
# Dot-sourced, this runs in the caller's scope: put its error handling back after.
$callerErrors = $ErrorActionPreference
$ErrorActionPreference = "Stop"
$ProgressPreference = "SilentlyContinue"

$sources = @{
    gtk = @{
        url = "https://github.com/wingtk/gvsbuild/releases/download/2026.10.0/GTK4_Gvsbuild_2026.10.0_x64.zip"
        sha256 = "8005b860447e73b10c7f508b1f348e2b6390e01dd61fd5c617b8190a046022fe"
    }
    gstreamer = @{
        url = "https://gstreamer.freedesktop.org/data/pkg/windows/1.28.9/msvc/gstreamer-1.0-msvc-x86_64-1.28.9.exe"
        sha256 = "ce4008705e8c6fe92803535b82fb3d6551e183f438e6ef26682ac4d0aca61076"
    }
    # The same build livekit's webrtc-sys would download (its WEBRTC_TAG).
    webrtc = @{
        url = "https://github.com/livekit/rust-sdks/releases/download/webrtc-a545de4/webrtc-win-x64-release.zip"
        sha256 = "862403fcb248c7d8803487e4c22b8821c6130e89100cb9c69be95ef45ff46146"
    }
}

function Fetch($name) {
    $source = $sources[$name]
    New-Item -ItemType Directory -Force $Downloads | Out-Null
    $file = Join-Path $Downloads (Split-Path $source.url -Leaf)
    if (-not (Test-Path $file)) { Invoke-WebRequest -UseBasicParsing $source.url -OutFile $file }
    if ((Get-FileHash -Algorithm SHA256 $file).Hash -ne $source.sha256) {
        Remove-Item $file
        throw "$name didn't match its checksum"
    }
    $file
}

if (-not (Test-Path C:\gtk\bin\gtk-4-1.dll)) { Expand-Archive (Fetch gtk) C:\gtk -Force }
if (-not (Test-Path C:\gstreamer\lib\pkgconfig\gstreamer-1.0.pc)) {
    Start-Process -Wait (Fetch gstreamer) -ArgumentList "/VERYSILENT /SUPPRESSMSGBOXES /NORESTART /ALLUSERS /TYPE=devel /DIR=C:\gstreamer"
    if (-not (Test-Path C:\gstreamer\lib\pkgconfig\gstreamer-1.0.pc)) { throw "GStreamer didn't install" }
}
$webrtc = "C:\webrtc\win-x64-release"
if (-not (Test-Path "$webrtc\lib\webrtc.lib")) { Expand-Archive (Fetch webrtc) C:\webrtc -Force }

# SQLCipher encrypts with the BoringSSL that's already inside WebRTC: a
# second copy (OpenSSL) would define the same functions and fail to link.
# Its build still links a "libcrypto", so give it an empty one.
$stub = "C:\webrtc\stub"
if (-not (Test-Path "$stub\libcrypto.lib")) {
    $vswhere = "${env:ProgramFiles(x86)}\Microsoft Visual Studio\Installer\vswhere.exe"
    $vs = & $vswhere -latest -products * -requires Microsoft.VisualStudio.Component.VC.Tools.x86.x64 -property installationPath
    $lib = Get-ChildItem "$vs\VC\Tools\MSVC\*\bin\Hostx64\x64\lib.exe" | Select-Object -Last 1
    New-Item -ItemType Directory -Force $stub | Out-Null
    Set-Content "$stub\libcrypto.def" "LIBRARY libcrypto`r`nEXPORTS"
    & $lib.FullName /NOLOGO /MACHINE:X64 /DEF:"$stub\libcrypto.def" /OUT:"$stub\libcrypto.lib" | Out-Null
    if (-not (Test-Path "$stub\libcrypto.lib")) { throw "couldn't make the libcrypto stub" }
}

$variables = [ordered]@{
    PKG_CONFIG = "C:\gtk\bin\pkg-config.exe"
    # GTK's GLib comes first: it's newer than GStreamer's copy, and only one can load.
    PKG_CONFIG_PATH = "C:\gtk\lib\pkgconfig;C:\gstreamer\lib\pkgconfig"
    LK_CUSTOM_WEBRTC = $webrtc
    OPENSSL_INCLUDE_DIR = "$webrtc\include\third_party\boringssl\src\include"
    OPENSSL_LIB_DIR = $stub
    # windows.h's crypto header defines names (X509_NAME...) that BoringSSL's clash with.
    LIBSQLITE3_FLAGS = "-DNOCRYPT"
}
$paths = @("C:\gtk\bin", "C:\gstreamer\bin")
if ($GithubEnv) {
    foreach ($name in $variables.Keys) { "$name=$($variables[$name])" >> $env:GITHUB_ENV }
    foreach ($path in $paths) { $path >> $env:GITHUB_PATH }
} else {
    foreach ($name in $variables.Keys) { Set-Item "env:$name" $variables[$name] }
    $env:PATH = ($paths -join ";") + ";" + $env:PATH
}
$ErrorActionPreference = $callerErrors
