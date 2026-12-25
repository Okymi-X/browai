# Lets every terminal of this person find browai, or takes that back: path.ps1 <folder> [-Remove]
param([Parameter(Mandatory)] [string] $Folder, [switch] $Remove)

$key = [Microsoft.Win32.Registry]::CurrentUser.OpenSubKey('Environment', $true)
# As it is written, with the names of other variables in it.
$now = $key.GetValue('Path', '', 'DoNotExpandEnvironmentNames')
$others = @($now -split ';' | Where-Object { $_ -and $_ -ne $Folder })
$wanted = if ($Remove) { $others } else { $others + $Folder }
$key.SetValue('Path', ($wanted -join ';'), 'ExpandString')
$key.Close()
# Tells the desktop, so that terminals opened from now on know. Any variable does.
[Environment]::SetEnvironmentVariable('BROWAI_SETUP', $null, 'User')
