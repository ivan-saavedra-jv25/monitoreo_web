# monitoreo_web (Rust)

Reescritura del backend en Rust, con una interfaz de consola interactiva estilo `htop` (ratatui).
Mantiene la API del backend Flask (`/websites`) y el mismo esquema SQLite, así que el dashboard React sigue funcionando.

## Uso

```bash
cd rust
cargo run --release                 # TUI + API en :5000
cargo run --release -- --headless   # solo API (sin TUI)
# opciones: --port 5000  --db monitoreo.db  --interval 30
```

Para reutilizar la base existente: `--db ../backend/instance/database.db`.

## Teclas (TUI)

| Tecla | Acción |
|---|---|
| `↑/↓`, `j/k`, PgUp/PgDn, `g/G` | Moverse |
| `F2` / `a` | Agregar sitio |
| `F3` / `/` | Filtrar por URL (Esc limpia) |
| `F5` / `r` | Refrescar ahora (además hay auto-refresh) |
| `F6` / `s` | Cambiar columna de orden; `F7` / `i` invierte |
| `F9` / `d` | Eliminar (pide confirmación) |
| `F10` / `q` / `Ctrl+C` | Salir |

## API

`GET /websites`, `POST /websites {"url": ...}`, `PUT /websites` (re-chequea estado/latencia), `DELETE /websites/{id}`.

## Notas

- `.cl` se consulta en NIC Chile (scraping); el resto por WHOIS directo (puerto 43, vía IANA).
- Tests: `cargo test`.
