# Cuotas IA

Panel local en `http://127.0.0.1:8765/` con la cuota de IA que queda en Codex,
Antigravity y OpenCode Go. Reconstrucción del panel que se perdió con la
reinstalación de Windows del 26/09/2026.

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

El `.vbs` tiene el path al repo hardcodeado, así que si movés el repo, cambiás de
máquina o reinstalás Windows, doble clic en `autostart.bat`: lo vuelve a escribir
con el path actual.

Necesita Python 3 en el PATH (`py -3`).

## Qué muestra

- **Codex** — % restante de la ventana, fecha y tiempo hasta el reset, plan y el
  crédito de reset disponible si lo hay.
- **Antigravity** — Gemini y Claude/GPT, ventana semanal y de 5 h, con fecha y tiempo
  hasta cada reset.
- **OpenCode Go** — ventanas de 5 h, semanal y mensual, con la cuenta conectada.

Cuando una ventana **semanal o mensual** entra en su último 20 % y todavía queda
al menos 25 % de cuota, el panel la marca en ámbar con `usá la cuota` y muestra
un aviso `cuota por vencer` en la cabecera. Las ventanas de 5 h no se marcan:
resetean demasiado seguido.

## Cómo obtiene los datos

| Fuente | Cómo | Gasta cuota |
|---|---|---|
| Codex | `codex app-server` por stdio → `account/rateLimits/read` | no |
| Antigravity | `agy --print "/quota"` → TSV de 4 filas | no |
| OpenCode Go | `GET opencode.ai/zen/go/v1/usage` con la credencial de OpenCode Console | no |

Ninguna de las tres fuentes corre prompts ni escribe nada. No hay llamadas a BigQuery.

La credencial de OpenCode Go se lee de la base local de OpenCode
(`~/.local/share/opencode/opencode.db`, tabla `credential`), la misma que guarda
`/connect`. Si el panel dice que la credencial fue rechazada, hay que volver a
conectar OpenCode Go.

## Por qué hay cache

`agy` tarda ~22 s y el app-server de Codex ~10 s; OpenCode Go responde en menos
de un segundo. Las fuentes se consultan bajo demanda mediante el botón
`actualizar` (o en la primera carga si aún no hay datos) y el HTTP sirve el
snapshot en memoria, así que la navegación responde en milisegundos. No hay
lecturas automáticas periódicas.

Si una lectura falla, el panel conserva el último dato de esa fuente y avisa que no
se pudo actualizar. Las demás fuentes siguen mostrándose.

## Archivos

- `server.py` — server HTTP + los tres fetchers. Solo stdlib.
- `panel.html` — la interfaz.
- `assets/*.woff2` — JetBrains Mono, servida desde disco.
- `start.bat` — levanta y abre la pestaña.
- `toggle.bat` — prende el server en segundo plano o lo apaga si ya está corriendo.
- `autostart.bat` — escribe el `.vbs` de la carpeta Startup (arranque al iniciar sesión).
