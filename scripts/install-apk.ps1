# Instala el APK debug en el telefono conectado y abre la app.

$ErrorActionPreference = "Stop"
$root = Split-Path -Parent $PSScriptRoot
$apk = Join-Path $root "android\app\build\outputs\apk\debug\app-debug.apk"

if (-not (Test-Path $apk)) {
    throw "No existe el APK: $apk (ejecuta scripts/build-android.ps1)"
}

Write-Host "== Instalando APK ==" -ForegroundColor Cyan
& adb install -r $apk
if ($LASTEXITCODE -ne 0) { throw "adb install fallo" }

& adb shell am start -n com.spooklink.app/.MainActivity
if ($LASTEXITCODE -ne 0) { throw "No se pudo abrir la app" }

Write-Host "[OK] SpookLink instalado y abierto" -ForegroundColor Green
