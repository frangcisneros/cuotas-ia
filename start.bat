@echo off
rem Cuotas IA - levanta el panel y abre la pestana.
rem Doble clic. Para cerrar, cerrar esta ventana.
cd /d "%~dp0"
start "" http://127.0.0.1:8765/
"C:\Program Files\Python314\python.exe" server.py
pause
