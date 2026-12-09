//! Operaciones de alto nivel compartidas por la API HTTP y la TUI.
use crate::{consulta, db};
use rusqlite::Connection;
use std::sync::{Arc, Mutex};

#[derive(Clone)]
pub struct Servicio {
    pub conn: Arc<Mutex<Connection>>,
    pub client: reqwest::Client,
}

impl Servicio {
    pub fn nuevo(conn: Connection) -> Self {
        let client = reqwest::Client::builder().user_agent("monitoreo_web/0.1").build().expect("cliente http");
        Self { conn: Arc::new(Mutex::new(conn)), client }
    }

    pub fn listar(&self) -> Vec<db::Website> {
        db::listar(&self.conn.lock().unwrap()).unwrap_or_default()
    }

    /// Consulta la URL y la guarda (alta o actualización completa).
    pub async fn agregar(&self, url: &str) -> Result<db::Website, String> {
        let info = consulta::obtener_info_web(&self.client, url).await;
        let d = info.dominio.unwrap_or_default();
        let w = db::Website {
            id: 0,
            url: info.url,
            titular: d.titular,
            fecha_creacion: d.fecha_creacion,
            fecha_expiracion: d.fecha_expiracion,
            estado: info.web.as_ref().map(|x| x.status_code as i64),
            latency_ms: info.web.as_ref().map(|x| x.latency_ms),
            checked_at: None,
        };
        let c = self.conn.lock().unwrap();
        let id = db::upsert(&c, &w).map_err(|e| e.to_string())?;
        Ok(db::obtener(&c, id).map_err(|e| e.to_string())?.unwrap())
    }

    pub fn eliminar(&self, id: i64) -> bool {
        db::eliminar(&self.conn.lock().unwrap(), id).unwrap_or(false)
    }

    /// Re-chequea estado y latencia de un sitio.
    pub async fn refrescar(&self, id: i64, url: &str) {
        let r = consulta::consulta_web(&self.client, url).await;
        let c = self.conn.lock().unwrap();
        let _ = db::actualizar_estado(&c, id, r.as_ref().map(|x| x.status_code as i64), r.as_ref().map(|x| x.latency_ms));
    }

    /// Re-chequea todos en paralelo.
    pub async fn refrescar_todos(&self) -> Vec<db::Website> {
        let tareas: Vec<_> = self
            .listar()
            .into_iter()
            .map(|w| {
                let s = self.clone();
                tokio::spawn(async move { s.refrescar(w.id, &w.url).await })
            })
            .collect();
        for t in tareas {
            let _ = t.await;
        }
        self.listar()
    }
}
