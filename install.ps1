# claude-sticky-notify installer for Windows
#
#   irm https://raw.githubusercontent.com/librehyangSu/claude-sticky-notify/main/install.ps1 | iex
#
# Options (run as a script block to pass them):
#   & ([scriptblock]::Create((irm https://raw.githubusercontent.com/librehyangSu/claude-sticky-notify/main/install.ps1))) -NoAutoDismiss
#
# Downloads the latest release binary and runs `claude-sticky-notify install`, which copies it to
# ~/.claude/bin and registers the Claude Code hooks in ~/.claude/settings.json (backup is kept).

param([switch]$NoAutoDismiss)
$ErrorActionPreference = 'Stop'
$Repo = 'librehyangSu/claude-sticky-notify'

$tmpDir = Join-Path ([IO.Path]::GetTempPath()) ("claude-sticky-notify-" + [guid]::NewGuid())
New-Item -ItemType Directory -Force $tmpDir | Out-Null
try {
    $arch = if ($env:PROCESSOR_ARCHITECTURE -eq 'ARM64' -or $env:PROCESSOR_ARCHITEW6432 -eq 'ARM64') { 'arm64' } else { 'x64' }
    # $env:CLAUDE_STICKY_NOTIFY_VERSION = 'v0.1.0' pins a release (also works for pre-releases); default is the latest.
    $base = if ($env:CLAUDE_STICKY_NOTIFY_VERSION) { "https://github.com/$Repo/releases/download/$($env:CLAUDE_STICKY_NOTIFY_VERSION)" } else { "https://github.com/$Repo/releases/latest/download" }
    $url = "$base/claude-sticky-notify-windows-$arch.exe"
    $exe = Join-Path $tmpDir 'claude-sticky-notify.exe'
    Write-Host "Downloading $url"
    [Net.ServicePointManager]::SecurityProtocol = [Net.SecurityProtocolType]::Tls12
    $ProgressPreference = 'SilentlyContinue'
    try {
        Invoke-WebRequest -UseBasicParsing -Uri $url -OutFile $exe
    } catch {
        throw "Download failed: $url`nCheck that the release exists: https://github.com/$Repo/releases ($($_.Exception.Message))"
    }

    $installArgs = @('install')
    if ($NoAutoDismiss) { $installArgs += '--no-auto-dismiss' }
    # Piping makes PowerShell wait for the (GUI subsystem) exe and show its output.
    & $exe @installArgs | Out-Host
    if ($LASTEXITCODE -ne 0) { throw "install failed (exit $LASTEXITCODE)" }
} finally {
    Remove-Item -Recurse -Force $tmpDir -ErrorAction SilentlyContinue
}
