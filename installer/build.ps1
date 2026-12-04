# Builds shiftopen.exe for ARM64, x64 and x86, a portable zip of each, and an installer that
# holds all three. Everything lands in target\installer.
#
#   .\installer\build.ps1                  # *-pc-windows-gnullvm, with llvm-mingw on PATH
#   .\installer\build.ps1 -Toolchain msvc  # *-pc-windows-msvc, with Visual Studio
#
# The installer needs NSIS (makensis) on PATH; without it you get only the zips. The version
# comes from SHIFTOPEN_VERSION, or Cargo.toml when that isn't set.
param(
    [ValidateSet('gnullvm', 'msvc')][string]$Toolchain = 'gnullvm'
)
$ErrorActionPreference = 'Stop'
$root = Split-Path $PSScriptRoot -Parent
Set-Location $root

$version = $env:SHIFTOPEN_VERSION
if (-not $version) {
    $version = (Select-String -Path Cargo.toml -Pattern '^version = "(.+)"' | Select-Object -First 1).Matches[0].Groups[1].Value
}
$out = Join-Path $root 'target\installer'
New-Item -ItemType Directory -Force $out | Out-Null

$exes = @{}
foreach ($arch in @{ arm64 = 'aarch64'; x64 = 'x86_64'; x86 = 'i686' }.GetEnumerator()) {
    $target = "$($arch.Value)-pc-windows-$Toolchain"
    cargo build --release --target $target
    if ($LASTEXITCODE -ne 0) { throw "cargo build failed for $target" }
    $exe = Join-Path $root "target\$target\release\shiftopen.exe"
    Compress-Archive -Force -Path $exe, README.md -DestinationPath (Join-Path $out "shiftopen-$version-$($arch.Key).zip")
    $exes[$arch.Key] = $exe
}

$makensis = Get-Command makensis -ErrorAction SilentlyContinue
if ($makensis) {
    & $makensis.Source /V2 "/DVersion=$version" "/DArm64Exe=$($exes.arm64)" "/DX64Exe=$($exes.x64)" "/DX86Exe=$($exes.x86)" "/DOutFile=$out\shiftopen-$version-setup.exe" (Join-Path $PSScriptRoot 'shiftopen.nsi')
    if ($LASTEXITCODE -ne 0) { throw 'makensis failed' }
} else {
    Write-Host 'makensis is not on PATH, so there is no installer this time.'
}
Get-ChildItem $out | Select-Object Name, Length
