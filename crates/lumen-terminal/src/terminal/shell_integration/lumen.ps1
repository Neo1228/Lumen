# Lumen's PowerShell integration, run after the profiles: prompt marks (OSC 133) and the
# working directory (OSC 7).
if ($Global:__LumenPrompt) { return }
$Global:__LumenPrompt = $function:prompt
$Global:__LumenRan = $false
$Global:__LumenForeign = $false

function Global:prompt {
    $ok = $?
    $code = $Global:LASTEXITCODE
    $esc = [char]27
    $bel = [char]7
    # The user's prompt must still see whether the command failed.
    if (-not $ok) { Write-Error '' -ErrorAction Ignore }
    $text = -join @($Global:__LumenPrompt.Invoke())
    $out = ''
    $place = $ExecutionContext.SessionState.Path.CurrentLocation
    if ($place.Provider.Name -eq 'FileSystem') {
        $path = $place.ProviderPath -replace '\p{Cc}', '' -replace '%', '%25'
        if ([IO.Path]::DirectorySeparatorChar -eq '\') { $path = $path.Replace('\', '/') }
        if (-not $path.StartsWith('/')) { $path = "/$path" }
        $out = "$esc]7;file://$([Environment]::MachineName)$path$bel"
    }
    # A prompt that writes the marks itself keeps them.
    $Global:__LumenForeign = $text.Contains(']133;')
    if ($Global:__LumenForeign) { return "$out$text" }
    if ($Global:__LumenRan) {
        $status = if ($ok) { 0 } elseif ($code) { $code } else { 1 }
        $out += "$esc]133;D;$status$bel"
        $Global:__LumenRan = $false
    }
    "$out$esc]133;A$bel$text$esc]133;B$bel"
}

# PowerShell has no hook before a command; PSReadLine's line reader is the point where one is
# accepted.
if (Get-Module -Name PSReadLine) {
    $Global:__LumenReadLine = $function:PSConsoleHostReadLine
    function Global:PSConsoleHostReadLine {
        $ok = $?
        if (-not $ok) { Write-Error '' -ErrorAction Ignore }
        $line = -join @($Global:__LumenReadLine.Invoke())
        if (-not $Global:__LumenForeign -and $line.Trim()) {
            # The command line travels with the mark, without continuation prompts.
            $sent = if ($line.Length -le 4000) { ";cmdline_url=$([Uri]::EscapeDataString($line))" } else { '' }
            [Console]::Write("$([char]27)]133;C$sent$([char]7)")
            $Global:__LumenRan = $true
        }
        $line
    }
}
