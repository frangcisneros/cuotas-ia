# Cómo sumar otro proveedor

La app tiene un catálogo fijo de límites y un fetcher por fuente. Sumar un proveedor
son cinco lugares en `app/src/main.rs`, todos marcados abajo. El ejemplo agrega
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

Y su color en `icon_for`, donde se decide cómo se dibuja el ícono:

```rust
let (col, alpha) = match src {
    Src::Oc => (WHITE, ...),
    Src::Agy => { /* cuatro colores de Google por cuadrante */ }
    Src::Ds => ([0.35, 0.55, 1.0], ...), // RGB 0..1
};
```

Si querés un ícono multicolor, el de Antigravity es el ejemplo: elige el color según
el ángulo `a` (0..360, arrancando arriba y en sentido horario) y usa `GOOGLE[q]`.

## 2. El catálogo (`const CATALOG`)

Una entrada por cada límite que el usuario pueda elegir mostrar. El `id` es la clave
que viaja por todos lados; el `name` es lo que se lee en el popover.

```rust
const CATALOG: [Meta; 6] = [        // <- cambiar la cantidad
    ...
    Meta { id: "ds-week", src: Src::Ds, name: "semanal" },
];
```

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
agregá `Msg::Ds(r) => r`.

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
    std::thread::sleep(Duration::from_secs(1));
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

`rows_layout()` arma las filas en orden de catálogo y hoy corta con `if i == 3`
(para dejar aire entre grupos). Con un grupo nuevo, ese corte pasa a ser
`if CATALOG[i].src != CATALOG[i - 1].src { y += 20; }`, que es más sano y no depende
de cuántos límites tenga cada fuente.

`draw_popover` dibuja los títulos de grupo con un array fijo:

```rust
for (gi, src) in [Src::Oc, Src::Agy].iter().enumerate() {
    let gy = if gi == 0 { 44 } else { 146 };
```

Agregá `Src::Ds` al array y su `gy` (el anterior + filas * 28 + 20).

Por último, el alto: `const H: i32 = 262`. Cada fila nueva son **28 px** y cada grupo
nuevo **20 px** más. El pie se dibuja relativo a `H`, así que se acomoda solo.

## Checklist

- [ ] `Src` + color en `icon_for` + `source_name`
- [ ] `CATALOG` (y su tamaño `[Meta; N]`)
- [ ] `values: [Option<Value>; N]` y `[None; N]`
- [ ] fetcher con `pct` restante y `reset` epoch
- [ ] `Msg` + `apply`
- [ ] worker con intervalo y gate por `slots`
- [ ] grupo en `draw_popover` + `H`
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
