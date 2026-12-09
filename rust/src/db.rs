//! Persistencia SQLite, compatible con el esquema de SQLAlchemy del backend Python.
use rusqlite::{params, Connection};
use serde::Serialize;

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Website {
    pub id: i64,
    pub url: String,
    pub titular: Option<String>,
    pub fecha_creacion: Option<String>,
    pub fecha_expiracion: Option<String>,
    pub estado: Option<i64>,
    pub latency_ms: Option<f64>,
    pub checked_at: Option<String>,
}

pub fn abrir(ruta: &str) -> rusqlite::Result<Connection> {
    let c = Connection::open(ruta)?;
    c.execute_batch(
        "CREATE TABLE IF NOT EXISTS website (
            id INTEGER PRIMARY KEY,
            url VARCHAR(255) NOT NULL UNIQUE,
            titular VARCHAR(255),
            fecha_creacion VARCHAR(50),
            fecha_expiracion VARCHAR(50),
            estado INTEGER,
            latency_ms FLOAT,
            checked_at DATETIME
        );",
    )?;
    Ok(c)
}

fn ahora() -> String {
    chrono::Utc::now().format("%Y-%m-%d %H:%M:%S").to_string()
}

fn fila(r: &rusqlite::Row) -> rusqlite::Result<Website> {
    Ok(Website {
        id: r.get(0)?,
        url: r.get(1)?,
        titular: r.get(2)?,
        fecha_creacion: r.get(3)?,
        fecha_expiracion: r.get(4)?,
        estado: r.get(5)?,
        latency_ms: r.get(6)?,
        checked_at: r.get(7)?,
    })
}

const COLS: &str = "id,url,titular,fecha_creacion,fecha_expiracion,estado,latency_ms,checked_at";

pub fn listar(c: &Connection) -> rusqlite::Result<Vec<Website>> {
    let mut st = c.prepare(&format!("SELECT {COLS} FROM website ORDER BY id"))?;
    let v = st.query_map([], fila)?.collect();
    v
}

pub fn obtener(c: &Connection, id: i64) -> rusqlite::Result<Option<Website>> {
    let mut st = c.prepare(&format!("SELECT {COLS} FROM website WHERE id=?1"))?;
    let mut it = st.query_map([id], fila)?;
    it.next().transpose()
}

/// Inserta o actualiza por URL (igual que el POST de Flask). Devuelve el id.
pub fn upsert(c: &Connection, w: &Website) -> rusqlite::Result<i64> {
    c.execute(
        "INSERT INTO website (url,titular,fecha_creacion,fecha_expiracion,estado,latency_ms,checked_at)
         VALUES (?1,?2,?3,?4,?5,?6,?7)
         ON CONFLICT(url) DO UPDATE SET titular=?2,fecha_creacion=?3,fecha_expiracion=?4,
           estado=?5,latency_ms=?6,checked_at=?7",
        params![w.url, w.titular, w.fecha_creacion, w.fecha_expiracion, w.estado, w.latency_ms, ahora()],
    )?;
    c.query_row("SELECT id FROM website WHERE url=?1", [&w.url], |r| r.get(0))
}

/// Actualiza solo estado y latencia (igual que el PUT de Flask).
pub fn actualizar_estado(c: &Connection, id: i64, estado: Option<i64>, lat: Option<f64>) -> rusqlite::Result<()> {
    c.execute(
        "UPDATE website SET estado=?2, latency_ms=?3, checked_at=?4 WHERE id=?1",
        params![id, estado, lat, ahora()],
    )?;
    Ok(())
}

pub fn eliminar(c: &Connection, id: i64) -> rusqlite::Result<bool> {
    Ok(c.execute("DELETE FROM website WHERE id=?1", [id])? > 0)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn w(url: &str) -> Website {
        Website { id: 0, url: url.into(), titular: Some("X".into()), fecha_creacion: None, fecha_expiracion: None, estado: Some(200), latency_ms: Some(12.5), checked_at: None }
    }

    #[test]
    fn crud() {
        let c = abrir(":memory:").unwrap();
        let id = upsert(&c, &w("a.cl")).unwrap();
        assert_eq!(upsert(&c, &w("a.cl")).unwrap(), id);
        assert_eq!(listar(&c).unwrap().len(), 1);
        actualizar_estado(&c, id, Some(500), None).unwrap();
        assert_eq!(obtener(&c, id).unwrap().unwrap().estado, Some(500));
        assert!(eliminar(&c, id).unwrap());
        assert!(!eliminar(&c, id).unwrap());
    }
}
