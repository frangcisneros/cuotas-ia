# Cuotas IA

Panel local en `http://127.0.0.1:8765/` con la cuota de IA que queda en
Antigravity y OpenCode Go. Reconstrucción del panel que se perdió con la
reinstalación de Windows del 26/09/2026.

## App en la bandeja (Rust)

`app/` es la versión nativa: dos íconos en el área de notificación, sin ventana ni
navegador.

- Doble clic en `app\install.bat`: compila, copia el exe a
  `%LOCALAPPDATA%\cuotas-ia-bar\` y lo deja arrancando solo al iniciar sesión.
- Cada ícono muestra un límite: **OpenCode en blanco**, **Antigravity con los cuatro
  colores de Google**. La parte gastada queda al 35 % de opacidad, así se lee el
  nivel sin que el ícono se vea cortado.
- **Clic** en un ícono abre el selector de ese ícono: elegís cuál de los 5 límites
  muestra (3 de OpenCode Go, 2 de Antigravity Gemini). Se elige uno solo por ícono.
- **Clic derecho**: actualizar / salir. El tooltip de cada ícono dice la fuente, el
  % exacto y el tiempo al reset.

La primera vez Windows manda los íconos nuevos al cajón (`^`): arrastralos a la barra
una vez y quedan ahí.

Config: `%APPDATA%\cuotas-ia-bar\config.json` (los dos límites elegidos).
Para desinstalarla: borrar el `.vbs` de la carpeta Startup y la carpeta
`%LOCALAPPDATA%\cuotas-ia-bar\`.

Refresco: OpenCode Go cada 60 s; Antigravity cada 10 min y **solo si hay un límite
de Antigravity entre los dos elegidos** (si no, `agy.exe` no se ejecuta nunca).
Ninguna consulta gasta cuota. En reposo: ~3 MB privados, ~15 MB de working set, 0 %
de CPU y un exe de 2,4 MB.

```
cd app
cargo run --release
```

Para sumar un proveedor nuevo (otra API de cuota), los pasos están en
[`app/AGREGAR-PROVEEDOR.md`](app/AGREGAR-PROVEEDOR.md).

## Correr (panel web)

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

Dos columnas parejas, sin cifra grande:

- **Antigravity** — Gemini y Claude/GPT, ventana semanal y de 5 h, con fecha y tiempo
  hasta cada reset.
- **OpenCode Go** — ventanas de 5 h, semanal y mensual, con la cuenta conectada.

Cuando una ventana **semanal o mensual** de Antigravity entra en su último 20 % y
todavía queda al menos 25 % de cuota, el panel la marca en ámbar con `usá la cuota` y
muestra un aviso `cuota por vencer` en la cabecera. En OpenCode Go solo avisa la
ventana **mensual**; la semanal y la de 5 h no se marcan.

## Cómo obtiene los datos

| Fuente | Cómo | Gasta cuota |
|---|---|---|
| Antigravity | `agy --print "/quota"` → TSV de 4 filas | no |
| OpenCode Go | `GET opencode.ai/zen/go/v1/usage` con la credencial de OpenCode Console | no |

Ninguna de las dos fuentes corre prompts ni escribe nada.

La credencial de OpenCode Go se lee de la base local de OpenCode
(`~/.local/share/opencode/opencode.db`, tabla `credential`), la misma que guarda
`/connect`. Si el panel dice que la credencial fue rechazada, hay que volver a
conectar OpenCode Go.

## Por qué hay cache

`agy` tarda ~22 s; OpenCode Go responde en menos de un segundo. Las fuentes se
consultan bajo demanda mediante el botón `actualizar` (o en la primera carga si aún
no hay datos) y el HTTP sirve el snapshot en memoria, así que la navegación responde
en milisegundos. No hay lecturas automáticas periódicas.

Si una lectura falla, el panel conserva el último dato de esa fuente y avisa que no
se pudo actualizar. La otra fuente sigue mostrándose.

## Archivos

- `server.py` — server HTTP + los dos fetchers. Solo stdlib.
- `panel.html` — la interfaz.
- `assets/*.woff2` — JetBrains Mono, servida desde disco.
- `app/` — la tira nativa en Rust (egui) + `install.bat`.
- `start.bat` — levanta y abre la pestaña del panel web.
- `toggle.bat` — prende el server en segundo plano o lo apaga si ya está corriendo.
- `autostart.bat` — escribe el `.vbs` de la carpeta Startup (arranque al iniciar sesión).
