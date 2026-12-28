# Gathers Tether for Windows into one folder that runs on a clean machine:
#
#   Tether\bin\        tether.exe and every DLL it loads (found by walking
#                      imports), plus the Visual C++ runtime
#   Tether\lib\        the GStreamer plugins calls use
#   Tether\libexec\    GStreamer's plugin scanner
#   Tether\share\      GSettings schemas, icons, emoji data
#   Tether\etc\        fontconfig's settings
#
# GLib, GTK, gdk-pixbuf and GStreamer all find their files relative to their
# own DLLs, so this layout needs no environment variables. Run deps.ps1
# first; it installs what this copies from.
param(
    [string]$Exe = "target\release\tether.exe",
    [string]$Out = "dist\Tether",
    [string]$Gtk = "C:\gtk",
    [string]$Gstreamer = "C:\gstreamer"
)

$callerErrors = $ErrorActionPreference
$ErrorActionPreference = "Stop"
try {
    # Only what's used: capture, conversion, the ringtone (playbin on a
    # WAV file), cameras, voice messages (Ogg Opus, or MP4 AAC from older
    # phones), videos, and test sources for test rigs.
    $plugins = @(
        "app", "audioconvert", "audiofx", "audioparsers", "audioresample", "audiotestsrc",
        "autodetect", "coreelements", "d3d11", "d3d12", "isomp4", "jpeg", "mediafoundation",
        "ogg", "opus", "playback", "typefindfunctions", "videoconvertscale",
        "videofilter", "videoparsersbad", "videorate", "vpx", "matroska", "videotestsrc", "volume", "wasapi2", "wavparse"
    )

    $installation = & "${env:ProgramFiles(x86)}\Microsoft Visual Studio\Installer\vswhere.exe" -products * -latest -property installationPath
    $tools = Get-ChildItem "$installation\VC\Tools\MSVC" -Directory | Sort-Object Name | Select-Object -Last 1
    $dumpbin = "$($tools.FullName)\bin\Hostx64\x64\dumpbin.exe"
    $redist = Get-ChildItem "$installation\VC\Redist\MSVC" -Directory |
        Where-Object { Test-Path "$($_.FullName)\x64\Microsoft.VC143.CRT" } |
        Sort-Object Name | Select-Object -Last 1
    $runtime = "$($redist.FullName)\x64\Microsoft.VC143.CRT"

    if (Test-Path $Out) { Remove-Item -Recurse -Force $Out }
    $bin = New-Item -ItemType Directory -Force "$Out\bin"
    $pluginDir = New-Item -ItemType Directory -Force "$Out\lib\gstreamer-1.0"
    $scannerDir = New-Item -ItemType Directory -Force "$Out\libexec\gstreamer-1.0"

    # GTK's copies of shared libraries (GLib above all) come first: they're
    # the newer ones, and GStreamer works with them.
    $searchDirs = @("$Gtk\bin", "$Gstreamer\bin", $runtime)
    $found = @{}
    $queue = New-Object System.Collections.Generic.Queue[string]

    function Add-Binary([string]$path) {
        $queue.Enqueue($path)
    }

    Copy-Item $Exe $bin
    Add-Binary "$bin\tether.exe"
    foreach ($plugin in $plugins) {
        $file = "$Gstreamer\lib\gstreamer-1.0\gst$plugin.dll"
        if (-not (Test-Path $file)) { throw "GStreamer plugin $plugin is missing ($file)" }
        Copy-Item $file $pluginDir
        Add-Binary "$pluginDir\gst$plugin.dll"
    }
    Copy-Item "$Gstreamer\libexec\gstreamer-1.0\gst-plugin-scanner.exe" $scannerDir
    Add-Binary "$scannerDir\gst-plugin-scanner.exe"
    # g_spawn needs these next to GLib.
    foreach ($helper in "gspawn-win64-helper.exe", "gspawn-win64-helper-console.exe") {
        Copy-Item "$Gtk\bin\$helper" $bin
    }

    # Walk imports: whatever a binary loads from the search folders comes
    # along; anything else is part of Windows.
    while ($queue.Count -gt 0) {
        $binary = $queue.Dequeue()
        $imports = & $dumpbin /nologo /dependents $binary |
            ForEach-Object { $_.Trim() } |
            Where-Object { $_ -match '^[\w.+-]+\.dll$' }
        foreach ($name in $imports) {
            $key = $name.ToLowerInvariant()
            if ($found.ContainsKey($key)) { continue }
            $found[$key] = $true
            foreach ($dir in $searchDirs) {
                $candidate = Join-Path $dir $name
                if (Test-Path $candidate) {
                    Copy-Item $candidate $bin
                    Add-Binary (Join-Path $bin $name)
                    break
                }
            }
        }
    }

    # Data GLib and GTK look for.
    $schemas = New-Item -ItemType Directory -Force "$Out\share\glib-2.0\schemas"
    Copy-Item "$Gtk\share\glib-2.0\schemas\gschemas.compiled" $schemas
    New-Item -ItemType Directory -Force "$Out\share\icons" | Out-Null
    Copy-Item -Recurse "$Gtk\share\icons\Adwaita", "$Gtk\share\icons\hicolor" "$Out\share\icons"
    New-Item -ItemType Directory -Force "$Out\share\gtk-4.0" | Out-Null
    Copy-Item -Recurse "$Gtk\share\gtk-4.0\emoji" "$Out\share\gtk-4.0"
    Copy-Item -Recurse "$Gtk\etc\fonts" (New-Item -ItemType Directory -Force "$Out\etc")

    # Licenses of what ships inside.
    $licenses = New-Item -ItemType Directory -Force "$Out\share\licenses"
    Copy-Item LICENSE "$licenses\Tether.txt"
    Copy-Item desktop\data\fonts\OFL.txt "$licenses\Bricolage Grotesque.txt"
    Copy-Item design\icons\LICENSE-Lucide.txt "$licenses\Lucide.txt"
    Copy-Item voice\model\LICENSE-MIT "$licenses\DeepFilterNet.txt"
    if (Test-Path "$Gtk\share\licenses") { Copy-Item -Recurse "$Gtk\share\licenses\*" $licenses }
    if (Test-Path "$Gstreamer\share\licenses") { Copy-Item -Recurse -Force "$Gstreamer\share\licenses\*" $licenses }

    $size = (Get-ChildItem $Out -Recurse -File | Measure-Object Length -Sum).Sum / 1MB
    Write-Host ("Bundled {0} DLLs and {1} plugins into {2} ({3:N0} MB)" -f `
        (Get-ChildItem "$bin\*.dll").Count, $plugins.Count, $Out, $size)
} finally {
    $ErrorActionPreference = $callerErrors
}
