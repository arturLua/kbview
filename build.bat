@echo off
setlocal
REM ====== CONFIGURE AQUI: nome do .exe gerado (campo "name" do Cargo.toml) ======
set EXE_NAME=kbview
set VERSION=0.1.0

echo.
echo === Compilando (release)... ===
cargo build --release
if errorlevel 1 (
    echo.
    echo ERRO na compilacao.
    pause
    exit /b 1
)

echo.
echo === Montando a pasta de distribuicao... ===
if exist dist rmdir /s /q dist
mkdir dist\kbview
copy /y "target\release\%EXE_NAME%.exe" "dist\kbview\kbview.exe" >nul
if errorlevel 1 (
    echo.
    echo ERRO: nao achei target\release\%EXE_NAME%.exe. Confira EXE_NAME neste arquivo.
    pause
    exit /b 1
)
if exist LEIA-ME.txt copy /y LEIA-ME.txt dist\kbview\ >nul

echo.
echo === Gerando o .zip... ===
powershell -NoProfile -Command "Compress-Archive -Path 'dist\kbview' -DestinationPath 'dist\kbview-%VERSION%.zip' -Force"

echo.
echo === SHA-256 do zip (para divulgar junto) ===
certutil -hashfile "dist\kbview-%VERSION%.zip" SHA256

echo.
echo Pronto: dist\kbview-%VERSION%.zip
pause
