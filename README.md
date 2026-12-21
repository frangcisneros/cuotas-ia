# Cuotas IA

App nativa de Windows en la bandeja del sistema: dos íconos que muestran cuánta cuota de IA queda en OpenCode Go y Antigravity. No tiene panel web, ventana ni navegador.

## Uso

- **Doble clic en `app\install.bat`**: compila, copia el exe a `%LOCALAPPDATA%\cuotas-ia-bar\` y lo deja arrancando solo al iniciar sesión.
- **Íconos**: cada uno muestra un límite elegido. **OpenCode** en blanco y **Antigravity** con los cuatro colores de Google; la parte gastada queda tenue para leer el nivel sin cortar el ícono.
- **Pasar el mouse**: abre un gráfico con el historial del límite elegido y la predicción según el ritmo de uso: cuándo se gastaría o si no se gasta antes del reset.
- **Clic**: abre el mismo gráfico junto al selector del ícono. Hay 5 límites disponibles (3 de OpenCode Go y 2 de Antigravity Gemini) y se elige uno por ícono.
- **Clic derecho**: actualizar / salir.

La primera vez Windows puede mandar los íconos nuevos al cajón (`^`): arrastralos a la barra una vez y quedan ahí.

Config: `%APPDATA%\cuotas-ia-bar\config.json` (los dos límites elegidos).
Historial: `%USERPROFILE%\.local\state\cuotas-ia\history.db`.
Para desinstalarla: borrar `cuotas-ia-bar.vbs` de la carpeta Startup y la carpeta `%LOCALAPPDATA%\cuotas-ia-bar\`.

## Datos y consumo

| Fuente | Cómo | Gasta cuota |
|---|---|---|
| Antigravity | `agy --print "/quota"` → TSV | no |
| OpenCode Go | `GET opencode.ai/zen/go/v1/usage` con la credencial de OpenCode | no |

La credencial de OpenCode Go se lee de `~/.local/share/opencode/opencode.db` (tabla `credential`), la misma que guarda `/connect`.

Refresco: OpenCode Go cada 60 s; Antigravity cada 10 min y **solo si hay un límite de Antigravity entre los dos elegidos** (si no, `agy.exe` no se ejecuta nunca). La app guarda su propio historial en `history.db`. Ninguna consulta gasta cuota.

En reposo: ~4 MB privados, ~22 MB de working set, 0 % de CPU, sin sondeos a la bandeja mientras el mouse no se mueve. Exe de ~2,6 MB.

## Compilar

```
cd app
cargo run --release
```

Usa solo Win32 + GDI+ (sin dependencias de UI externas). Para sumar un proveedor nuevo, los pasos están en [`app/AGREGAR-PROVEEDOR.md`](app/AGREGAR-PROVEEDOR.md).

## Archivos

- `app/src/main.rs` — app completa: íconos de bandeja, fetchers, historial, predicción y popovers.
- `app/Cargo.toml` / `app/Cargo.lock` — dependencias.
- `app/install.bat` — compila, instala y crea el arranque automático.
- `app/AGREGAR-PROVEEDOR.md` — guía para agregar otra fuente.
