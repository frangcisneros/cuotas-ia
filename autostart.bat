@echo off
rem Cuotas IA - instala el arranque automatico: el server se levanta solo al
rem iniciar sesion, sin ventana. Correr de nuevo si moves el repo de carpeta.
setlocal
set "VBS=%APPDATA%\Microsoft\Windows\Start Menu\Programs\Startup\cuotas-ia.vbs"
> "%VBS%" echo Set sh = CreateObject("WScript.Shell")
>>"%VBS%" echo sh.CurrentDirectory = "%~dp0."
>>"%VBS%" echo sh.Run "cmd.exe /c py -3 server.py", 0, False
echo Listo: el server arranca solo al iniciar sesion.
echo %VBS%
pause
