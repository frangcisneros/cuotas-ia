# Cuotas IA

Panel local en `http://127.0.0.1:8765/` con la cuota de IA que queda en Codex y en
Antigravity. Reconstrucción del panel que se perdió con la reinstalación de Windows
del 26/09/2026.

## Correr

Doble clic en `toggle.bat`: si el server está apagado lo prende en segundo plano
(ventana oculta) y si está corriendo lo apaga. También levanta y abre la pestaña
`start.bat`, o desde una terminal:

```
"C:\Program Files\Python314\python.exe" server.py
```

Opciones: `server.py --port 9000`. El server se queda corriendo hasta que lo apagues
o reinicies la PC: solo consulta las dos fuentes cada 120 s, en el resto del tiempo
no hace nada.

## Qué muestra

- **Codex** — % restante de la ventana, fecha de reset, plan, tokens por día y el
  crédito de reset disponible si lo hay.
- **Antigravity** — Gemini y Claude/GPT, ventana semanal y de 5 h, con su fecha de
  reset.

## Cómo obtiene los datos

| Fuente | Cómo | Gasta cuota |
|---|---|---|
| Codex | `codex app-server` por stdio → `account/rateLimits/read` y `account/usage/read` | no |
| Antigravity | `agy --print "/quota"` → TSV de 4 filas | no |

Ninguna de las dos fuentes corre prompts ni escribe nada. No hay llamadas a BigQuery.

## Por qué hay cache

`agy` tarda ~22 s y el app-server de Codex ~10 s. Las dos fuentes se consultan en un
hilo de fondo cada 120 s y el HTTP sirve el snapshot en memoria, así que la página
responde en milisegundos. El botón `refrescar` fuerza una lectura nueva.

Si una fuente se cae, la otra sigue mostrándose y el error aparece en su bloque.

## Archivos

- `server.py` — server HTTP + los dos fetchers. Solo stdlib.
- `panel.html` — la interfaz.
- `assets/*.woff2` — JetBrains Mono, servida desde disco.
- `start.bat` — levanta y abre la pestaña.
- `toggle.bat` — prende el server en segundo plano o lo apaga si ya está corriendo.
