---
name: Cuotas IA
description: Panel de una sola mirada con la cuota restante de Codex, Antigravity y OpenCode Go en gramática de terminal.
colors:
  bg: "#0c0e0d"
  surface: "#101312"
  surface-2: "#151917"
  track: "#1b201e"
  line: "#232927"
  line-strong: "#39413d"
  text: "#d9dfdb"
  text-dim: "#949c97"
  ok: "#5fd39a"
  warn: "#e3b341"
  bad: "#f0715c"
  usage-idle: "#3f6f5b"
  path-blue: "#79a9d4"
  error-border: "#4a2b25"
  error-text: "#e8b0a4"
typography:
  display:
    fontFamily: "JetBrains Mono, ui-monospace, Consolas, Cascadia Mono, monospace"
    fontSize: "clamp(3rem, 7.5vw, 5.2rem)"
    fontWeight: 700
    lineHeight: 0.86
    letterSpacing: "-0.045em"
  title:
    fontFamily: "JetBrains Mono, ui-monospace, Consolas, Cascadia Mono, monospace"
    fontSize: "clamp(1.7rem, 4vw, 2.3rem)"
    fontWeight: 700
    lineHeight: 1.05
    letterSpacing: "-0.04em"
  section:
    fontFamily: "JetBrains Mono, ui-monospace, Consolas, Cascadia Mono, monospace"
    fontSize: "14px"
    fontWeight: 700
    lineHeight: 1.2
    letterSpacing: "0.14em"
  body:
    fontFamily: "JetBrains Mono, ui-monospace, Consolas, Cascadia Mono, monospace"
    fontSize: "15px"
    fontWeight: 400
    lineHeight: 1.5
  label:
    fontFamily: "JetBrains Mono, ui-monospace, Consolas, Cascadia Mono, monospace"
    fontSize: "13px"
    fontWeight: 400
    lineHeight: 1.5
rounded:
  sm: "2px"
  md: "3px"
  lg: "6px"
spacing:
  sm: "8px"
  md: "16px"
  lg: "22px"
  xl: "30px"
components:
  button-refresh:
    backgroundColor: "{colors.surface-2}"
    textColor: "{colors.text}"
    typography: "{typography.label}"
    rounded: "{rounded.md}"
    padding: "6px 14px"
  button-refresh-hover:
    backgroundColor: "#1e2523"
    textColor: "{colors.text}"
    rounded: "{rounded.md}"
    padding: "6px 14px"
  status-dot:
    size: "7px"
    backgroundColor: "{colors.text-dim}"
  meter:
    backgroundColor: "{colors.track}"
    height: "14px"
    rounded: "{rounded.sm}"
  quota-bar:
    backgroundColor: "{colors.track}"
    height: "7px"
    rounded: "{rounded.sm}"
  usage-track:
    backgroundColor: "{colors.track}"
    height: "6px"
    rounded: "{rounded.sm}"
  state-box:
    backgroundColor: "{colors.surface}"
    textColor: "{colors.text-dim}"
    rounded: "{rounded.md}"
    padding: "16px"
  credit-card:
    backgroundColor: "{colors.surface}"
    rounded: "{rounded.md}"
    padding: "14px 16px"
---

# Design System: Cuotas IA

## Overview

**Creative North Star: "La Lectura de Reojo"**

El panel existe para abrirse, leerse y cerrarse: cuánta cuota resta de Codex, de Antigravity y de OpenCode Go, la fecha y el tiempo hasta cada reset, y nada más. Responde en la gramática de una terminal —fondo plano, tipografía monoespaciada, reglas de 1 px— y no en la de un dashboard. Rechaza explícitamente la grilla de tarjetas iguales con número grande y etiqueta chica que esta categoría entrega por defecto.

La densidad es alta sin ruido: las cuotas entran en dos columnas (`1.45fr / 1fr`) sin scroll a 1440×800 y 500×800; Codex y OpenCode Go comparten la columna izquierda y Antigravity ocupa la derecha. La tabla de uso diario sigue debajo y puede requerir scroll. La jerarquía la marca el tamaño tipográfico y el color semántico, no las cajas. El color solo aparece donde hay dato: verde, ámbar o rojo según el porcentaje restante; el resto de la pantalla es carbón y gris.

La única animación con intención es el llenado de cada barra (850 ms, ease-out exponencial, arrancando desde el último valor pintado —nunca desde cero—) más el caret de la status line. Todo lo demás se mueve solo para confirmar estado: hover de fila, transición del botón, pulso del indicador busy.

**Key Characteristics:**

- JetBrains Mono (400/700) como única cara, con `tabular-nums` en todo el documento.
- Fondo plano `#0c0e0d`: sin gradientes, sin glow, sin sombras, sin blur.
- Color solo en dato, codificado por semáforo: ≥60 % verde, 30–59 % ámbar, <30 % rojo.
- Separación por reglas de 1 px; la profundidad es un cambio de tono de fondo, nunca una sombra.
- Una sola cifra display por pantalla (el % restante de Codex).
- Las cuotas se leen lado a lado; el layout se apila recién a 460 px.
- Foco visible siempre: anillo verde de 2 px con offset de 3 px.

## Colors

La paleta es carbón neutro para todo lo que no es dato, y un semáforo de tres estados para todo lo que lo es.

### Señal

- **Verde Señal** (#5fd39a): estado "actualizado" del dot, foco, caret, prompt `francisco@desktop`, y el relleno de barra cuando el % restante es ≥60. Es el color primario del sistema.
- **Ámbar Aviso** (#e3b341): % restante entre 30 y 59, vencimiento de créditos de reset, y el `code` dentro de las cajas de estado.
- **Rojo Límite** (#f0715c): % restante bajo 30, dot de "parcial/caído".

### Neutral

- **Carbón Plano** (#0c0e0d): fondo de página y de la pista del scrollbar.
- **Grafito** (#101312): superficie de tarjetas (crédito, estado) y hover de filas de tabla.
- **Grafito Alzado** (#151917): fondo del botón "refrescar".
- **Pista Oscura** (#1b201e): pista de todas las barras, siempre bajo un relleno de color.
- **Hilo Ceniza** (#232927): reglas internas —separadores de fila, bordes de tabla, divisor bajo el heading.
- **Hilo Firme** (#39413d): reglas estructurales —bajo la cabecera y sobre el pie— y borde del botón.
- **Marfil de Consola** (#d9dfdb): texto principal, cifras, valores.
- **Gris Consola** (#949c97): metadatos, rótulos, escalas, texto secundario.

### Auxiliares

- **Verde Apagado** (#3f6f5b): relleno de la tabla de uso diario en reposo; al hacer hover de fila sube a Verde Señal.
- **Azul Ruta** (#79a9d4): la ruta `~/cuotas-ia` de la status line. Único azul del sistema, no se extiende a ningún otro elemento.
- **Borde Quemado** (#4a2b25) y **Rojo Pálido** (#e8b0a4): borde y texto de la caja de error.

### Named Rules

**La Regla del Semáforo.** El color codifica el % restante, no decora: verde desde 60, ámbar de 30 a 59, rojo por debajo de 30. Un elemento coloreado sin dato detrás —título, borde, ícono— viola la regla.

## Typography

**Display Font:** JetBrains Mono (fallback: `ui-monospace, Consolas, Cascadia Mono, monospace`)
**Body Font:** JetBrains Mono (la misma, es la única del sistema)

**Character:** monoespaciada única en 400 y 700, auto-hosteada en woff2. La personalidad la dan el tracking negativo en las cifras grandes, el `tabular-nums` que alinea columnas de porcentaje, y los headings de sección en minúsculas con `letter-spacing` amplio.

### Hierarchy

- **Display** (700, `clamp(3rem, 7.5vw, 5.2rem)`, lh 0.86, ls −0.045em): el % restante de Codex con su sufijo `% restante` en 0.3em regular. Pieza única de la pantalla.
- **Title** (700, `clamp(1.7rem, 4vw, 2.3rem)`, lh 1.05, ls −0.04em): `Cuotas IA` en la cabecera.
- **Section** (700, 14 px, ls 0.14em, `lowercase`): `codex`, `opencode go`, `antigravity`, `uso diario`; cada uno cierra con una regla de 1 px que llena el sobrante.
- **Body** (400, 15 px, lh 1.5, `tabular-nums`): texto corrido y cifras; baja a 14 px bajo 520 px.
- **Label** (400, 11.5–13 px): `head-meta`, `row-sub`, `meter-scale`, `dt` de datos de cuenta, encabezados de tabla (11.5 px, ls 0.06em) y captions (12 px).

### Named Rules

**La Regla de la Cifra Única.** Solo un elemento de la pantalla usa el tamaño display. Si una segunda cuota creciera al mismo tamaño, el layout se apila antes que admitir dos cifras gigantes compitiendo.

## Layout

Marco de `max-width: 1180px` centrado con padding `34px 28px 26px`. La cabecera es un flex (`h1` + meta con dot + botón) separada por regla `line-strong`; la status line tipo prompt ocupa el ancho de las dos columnas entre las cuotas y la tabla de uso diario, separada por otra regla `line-strong`.

El cuerpo es una grilla de dos columnas `1.45fr / 1fr` con `gap: 0 30px`: la columna izquierda apila Codex (lectura grande + meter + datos de cuenta) y OpenCode Go (filas con barra para 5 h, semanal y mensual); Antigravity ocupa la derecha (filas con barra por modelo/ventana). La status line y la sección `uso diario` ocupan `grid-column: 1 / -1`; la tabla lleva `margin-top: 32px` y regla superior propia.

Ritmo de espaciado: 22 px entre grupos internos, 26 px entre secciones apiladas, 16 px bajo la cabecera, 11 px de padding por fila de datos.

Breakpoints observados: 820 px (padding del marco), 640 px (gap de grilla a 22 px), 520 px (tipografía compacta: body 14 px, figure 2.7rem, meter 11 px, se colapsa la descripción de crédito), **460 px (apilado a una columna con gap 26 px** — es el punto donde las cuotas dejan de leerse lado a lado y por eso está casi pegado al mínimo soportado de 500 px).

## Elevation & Depth

El sistema no tiene sombras. La profundidad se construye con tres recursos: cambio de tono de fondo (`bg` → `surface` → `surface-2`), reglas de 1 px, y `overflow: hidden` en las pistas de barra que recortan el relleno. No hay `box-shadow`, `filter: blur`, ni `backdrop-filter` en ninguna regla del archivo.

### Shadow Vocabulary

No aplica: cero tokens de sombra.

### Named Rules

**La Regla del Plano.** Las superficies están planas en reposo. Si algo necesita destacar, sube un tono de fondo o se separa con una regla; nunca con sombra.

## Shapes

Radios de 2 px para lo que mide dato (`.meter`, `.bar`, `.track` y el anillo de foco), 3 px para lo que contiene (botón, `.credit`, `.state-box`), `50%` solo para los dots de estado de 7 px, y 6 px únicamente en el thumb del scrollbar —ambos elementos del chrome del navegador, no del contenido. No hay ningún radio mayor a 6 px en el sistema.

Bordes: siempre `1px solid`, en `line` para repetirse y en `line-strong` para marcar estructura (cabecera, pie, botón). Las barras no tienen borde propio: la pista es fondo y el recorte lo hace `overflow: hidden`.

### Named Rules

**La Regla del Radio de Dato.** Lo que representa una medida lleva 2 px; lo que contiene información lleva 3 px; nada del contenido supera los 6 px.

## Components

### Buttons

- **Shape:** radius 3 px, padding `6px 14px`, 13 px.
- **Primary (único: "refrescar"):** fondo `surface-2`, texto `text`, borde 1 px `line-strong`.
- **Hover:** fondo `#1e2523` con borde `#4c5751`; **Active:** fondo `#0f1211`. Transición de 160 ms ease sobre background, border y color.
- **Disabled:** `opacity: .45` y `cursor: progress` —es el estado busy del refresco manual.

### Status Dot

- **Shape:** círculo de 7 px (`border-radius: 50%`), acompañando al headline.
- **States:** `live` verde, `busy` ámbar con `pulse` de 1.1 s, `down` rojo, reposo gris `text-dim`.

### Meter (signature)

- **Shape:** 14 px de alto (11 px bajo 520 px), fondo `track`, borde 1 px `line`, radio 2 px, `overflow: hidden`.
- **Fill:** relleno sólido en el color del semáforo, animado con `transform: scaleX` desde el último valor conocido —`transform-origin: left center`, transición `transform .85s cubic-bezier(.16,1,.3,1)`; **nunca se anima `width`**.
- **Escala:** `0 · 50 · 100` debajo, 11.5 px en `text-dim`.

### Quota Rows (Antigravity y OpenCode Go)

- **Shape:** grilla `1fr auto` con padding `11px 0` y regla inferior `line`; la barra ocupa `grid-column: 1 / -1`.
- **Value:** 15 px bold alineado a la derecha, coloreado por el semáforo.
- **Reset:** fecha corta y contador `d/h/m` en dos líneas secundarias; se recalcula con cada lectura del panel, cada 15 s.
- **Bar:** 7 px, pista `track`, relleno del mismo color del value.

### Usage Table

- **Shape:** `border-collapse`, filas con regla `line`, hover a fondo `surface` en 140 ms.
- **Inline track:** 6 px, relleno `usage-idle`; con hover de fila el relleno sube a `ok`.
- **Detalle:** un día con uso mínimo pinta 0.6 % (≈4 px) para dejar trazo; nunca se oculta por completo.

### State Boxes / Credit Card

- **Shape:** radio 3 px, fondo `surface`, borde 1 px `line`, padding 14–16 px.
- **Error variant:** borde `error-border`, texto `error-text`, `code` en `warn`.
- **Credit:** título bold 13.5 px, descripción 12.5 px `text-dim`, vencimiento con la fecha en `warn`.

### Status Line (signature)

- **Shape:** bajo las cuotas y antes de uso diario, a ancho completo, flex con gap 18 px, 12.5 px y regla superior `line-strong`.
- **Anatomía:** prompt `francisco@desktop` en `ok` + `:` + ruta `~/cuotas-ia` en `path-blue` + `$` + comando en `text` + caret de 8×15 px en `ok` parpadeando con `steps(1,end)` cada 1.06 s.

### Shared Fill Behavior

Las tres familias de barras (meter de Codex, tracks de uso diario, bars de Antigravity) comparten la función `fill()` con claves estables `data-k`: el estado de porcentaje vive fuera del DOM en `lastPct` + `localStorage` (`cuotas.lastPct`), de modo que un render o un F5 retoma la animación desde el último valor pintado y no arranca de cero.

## Do's and Don'ts

### Do:

- **Do** colorear solo datos: el semáforo 60/30 sobre el % restante, en cualquier barra, cifra o dot nuevo.
- **Do** separar secciones con reglas de 1 px (`line` para repetirse, `line-strong` para cabecera y pie).
- **Do** animar el llenado de barras con `transform: scaleX` y `transition: transform .85s cubic-bezier(.16,1,.3,1)`, persistiendo el valor previo en `data-k`/`localStorage`.
- **Do** mantener JetBrains Mono como única familia, `font-variant-numeric: tabular-nums` en el body y `es-AR` en todos los formatos numéricos y de fecha.
- **Do** conservar las cuotas lado a lado hasta 460 px, con la tabla de uso diario a ancho completo debajo.
- **Do** respetar `prefers-reduced-motion`: toda animación colapsa a 0.001 ms.

### Don't:

- **Don't** agregar gradientes, glow, sombras ni `backdrop-filter`; la profundidad es tono y regla de 1 px.
- **Don't** introducir una segunda tipografía ni tamaños display fuera de la lectura principal.
- **Don't** colorear títulos, bordes o íconos que no lleven dato detrás.
- **Don't** transicionar `width` en ninguna barra: el llenado va por `transform`.
- **Don't** caer en la grilla de tarjetas iguales con número grande y etiqueta chica.
- **Don't** dejar una barra en 0 % invisible cuando tiene valor: el mínimo visible es 0.6 %.
