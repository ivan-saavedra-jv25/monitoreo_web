//! Interfaz de consola interactiva estilo htop.
use crate::{db::Website, servicio::Servicio};
use crossterm::event::{self, Event, KeyCode, KeyEventKind, KeyModifiers};
use ratatui::{prelude::*, widgets::*};
use std::time::{Duration, Instant};
use tokio::sync::mpsc;

#[derive(Clone, Copy, PartialEq)]
enum Orden { Id, Url, Estado, Latencia, Expira }

impl Orden {
    fn sig(self) -> Self {
        match self { Self::Id => Self::Url, Self::Url => Self::Estado, Self::Estado => Self::Latencia, Self::Latencia => Self::Expira, Self::Expira => Self::Id }
    }
    fn nombre(self) -> &'static str {
        match self { Self::Id => "ID", Self::Url => "URL", Self::Estado => "ESTADO", Self::Latencia => "LATENCIA", Self::Expira => "EXPIRA" }
    }
}

enum Modo { Normal, Agregar(String), ConfirmarBorrar(i64), Filtro(String) }

enum Msg { Lista(Vec<Website>, String) }

struct App {
    sitios: Vec<Website>,
    tabla: TableState,
    orden: Orden,
    desc: bool,
    modo: Modo,
    filtro: String,
    estado: String,
    ocupado: u32,
    salir: bool,
}

fn activo(w: &Website) -> bool {
    matches!(w.estado, Some(s) if (200..400).contains(&s))
}

impl App {
    fn visibles(&self) -> Vec<&Website> {
        let f = self.filtro.to_lowercase();
        let mut v: Vec<&Website> = self.sitios.iter().filter(|w| f.is_empty() || w.url.to_lowercase().contains(&f)).collect();
        v.sort_by(|a, b| {
            let o = match self.orden {
                Orden::Id => a.id.cmp(&b.id),
                Orden::Url => a.url.cmp(&b.url),
                Orden::Estado => a.estado.cmp(&b.estado),
                Orden::Latencia => a.latency_ms.partial_cmp(&b.latency_ms).unwrap_or(std::cmp::Ordering::Equal),
                Orden::Expira => a.fecha_expiracion.cmp(&b.fecha_expiracion),
            };
            if self.desc { o.reverse() } else { o }
        });
        v
    }

    fn seleccionado(&self) -> Option<Website> {
        self.tabla.selected().and_then(|i| self.visibles().get(i).map(|w| (*w).clone()))
    }

    fn mover(&mut self, d: isize) {
        let n = self.visibles().len();
        if n == 0 { self.tabla.select(None); return; }
        let i = self.tabla.selected().unwrap_or(0) as isize + d;
        self.tabla.select(Some(i.clamp(0, n as isize - 1) as usize));
    }
}

fn lanzar<F>(app: &mut App, tx: &mpsc::UnboundedSender<Msg>, s: &Servicio, msg: &str, f: F)
where
    F: FnOnce(Servicio) -> std::pin::Pin<Box<dyn std::future::Future<Output = String> + Send>> + Send + 'static,
{
    app.ocupado += 1;
    app.estado = msg.to_string();
    let (tx, s) = (tx.clone(), s.clone());
    tokio::spawn(async move {
        let texto = f(s.clone()).await;
        let _ = tx.send(Msg::Lista(s.listar(), texto));
    });
}

pub async fn ejecutar(s: Servicio, intervalo: Duration, info: String) -> anyhow::Result<()> {
    let mut term = ratatui::init();
    let r = bucle(&mut term, s, intervalo, info).await;
    ratatui::restore();
    r
}

async fn bucle(term: &mut ratatui::DefaultTerminal, s: Servicio, intervalo: Duration, info: String) -> anyhow::Result<()> {
    let (tx, mut rx) = mpsc::unbounded_channel();
    let mut app = App { sitios: s.listar(), tabla: TableState::default(), orden: Orden::Id, desc: false, modo: Modo::Normal, filtro: String::new(), estado: info, ocupado: 0, salir: false };
    app.mover(0);
    let mut ultimo = Instant::now();
    lanzar(&mut app, &tx, &s, "Actualizando…", |s| Box::pin(async move { s.refrescar_todos().await; "Actualizado".into() }));

    while !app.salir {
        while let Ok(Msg::Lista(l, t)) = rx.try_recv() {
            app.sitios = l;
            app.ocupado = app.ocupado.saturating_sub(1);
            app.estado = t;
            app.mover(0);
        }
        if ultimo.elapsed() >= intervalo {
            ultimo = Instant::now();
            if app.ocupado == 0 {
                lanzar(&mut app, &tx, &s, "Actualizando…", |s| Box::pin(async move { s.refrescar_todos().await; "Actualizado".into() }));
            }
        }
        term.draw(|f| dibujar(f, &mut app, intervalo))?;
        if event::poll(Duration::from_millis(100))? {
            if let Event::Key(k) = event::read()? {
                if k.kind != KeyEventKind::Press { continue; }
                if k.modifiers.contains(KeyModifiers::CONTROL) && k.code == KeyCode::Char('c') { break; }
                tecla(&mut app, k.code, &tx, &s, &mut ultimo);
            }
        }
    }
    Ok(())
}

fn tecla(app: &mut App, k: KeyCode, tx: &mpsc::UnboundedSender<Msg>, s: &Servicio, ultimo: &mut Instant) {
    match &mut app.modo {
        Modo::Agregar(t) => match k {
            KeyCode::Esc => app.modo = Modo::Normal,
            KeyCode::Backspace => { t.pop(); }
            KeyCode::Char(c) => t.push(c),
            KeyCode::Enter => {
                let url = t.trim().to_string();
                app.modo = Modo::Normal;
                if !url.is_empty() {
                    let m = format!("Consultando {url}…");
                    lanzar(app, tx, s, &m, move |s| Box::pin(async move {
                        match s.agregar(&url).await { Ok(w) => format!("Agregado {} (id {})", w.url, w.id), Err(e) => format!("Error: {e}") }
                    }));
                }
            }
            _ => {}
        },
        Modo::Filtro(t) => match k {
            KeyCode::Esc => { app.filtro.clear(); app.modo = Modo::Normal; }
            KeyCode::Enter => { app.filtro = t.clone(); app.modo = Modo::Normal; app.mover(0); }
            KeyCode::Backspace => { t.pop(); }
            KeyCode::Char(c) => t.push(c),
            _ => {}
        },
        Modo::ConfirmarBorrar(id) => {
            let id = *id;
            app.modo = Modo::Normal;
            if matches!(k, KeyCode::Char('y' | 'Y' | 's' | 'S')) {
                lanzar(app, tx, s, "Eliminando…", move |s| Box::pin(async move {
                    if s.eliminar(id) { format!("Eliminado id {id}") } else { "No existe ese id".into() }
                }));
            }
        }
        Modo::Normal => match k {
            KeyCode::Char('q') | KeyCode::F(10) | KeyCode::Esc => app.salir = true,
            KeyCode::Down | KeyCode::Char('j') => app.mover(1),
            KeyCode::Up | KeyCode::Char('k') => app.mover(-1),
            KeyCode::PageDown => app.mover(10),
            KeyCode::PageUp => app.mover(-10),
            KeyCode::Home | KeyCode::Char('g') => app.mover(-100000),
            KeyCode::End | KeyCode::Char('G') => app.mover(100000),
            KeyCode::Char('a') | KeyCode::F(2) => app.modo = Modo::Agregar(String::new()),
            KeyCode::Char('/') | KeyCode::F(3) => app.modo = Modo::Filtro(app.filtro.clone()),
            KeyCode::Char('s') | KeyCode::F(6) => { app.orden = app.orden.sig(); app.mover(0); }
            KeyCode::Char('i') | KeyCode::F(7) => { app.desc = !app.desc; }
            KeyCode::Char('d') | KeyCode::Delete | KeyCode::F(9) => {
                if let Some(w) = app.seleccionado() { app.modo = Modo::ConfirmarBorrar(w.id); }
            }
            KeyCode::Char('r') | KeyCode::F(5) => {
                *ultimo = Instant::now();
                if app.ocupado == 0 {
                    lanzar(app, tx, s, "Actualizando…", |s| Box::pin(async move { s.refrescar_todos().await; "Actualizado".into() }));
                }
            }
            _ => {}
        },
    }
}

fn color_estado(w: &Website) -> Color {
    match w.estado { Some(s) if (200..400).contains(&s) => Color::Green, Some(_) => Color::Yellow, None => Color::Red }
}

fn barra(etiqueta: &str, valor: usize, total: usize, color: Color, ancho: usize) -> Line<'static> {
    let lleno = if total == 0 { 0 } else { valor * ancho / total };
    Line::from(vec![
        Span::styled(format!("{etiqueta:<4}"), Style::new().fg(Color::Cyan).bold()),
        Span::raw("["),
        Span::styled("|".repeat(lleno), Style::new().fg(color)),
        Span::raw(" ".repeat(ancho - lleno)),
        Span::styled(format!("{valor}/{total}"), Style::new().bold()),
        Span::raw("]"),
    ])
}

fn dibujar(f: &mut Frame, app: &mut App, intervalo: Duration) {
    let [cab, cuerpo, pie] = Layout::vertical([Constraint::Length(5), Constraint::Min(3), Constraint::Length(1)]).areas(f.area());
    let total = app.sitios.len();
    let up = app.sitios.iter().filter(|w| activo(w)).count();
    let caidos = total - up;
    let lats: Vec<f64> = app.sitios.iter().filter_map(|w| w.latency_ms).collect();
    let prom = if lats.is_empty() { 0.0 } else { lats.iter().sum::<f64>() / lats.len() as f64 };
    let max = lats.iter().cloned().fold(0.0, f64::max);

    let [izq, der] = Layout::horizontal([Constraint::Percentage(50), Constraint::Percentage(50)]).areas(cab);
    let ancho = (izq.width as usize).saturating_sub(16).max(10);
    f.render_widget(Paragraph::new(vec![
        barra("UP", up, total, Color::Green, ancho),
        barra("DOWN", caidos, total, Color::Red, ancho),
        Line::from(vec![Span::styled("Tot ", Style::new().fg(Color::Cyan).bold()), Span::raw(format!("{total} sitios"))]),
    ]), izq);
    let lat_barra = if max > 0.0 { (prom / max * 20.0) as usize } else { 0 };
    f.render_widget(Paragraph::new(vec![
        Line::from(vec![Span::styled("Lat promedio ", Style::new().fg(Color::Cyan).bold()), Span::styled(format!("{prom:.0} ms "), Style::new().bold()), Span::styled("|".repeat(lat_barra), Style::new().fg(Color::Magenta))]),
        Line::from(vec![Span::styled("Lat máxima   ", Style::new().fg(Color::Cyan).bold()), Span::raw(format!("{max:.0} ms"))]),
        Line::from(vec![Span::styled("Auto-refresh ", Style::new().fg(Color::Cyan).bold()), Span::raw(format!("cada {}s", intervalo.as_secs())), Span::raw(if app.ocupado > 0 { "  ⟳" } else { "" })]),
    ]), der);

    let cols = ["ID", "URL", "ESTADO", "LAT(ms)", "TITULAR", "CREACIÓN", "EXPIRA", "CHEQUEADO"];
    let cabecera = Row::new(cols.iter().map(|c| {
        let marca = if c.starts_with(app.orden.nombre()) || (app.orden == Orden::Latencia && *c == "LAT(ms)") { if app.desc { "▼" } else { "▲" } } else { "" };
        Cell::from(format!("{c}{marca}"))
    })).style(Style::new().bg(Color::Green).fg(Color::Black).bold());
    let filas: Vec<Row> = app.visibles().iter().map(|w| {
        let c = color_estado(w);
        Row::new(vec![
            Cell::from(w.id.to_string()),
            Cell::from(w.url.clone()),
            Cell::from(match w.estado { Some(s) => format!("● {s}"), None => "● CAÍDO".into() }).style(Style::new().fg(c).bold()),
            Cell::from(w.latency_ms.map_or("-".into(), |l| format!("{l:.0}"))),
            Cell::from(w.titular.clone().unwrap_or_else(|| "-".into())),
            Cell::from(w.fecha_creacion.as_deref().map_or("-".to_string(), |s| s.chars().take(10).collect())),
            Cell::from(w.fecha_expiracion.as_deref().map_or("-".to_string(), |s| s.chars().take(10).collect())),
            Cell::from(w.checked_at.clone().unwrap_or_else(|| "-".into())),
        ])
    }).collect();
    let tabla = Table::new(filas, [Constraint::Length(4), Constraint::Min(24), Constraint::Length(9), Constraint::Length(8), Constraint::Min(14), Constraint::Length(11), Constraint::Length(11), Constraint::Length(20)])
        .header(cabecera)
        .row_highlight_style(Style::new().bg(Color::Cyan).fg(Color::Black));
    f.render_stateful_widget(tabla, cuerpo, &mut app.tabla);

    let linea = match &app.modo {
        Modo::Agregar(t) => Line::from(vec![Span::styled(" Nueva URL: ", Style::new().bg(Color::Cyan).fg(Color::Black)), Span::raw(format!(" {t}█"))]),
        Modo::Filtro(t) => Line::from(vec![Span::styled(" Filtro: ", Style::new().bg(Color::Cyan).fg(Color::Black)), Span::raw(format!(" {t}█"))]),
        Modo::ConfirmarBorrar(id) => Line::from(Span::styled(format!(" ¿Eliminar id {id}? (y/n) "), Style::new().bg(Color::Red).fg(Color::White).bold())),
        Modo::Normal => {
            let mut v = Vec::new();
            for (k, n) in [("F2", "Agregar"), ("F3", "Filtrar"), ("F5", "Refrescar"), ("F6", "Orden"), ("F7", "Invertir"), ("F9", "Borrar"), ("F10", "Salir")] {
                v.push(Span::styled(k, Style::new().bold()));
                v.push(Span::styled(format!("{n:<10}"), Style::new().bg(Color::Cyan).fg(Color::Black)));
            }
            v.push(Span::styled(format!(" {}", app.estado), Style::new().fg(Color::Yellow)));
            Line::from(v)
        }
    };
    f.render_widget(Paragraph::new(linea), pie);
}
