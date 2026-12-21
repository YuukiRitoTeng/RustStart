# RustStart per-user deployment. Never registers a replacement Explorer shell,
# modifies the taskbar, or removes configuration/pinned applications.
[CmdletBinding()]
param([switch]$Uninstall, [switch]$NoAutostart, [switch]$NoLaunch)
$ErrorActionPreference = 'Stop'
$root = Join-Path ([Environment]::GetFolderPath('LocalApplicationData')) 'Programs\RustStart'
$exe = Join-Path $root 'ruststart.exe'
$marker = Join-Path $root '.ruststart-install'
$registry = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall\RustStart.OpenShellPort'
$signature = 'RustStart.OpenShellPort.v1'
function Invoke-RustStart([string]$Path,[string]$Argument) {
    $p = Start-Process -FilePath $Path -ArgumentList $Argument -Wait -PassThru
    if ($p.ExitCode -ne 0) { throw "RustStart $Argument failed ($($p.ExitCode))" }
}
function Stop-InstalledInstance {
    $running = @(Get-Process -Name ruststart -ErrorAction SilentlyContinue)
    if (@($running | Where-Object { !$_.Path -or ![string]::Equals($_.Path,$exe,[StringComparison]::OrdinalIgnoreCase) }).Count -gt 0) {
        throw 'Another RustStart executable is running. Close it manually before proceeding.'
    }
    if ($running.Count -eq 0) { return }
    Invoke-RustStart $exe '--exit'
    $deadline = [DateTime]::UtcNow.AddSeconds(10)
    do {
        $running = @(Get-Process -Name ruststart -ErrorAction SilentlyContinue | Where-Object {
            $_.Path -and [string]::Equals($_.Path,$exe,[StringComparison]::OrdinalIgnoreCase)
        })
        if ($running.Count -eq 0) { return }
        Start-Sleep -Milliseconds 200
    } while ([DateTime]::UtcNow -lt $deadline)
    throw 'RustStart has not exited. Close it normally before proceeding.'
}
function Assert-InstallDirectory {
    if (Test-Path -LiteralPath $root) {
        $dir = Get-Item -LiteralPath $root -Force
        if (($dir.Attributes -band [IO.FileAttributes]::ReparsePoint) -ne 0) { throw 'Refusing a redirected installation directory.' }
        if (!(Test-Path -LiteralPath $marker -PathType Leaf) -or (Get-Content -LiteralPath $marker -Raw).Trim() -ne $signature) {
            throw 'The destination already exists and is not a recognized RustStart installation.'
        }
    }
    if (Test-Path -LiteralPath $registry) {
        $record = Get-ItemProperty -LiteralPath $registry
        if ($record.InstallLocation -ne $root) { throw 'Existing uninstall registration has another installation location.' }
    }
}
Assert-InstallDirectory
if ($Uninstall) {
    if (!(Test-Path -LiteralPath $marker -PathType Leaf)) { throw 'No owned RustStart installation was found.' }
    Stop-InstalledInstance
    Invoke-RustStart $exe '--disable-autostart'
    Invoke-RustStart $exe '--unregister-pin-menu'
    foreach ($file in @('ruststart.exe','ruststart.previous.exe','ruststart.exe.sha256','install.ps1','.ruststart-install')) {
        $path = Join-Path $root $file
        if (Test-Path -LiteralPath $path -PathType Leaf) { Remove-Item -LiteralPath $path -Force }
    }
    if (Test-Path -LiteralPath $registry) { Remove-Item -LiteralPath $registry }
    if (@(Get-ChildItem -LiteralPath $root -Force).Count -eq 0) { Remove-Item -LiteralPath $root }
    Write-Host 'RustStart removed. Configuration and pinned items retained.'
    return
}
$source = Join-Path $PSScriptRoot 'ruststart.exe'
$checksum = Join-Path $PSScriptRoot 'ruststart.exe.sha256'
if (!(Test-Path -LiteralPath $source -PathType Leaf) -or !(Test-Path -LiteralPath $checksum -PathType Leaf)) {
    throw 'Extract the complete RustStart release archive before installation.'
}
if ([string]::Equals([IO.Path]::GetFullPath($source),$exe,[StringComparison]::OrdinalIgnoreCase)) { throw 'Run installation from an extracted release archive.' }
$expected = ((Get-Content -LiteralPath $checksum -Raw).Trim() -split '\s+')[0]
if ($expected -notmatch '^[a-fA-F0-9]{64}$' -or (Get-FileHash -LiteralPath $source -Algorithm SHA256).Hash -ine $expected) {
    throw 'Release SHA-256 check failed.'
}
if (!(Test-Path -LiteralPath $root)) {
    New-Item -ItemType Directory -Path $root | Out-Null
    Set-Content -LiteralPath $marker -Value $signature -Encoding utf8
}
Stop-InstalledInstance
$previous = Join-Path $root 'ruststart.previous.exe'
$stage = Join-Path $root 'ruststart.staged.exe'
Copy-Item -LiteralPath $source -Destination $stage -Force
if ((Get-FileHash -LiteralPath $stage -Algorithm SHA256).Hash -ine $expected) { Remove-Item -LiteralPath $stage; throw 'Staged file SHA-256 check failed.' }
$upgrading = Test-Path -LiteralPath $exe -PathType Leaf
try {
    if ($upgrading) {
        [IO.File]::Replace($stage,$exe,$previous)
    } else {
        [IO.File]::Move($stage,$exe)
    }
    if (!$NoAutostart -and !$upgrading) { Invoke-RustStart $exe '--enable-autostart' }
    Copy-Item -LiteralPath $checksum -Destination (Join-Path $root 'ruststart.exe.sha256') -Force
    Copy-Item -LiteralPath $PSCommandPath -Destination (Join-Path $root 'install.ps1') -Force
    New-Item -Path $registry -Force | Out-Null
    New-ItemProperty -LiteralPath $registry -Name DisplayName -Value 'RustStart' -Force | Out-Null
    New-ItemProperty -LiteralPath $registry -Name Publisher -Value 'RustStart' -Force | Out-Null
    New-ItemProperty -LiteralPath $registry -Name InstallLocation -Value $root -Force | Out-Null
    New-ItemProperty -LiteralPath $registry -Name DisplayIcon -Value $exe -Force | Out-Null
    $shell = Join-Path $PSHOME 'pwsh.exe'
    if (!(Test-Path -LiteralPath $shell)) { $shell = Join-Path $PSHOME 'powershell.exe' }
    $uninstallCommand = '"' + $shell + '" -NoProfile -File "' + (Join-Path $root 'install.ps1') + '" -Uninstall'
    New-ItemProperty -LiteralPath $registry -Name UninstallString -Value $uninstallCommand -Force | Out-Null
    New-ItemProperty -LiteralPath $registry -Name NoModify -Value 1 -PropertyType DWord -Force | Out-Null
    New-ItemProperty -LiteralPath $registry -Name NoRepair -Value 1 -PropertyType DWord -Force | Out-Null
} catch {
    if (!$upgrading -and (Test-Path -LiteralPath $exe -PathType Leaf)) {
        # Only the executable's ownership-checked command can remove its Run entry.
        try { Invoke-RustStart $exe '--disable-autostart' } catch { Write-Warning "Could not clean up startup registration: $_"; throw }
        Remove-Item -LiteralPath $exe -Force
    }
    if ($upgrading -and (Test-Path -LiteralPath $previous -PathType Leaf)) {
        # Restore the prior executable without disturbing the user's settings.
        Copy-Item -LiteralPath $previous -Destination $exe -Force
    }
    throw
} finally {
    if (Test-Path -LiteralPath $stage -PathType Leaf) { Remove-Item -LiteralPath $stage -Force }
}
if (!$NoLaunch) { Start-Process -FilePath $exe -ArgumentList '--replace-start' }
Write-Host "Installed RustStart in $root"
# Clean only a per-user updater staging directory after a successful install.
# Downloads which fail validation are deliberately retained for inspection.
if ((Split-Path -Parent $PSScriptRoot) -eq $root -and (Split-Path -Leaf $PSScriptRoot) -match '^update-[0-9]+-[0-9]+$') {
    $dir = Get-Item -LiteralPath $PSScriptRoot -Force
    if (($dir.Attributes -band [IO.FileAttributes]::ReparsePoint) -eq 0) {
        foreach ($file in @('ruststart.exe','ruststart.exe.sha256','install.ps1')) {
            Remove-Item -LiteralPath (Join-Path $PSScriptRoot $file) -ErrorAction SilentlyContinue
        }
        if (@(Get-ChildItem -LiteralPath $PSScriptRoot -Force).Count -eq 0) {
            Remove-Item -LiteralPath $PSScriptRoot -ErrorAction SilentlyContinue
        }
    }
}
