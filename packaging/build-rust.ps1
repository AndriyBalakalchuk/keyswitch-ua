# Builds the Windows installer and portable archive of KeySwitch UA:
# cargo build --release -p ks-win, staged folder (KeySwitch.exe + resources\), then Inno Setup 6.
param(
    [string]$OutputDirectory = "",
    # x64, arm64 or x86; empty means the architecture of this computer.
    [string]$Architecture = ""
)

$ErrorActionPreference = "Stop"

function Invoke-NativeCommand {
    param([string]$Command, [string[]]$Arguments, [string]$FailureMessage)
    $Previous = $ErrorActionPreference
    try {
        $ErrorActionPreference = "Continue"
        & $Command @Arguments
        $Code = $LASTEXITCODE
    }
    finally {
        $ErrorActionPreference = $Previous
    }
    if ($Code -ne 0) {
        throw "$FailureMessage (exit code $Code)"
    }
}

$ProjectDirectory = (Resolve-Path (Join-Path $PSScriptRoot "..")).Path
if (-not $OutputDirectory) {
    $OutputDirectory = Join-Path $ProjectDirectory "dist"
}
if (-not $Architecture) {
    $Architecture = switch ($env:PROCESSOR_ARCHITECTURE) { "ARM64" { "arm64" } "x86" { "x86" } default { "x64" } }
}
$Triple = switch ($Architecture) {
    "arm64" { "aarch64-pc-windows-msvc" }
    "x86" { "i686-pc-windows-msvc" }
    "x64" { "x86_64-pc-windows-msvc" }
    default { throw "Architecture must be x64, arm64 or x86" }
}

$WorkspaceManifest = Get-Content -LiteralPath (Join-Path $ProjectDirectory "Cargo.toml") -Raw
if ($WorkspaceManifest -notmatch '(?m)^version\s*=\s*"([0-9]+\.[0-9]+\.[0-9]+)"') {
    throw "The workspace version is not in Cargo.toml"
}
$Version = $Matches[1]

# Static CRT: the executable needs no Visual C++ redistributable on the target.
$env:RUSTFLAGS = "-C target-feature=+crt-static"
Push-Location $ProjectDirectory
try {
    Invoke-NativeCommand -Command "cargo" -Arguments @("build", "--release", "--locked", "-p", "ks-win", "--target", $Triple) -FailureMessage "cargo build failed"
}
finally {
    Pop-Location
}
$TargetRoot = if ($env:CARGO_TARGET_DIR) { $env:CARGO_TARGET_DIR } else { Join-Path $ProjectDirectory "target" }
$Executable = Join-Path $TargetRoot "$Triple\release\KeySwitch.exe"
if (-not (Test-Path -LiteralPath $Executable -PathType Leaf)) {
    throw "cargo did not produce $Executable"
}

$Stage = Join-Path $ProjectDirectory "dist\KeySwitch"
if (Test-Path -LiteralPath $Stage) {
    Remove-Item -Recurse -Force -LiteralPath $Stage
}
$ResourceStage = Join-Path $Stage "resources"
New-Item -ItemType Directory -Force $ResourceStage, (Join-Path $ResourceStage "licenses") | Out-Null
Copy-Item -LiteralPath $Executable -Destination (Join-Path $Stage "KeySwitch.exe")
Copy-Item -LiteralPath (Join-Path $ProjectDirectory "LICENSE") -Destination (Join-Path $ResourceStage "licenses\LICENSE.KeySwitch.txt")
$ThirdParty = Join-Path $ProjectDirectory "packaging\third-party-licenses\windows.txt"
if (Test-Path -LiteralPath $ThirdParty -PathType Leaf) {
    Copy-Item -LiteralPath $ThirdParty -Destination (Join-Path $ResourceStage "licenses\third-party-rust.txt")
}
$Icon = Join-Path $ResourceStage "keyswitch.ico"
Copy-Item -LiteralPath (Join-Path $ProjectDirectory "packaging\windows\keyswitch.ico") -Destination $Icon

# Verify the staged executable runs --diagnose cleanly.
$Probe = Join-Path $ProjectDirectory "dist\post-build-diagnostics.json"
$env:KEYSWITCH_CONFIG_DIR = Join-Path $ProjectDirectory "dist\post-build-config"
$env:KEYSWITCH_DATA_DIR = Join-Path $ProjectDirectory "dist\post-build-data"
New-Item -ItemType Directory -Force $env:KEYSWITCH_CONFIG_DIR, $env:KEYSWITCH_DATA_DIR | Out-Null
$Process = Start-Process -FilePath (Join-Path $Stage "KeySwitch.exe") -ArgumentList "--diagnose" -RedirectStandardOutput $Probe -PassThru
$null = $Process.Handle
if (-not $Process.WaitForExit(30000)) {
    $Process.Kill()
    throw "Post-build diagnostics timed out after 30 seconds"
}
if ($Process.ExitCode -notin @(0, 1)) {
    throw "Post-build diagnostics failed with exit code $($Process.ExitCode)"
}
$Diagnostics = Get-Content -LiteralPath $Probe -Raw -Encoding UTF8 | ConvertFrom-Json
if (-not $Diagnostics.keyswitch_ua) { throw "Unexpected diagnostics payload from staged KeySwitch.exe" }
Remove-Item Env:KEYSWITCH_CONFIG_DIR, Env:KEYSWITCH_DATA_DIR

$IsccCommand = Get-Command ISCC.exe -ErrorAction SilentlyContinue
$IsccPath = if ($IsccCommand) { $IsccCommand.Source } else { "" }
if (-not $IsccPath) {
    $Default = Join-Path ${env:ProgramFiles(x86)} "Inno Setup 6\ISCC.exe"
    if (Test-Path -LiteralPath $Default -PathType Leaf) { $IsccPath = $Default }
}
if (-not $IsccPath) {
    throw "Inno Setup 6 compiler (ISCC.exe) is required"
}
New-Item -ItemType Directory -Force $OutputDirectory | Out-Null
$OutputDirectory = (Resolve-Path -LiteralPath $OutputDirectory).Path
Invoke-NativeCommand -Command $IsccPath -Arguments @(
    "/DMyAppVersion=$Version", "/DArch=$Architecture", "/DSourceDir=$Stage", "/DOutputDir=$OutputDirectory",
    "/DSetupIcon=$Icon", (Join-Path $PSScriptRoot "windows\KeySwitch.iss")
) -FailureMessage "Inno Setup build failed"
$Installer = Join-Path $OutputDirectory "KeySwitch-Setup-$Version-$Architecture.exe"
if (-not (Test-Path -LiteralPath $Installer -PathType Leaf)) {
    throw "Inno Setup did not produce $Installer"
}

$Archive = Join-Path $OutputDirectory "KeySwitch-$Version-windows-$Architecture.zip"
if (Test-Path -LiteralPath $Archive) {
    Remove-Item -Force -LiteralPath $Archive
}
Compress-Archive -Path (Join-Path $Stage "*") -DestinationPath $Archive -CompressionLevel Optimal

function Format-Size([long]$Bytes) { return "{0:N1} MB" -f ($Bytes / 1MB) }
Write-Host ("KeySwitch.exe: {0}" -f (Format-Size (Get-Item (Join-Path $Stage "KeySwitch.exe")).Length))
Write-Host ("Installer:     {0}  {1}" -f (Format-Size (Get-Item $Installer).Length), $Installer)
Write-Host ("Archive:       {0}  {1}" -f (Format-Size (Get-Item $Archive).Length), $Archive)
