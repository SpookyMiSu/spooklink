# Genera bindings de UniFFI para Android y iOS.
# Requiere: cargo install --path crates/uniffi-bindgen --locked
#
# Los comandos nativos van por `cmd /c ... 2>&1`: cargo escribe en stderr y en
# PowerShell eso no debe abortar el script.

$ErrorActionPreference = "Continue"
$PSNativeCommandUseErrorActionPreference = $false

$root = Split-Path -Parent $PSScriptRoot
$androidOut = Join-Path $root "generated\android"
$iosOut = Join-Path $root "generated\ios"

Write-Host "== Generando bindings UniFFI ==" -ForegroundColor Cyan

Push-Location $root
try {
    & cmd /c "cargo build -p spooklink-ffi --release 2>&1"
    if ($LASTEXITCODE -ne 0) { throw "cargo build fallo (exit $LASTEXITCODE)" }

    $lib = if ($env:OS -eq "Windows_NT") {
        Join-Path $root "target\release\spooklink_ffi.dll"
    } elseif (Test-Path "/System/Library") {
        Join-Path $root "target/release/libspooklink_ffi.dylib"
    } else {
        Join-Path $root "target/release/libspooklink_ffi.so"
    }

    if (-not (Test-Path $lib)) {
        throw "No se encontro la libreria compilada: $lib"
    }

    New-Item -ItemType Directory -Force -Path $androidOut | Out-Null
    New-Item -ItemType Directory -Force -Path $iosOut | Out-Null

    & cmd /c "uniffi-bindgen generate --library `"$lib`" --language kotlin --out-dir `"$androidOut`" --no-format 2>&1"
    if ($LASTEXITCODE -ne 0) { throw "uniffi-bindgen (kotlin) fallo (exit $LASTEXITCODE)" }

    & cmd /c "uniffi-bindgen generate --library `"$lib`" --language swift --out-dir `"$iosOut`" --no-format 2>&1"
    if ($LASTEXITCODE -ne 0) { throw "uniffi-bindgen (swift) fallo (exit $LASTEXITCODE)" }

    Write-Host "[OK] Kotlin -> $androidOut" -ForegroundColor Green
    Write-Host "[OK] Swift  -> $iosOut" -ForegroundColor Green
} finally {
    Pop-Location
}
