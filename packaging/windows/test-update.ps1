# Updates the installed copy, which runs, the way the program does (.github/workflows/ci.yml): the new version is tried beside
# the old one, then takes its place and runs. Then once more with the new KeySwitch.exe taken away as soon as it is in its place,
# as an antivirus that suspects it does: the version that was there has to be back, whole and working, and the user told of it.
param([Parameter(Mandatory)][string]$Setup)
$ErrorActionPreference = "Stop"
$root = "$env:LOCALAPPDATA\Programs\KeySwitchUA"
$app = Join-Path $root "KeySwitch.exe"
$trial = Join-Path $root "KeySwitch-update"
$updating = "/SP-", "/VERYSILENT", "/SUPPRESSMSGBOXES", "/NORESTART", "/CLOSEAPPLICATIONS", "/NORESTARTAPPLICATIONS", "/KEYSWITCHUPDATE=1"

function Get-Installed {
    # The files of the copy, and what Windows says is installed.
    $entry = "HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall\{A7C92B4F-5D1E-48A3-9C26-1E8B4F0A3D72}_is1"
    return (@((Get-ItemProperty -LiteralPath $entry).DisplayVersion) + (Get-ChildItem -LiteralPath $root -Recurse -File | ForEach-Object { "$($_.FullName) $((Get-FileHash -LiteralPath $_.FullName).Hash)" })) -join "`n"
}

function Wait-For([int]$Seconds, [string]$What, [scriptblock]$Found) {
    for ($deadline = (Get-Date).AddSeconds($Seconds); (Get-Date) -lt $deadline; Start-Sleep -Milliseconds 200) {
        $result = & $Found
        if ($result) { return $result }
    }
    throw "$What did not come in $Seconds seconds"
}

function Get-Running {
    return Get-Process -Name "KeySwitch" -ErrorAction SilentlyContinue | Where-Object { $_.Path -eq $app } | Select-Object -First 1
}

function Wait-Mutex {
    Wait-For 120 "the single-instance mutex of KeySwitch" {
        $mutex = $null
        $held = [System.Threading.Mutex]::TryOpenExisting("Local\io.github.andriybalakalchuk.KeySwitchUA", [ref]$mutex)
        if ($held) { $mutex.Dispose() }
        $held
    } | Out-Null
}

if (-not (Get-Running)) { Start-Process -FilePath $app -ArgumentList "--hidden" }
Wait-Mutex
$before = Get-Installed

# The trial: the files are unpacked beside the program, the new one starts, and the old one goes on.
$old = Get-Running
$null = $old.Handle
$unpacking = Start-Process -FilePath $Setup -ArgumentList "/VERYSILENT", "/SUPPRESSMSGBOXES", "/NORESTART", "/KEYSWITCHTRIAL=1", "/DIR=$trial" -PassThru
$null = $unpacking.Handle
if (-not $unpacking.WaitForExit(120000) -or $unpacking.ExitCode -ne 0) { throw "the new version was not unpacked beside the old one" }
$check = Start-Process -FilePath (Join-Path $trial "KeySwitch.exe") -ArgumentList "--self-check" -PassThru
$null = $check.Handle
if (-not $check.WaitForExit(60000) -or $check.ExitCode -ne 0) { throw "the new version does not start" }
if ($old.HasExited) { throw "the trial of the new version stopped the old one" }
Remove-Item -LiteralPath $trial -Recurse -Force
if ((Get-Installed) -ne $before) { throw "the trial of the new version changed the installed one" }
"the trial leaves the installed version alone"

# The update: the old program is stopped, and the new one runs when the installer ends.
$update = Start-Process -FilePath $Setup -ArgumentList $updating -PassThru
$null = $update.Handle
if (-not $update.WaitForExit(300000)) { $update.Kill(); throw "the update did not finish in five minutes" }
if ($update.ExitCode -ne 0) { throw "the update exited with $($update.ExitCode)" }
if (-not $old.HasExited) { throw "the update left the old program running" }
if (-not (Get-Running)) { throw "the updated program does not run" }
if (Test-Path -LiteralPath $trial) { throw "the update left the previous version beside the new one" }
"the update is in its place and runs"

# The update an antivirus breaks.
$before = Get-Installed
$watcher = New-Object System.IO.FileSystemWatcher $root
$update = Start-Process -FilePath $Setup -ArgumentList $updating -PassThru
$null = $update.Handle
# Inno Setup writes a file under a name of its own and renames it.
do {
    $change = $watcher.WaitForChanged([System.IO.WatcherChangeTypes]::Renamed, 120000)
    if ($change.TimedOut) { throw "the update put no new program in its place" }
} until ($change.Name -eq "KeySwitch.exe")
Wait-For 20 "the end of the new program" {
    Get-Process -Name "KeySwitch" -ErrorAction SilentlyContinue | Stop-Process -Force -ErrorAction SilentlyContinue
    Remove-Item -LiteralPath $app -Force -ErrorAction SilentlyContinue
    -not (Test-Path -LiteralPath $app)
} | Out-Null
$message = Wait-For 120 "the message to the user" {
    Get-Process | Where-Object { $_.Name -like "KeySwitch-Setup-*" -and $_.MainWindowHandle -ne 0 } | Select-Object -First 1
}
"the installer says: $($message.MainWindowTitle)"
if (-not (Get-Running)) { throw "the previous version does not run" }
if (-not $message.CloseMainWindow()) { throw "the message cannot be closed" }
if (-not $update.WaitForExit(30000)) { $update.Kill(); throw "the installer goes on after its message" }
if ($update.ExitCode -eq 0) { throw "the failed update says it is done" }
if (Test-Path -LiteralPath $trial) { throw "the installer left what it kept" }
# The uninstaller, which knows both versions, is the new one.
$lost = Compare-Object ($before -split "`n") ((Get-Installed) -split "`n") | Where-Object { $_.SideIndicator -eq "<=" -and $_.InputObject -notmatch '\\unins\d+\.(exe|dat) ' }
if ($lost) { throw "the previous version is not what it was:`n$($lost.InputObject -join "`n")" }
"the previous version is back and runs"
