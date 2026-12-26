# Installs Browai, or brings it up to date:
#   irm https://browai.okymi.org/install.ps1 | iex
#
# It takes the newest release from GitHub, checks its checksum, and installs it for you alone,
# in %LOCALAPPDATA%\Programs\Browai. It needs no administrator, changes no settings, and not
# your default browser either. Remove it like any program, in Settings, Apps.
#
# $env:BROWAI_VERSION = '0.1.0' takes that version instead of the newest.

& {
    $ErrorActionPreference = 'Stop'
    $ProgressPreference = 'SilentlyContinue' # drawing it takes longer than the download
    [Net.ServicePointManager]::SecurityProtocol = [Net.ServicePointManager]::SecurityProtocol -bor 'Tls12'

    $releases = 'https://github.com/Okymi-X/browai/releases'
    $source = if ($env:BROWAI_VERSION) { "$releases/download/v$env:BROWAI_VERSION" } else { "$releases/latest/download" }
    $folder = "$env:LOCALAPPDATA\Programs\Browai"

    function Test-Engine {
        # The engine of Windows, for the whole computer or for this person.
        $client = 'Microsoft\EdgeUpdate\Clients\{F3017226-FE2A-4295-8BDF-00C3A9A7E4C5}'
        foreach ($key in "HKLM:\SOFTWARE\WOW6432Node\$client", "HKLM:\SOFTWARE\$client", "HKCU:\SOFTWARE\$client") {
            $version = (Get-ItemProperty $key -Name pv -ErrorAction SilentlyContinue).pv
            if ($version -and $version -ne '0.0.0.0') { return $true }
        }
        $false
    }

    if (-not [Environment]::Is64BitOperatingSystem) { throw 'Browai needs Windows with 64 bits.' }
    if (-not (Test-Engine)) {
        throw 'Browai needs WebView2, which this Windows lacks. Get it from https://go.microsoft.com/fwlink/p/?LinkId=2124703 and try again.'
    }
    if (Get-Process Browai -ErrorAction SilentlyContinue | Where-Object { $_.Path -like "$folder\*" }) {
        throw 'Browai is open. Close it, also where an AI uses it, then try again.'
    }

    $work = Join-Path ([IO.Path]::GetTempPath()) "browai-$([Guid]::NewGuid())"
    New-Item -ItemType Directory $work | Out-Null
    try {
        Invoke-WebRequest "$source/SHA256SUMS" -OutFile "$work\SHA256SUMS" -UseBasicParsing
        $line = Get-Content "$work\SHA256SUMS" | Where-Object { $_ -match '^[0-9a-f]{64}  Browai-[0-9.]+-windows-x64-setup\.exe$' }
        if (-not $line) { throw "This release has no installer for Windows. All files: $releases" }
        $sum, $file = $line -split '  ', 2

        Write-Host "Downloading $file"
        Invoke-WebRequest "$source/$file" -OutFile "$work\$file" -UseBasicParsing
        if ((Get-FileHash "$work\$file" -Algorithm SHA256).Hash -ne $sum) {
            throw "The checksum of $file is wrong. Nothing was changed."
        }
        $setup = Start-Process "$work\$file" -ArgumentList '/S' -Wait -PassThru
        if ($setup.ExitCode -ne 0) { throw "The installer stopped with $($setup.ExitCode)." }
    }
    finally {
        Remove-Item $work -Recurse -Force -ErrorAction SilentlyContinue
    }

    Write-Host ''
    Write-Host "$(& "$folder\browai.com" --version) is installed. Start it from the Start menu, or connect your AI:"
    Write-Host ''
    Write-Host "  claude mcp add --scope user browai -- `"$folder\Browai.exe`""
    Write-Host ''
}
