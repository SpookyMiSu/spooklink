# Compila spooklink-ffi para Android, genera bindings y arma el APK debug.
# Requiere: rustup targets de Android + cargo-ndk + uniffi-bindgen + NDK.

$ErrorActionPreference = "Continue"
$PSNativeCommandUseErrorActionPreference = $false

$root = Split-Path -Parent $PSScriptRoot
$jniLibs = Join-Path $root "android\app\src\main\jniLibs"
$generated = Join-Path $root "generated\android"

function Assert-GradleJdk {
    $javaHome = $env:JAVA_HOME
    if (-not $javaHome -or -not (Test-Path (Join-Path $javaHome "bin\java.exe"))) {
        Write-Host "[X] JAVA_HOME no apunta a un JDK valido: '$javaHome'" -ForegroundColor Red
        exit 1
    }

    $raw = & cmd /c "`"$javaHome\bin\java.exe`" -version 2>&1"
    $first = @($raw | Out-String).Trim() -split "`r?`n" | Select-Object -First 1
    if ($first -match '"(\d+)') {
        $major = [int]$Matches[1]
        if ($major -lt 17 -or $major -gt 21) {
            Write-Host "[X] Java $major no es compatible con AGP 8.10.1 (soporta 17-21)." -ForegroundColor Red
            exit 1
        }
        Write-Host "[OK] Gradle JDK: Java $major ($javaHome)" -ForegroundColor Green
    }
}

Assert-GradleJdk

Write-Host "== Compilando spooklink-ffi para Android ==" -ForegroundColor Cyan

Push-Location $root
try {
    $kotlinBinding = Join-Path $generated "uniffi\spooklink_ffi\spooklink_ffi.kt"
    if (-not (Test-Path $kotlinBinding)) {
        Write-Host "[!] Bindings ausentes: ejecutando generate-bindings.ps1" -ForegroundColor Yellow
        & (Join-Path $PSScriptRoot "generate-bindings.ps1")
        if ($LASTEXITCODE -ne 0) { throw "generate-bindings.ps1 fallo" }
    }

    New-Item -ItemType Directory -Force -Path $jniLibs | Out-Null

    & cmd /c "cargo ndk -t arm64-v8a -t armeabi-v7a -t x86_64 -o `"$jniLibs`" build -p spooklink-ffi --release 2>&1"
    if ($LASTEXITCODE -ne 0) { throw "cargo ndk fallo (exit $LASTEXITCODE)" }

    Write-Host "[OK] Librerias en $jniLibs" -ForegroundColor Green
} finally {
    Pop-Location
}

$gradlew = Join-Path $root "android\gradlew.bat"
if (-not (Test-Path $gradlew)) {
    throw "No existe gradlew.bat en android/."
}

Write-Host "== Compilando APK debug ==" -ForegroundColor Cyan
Push-Location (Join-Path $root "android")
try {
    & cmd /c "`"$gradlew`" :app:assembleDebug 2>&1"
    if ($LASTEXITCODE -ne 0) { throw "gradlew :app:assembleDebug fallo (exit $LASTEXITCODE)" }

    $apk = Join-Path $root "android\app\build\outputs\apk\debug\app-debug.apk"
    if (Test-Path $apk) {
        $mb = [math]::Round((Get-Item $apk).Length / 1MB, 2)
        Write-Host "[OK] APK: $apk ($mb MB)" -ForegroundColor Green
    }
} finally {
    Pop-Location
}
