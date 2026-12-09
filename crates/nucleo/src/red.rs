//! Filtro de las descargas que pide un usuario (feeds, páginas e imágenes): solo direcciones públicas de internet.
//! Sin él, cualquier cuenta podría usar el servidor para llegar a la base de datos o a otras máquinas de la red.
use reqwest::dns::{Addrs, Name, Resolve, Resolving};
use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::sync::{Arc, LazyLock};
use url::{Host, Url};

const MAX_REDIRECCIONES: usize = 8;

/// Excepciones como `host:puerto`, para los feeds sintéticos del laboratorio (`GACETIN_HOSTS_INTERNOS=feeds:8099`).
static INTERNOS: LazyLock<Vec<(String, u16)>> = LazyLock::new(|| leer_internos(&std::env::var("GACETIN_HOSTS_INTERNOS").unwrap_or_default()));

fn leer_internos(lista: &str) -> Vec<(String, u16)> {
    lista.split(',').filter_map(|x| x.trim().rsplit_once(':')).filter_map(|(h, p)| Some((h.to_lowercase(), p.parse().ok()?))).collect()
}

fn v4_publica(ip: Ipv4Addr) -> bool {
    let [a, b, c, _] = ip.octets();
    !(ip.is_private()
        || ip.is_loopback()
        || ip.is_link_local()
        || ip.is_documentation()
        || ip.is_multicast()
        || a == 0
        || a >= 240
        || (a == 100 && (64..128).contains(&b))
        || (a == 192 && b == 0 && c == 0)
        || (a == 198 && (b == 18 || b == 19)))
}

fn publica(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(ip) => v4_publica(ip),
        IpAddr::V6(ip) => {
            if let Some(v4) = ip.to_ipv4_mapped() {
                return v4_publica(v4);
            }
            // Solo el rango global, sin documentación ni los túneles que llevan una IPv4 dentro (Teredo y 6to4).
            let s = ip.segments();
            s[0] & 0xe000 == 0x2000 && s[0] != 0x2002 && !(s[0] == 0x2001 && (s[1] == 0 || s[1] == 0x0db8))
        }
    }
}

fn permitida_con(url: &Url, internos: &[(String, u16)]) -> bool {
    if !matches!(url.scheme(), "http" | "https") {
        return false;
    }
    let (Some(host), Some(puerto)) = (url.host(), url.port_or_known_default()) else { return false };
    let texto = host.to_string();
    if internos.iter().any(|(h, _)| *h == texto) {
        return internos.iter().any(|(h, p)| *h == texto && *p == puerto);
    }
    match host {
        // Los nombres se comprueban al resolverlos, en `Resolutor`.
        Host::Domain(_) => true,
        Host::Ipv4(ip) => publica(ip.into()),
        Host::Ipv6(ip) => publica(ip.into()),
    }
}

/// Hay que llamarla antes de cada petición: reqwest no consulta el resolutor si la URL ya trae una IP.
pub fn permitida(url: &str) -> bool {
    Url::parse(url).is_ok_and(|u| permitida_con(&u, &INTERNOS))
}

/// Filtra las IP en el momento de conectar, así que un nombre no puede cambiar de IP entre la comprobación y el uso.
struct Resolutor;

impl Resolve for Resolutor {
    fn resolve(&self, nombre: Name) -> Resolving {
        Box::pin(async move {
            let host = nombre.as_str().to_lowercase();
            let interno = INTERNOS.iter().any(|(h, _)| *h == host);
            let ips: Vec<SocketAddr> = tokio::net::lookup_host((host.as_str(), 0)).await?.filter(|a| interno || publica(a.ip())).collect();
            if ips.is_empty() {
                return Err("dirección no permitida".into());
            }
            Ok(Box::new(ips.into_iter()) as Addrs)
        })
    }
}

/// Aplica el filtro a los nombres y a las redirecciones.
pub fn proteger(cliente: reqwest::ClientBuilder) -> reqwest::ClientBuilder {
    cliente.no_proxy().dns_resolver(Arc::new(Resolutor)).redirect(reqwest::redirect::Policy::custom(|intento| {
        if intento.previous().len() > MAX_REDIRECCIONES {
            intento.error("demasiadas redirecciones")
        } else if permitida_con(intento.url(), &INTERNOS) {
            intento.follow()
        } else {
            intento.error("dirección no permitida")
        }
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pasa(url: &str) -> bool {
        permitida_con(&Url::parse(url).unwrap(), &leer_internos("feeds:8099, 10.20.0.11:8099"))
    }

    #[test]
    fn solo_direcciones_publicas() {
        for url in ["https://example.com/feed", "http://1.1.1.1/", "http://[2606:4700::1111]/"] {
            assert!(pasa(url), "{url}");
        }
        for url in [
            "http://127.0.0.1:5432/", "http://127.1/", "http://2130706433/", "http://0x7f000001/", "http://0.0.0.0/",
            "http://10.20.0.10:8086/", "http://172.16.0.1/", "http://192.168.1.1/", "http://100.64.0.1/",
            "http://169.254.169.254/latest/meta-data/", "http://[::1]/", "http://[::ffff:10.20.0.10]/",
            "http://[fd00:ec2::254]/", "http://[fe80::1]/", "http://[64:ff9b::a14:a]/", "http://[2002:a14:a::1]/",
            "file:///etc/passwd", "ftp://example.com/",
        ] {
            assert!(!pasa(url), "{url}");
        }
    }

    #[test]
    fn las_excepciones_valen_solo_para_su_puerto() {
        assert!(pasa("http://feeds:8099/feed/1") && pasa("http://10.20.0.11:8099/feed/1"));
        assert!(!pasa("http://feeds:5432/") && !pasa("http://10.20.0.11:5432/"));
    }

    async fn error_de(url: &str) -> String {
        let http = proteger(reqwest::Client::builder()).build().unwrap();
        format!("{:?}", http.get(url).send().await.unwrap_err())
    }

    #[tokio::test]
    async fn un_nombre_que_resuelve_a_una_ip_interna_se_rechaza() {
        assert!(error_de("http://localhost:9/").await.contains("dirección no permitida"));
    }

    #[tokio::test]
    async fn una_redireccion_a_una_ip_interna_se_rechaza() {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let servidor = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let puerto = servidor.local_addr().unwrap().port();
        tokio::spawn(async move {
            let (mut c, _) = servidor.accept().await.unwrap();
            let _ = c.read(&mut [0; 1024]).await;
            let _ = c.write_all(b"HTTP/1.1 302 Found\r\nLocation: http://169.254.169.254/\r\nContent-Length: 0\r\n\r\n").await;
        });
        // La primera petición va a una IP escrita en la URL, que `send` no filtra: aquí se prueba solo la redirección.
        assert!(error_de(&format!("http://127.0.0.1:{puerto}/")).await.contains("dirección no permitida"));
    }
}
