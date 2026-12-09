//! Lógica de consulta (equivalente a backend/consulta_web.py).
use scraper::{Html, Selector};
use std::time::{Duration, Instant};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;

#[derive(Debug, Clone, Default)]
pub struct EstadoWeb {
    pub status_code: u16,
    pub latency_ms: f64,
}

#[derive(Debug, Clone, Default)]
pub struct InfoDominio {
    pub titular: Option<String>,
    pub fecha_creacion: Option<String>,
    pub fecha_expiracion: Option<String>,
}

#[derive(Debug, Clone, Default)]
pub struct InfoWeb {
    pub url: String,
    pub web: Option<EstadoWeb>,
    pub dominio: Option<InfoDominio>,
}

pub fn con_esquema(url: &str) -> String {
    if url.starts_with("http://") || url.starts_with("https://") {
        url.to_string()
    } else {
        format!("http://{url}")
    }
}

/// Extrae el host de una URL (sin esquema, puerto ni ruta).
fn host(url: &str) -> String {
    let s = url.split("://").last().unwrap_or(url);
    let s = s.split(['/', '?', '#']).next().unwrap_or(s);
    let s = s.rsplit('@').next().unwrap_or(s);
    s.split(':').next().unwrap_or(s).to_lowercase()
}

/// Dominio registrable (equivalente a tldextract: dominio.sufijo).
pub fn limpiar_url(url: &str) -> String {
    let h = host(url);
    match psl::domain(h.as_bytes()) {
        Some(d) => String::from_utf8_lossy(d.as_bytes()).to_string(),
        None => h,
    }
}

pub fn is_website(url: &str) -> bool {
    let h = host(url);
    if h.is_empty() || h.chars().all(|c| c.is_ascii_digit() || c == '.') {
        return false; // IP
    }
    let partes: Vec<&str> = h.split('.').collect();
    partes.len() >= 2
        && partes.iter().all(|p| !p.is_empty() && p.chars().all(|c| c.is_ascii_alphanumeric() || c == '-'))
        && partes.last().map_or(false, |t| t.len() >= 2 && t.chars().all(|c| c.is_ascii_alphabetic()))
}

pub fn is_national(url: &str) -> bool {
    host(url).ends_with(".cl")
}

pub async fn consulta_web(client: &reqwest::Client, url: &str) -> Option<EstadoWeb> {
    let inicio = Instant::now();
    let res = client.get(con_esquema(url)).timeout(Duration::from_secs(5)).send().await.ok()?;
    Some(EstadoWeb {
        status_code: res.status().as_u16(),
        latency_ms: inicio.elapsed().as_secs_f64() * 1000.0,
    })
}

fn normalizar_clave(k: &str) -> String {
    let sin_acentos: String = k
        .chars()
        .map(|c| match c {
            'á' | 'Á' => 'a',
            'é' | 'É' => 'e',
            'í' | 'Í' => 'i',
            'ó' | 'Ó' => 'o',
            'ú' | 'Ú' => 'u',
            'ñ' | 'Ñ' => 'n',
            c => c,
        })
        .collect();
    sin_acentos
        .replace(' ', "_")
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '_')
        .collect()
}

/// Parsea la tabla de NIC Chile (`tablabusqueda`).
pub fn parsear_nic(html: &str) -> Option<InfoDominio> {
    let doc = Html::parse_document(html);
    let tabla = doc.select(&Selector::parse("table.tablabusqueda").ok()?).next()?;
    let (tr, td, div) = (Selector::parse("tr").ok()?, Selector::parse("td").ok()?, Selector::parse("div").ok()?);
    let mut info = InfoDominio::default();
    for fila in tabla.select(&tr) {
        let Some(celda) = fila.select(&td).next() else { continue };
        let divs: Vec<String> = celda.select(&div).map(|d| d.text().collect::<String>().trim().to_string()).collect();
        if divs.len() >= 2 {
            let v = Some(divs[1].clone());
            match normalizar_clave(&divs[0]).as_str() {
                "Titular" => info.titular = v,
                "Fecha_de_creacion" => info.fecha_creacion = v,
                "Fecha_de_expiracion" => info.fecha_expiracion = v,
                _ => {}
            }
        }
    }
    Some(info)
}

pub async fn consulta_nacional(client: &reqwest::Client, url: &str) -> Option<InfoDominio> {
    let u = format!("https://www.nic.cl/registry/Whois.do?d={}", limpiar_url(url));
    let res = client.get(u).header("User-Agent", "Mozilla/5.0").timeout(Duration::from_secs(10)).send().await.ok()?;
    if !res.status().is_success() {
        return None;
    }
    parsear_nic(&res.text().await.ok()?)
}

async fn whois_query(servidor: &str, consulta: &str) -> Option<String> {
    let fut = async {
        let mut s = TcpStream::connect((servidor, 43)).await.ok()?;
        s.write_all(format!("{consulta}\r\n").as_bytes()).await.ok()?;
        let mut buf = Vec::new();
        s.read_to_end(&mut buf).await.ok()?;
        Some(String::from_utf8_lossy(&buf).to_string())
    };
    tokio::time::timeout(Duration::from_secs(8), fut).await.ok()?
}

fn campo(texto: &str, claves: &[&str]) -> Option<String> {
    texto.lines().find_map(|l| {
        let (k, v) = l.split_once(':')?;
        let k = k.trim().to_lowercase();
        let v = v.trim();
        (claves.iter().any(|c| k == *c) && !v.is_empty()).then(|| v.to_string())
    })
}

pub fn parsear_whois(texto: &str) -> InfoDominio {
    InfoDominio {
        titular: campo(texto, &["registrant organization", "registrant", "org", "organization"]),
        fecha_creacion: campo(texto, &["creation date", "created", "registered on"]),
        fecha_expiracion: campo(
            texto,
            &["registry expiry date", "registrar registration expiration date", "expiration date", "expires", "paid-till"],
        ),
    }
}

pub async fn consulta_whois(url: &str) -> Option<InfoDominio> {
    let dominio = limpiar_url(url);
    let iana = whois_query("whois.iana.org", &dominio).await?;
    let servidor = campo(&iana, &["refer", "whois"])?;
    let texto = whois_query(&servidor, &dominio).await?;
    Some(parsear_whois(&texto))
}

pub async fn obtener_info_web(client: &reqwest::Client, url: &str) -> InfoWeb {
    let dominio = if is_website(url) {
        if is_national(url) { consulta_nacional(client, url).await } else { consulta_whois(url).await }
    } else {
        None
    };
    InfoWeb { url: url.to_string(), web: consulta_web(client, url).await, dominio }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validacion() {
        assert!(is_website("ejemplo.cl"));
        assert!(is_website("https://www.ejemplo.com/a?b=1"));
        assert!(!is_website("192.168.0.1"));
        assert!(!is_website("http://10.0.0.1:8080/x"));
        assert!(is_national("https://www.uchile.cl"));
        assert!(!is_national("google.com"));
    }

    #[test]
    fn dominio_limpio() {
        assert_eq!(limpiar_url("https://www.uchile.cl/x"), "uchile.cl");
        assert_eq!(limpiar_url("foo.bar.co.uk"), "bar.co.uk");
    }

    #[test]
    fn nic() {
        let html = r#"<table class="tablabusqueda"><tr><td><div>Titular:</div><div>Juan</div></td></tr>
        <tr><td><div>Fecha de creación:</div><div>2020-01-02</div></td></tr>
        <tr><td><div>Fecha de expiración:</div><div>2027-01-02</div></td></tr></table>"#;
        let i = parsear_nic(html).unwrap();
        assert_eq!(i.titular.as_deref(), Some("Juan"));
        assert_eq!(i.fecha_creacion.as_deref(), Some("2020-01-02"));
        assert_eq!(i.fecha_expiracion.as_deref(), Some("2027-01-02"));
    }

    #[test]
    fn whois() {
        let i = parsear_whois("Creation Date: 1997-09-15T04:00:00Z\nRegistry Expiry Date: 2028-09-14T04:00:00Z\nRegistrant Organization: Google LLC\n");
        assert_eq!(i.titular.as_deref(), Some("Google LLC"));
        assert!(i.fecha_expiracion.unwrap().starts_with("2028"));
    }
}
