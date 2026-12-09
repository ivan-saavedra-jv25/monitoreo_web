mod api;
mod consulta;
mod db;
mod servicio;
mod tui;

use std::time::Duration;

const AYUDA: &str = "monitoreo_web — monitoreo de sitios y dominios (backend + TUI estilo htop)

Uso: monitoreo_web [opciones]
  --headless        Solo backend HTTP, sin interfaz de consola
  --port <n>        Puerto de la API (por defecto 5000)
  --db <ruta>       Base SQLite (por defecto monitoreo.db)
  --interval <seg>  Auto-refresh de la TUI (por defecto 30)
  -h, --help        Muestra esta ayuda";

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    let (mut headless, mut port, mut ruta, mut intervalo) = (false, 5000u16, "monitoreo.db".to_string(), 30u64);
    let mut args = std::env::args().skip(1);
    while let Some(a) = args.next() {
        match a.as_str() {
            "--headless" => headless = true,
            "--port" => port = args.next().and_then(|v| v.parse().ok()).ok_or_else(|| anyhow::anyhow!("--port requiere un número"))?,
            "--db" => ruta = args.next().ok_or_else(|| anyhow::anyhow!("--db requiere una ruta"))?,
            "--interval" => intervalo = args.next().and_then(|v| v.parse().ok()).ok_or_else(|| anyhow::anyhow!("--interval requiere segundos"))?,
            "-h" | "--help" => { println!("{AYUDA}"); return Ok(()); }
            otro => anyhow::bail!("opción desconocida: {otro}\n\n{AYUDA}"),
        }
    }
    let s = servicio::Servicio::nuevo(db::abrir(&ruta)?);
    let app = api::router(s.clone());
    let listener = tokio::net::TcpListener::bind(("0.0.0.0", port)).await;

    if headless {
        let listener = listener?;
        eprintln!("API escuchando en http://0.0.0.0:{port} (db: {ruta})");
        axum::serve(listener, app).await?;
        return Ok(());
    }
    let info = match listener {
        Ok(l) => { tokio::spawn(async move { let _ = axum::serve(l, app).await; }); format!("API en :{port}") }
        Err(e) => format!("API no iniciada (:{port}): {e}"),
    };
    tui::ejecutar(s, Duration::from_secs(intervalo), info).await
}
