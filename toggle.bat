@echo off
rem Cuotas IA - server on/off con doble clic.
rem Si el puerto 8765 esta escuchando, lo apaga. Si no, lo prende oculto
rem (sin ventana) y queda corriendo hasta que lo apagues o apagues la PC.
setlocal
cd /d "%~dp0"
set "PY=C:\Program Files\Python314\python.exe"
set "HOSTPORT=127.0.0.1:8765"

set "RUNNING="
for /f "tokens=5" %%p in ('netstat -ano ^| findstr LISTENING ^| findstr /c:"%HOSTPORT%"') do (
  set "RUNNING=1"
  taskkill /PID %%p /F >nul 2>&1
)

if defined RUNNING (
  echo Server apagado.
  goto :end
)

echo Prendiendo server en segundo plano...
del "server.log" 2>nul
del "server.err.log" 2>nul
powershell -NoProfile -Command "Start-Process -FilePath '%PY%' -ArgumentList 'server.py' -WorkingDirectory '%CD%' -WindowStyle Hidden -RedirectStandardOutput 'server.log' -RedirectStandardError 'server.err.log'"

rem el server puede tardar unos segundos en bindear el puerto
set /a TRIES=0
:waitport
timeout /t 1 /nobreak >nul
netstat -ano | findstr LISTENING | findstr /c:"%HOSTPORT%" >nul
if not errorlevel 1 goto :up
set /a TRIES+=1
if %TRIES% lss 10 goto :waitport
echo El server no abrio el puerto. Mirar server.err.log
goto :end

:up
echo Server corriendo en http://127.0.0.1:8765/

:end
pause
