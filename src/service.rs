use crate::{clipboard, media};
use qrcodegen::{QrCode, QrCodeEcc};
use serde_json::{json, Value};
use std::{
    collections::VecDeque,
    io::Read,
    net::Ipv4Addr,
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};
use tiny_http::{Header, Method, Request, Response, Server};

const PHOTO_LIMIT: usize = 24 * 1024 * 1024;
const HISTORY_LIMIT: usize = 64 * 1024 * 1024;
const MAX_ITEMS: usize = 8;
type Shared = Arc<Mutex<State>>;

pub fn secret() -> Result<String, String> {
    let mut bytes = [0u8; 24];
    getrandom::getrandom(&mut bytes)
        .map_err(|_| "Sumber acak sistem tidak tersedia.".to_owned())?;
    Ok(bytes.iter().map(|b| format!("{b:02x}")).collect())
}
fn qr(value: &str) -> String {
    let code = QrCode::encode_text(value, QrCodeEcc::Medium).expect("bounded pairing URL");
    let side = code.size();
    let mut path = String::new();
    for y in 0..side {
        for x in 0..side {
            if code.get_module(x, y) {
                path.push_str(&format!("M{x} {y}h1v1h-1z"))
            }
        }
    }
    format!("<svg xmlns='http://www.w3.org/2000/svg' viewBox='-4 -4 {0} {0}' shape-rendering='crispEdges'><rect x='-4' y='-4' width='{0}' height='{0}' fill='white'/><path fill='#102937' d='{path}'/></svg>",side+8)
}
struct Session {
    host: String,
    token: String,
    qr: String,
    paired: bool,
    auto_photo: bool,
    expires: Instant,
}
struct Item {
    id: String,
    kind: &'static str,
    mime: &'static str,
    data: Vec<u8>,
    width: u32,
    height: u32,
    created: Instant,
}
impl Item {
    fn summary(&self) -> Value {
        json!({"id":self.id,"kind":self.kind,"size":self.data.len(),"mime":self.mime,
        "width":self.width,"height":self.height,"age":self.created.elapsed().as_secs(),
        "preview":if self.kind=="text"{String::from_utf8_lossy(&self.data).chars().take(130).collect::<String>()}else{String::new()}})
    }
}
pub struct State {
    ip: Option<Ipv4Addr>,
    local: bool,
    session: Option<Session>,
    items: VecDeque<Item>,
    pub quit: bool,
    last_seen: Instant,
}
impl State {
    pub fn new(ip: Option<Ipv4Addr>, local: bool) -> Self {
        Self {
            ip,
            local,
            session: None,
            items: VecDeque::new(),
            quit: false,
            last_seen: Instant::now(),
        }
    }
    pub fn expire(&mut self) {
        if self
            .session
            .as_ref()
            .is_some_and(|s| s.expires <= Instant::now())
        {
            self.session = None;
        }
        self.items
            .retain(|i| i.created.elapsed() < Duration::from_secs(1800));
    }
    pub fn idle(&self) -> bool {
        self.last_seen.elapsed() > Duration::from_secs(180)
    }
    fn summary(&self, with_qr: bool) -> Value {
        let s = self.session.as_ref();
        json!({"ip":self.ip.map(|ip|ip.to_string()),"active":s.is_some(),
            "paired":s.is_some_and(|s|s.paired),"host":s.map(|s| &s.host),
            "autoPhoto":s.is_some_and(|s|s.paired && s.auto_photo),
            "remaining":s.map(|s|s.expires.saturating_duration_since(Instant::now()).as_secs()).unwrap_or(0),
            "qr":s.filter(|s|with_qr&&!s.paired).map(|s|&s.qr),
            "items":self.items.iter().map(Item::summary).collect::<Vec<_>>()})
    }
    fn add(&mut self, item: Item) {
        self.items.push_front(item);
        while self.items.len() > MAX_ITEMS
            || self.items.iter().map(|i| i.data.len()).sum::<usize>() > HISTORY_LIMIT
        {
            self.items.pop_back();
        }
    }
}
pub fn open_session(shared: &Shared, ip: Ipv4Addr) -> Result<String, String> {
    if !(ip.is_private() || (ip.is_loopback() && shared.lock().unwrap().local)) {
        return Err("Gunakan IPv4 privat PC di jaringan Wi-Fi.".into());
    }
    let token = secret()?;
    let server = Server::http((ip, 0))
        .map_err(|_| "Alamat IP tidak dapat digunakan. Periksa IPv4 Wi-Fi PC.".to_string())?;
    let host = server.server_addr().to_ip().unwrap().to_string();
    let url = format!("http://{host}/#{token}");
    {
        let mut state = shared.lock().unwrap();
        state.ip = Some(ip);
        state.session = Some(Session {
            token,
            qr: qr(&url),
            paired: false,
            auto_photo: false,
            host: host.clone(),
            expires: Instant::now() + Duration::from_secs(120),
        });
    }
    let shared = shared.clone();
    std::thread::spawn(move || loop {
        {
            let mut state = shared.lock().unwrap();
            state.expire();
            if state.quit || !state.session.as_ref().is_some_and(|s| s.host == host) {
                break;
            }
        }
        match server.recv_timeout(Duration::from_millis(300)) {
            Ok(Some(r)) => serve(r, &host, &shared, None),
            Ok(None) => (),
            Err(_) => break,
        }
    });
    Ok(url)
}

fn header(name: &str, value: &str) -> Header {
    Header::from_bytes(name.as_bytes(), value.as_bytes()).expect("static header")
}
fn send(r: Request, status: u16, mime: &str, data: Vec<u8>) {
    let mut resp = Response::from_data(data).with_status_code(status);
    for (k,v) in [
        ("Content-Type",mime),("Cache-Control","no-store"),("Referrer-Policy","no-referrer"),
        ("X-Content-Type-Options","nosniff"),("Cross-Origin-Resource-Policy","same-origin"),
        ("Content-Security-Policy","default-src 'self'; img-src 'self' blob: data:; style-src 'self'; script-src 'self'; object-src 'none'; base-uri 'none'; frame-ancestors 'none'; form-action 'none'"),
    ] {resp.add_header(header(k,v));}
    let _ = r.respond(resp);
}
fn answer(r: Request, status: u16, value: Value) {
    send(
        r,
        status,
        "application/json; charset=utf-8",
        value.to_string().into_bytes(),
    )
}
fn fail(r: Request, status: u16, message: &str) {
    answer(r, status, json!({"error":message}))
}
fn ok(r: Request) {
    answer(r, 200, json!({"ok":true}))
}
fn denied(r: Request) {
    fail(r, 403, "Sesi tidak berlaku. Pindai QR baru dari PC.")
}
fn read_body(r: &mut Request, limit: usize) -> Result<Vec<u8>, ()> {
    let expected = r.body_length().ok_or(())?;
    if expected == 0 || expected > limit {
        return Err(());
    }
    let mut out = Vec::with_capacity(expected);
    r.as_reader()
        .take(limit as u64 + 1)
        .read_to_end(&mut out)
        .map_err(|_| ())?;
    if out.len() != expected {
        return Err(());
    }
    Ok(out)
}

pub fn serve(r: Request, host: &str, shared: &Shared, admin: Option<&str>) {
    let method = r.method().clone();
    let route = r.url().to_string();
    let authority = r
        .headers()
        .iter()
        .find(|h| h.field.equiv("Host"))
        .map(|h| h.value.as_str());
    if authority != Some(host) {
        return denied(r);
    }
    let expected = format!("http://{host}");
    if r.headers()
        .iter()
        .any(|h| h.field.equiv("Origin") && h.value.as_str() != expected)
    {
        return denied(r);
    }
    if method == Method::Get {
        let asset = match (route.as_str(), admin.is_some()) {
            ("/", true) => Some((
                "text/html; charset=utf-8",
                include_str!("../web/desktop.html"),
            )),
            ("/", false) => Some((
                "text/html; charset=utf-8",
                include_str!("../web/phone.html"),
            )),
            ("/app.js", true) => Some((
                "text/javascript; charset=utf-8",
                include_str!("../web/desktop.js"),
            )),
            ("/app.js", false) => Some((
                "text/javascript; charset=utf-8",
                include_str!("../web/phone.js"),
            )),
            ("/style.css", _) => Some(("text/css", include_str!("../web/style.css"))),
            _ => None,
        };
        if let Some((mime, s)) = asset {
            return send(r, 200, mime, s.as_bytes().to_vec());
        }
    }
    let key = r
        .headers()
        .iter()
        .find(|h| h.field.equiv("Authorization"))
        .and_then(|h| h.value.as_str().strip_prefix("Bearer "))
        .unwrap_or("")
        .to_owned();
    if key.is_empty() {
        return denied(r);
    }
    if let Some(admin) = admin {
        if key != admin {
            return denied(r);
        }
        desktop(r, &route, method, shared)
    } else {
        if method != Method::Post {
            return denied(r);
        }
        phone(r, &route, host, &key, shared)
    }
}

fn desktop(r: Request, route: &str, method: Method, shared: &Shared) {
    let mut st = shared.lock().unwrap();
    st.expire();
    st.last_seen = Instant::now();
    if method == Method::Get {
        if route == "/state" || route == "/state?qr=1" {
            let data = st.summary(route.ends_with("=1"));
            drop(st);
            return answer(r, 200, data);
        }
        if let Some(id) = route.strip_prefix("/item/") {
            if let Some(item) = st.items.iter().find(|i| i.id == id) {
                let mime = item.mime;
                let data = item.data.clone();
                drop(st);
                return send(r, 200, mime, data);
            }
        }
    } else if method == Method::Post {
        match route {
            "/auto/on" | "/auto/off" => {
                if let Some(session) = st.session.as_mut().filter(|s| s.paired) {
                    session.auto_photo = route == "/auto/on";
                    return ok(r);
                }
                return fail(r, 409, "Hubungkan HP dahulu.");
            }
            "/stop" => {
                st.session = None;
                return ok(r);
            }
            "/quit" => {
                st.session = None;
                st.items.clear();
                st.quit = true;
                return ok(r);
            }
            "/clear" => {
                st.items.clear();
                return ok(r);
            }
            _ => {}
        }
        if route == "/start" || route.starts_with("/start?ip=") {
            let ip = match route.strip_prefix("/start?ip=") {
                Some(s) => s.parse::<Ipv4Addr>().ok(),
                None => st.ip,
            };
            let Some(ip) = ip else {
                return fail(
                    r,
                    400,
                    "Masukkan alamat IPv4 Wi-Fi PC. Contoh 192.168.1.12.",
                );
            };
            drop(st);
            return match open_session(shared, ip) {
                Ok(_) => ok(r),
                Err(e) => fail(r, 400, &e),
            };
        }
        if let Some(id) = route.strip_prefix("/remove/") {
            st.items.retain(|i| i.id != id);
            return ok(r);
        }
        if let Some(id) = route.strip_prefix("/copy/") {
            if st.local {
                return fail(r, 403, "Clipboard disabled in test mode.");
            }
            if let Some(item) = st.items.iter().find(|i| i.id == id) {
                let text = item.kind == "text";
                let bytes = item.data.clone();
                drop(st);
                let result = if text {
                    clipboard::copy_text(&String::from_utf8_lossy(&bytes))
                } else {
                    clipboard::copy_photo(&bytes)
                };
                return match result {
                    Ok(()) => ok(r),
                    Err(e) => fail(r, 409, &e),
                };
            }
        }
    }
    fail(r, 404, "Item tidak tersedia.")
}

fn phone(mut r: Request, route: &str, host: &str, key: &str, shared: &Shared) {
    {
        let mut st = shared.lock().unwrap();
        st.expire();
        let Some(s) = st.session.as_mut() else {
            return denied(r);
        };
        if s.host != host || s.token != key {
            return denied(r);
        }
        if route == "/claim" && !s.paired {
            let Ok(token) = secret() else {
                return fail(r, 500, "Gagal membuat sesi.");
            };
            s.paired = true;
            s.qr.clear();
            s.token = token.clone();
            s.expires = Instant::now() + Duration::from_secs(900);
            drop(st);
            return answer(r, 200, json!({"token":token,"seconds":900}));
        }
        if !s.paired {
            return denied(r);
        }
        if route == "/ping" {
            return answer(
                r,
                200,
                json!({"seconds":s.expires.saturating_duration_since(Instant::now()).as_secs()}),
            );
        }
    }
    let Ok(id) = secret() else {
        return fail(r, 500, "Gagal menyimpan item.");
    };
    let item = if route == "/text" {
        let Ok(data) = read_body(&mut r, 64 * 1024) else {
            return fail(r, 413, "Teks kosong atau melebihi 64 KiB.");
        };
        if !std::str::from_utf8(&data).is_ok_and(|s| !s.trim().is_empty() && !s.contains('\0')) {
            return fail(r, 400, "Teks tidak valid.");
        }
        Item {
            id,
            kind: "text",
            mime: "text/plain; charset=utf-8",
            data,
            width: 0,
            height: 0,
            created: Instant::now(),
        }
    } else if route == "/photo" || route.starts_with("/photo?kb=") {
        let target = match route.strip_prefix("/photo?kb=") {
            None => None,
            Some(n) => match n.parse::<u32>() {
                Ok(n @ (100 | 200 | 500 | 1000)) => Some(n),
                _ => return fail(r, 400, "Target tidak tersedia."),
            },
        };
        let Ok(data) = read_body(&mut r, PHOTO_LIMIT) else {
            return fail(r, 413, "Batas foto 24 MiB.");
        };
        match media::prepare(&data, target) {
            Ok(photo) => Item {
                id,
                kind: "photo",
                mime: photo.mime,
                data: photo.bytes,
                width: photo.width,
                height: photo.height,
                created: Instant::now(),
            },
            Err(e) => return fail(r, 400, &e),
        }
    } else {
        return fail(r, 404, "Permintaan tidak dikenal.");
    };
    // A stop or a new pairing during compression must invalidate the pending upload.
    let mut st = shared.lock().unwrap();
    st.expire();
    if !st
        .session
        .as_ref()
        .is_some_and(|s| s.host == host && s.token == key && s.paired)
    {
        return denied(r);
    }
    let mut result = item.summary();
    // Only the receiver can opt in. Test mode never touches the OS clipboard.
    if item.kind == "photo" && !st.local && st.session.as_ref().is_some_and(|s| s.auto_photo) {
        result["copied"] = json!(clipboard::copy_photo(&item.data).is_ok());
    }
    st.add(item);
    drop(st);
    answer(r, 200, result)
}
