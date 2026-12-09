//! API REST compatible con el backend Flask: GET/POST/PUT /websites, DELETE /websites/{id}.
use crate::{db::Website, servicio::Servicio};
use axum::{extract::{Path, State}, http::StatusCode, routing::{delete, get}, Json, Router};
use serde_json::{json, Value};
use tower_http::cors::{Any, CorsLayer};

fn fecha10(v: &Option<String>) -> Option<String> {
    v.as_ref().map(|s| s.chars().take(10).collect())
}

fn a_json(w: &Website) -> Value {
    json!({
        "id": w.id, "url": w.url, "titular": w.titular,
        "fecha_creacion": fecha10(&w.fecha_creacion),
        "fecha_expiracion": fecha10(&w.fecha_expiracion),
        "estado": w.estado, "latency_ms": w.latency_ms,
        "checked_at": fecha10(&w.checked_at),
    })
}

async fn listar(State(s): State<Servicio>) -> Json<Vec<Value>> {
    Json(s.listar().iter().map(a_json).collect())
}

async fn agregar(State(s): State<Servicio>, Json(p): Json<Value>) -> (StatusCode, Json<Value>) {
    let Some(url) = p.get("url").and_then(|u| u.as_str()).filter(|u| !u.is_empty()) else {
        return (StatusCode::BAD_REQUEST, Json(json!({"error": "Se requiere la URL"})));
    };
    match s.agregar(url).await {
        Ok(w) => (StatusCode::OK, Json(json!({"message": "Website added/updated", "id": w.id, "data": a_json(&w)}))),
        Err(e) => (StatusCode::INTERNAL_SERVER_ERROR, Json(json!({"error": e}))),
    }
}

async fn refrescar(State(s): State<Servicio>) -> Json<Vec<Value>> {
    Json(s.refrescar_todos().await.iter().map(a_json).collect())
}

async fn eliminar(State(s): State<Servicio>, Path(id): Path<i64>) -> (StatusCode, Json<Value>) {
    if s.eliminar(id) {
        (StatusCode::OK, Json(json!({"message": format!("Website con id {id} eliminado correctamente")})))
    } else {
        (StatusCode::NOT_FOUND, Json(json!({"error": "No existe el registro con ese id"})))
    }
}

pub fn router(s: Servicio) -> Router {
    Router::new()
        .route("/websites", get(listar).post(agregar).put(refrescar))
        .route("/websites/:id", delete(eliminar))
        .layer(CorsLayer::new().allow_origin(Any).allow_methods(Any).allow_headers(Any))
        .with_state(s)
}
