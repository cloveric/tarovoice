#Requires -Version 5.1
param(
    [string]$Version = "0.10.2",
    [switch]$SkipBuild,
    [switch]$SkipTests
)

$ErrorActionPreference = "Stop"
$WinRoot = Split-Path -Parent $PSScriptRoot
$RepoRoot = Split-Path -Parent $WinRoot
$DistDir = Join-Path $WinRoot "dist"
$StageDir = Join-Path $DistDir "QingYu-v$Version-win-x64"
$ZipPath = Join-Path $DistDir "QingYu-v$Version-win-x64.zip"
$SetupPath = Join-Path $DistDir "QingYu-v$Version-win-x64-setup.exe"

Push-Location $WinRoot
try {
    Write-Host "==> Checking synced i18n and icon assets..."
    $PythonCmd = $null
    $PythonPrefix = @()
    foreach ($cand in @("python", "python3")) {
        $found = Get-Command $cand -ErrorAction SilentlyContinue
        if ($found -and $found.Source -notlike "*\WindowsApps\*") {
            $PythonCmd = $found.Source
            break
        }
    }
    if (-not $PythonCmd) {
        $pyLauncher = Get-Command py -ErrorAction SilentlyContinue
        if ($pyLauncher) {
            $PythonCmd = $pyLauncher.Source
            $PythonPrefix = @("-3")
        } else {
            throw "Python 3 not found (checked python, python3, and py -3)."
        }
    }
    & $PythonCmd @PythonPrefix "$WinRoot\scripts\sync-assets.py" --check
    if ($LASTEXITCODE -ne 0) { throw "sync-assets.py --check failed with exit code $LASTEXITCODE" }

    if (-not $SkipTests) {
        Write-Host "==> Running Rust workspace tests..."
        cargo test --workspace --locked
        if ($LASTEXITCODE -ne 0) { throw "cargo test --workspace --locked failed with exit code $LASTEXITCODE" }
    }

    if (-not $SkipBuild) {
        Write-Host "==> Building release binaries..."
        cargo build --workspace --release --locked
        if ($LASTEXITCODE -ne 0) { throw "cargo build --workspace --release --locked failed with exit code $LASTEXITCODE" }
    }

    $AppExe = Join-Path $WinRoot "target\release\QingYu.exe"
    $CliExe = Join-Path $WinRoot "target\release\qingyu-cli.exe"
    if (-not (Test-Path $AppExe)) { throw "Missing $AppExe" }
    if (-not (Test-Path $CliExe)) { throw "Missing $CliExe" }

    if (Test-Path $StageDir) { Remove-Item -Recurse -Force $StageDir }
    if (Test-Path $ZipPath) { Remove-Item -Force $ZipPath }
    if (Test-Path $SetupPath) { Remove-Item -Force $SetupPath }
    New-Item -ItemType Directory -Force -Path $StageDir | Out-Null

    Copy-Item $AppExe $StageDir
    Copy-Item $CliExe $StageDir
    Copy-Item (Join-Path $WinRoot "assets\qingyu_local_win.py") $StageDir
    Copy-Item (Join-Path $WinRoot "assets\icons\qingyu.ico") $StageDir
    Copy-Item (Join-Path $WinRoot "README.md") (Join-Path $StageDir "README.md")
    Copy-Item (Join-Path $RepoRoot "LICENSE") (Join-Path $StageDir "LICENSE")
    Copy-Item (Join-Path $RepoRoot "NOTICE") (Join-Path $StageDir "NOTICE")

    Write-Host "==> Creating portable ZIP: $ZipPath"
    Compress-Archive -Path $StageDir -DestinationPath $ZipPath -CompressionLevel Optimal

    $MakeNsisPath = $null
    $MakeNsis = Get-Command makensis -ErrorAction SilentlyContinue
    if ($MakeNsis) {
        $MakeNsisPath = $MakeNsis.Source
    } else {
        foreach ($candidate in @(
            (Join-Path ${env:ProgramFiles(x86)} "NSIS\makensis.exe"),
            (Join-Path $env:ProgramFiles "NSIS\makensis.exe")
        )) {
            if ($candidate -and (Test-Path $candidate)) {
                $MakeNsisPath = $candidate
                break
            }
        }
    }
    if ($MakeNsisPath) {
        Write-Host "==> Building NSIS installer: $SetupPath (using $MakeNsisPath)"
        & $MakeNsisPath `
            "/INPUTCHARSET" "UTF8" `
            "/DAPP_VERSION=$Version" `
            "/DSTAGE_DIR=$StageDir" `
            "/DLICENSE_FILE=$(Join-Path $RepoRoot 'LICENSE')" `
            "/DICON_FILE=$(Join-Path $WinRoot 'assets\icons\qingyu.ico')" `
            "/DOUT_FILE=$SetupPath" `
            "$WinRoot\scripts\installer.nsi"
        if ($LASTEXITCODE -ne 0) { throw "makensis failed with exit code $LASTEXITCODE" }
    } else {
        Write-Warning "makensis not found on PATH or standard Program Files paths; skipping installer build."
    }

    Write-Host "==> Generating SHA256SUMS.txt..."
    $Artifacts = Get-ChildItem -Path $DistDir -File | Where-Object {
        $_.Name -match '\.(zip|exe)$'
    } | Sort-Object Name
    $Lines = foreach ($f in $Artifacts) {
        $hash = (Get-FileHash -Algorithm SHA256 -Path $f.FullName).Hash.ToLowerInvariant()
        "$hash  $($f.Name)"
    }
    Set-Content -Path (Join-Path $DistDir "SHA256SUMS.txt") -Value $Lines -Encoding ascii
    Get-Content (Join-Path $DistDir "SHA256SUMS.txt")
} finally {
    Pop-Location
}
