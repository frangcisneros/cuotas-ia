# Cómo sumar otro proveedor

La app tiene un catálogo fijo de límites y un fetcher por fuente. Sumar un proveedor
son estos lugares en `app/src/main.rs`, todos marcados abajo. El ejemplo agrega
"DeepSeek" con una ventana semanal.

## 0. La regla de oro

Nunca consultar nada que gaste cuota. Solo endpoints de uso o de cuentas, como
`/zen/go/v1/usage` de OpenCode o `agy --print "/quota"`. Si el proveedor no expone
un endpoint de cuota, no hay nada que hacer acá.

## 1. La fuente (`enum Src`)

```rust
#[derive(Clone, Copy, PartialEq, Eq)]
enum Src {
    Oc,
    Agy,
    Ds, // nuevo
}
```

Y su color en `icon_for`, dentro del `match src` que decide el color de cada
submuestra del anillo (el alfa se calcula por cobertura; el color va recto):

```rust
let (col, alpha) = match src {
    Src::Oc => (
        if onboard { WHITE } else { spent_oc },
        if onboard { 1.0 } else { DIM_OC },
    ),
    Src::Agy => {
        let q = (a / 90.0) as usize % 4;
        (GOOGLE[q], if onboard { 1.0 } else { DIM })
    }
    Src::Ds => ([0.35, 0.55, 1.0], if onboard { 1.0 } else { DIM }), // RGB 0..1
};
```

Si querés un ícono multicolor, el de Antigravity es el ejemplo: elige el color según
el ángulo `a` (0..360, arrancando arriba y en sentido horario) y usa `GOOGLE[q]`.

## 2. El catálogo (`const CATALOG`) y el historial (`hist_key`)

Una entrada por cada límite que el usuario pueda elegir mostrar. El `id` es la clave
que viaja por todos lados; el `name` es lo que se lee en el popover.

```rust
const CATALOG: [Meta; 6] = [        // <- cambiar la cantidad
    ...
    Meta { id: "ds-week", src: Src::Ds, name: "semanal" },
];
```

En `hist_key(id)` agregá la terna `(provider, group, window)` que se usa como clave
en `history.db` y en el gráfico:

```rust
"ds-week" => Some(("deepseek", "DeepSeek", "semanal")),
```

El nombre de `window` tiene que contener un período que entienda `period_start`:
`5 horas` / `five hour`, `semanal` / `week`, o `mensual` / `month`. Si no lo
reconoce, el gráfico muestra "Sin fecha de reinicio".

## 3. El fetcher

Tiene que devolver `Result<Vec<Row>, String>` y respetar dos convenciones:

- `pct` es el porcentaje **que queda** (0..100). Si la API dice "used", restá de 100.
- `reset` es un epoch en segundos, o `None` si no hay reset real (agy devuelve
  1970-01-01 para las ventanas que no usás; por eso `epoch()` lo descarta).

```rust
fn deepseek() -> Result<Vec<Row>, String> {
    let key = env_dir("DEEPSEEK_API_KEY")?;
    let resp = ureq::get("https://api.deepseek.com/user/balance")
        .set("Authorization", &format!("Bearer {key}"))
        .set("User-Agent", "cuotas-ia/0.2")
        .call()
        .map_err(|e| format!("DeepSeek: {e}"))?;
    let body: serde_json::Value = serde_json::from_str(
        &resp.into_string().map_err(|e| e.to_string())?,
    )
    .map_err(|e| format!("DeepSeek devolvió algo inesperado: {e}"))?;

    let used = body["used_percent"].as_f64().unwrap_or(0.0);
    Ok(vec![Row {
        id: "ds-week",
        pct: (100.0 - used.clamp(0.0, 100.0)).round() as u8,
        reset: body["resets_at"].as_str().and_then(epoch),
    }])
}
```

Si es un CLI: `std::process::Command` con `creation_flags(0x0800_0000)`
(`CREATE_NO_WINDOW`) y un timeout, como `antigravity()`. Nunca dejes que un proceso
tarde más que el intervalo.

## 4. El worker

`Msg` y `apply`:

```rust
enum Msg {
    Oc(Result<Vec<Row>, String>),
    Agy(Result<Vec<Row>, String>),
    Ds(Result<Vec<Row>, String>),
}
```

En `apply` cada variante cae en el mismo `match` (hoy hace `Msg::Oc(r) => r`), así que
agregá `Msg::Ds(r) => r`. `apply` ya guarda muestras en `history.db` para todo id que
esté en `hist_key`.

En `spawn_workers`, un hilo más:

```rust
std::thread::spawn(move || {
    let mut ultima = Instant::now() - Duration::from_secs(9_000);
    loop {
        // solo consultar si el usuario tiene ese límite en alguno de los dos íconos
        let on = app().slots.iter().any(|s| s.starts_with("ds-"));
        if on && ultima.elapsed() >= Duration::from_secs(300) {
            let res = deepseek();
            ultima = Instant::now();
            if tx.send(Msg::Ds(res)).is_err() { return; }
        }
        std::thread::sleep(Duration::from_millis(500));
    }
});
```

Ese `if on` es lo que hace que un proveedor que no estás mirando cueste cero: si no
está elegido, no se ejecuta nunca.

## 5. El tamaño de los datos

```rust
struct App {
    values: [Option<Value>; 6], // <- uno por entrada del catálogo
    ...
}
```

y en el constructor `values: [None; 6]`.

## 6. El popover

`rows_layout()` arma las filas en orden de catálogo y hoy corta con `if i == 0`
(espacio del encabezado del primer grupo) e `if i == 3` (separación entre grupos).
Con un grupo nuevo, reemplazalo por un corte basado en `CATALOG[i].src !=
CATALOG[i - 1].src`, y agregá el encabezado del grupo en `draw_popover` junto a
`OPENCODE GO` y `ANTIGRAVITY`.

El alto es `const H: i32 = 584`; cada fila nueva suma `ROW_H` (28 px) y cada grupo
nuevo ~22 px más. El pie se dibuja relativo a `H`, así que se acomoda solo. El
gráfico se dibuja arriba del selector; no hay que tocarlo.

## Checklist

- [ ] `Src` + color en `icon_for` + `source_name`
- [ ] `CATALOG` (y su tamaño `[Meta; N]`) + `hist_key`
- [ ] `values: [Option<Value>; N]` y `[None; N]`
- [ ] fetcher con `pct` restante y `reset` epoch
- [ ] `Msg` + `apply`
- [ ] worker con intervalo y gate por `slots`
- [ ] filas y encabezado en `draw_popover` + `H`
- [ ] `cargo build --release` y probar los dos íconos

## Trampas conocidas

- **Porcentaje invertido**: casi todas las APIs devuelven "usado". El ícono dibuja lo
  que queda.
- **Reset en 1970**: si la ventana no existe, no inventes una fecha; `epoch()` ya
  devuelve `None` para valores menores a un día.
- **Procesos visibles**: cualquier CLI sin `CREATE_NO_WINDOW` hace parpadear una
  consola.
- **Intervalos**: OpenCode es un GET barato (60 s). Un CLI que tarda 20 s como `agy`
  no puede ir a 60 s: 10 minutos y solo si está elegido.
- **Historial**: si falta `hist_key`, el límite funciona en el ícono pero no guarda
  historial ni muestra gráfico.
