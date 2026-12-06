# Compila Fenix Recover para Windows (GNU/UCRT64) y deja el .exe en dist\
# Uso desde la carpeta del proyecto:
# powershell -ExecutionPolicy Bypass -File .\compilar.ps1

$ErrorActionPreference = "Stop"
$root = $PSScriptRoot
Set-Location $root

function Fail($msg) {
    Write-Host ""
    Write-Host "ERROR: $msg" -ForegroundColor Red
    exit 1
}

# MSYS2 UCRT64 (recomendado) o MinGW64 como alternativa.
$mingwCandidates = @(
    "C:\msys64\ucrt64\bin",
    "C:\msys64\mingw64\bin"
)
$mingw = $mingwCandidates | Where-Object {
    (Test-Path (Join-Path $_ "gcc.exe")) -and (Test-Path (Join-Path $_ "windres.exe"))
} | Select-Object -First 1

if (-not $mingw) {
    Fail "No encontré GCC y windres de MSYS2. Instala mingw-w64-ucrt-x86_64-gcc y mingw-w64-ucrt-x86_64-binutils, o revisa C:\msys64\ucrt64\bin."
}

$env:PATH = "$env:USERPROFILE\.cargo\bin;$mingw;$env:PATH"
$target = "x86_64-pc-windows-gnu"
$env:CARGO_TARGET_X86_64_PC_WINDOWS_GNU_LINKER = "gcc"
$env:RUSTFLAGS = "-C target-feature=+crt-static"

Write-Host "=== Fenix Recover | Compilación Windows GNU ===" -ForegroundColor Cyan
Write-Host "MSYS2: $mingw"
gcc --version | Select-Object -First 1
windres --version | Select-Object -First 1
cargo --version
rustup target add $target
if ($LASTEXITCODE -ne 0) { Fail "No se pudo instalar el target $target." }

Write-Host ""
Write-Host "=== Compilando Fenix Recover ===" -ForegroundColor Cyan
cargo build --release --target $target
if ($LASTEXITCODE -ne 0) {
    Fail "La compilación falló. Revisa el primer error que aparece arriba."
}

$app = Join-Path $root "target\$target\release\fenix-recover.exe"
if (-not (Test-Path $app)) { Fail "No se encontró el ejecutable generado: $app" }

$dist = Join-Path $root "dist"
New-Item -ItemType Directory -Path $dist -Force | Out-Null
$final = Join-Path $dist "Fenix-Recover.exe"
Copy-Item $app $final -Force
Copy-Item (Join-Path $root "README.md") $dist -Force

Write-Host ""
Write-Host "LISTO: $final" -ForegroundColor Green
Write-Host "El icono de Fenix Recover va incrustado en el .exe y en la ventana." -ForegroundColor Green
Write-Host "Abre Fenix-Recover.exe como administrador." -ForegroundColor Yellow
Start-Process explorer.exe $dist
