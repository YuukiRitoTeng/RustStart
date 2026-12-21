# Run only on an ephemeral GitHub-hosted Windows runner.
param([Parameter(Mandatory)][string]$PackageDirectory)
$ErrorActionPreference = 'Stop'
if ($env:GITHUB_ACTIONS -ne 'true' -or $env:RUNNER_ENVIRONMENT -ne 'github-hosted') {
    throw 'This deployment smoke test is restricted to an ephemeral CI runner.'
}
$dest = Join-Path ([Environment]::GetFolderPath('LocalApplicationData')) 'Programs\RustStart'
if (Test-Path -LiteralPath $dest) { throw 'Expected a clean runner.' }
$script = Join-Path $PackageDirectory 'install.ps1'
& $script -NoAutostart -NoLaunch
$installed = Join-Path $dest 'ruststart.exe'
$registered = Get-ItemPropertyValue 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall\RustStart.OpenShellPort' -Name UninstallString
$expectedCommand = '"' + (Join-Path $PSHOME 'pwsh.exe') + '" -NoProfile -File "' + (Join-Path $dest 'install.ps1') + '" -Uninstall'
if ($registered -cne $expectedCommand) { throw 'Incorrect uninstall registration.' }
$want = (Get-FileHash (Join-Path $PackageDirectory 'ruststart.exe')).Hash
if ((Get-FileHash $installed).Hash -ne $want) { throw 'Installed binary hash mismatch.' }
& $script -NoAutostart -NoLaunch
if (!(Test-Path (Join-Path $dest 'ruststart.previous.exe'))) { throw 'Upgrade did not retain rollback binary.' }
if ((Get-FileHash $installed).Hash -ne $want) { throw 'Upgraded binary hash mismatch.' }
& (Join-Path $dest 'install.ps1') -Uninstall
if (Test-Path -LiteralPath $dest) { throw 'Uninstall left installation files.' }
if (Test-Path 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall\RustStart.OpenShellPort') { throw 'Uninstall entry remained.' }
