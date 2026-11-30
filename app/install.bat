@echo off
rem Cuotas IA en la barra - compila, instala y deja el arranque automatico.
rem Doble clic. Volver a correrlo despues de cambiar el codigo.
setlocal
cd /d "%~dp0"

where cargo >nul 2>&1 || (echo Falta Rust: https://rustup.rs & pause & exit /b 1)
cargo build --release || (echo Fallo la compilacion. & pause & exit /b 1)

set "DEST=%LOCALAPPDATA%\cuotas-ia-bar"
if not exist "%DEST%" mkdir "%DEST%"
taskkill /IM cuotas-ia-bar.exe /F >nul 2>&1
rem el exe queda tomado unos instantes despues del kill: esperar antes de copiar
powershell -NoProfile -Command "Wait-Process -Name cuotas-ia-bar -Timeout 15 -ErrorAction SilentlyContinue"
for /l %%i in (1,1,10) do (
  copy /y "target\release\cuotas-ia-bar.exe" "%DEST%\cuotas-ia-bar.exe" >nul 2>&1 && goto :ok
  timeout /t 1 /nobreak >nul
)
echo No se pudo copiar el exe: cerralo desde el administrador de tareas y reintenta.
pause
exit /b 1

:ok
set "VBS=%APPDATA%\Microsoft\Windows\Start Menu\Programs\Startup\cuotas-ia-bar.vbs"
> "%VBS%" echo Set sh = CreateObject("WScript.Shell")
>>"%VBS%" echo sh.Run """%DEST%\cuotas-ia-bar.exe""", 0, False

start "" "%DEST%\cuotas-ia-bar.exe"
echo.
echo Listo: la tira queda al lado de la bandeja y arranca sola al iniciar sesion.
echo Para desinstalarla: borrar "%VBS%" y "%DEST%".
pause
