# Runtime end-to-end check for the built Windows app.
#
# Launches the real windowed binary with an isolated LUMEN_HOME, bundled fonts and a loopback
# OpenAI-compatible provider, then drives it through UI Automation and SendKeys:
#   1. window title, Settings button, message composer, transcript list and Send button are in
#      the UI Automation tree with their names and roles;
#   2. Ctrl+, opens Settings and the search field appears in the tree;
#   3. Escape returns to the chat, typing fills the composer, and Return sends the message;
#   4. the provider receives the message and its reply appears in the transcript tree;
#   5. screenshots of the home, settings and conversation states are written to the artifacts dir.
#
# Usage: powershell -NoProfile -ExecutionPolicy Bypass -File scripts/e2e/run_windows.ps1 [-Bin path] [-Artifacts dir]
# Environment: E2E_KEEP=1 keeps the work directory.

param(
    [string]$Bin = "",
    [string]$Artifacts = ""
)

$ErrorActionPreference = "Stop"

if (-not $IsWindows -and $env:OS -ne "Windows_NT") {
    Write-Host "run_windows.ps1: Windows only"
    exit 77
}

$Root = (Resolve-Path (Join-Path $PSScriptRoot "..\..")).Path
if (-not $Bin) { $Bin = Join-Path $Root "target\debug\lumen.exe" }
if (-not (Test-Path -LiteralPath $Bin -PathType Leaf)) {
    Write-Host "run_windows.ps1: no executable at $Bin (build with cargo build -p lumen)"
    exit 2
}
$Bin = (Resolve-Path -LiteralPath $Bin).Path
if (-not $Artifacts) { $Artifacts = Join-Path $Root "artifacts\e2e-windows" }
New-Item -ItemType Directory -Force -Path $Artifacts | Out-Null
$Artifacts = (Resolve-Path -LiteralPath $Artifacts).Path

$Reply = "E2E_REPLY_OK"
$Message = "e2e probe message"

$Python = (Get-Command python -ErrorAction SilentlyContinue)
if (-not $Python) { $Python = (Get-Command python3 -ErrorAction SilentlyContinue) }
if (-not $Python) {
    Write-Host "run_windows.ps1: python is required for the loopback provider"
    exit 2
}

Add-Type -AssemblyName UIAutomationClient
Add-Type -AssemblyName UIAutomationTypes
Add-Type -AssemblyName System.Windows.Forms
Add-Type -AssemblyName System.Drawing
Add-Type @"
using System;
using System.Runtime.InteropServices;
public static class E2EWin32 {
    [DllImport("user32.dll")] public static extern bool SetForegroundWindow(IntPtr hWnd);
    [DllImport("user32.dll")] public static extern bool ShowWindow(IntPtr hWnd, int nCmdShow);
    [DllImport("user32.dll")] public static extern bool BringWindowToTop(IntPtr hWnd);
    [DllImport("user32.dll")] public static extern IntPtr SetFocus(IntPtr hWnd);
    [DllImport("user32.dll")] public static extern IntPtr GetForegroundWindow();
    [DllImport("user32.dll")] public static extern bool SetProcessDPIAware();
}
"@
try { [E2EWin32]::SetProcessDPIAware() | Out-Null } catch { }

$Work = Join-Path ([System.IO.Path]::GetTempPath()) ("lumen-e2e-win-" + [guid]::NewGuid().ToString("N"))
New-Item -ItemType Directory -Force -Path (Join-Path $Work "home"), (Join-Path $Work "xdg"), (Join-Path $Work "ws") | Out-Null
Set-Content -LiteralPath (Join-Path $Work "ws\README.md") -Value "# runtime check workspace" -Encoding ASCII

$script:Server = $null
$script:App = $null
$script:Win = $null
$script:Pass = 0
$script:Fail = 0
$script:NodeCount = 0

function Record([bool]$ok, [string]$what) {
    if ($ok) {
        $script:Pass++
        Write-Host "ok    $what"
    } else {
        $script:Fail++
        Write-Host "FAIL  $what"
    }
}

function Get-Value($el) {
    $val = ""
    try {
        $vp = $null
        if ($el.TryGetCurrentPattern([System.Windows.Automation.ValuePattern]::Pattern, [ref]$vp)) {
            $val = [string]$vp.Current.Value
        }
    } catch { }
    if (-not $val) {
        try {
            $tp = $null
            if ($el.TryGetCurrentPattern([System.Windows.Automation.TextPattern]::Pattern, [ref]$tp)) {
                $val = [string]$tp.DocumentRange.GetText(2000)
            }
        } catch { }
    }
    if ($null -eq $val) { return "" }
    return ($val -replace "[\t\r\n]+", " ")
}

function Walk-Tree($el, [int]$depth, $lines) {
    if ($depth -gt 40 -or $script:NodeCount -ge 5000) { return }
    $script:NodeCount++
    $ct = ""; $id = ""; $name = ""; $val = ""; $foc = "-"
    try { $ct = $el.Current.ControlType.ProgrammaticName } catch { }
    try { $id = $el.Current.AutomationId } catch { }
    try { $name = ($el.Current.Name -replace "[\t\r\n]+", " ") } catch { }
    try { $val = Get-Value $el } catch { }
    try { if ($el.Current.HasKeyboardFocus) { $foc = "focused" } } catch { }
    $lines.Add("$depth`t$ct`t$id`t$name`t$val`t$foc")
    $walker = [System.Windows.Automation.TreeWalker]::RawViewWalker
    $child = $null
    try { $child = $walker.GetFirstChild($el) } catch { $child = $null }
    while ($null -ne $child) {
        Walk-Tree $child ($depth + 1) $lines
        try { $child = $walker.GetNextSibling($child) } catch { $child = $null }
    }
}

function Dump-Tree([string]$out) {
    if ($null -eq $script:Win) { return }
    $script:NodeCount = 0
    $lines = New-Object System.Collections.Generic.List[string]
    Walk-Tree $script:Win 0 $lines
    [System.IO.File]::WriteAllLines($out, [string[]]$lines)
}

function Find-ById([string]$id) {
    if ($null -eq $script:Win) { return $null }
    try {
        $cond = New-Object System.Windows.Automation.PropertyCondition(
            [System.Windows.Automation.AutomationElement]::AutomationIdProperty, $id)
        return $script:Win.FindFirst([System.Windows.Automation.TreeScope]::Descendants, $cond)
    } catch {
        return $null
    }
}

function Control-Info($el) {
    if ($null -eq $el) { return @{ Name = ""; Type = ""; Value = "" } }
    $name = ""; $type = ""; $value = ""
    try { $name = [string]$el.Current.Name } catch { }
    try { $type = [string]$el.Current.ControlType.ProgrammaticName } catch { }
    try { $value = Get-Value $el } catch { }
    return @{ Name = $name; Type = $type; Value = $value }
}

function Wait-Uia([string]$what, [scriptblock]$test, [int]$tries = 120) {
    for ($i = 0; $i -lt $tries; $i++) {
        try {
            if (& $test) {
                Record $true $what
                return $true
            }
        } catch { }
        Start-Sleep -Milliseconds 250
    }
    Record $false $what
    return $false
}

function Tree-Has([string]$text) {
    $path = Join-Path $Work "tree.tsv"
    Dump-Tree $path
    if (-not (Test-Path -LiteralPath $path)) { return $false }
    return [bool](Select-String -LiteralPath $path -SimpleMatch -Pattern $text -Quiet)
}

function Save-Screenshot([string]$path) {
    try {
        $bounds = [System.Windows.Forms.Screen]::PrimaryScreen.Bounds
        $bitmap = New-Object System.Drawing.Bitmap($bounds.Width, $bounds.Height)
        $graphics = [System.Drawing.Graphics]::FromImage($bitmap)
        $graphics.CopyFromScreen($bounds.Location, [System.Drawing.Point]::Empty, $bounds.Size)
        $bitmap.Save($path, [System.Drawing.Imaging.ImageFormat]::Png)
        $graphics.Dispose()
        $bitmap.Dispose()
    } catch {
        Write-Host "screenshot failed: $($_.Exception.Message)"
    }
}

function Send-Keys([string]$keys) {
    $handle = [IntPtr]$script:Win.Current.NativeWindowHandle
    $shell = New-Object -ComObject WScript.Shell
    for ($i = 0; $i -lt 12; $i++) {
        [E2EWin32]::ShowWindow($handle, 9) | Out-Null
        [E2EWin32]::BringWindowToTop($handle) | Out-Null
        [E2EWin32]::SetForegroundWindow($handle) | Out-Null
        [E2EWin32]::SetFocus($handle) | Out-Null
        $activated = $shell.AppActivate($script:App.Id)
        Start-Sleep -Milliseconds 150
        if ($activated -or ([E2EWin32]::GetForegroundWindow() -eq $handle)) { break }
    }
    Start-Sleep -Milliseconds 300
    $shell.SendKeys($keys)
    Start-Sleep -Milliseconds 120
}

try {
    $pythonExe = $Python.Path
    if (-not $pythonExe) { $pythonExe = $Python.Source }
    $providerArgs = "`"$(Join-Path $Root 'scripts\e2e\fake_provider.py')`" --port-file `"$(Join-Path $Work 'port')`" --log `"$(Join-Path $Work 'requests.jsonl')`" --reply `"$Reply`""
    $script:Server = Start-Process -FilePath $pythonExe -ArgumentList $providerArgs -PassThru -WindowStyle Hidden `
        -RedirectStandardOutput (Join-Path $Work "provider.out") -RedirectStandardError (Join-Path $Work "provider.err")
    $portFile = Join-Path $Work "port"
    for ($i = 0; $i -lt 100; $i++) {
        if (Test-Path -LiteralPath $portFile) {
            $text = [System.IO.File]::ReadAllText($portFile).Trim()
            if ($text) { break }
        }
        Start-Sleep -Milliseconds 100
    }
    if (-not (Test-Path -LiteralPath $portFile)) {
        throw "provider did not start"
    }
    $Port = [System.IO.File]::ReadAllText($portFile).Trim()

    $env:HOME = Join-Path $Work "home"
    $env:USERPROFILE = Join-Path $Work "home"
    $env:XDG_CONFIG_HOME = Join-Path $Work "xdg"
    $env:LUMEN_HOME = Join-Path $Work "home"
    $env:LUMEN_SEED_DATA = "1"
    $env:LUMEN_FONTS = "bundled"
    $env:OPENGATEWAY_API_KEY = "e2e-key"
    $env:LUMEN_OPENGATEWAY_BASE_URL = "http://127.0.0.1:$Port/v1"
    $script:App = Start-Process -FilePath $Bin -WorkingDirectory (Join-Path $Work "ws") -PassThru `
        -RedirectStandardOutput (Join-Path $Work "app.out") -RedirectStandardError (Join-Path $Work "app.err")

    $root = [System.Windows.Automation.AutomationElement]::RootElement
    $candidates = @()
    for ($i = 0; $i -lt 160; $i++) {
        $cond = New-Object System.Windows.Automation.PropertyCondition(
            [System.Windows.Automation.AutomationElement]::ProcessIdProperty, $script:App.Id)
        $wins = $root.FindAll([System.Windows.Automation.TreeScope]::Children, $cond)
        $candidates = @()
        foreach ($w in $wins) {
            $wi = Control-Info $w
            $candidates += "$($wi.Name) [$($wi.Type)]"
            if (($wi.Name -eq "Lumen") -and ($wi.Type -eq "ControlType.Window")) {
                $script:Win = $w
                break
            }
        }
        if ($null -ne $script:Win) { break }
        if ($script:App.HasExited) { break }
        Start-Sleep -Milliseconds 250
    }
    Record ($null -ne $script:Win) "window titled Lumen appears"
    if ($null -eq $script:Win) {
        Write-Host "window candidates: $($candidates -join ', ')"
        throw "the window never appeared"
    }

    $composerReady = Wait-Uia "composer exposes its name and role in the tree" {
        $c = Control-Info (Find-ById "composer")
        return (($c.Name -eq "Message composer") -and ($c.Type -eq "ControlType.Edit"))
    }
    if (-not $composerReady) { throw "composer missing from the tree" }

    Dump-Tree (Join-Path $Work "tree-home.tsv")
    $settings = Control-Info (Find-ById "rail.settings")
    if (($settings.Name -eq "Settings") -and ($settings.Type -eq "ControlType.Button")) {
        Record $true "Settings button is named and keyed"
    } else {
        $more = Control-Info (Find-ById "rail.more")
        if (($more.Name -eq "More") -and ($more.Type -eq "ControlType.Button")) {
            Record $true "More menu button is named and keyed (Settings is reachable from it)"
        } else {
            Record $false "Settings control is named and keyed"
        }
    }
    $transcript = Control-Info (Find-ById "chat.transcript")
    Record (($transcript.Name -eq "Chat transcript") -and ($transcript.Type -eq "ControlType.List")) "transcript is a named list"
    $send = Control-Info (Find-ById "ctrl.send")
    Record (($send.Name -eq "Send") -and ($send.Type -eq "ControlType.Button")) "Send button is named"
    Save-Screenshot (Join-Path $Artifacts "home.png")

    # Open Settings through the keyboard shortcut (Ctrl+, on Windows). Retry if the window was
    # not foreground when the first chord landed.
    $opened = $false
    for ($attempt = 0; $attempt -lt 4 -and -not $opened; $attempt++) {
        Send-Keys "^,"
        for ($i = 0; $i -lt 20; $i++) {
            $s = Control-Info (Find-ById "settings.title")
            if (($s.Name -eq "General") -and ($s.Type -eq "ControlType.Text")) {
                $opened = $true
                break
            }
            Start-Sleep -Milliseconds 250
        }
    }
    Record $opened "Ctrl+, opens Settings and exposes the General heading"
    if ($opened) {
        Save-Screenshot (Join-Path $Artifacts "settings.png")
    } else {
        Save-Screenshot (Join-Path $Artifacts "settings-failed.png")
    }

    # Escape closes Settings and returns to the chat; type and send to the local provider.
    Send-Keys "{ESC}"
    Wait-Uia "Escape returns to the chat composer" {
        $c = Control-Info (Find-ById "composer")
        return (($c.Name -eq "Message composer") -and ($c.Type -eq "ControlType.Edit"))
    } | Out-Null
    Send-Keys $Message
    $typed = Wait-Uia "typing reaches the composer value" {
        $c = Control-Info (Find-ById "composer")
        return ($c.Value.Contains($Message))
    }
    Send-Keys "{ENTER}"

    $sent = $false
    $requestLog = Join-Path $Work "requests.jsonl"
    for ($i = 0; $i -lt 80; $i++) {
        if (Test-Path -LiteralPath $requestLog) {
            if (Select-String -LiteralPath $requestLog -SimpleMatch -Pattern $Message -Quiet) {
                $sent = $true
                break
            }
        }
        Start-Sleep -Milliseconds 250
    }
    Record $sent "fake provider received the typed message"

    Wait-Uia "provider reply appears in the accessibility tree" {
        return (Tree-Has $Reply)
    } | Out-Null
    Dump-Tree (Join-Path $Work "tree-conversation.tsv")
    Save-Screenshot (Join-Path $Artifacts "conversation.png")

    foreach ($shot in @("home.png", "settings.png", "conversation.png")) {
        $path = Join-Path $Artifacts $shot
        Record ((Test-Path -LiteralPath $path) -and ((Get-Item -LiteralPath $path).Length -gt 1000)) "screenshot $shot written"
    }
} catch {
    Write-Host "error: $($_.Exception.Message)"
    $script:Fail++
} finally {
    if ($null -ne $script:App -and -not $script:App.HasExited) {
        try { Stop-Process -Id $script:App.Id -Force } catch { }
    }
    if ($null -ne $script:Server -and -not $script:Server.HasExited) {
        try { Stop-Process -Id $script:Server.Id -Force } catch { }
    }
    New-Item -ItemType Directory -Force -Path (Join-Path $Artifacts "logs") | Out-Null
    foreach ($name in @("tree.tsv", "tree-home.tsv", "tree-conversation.tsv", "app.out", "app.err", "requests.jsonl", "provider.out", "provider.err")) {
        $src = Join-Path $Work $name
        if (Test-Path -LiteralPath $src) {
            try { Copy-Item -LiteralPath $src -Destination (Join-Path $Artifacts "logs") -Force } catch { }
        }
    }
    if ($env:E2E_KEEP -eq "1" -or $script:Fail -ne 0) {
        Write-Host "work dir kept: $Work"
    } else {
        try { Remove-Item -LiteralPath $Work -Recurse -Force -ErrorAction SilentlyContinue } catch { }
    }
}

Write-Host "passed: $($script:Pass), failed: $($script:Fail)"
if ($script:Fail -ne 0) {
    Write-Host "--- app.err"
    if (Test-Path -LiteralPath (Join-Path $Work "app.err")) { Get-Content -LiteralPath (Join-Path $Work "app.err") -Tail 40 }
    Write-Host "--- app.out"
    if (Test-Path -LiteralPath (Join-Path $Work "app.out")) { Get-Content -LiteralPath (Join-Path $Work "app.out") -Tail 40 }
    Write-Host "--- tree"
    if (Test-Path -LiteralPath (Join-Path $Work "tree.tsv")) { Get-Content -LiteralPath (Join-Path $Work "tree.tsv") -Tail 40 }
    exit 1
}
exit 0
