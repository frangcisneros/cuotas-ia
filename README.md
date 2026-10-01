# Cuotas IA

Panel local en `http://127.0.0.1:8765/` con la cuota de IA que queda en Codex y en
Antigravity. Reconstrucción del panel que se perdió con la reinstalación de Windows
del 26/09/2026.

## Correr

Doble clic en `toggle.bat`: si el server está apagado lo prende en segundo plano
(ventana oculta) y si está corriendo lo apaga. También levanta y abre la pestaña
`start.bat`, o desde una terminal:

```
py -3 server.py
```

Opciones: `server.py --port 9000`. El server se queda corriendo hasta que lo apagues
o reinicies la PC: no consulta las fuentes automáticamente en segundo plano; solo
responde las peticiones HTTP y actualiza cuando se presiona el botón.

## Arranque automático

Al iniciar sesión de Windows el server ya está corriendo, sin ventana: hay un
`cuotas-ia.vbs` en la carpeta Startup
(`%APPDATA%\Microsoft\Windows\Start Menu\Programs\Startup`) que lo levanta con
`py -3 server.py` y ventana oculta. No abre el browser.

Si movés el repo o cambiás de máquina hay que rehacerlo: el `.vbs` tiene el path
al repo hardcodeado.

## Qué muestra

- **Codex** — % restante de la ventana, fecha y tiempo hasta el reset, plan, tokens por día y el
  crédito de reset disponible si lo hay.
- **Antigravity** — Gemini y Claude/GPT, ventana semanal y de 5 h, con fecha y tiempo
  hasta cada reset.

## Cómo obtiene los datos

| Fuente | Cómo | Gasta cuota |
|---|---|---|
| Codex | `codex app-server` por stdio → `account/rateLimits/read` y `account/usage/read` | no |
| Antigravity | `agy --print "/quota"` → TSV de 4 filas | no |

Ninguna de las dos fuentes corre prompts ni escribe nada. No hay llamadas a BigQuery.

## Por qué hay cache

`agy` tarda ~22 s y el app-server de Codex ~10 s. Las fuentes se consultan bajo demanda
mediante el botón `actualizar` (o en la primera carga si aún no hay datos) y el HTTP sirve
el snapshot en memoria, así que la navegación responde en milisegundos. No hay lecturas
automáticas periódicas.

Si una lectura falla, el panel conserva el último dato de esa fuente y avisa que no
se pudo actualizar. La otra fuente sigue mostrándose.

## Archivos

- `server.py` — server HTTP + los dos fetchers. Solo stdlib.
- `panel.html` — la interfaz.
- `assets/*.woff2` — JetBrains Mono, servida desde disco.
- `start.bat` — levanta y abre la pestaña.
- `toggle.bat` — prende el server en segundo plano o lo apaga si ya está corriendo.
