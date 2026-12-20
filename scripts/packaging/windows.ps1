#Requires -Version 5.1
Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'

# Builds native Windows release packages matching Quorum beta.2 naming:
#   release/Quorum-<RELEASE_TAG>-win-x64.exe  (NSIS installer)
#   release/Quorum-<RELEASE_TAG>-win-x64.zip  (portable archive)

$ReleaseTag = $env:RELEASE_TAG
if ([string]::IsNullOrWhiteSpace($ReleaseTag)) {
  throw 'RELEASE_TAG environment variable must be set.'
}
$VersionClean = $ReleaseTag -replace '^v', ''
$RootDir = (Resolve-Path (Join-Path $PSScriptRoot '..\..')).Path
Set-Location $RootDir

$TargetDir = if ($env:CARGO_TARGET_DIR) { $env:CARGO_TARGET_DIR } else { Join-Path $RootDir 'native\target' }
$GpuiBin = Join-Path $TargetDir 'release\quorum-gpui.exe'
if (-not (Test-Path $GpuiBin) -and -not $env:CARGO_TARGET_DIR) {
  $LegacyGpuiBin = Join-Path $RootDir 'native\quorum-gpui\target\release\quorum-gpui.exe'
  if (Test-Path $LegacyGpuiBin) {
    $GpuiBin = $LegacyGpuiBin
  }
}
$CliBin = Join-Path $RootDir 'native\bin\quorum-cli.exe'
$ChatHostBin = Join-Path $RootDir 'native\bin\quorum-chat-host.exe'
$EngineBin = Join-Path $RootDir 'native\bin\quorum-3d-engine.exe'
$IconFile = Join-Path $RootDir 'build\icon.ico'

foreach ($req in @($GpuiBin, $CliBin, $ChatHostBin, $EngineBin, $IconFile, 'dist-service\quorum-service.mjs', 'dist-electron\chat-worker.js')) {
  if (-not (Test-Path $req)) {
    throw "Missing required build artifact: $req"
  }
}

$ReleaseDir = Join-Path $RootDir 'release'
New-Item -ItemType Directory -Force -Path $ReleaseDir | Out-Null

$StageDir = Join-Path $ReleaseDir "quorum-$ReleaseTag-win-x64"
if (Test-Path $StageDir) {
  Remove-Item -Recurse -Force $StageDir
}
New-Item -ItemType Directory -Force -Path (Join-Path $StageDir 'dist-service') | Out-Null
New-Item -ItemType Directory -Force -Path (Join-Path $StageDir 'dist-electron') | Out-Null
New-Item -ItemType Directory -Force -Path (Join-Path $StageDir 'native\bin') | Out-Null
New-Item -ItemType Directory -Force -Path (Join-Path $StageDir 'python') | Out-Null

$PkgJson = (@{ name = 'quorum'; version = $VersionClean } | ConvertTo-Json -Compress) + "`n"
[System.IO.File]::WriteAllText((Join-Path $StageDir 'package.json'), $PkgJson, [System.Text.UTF8Encoding]::new($false))
Copy-Item $GpuiBin (Join-Path $StageDir 'Quorum.exe')
Copy-Item $CliBin (Join-Path $StageDir 'quorum-cli.exe')
Copy-Item $IconFile (Join-Path $StageDir 'icon.ico')
Copy-Item 'dist-service\quorum-service.mjs' (Join-Path $StageDir 'dist-service\')
Copy-Item 'dist-electron\chat-worker.js' (Join-Path $StageDir 'dist-electron\')
Copy-Item $ChatHostBin (Join-Path $StageDir 'native\bin\')
Copy-Item $EngineBin (Join-Path $StageDir 'native\bin\')
Copy-Item 'python\*.py' (Join-Path $StageDir 'python\')
Copy-Item 'python\requirements.txt' (Join-Path $StageDir 'python\')

$NodeCmd = Get-Command node -ErrorAction SilentlyContinue
if ($NodeCmd -and (Test-Path $NodeCmd.Source)) {
  Copy-Item $NodeCmd.Source (Join-Path $StageDir 'native\bin\node.exe')
  Write-Host "==> Bundled Node runtime: $($NodeCmd.Source)"
}

# Resolve NSIS upfront so ZIP and installer can build concurrently.
$Makensis = Get-Command makensis -ErrorAction SilentlyContinue | Select-Object -ExpandProperty Source -ErrorAction SilentlyContinue
if (-not $Makensis) {
  foreach ($candidate in @('C:\Program Files (x86)\NSIS\makensis.exe', 'C:\Program Files\NSIS\makensis.exe')) {
    if (Test-Path $candidate) {
      $Makensis = $candidate
      break
    }
  }
}
if (-not $Makensis) {
  Write-Host '==> Installing NSIS via Chocolatey...'
  choco install nsis -y --no-progress | Out-Host
  $Makensis = 'C:\Program Files (x86)\NSIS\makensis.exe'
}
if (-not (Test-Path $Makensis)) {
  throw 'makensis.exe not found; cannot build Windows installer.'
}

$ZipOut = Join-Path $ReleaseDir "Quorum-$ReleaseTag-win-x64.zip"
if (Test-Path $ZipOut) { Remove-Item -Force $ZipOut }

$ExeOut = Join-Path $ReleaseDir "Quorum-$ReleaseTag-win-x64.exe"
if (Test-Path $ExeOut) { Remove-Item -Force $ExeOut }
$NsiScript = Join-Path $PSScriptRoot 'quorum.nsi'

# 1) Build Portable ZIP in background while NSIS builds the installer.
$ZipJob = Start-Job -ScriptBlock {
  param($SrcGlob, $DstZip)
  $ErrorActionPreference = 'Stop'
  Compress-Archive -Path $SrcGlob -DestinationPath $DstZip -Force
} -ArgumentList (Join-Path $StageDir '*'), $ZipOut

try {
  # 2) NSIS Installer (.exe)
  & $Makensis `
    "/DVERSION=$VersionClean" `
    "/DOUT_FILE=$ExeOut" `
    "/DSTAGE_DIR=$StageDir" `
    "/DICON_FILE=$IconFile" `
    $NsiScript
  if ($LASTEXITCODE -ne 0) {
    throw "makensis failed with exit code $LASTEXITCODE"
  }
  Write-Host "==> Created $ExeOut"

  Receive-Job -Job $ZipJob -Wait -ErrorAction Stop
  if ($ZipJob.State -ne 'Completed') {
    throw "Portable ZIP build failed (job state: $($ZipJob.State))."
  }
  Write-Host "==> Created $ZipOut"
} finally {
  if ($ZipJob) {
    Remove-Job -Job $ZipJob -Force -ErrorAction SilentlyContinue
  }
}
