# Installs Browai with its installer, runs the tests with the installed program, removes it.
#   packaging/windows/try.ps1 -Setup Browai-...-setup.exe -Tests target/windows/tests
param([Parameter(Mandatory)] [string] $Setup, [Parameter(Mandatory)] [string] $Tests)

$ErrorActionPreference = 'Stop'
$folder = "$env:LOCALAPPDATA\Programs\Browai"

function Wait-Program($File, $Words, $Minutes, $Output) {
    $more = @{}
    if ($Words) { $more.ArgumentList = $Words }
    if ($Output) {
        $more.RedirectStandardOutput = "$Output.out"
        $more.RedirectStandardError = "$Output.err"
    }
    $process = Start-Process $File -PassThru @more
    $null = $process.Handle
    if (-not $process.WaitForExit($Minutes * 60000)) {
        $process.Kill($true)
        return 'did not end'
    }
    $process.ExitCode
}

$code = Wait-Program (Resolve-Path $Setup) '/S' 5
if ($code -ne 0) { throw "the installer: $code" }
& "$folder\browai.com" --version
if ($LASTEXITCODE -ne 0) { throw 'browai does not start' }

# The tests need the libraries, so they stand beside a copy of the program.
$place = Join-Path ([IO.Path]::GetTempPath()) 'browai-tests'
New-Item -ItemType Directory -Force $place | Out-Null
Copy-Item "$folder\*" $place -Recurse -Force
Copy-Item "$Tests\*.exe" $place -Force
$env:BROWAI_TEST_PROGRAM = "$place\Browai.exe"
$env:RUST_BACKTRACE = '1'

$failed = @()
foreach ($test in Get-ChildItem "$Tests\*.exe") {
    $output = "$place\$($test.BaseName)"
    $code = Wait-Program "$place\$($test.Name)" $null 20 $output
    Write-Output "::group::$($test.BaseName): $code"
    Get-Content "$output.out", "$output.err" -Encoding utf8
    Write-Output '::endgroup::'
    if ($code -ne 0) { $failed += $test.BaseName }
}

$code = Wait-Program "$folder\Uninstall.exe" '/S' 5
# The uninstaller goes on in a copy of itself.
for ($i = 0; $i -lt 60 -and (Test-Path "$folder\Browai.exe"); $i++) { Start-Sleep 1 }
if (Test-Path "$folder\Browai.exe") { $failed += 'removing it' }
Remove-Item $place -Recurse -Force -ErrorAction SilentlyContinue
if ($failed) { throw "failed: $($failed -join ', ')" }
Write-Output 'Everything passed.'
