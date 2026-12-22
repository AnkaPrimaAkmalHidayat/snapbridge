#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod clipboard;
mod media;
mod service;
use serde_json::json;
use service::{open_session, secret, serve, State};
use std::{
    net::{Ipv4Addr, UdpSocket},
    sync::{Arc, Mutex},
    time::Duration,
};
use tiny_http::Server;

fn preferred_ip() -> Option<Ipv4Addr> {
    // UDP connect chooses a route without sending a packet to the test network.
    let socket = UdpSocket::bind("0.0.0.0:0").ok()?;
    socket.connect("192.0.2.1:9").ok()?;
    match socket.local_addr().ok()?.ip() {
        std::net::IpAddr::V4(ip) if ip.is_private() => Some(ip),
        _ => None,
    }
}

#[cfg(windows)]
fn open(url: &str) -> bool {
    #[link(name = "shell32")]
    extern "system" {
        fn ShellExecuteW(
            hwnd: isize,
            op: *const u16,
            path: *const u16,
            params: *const u16,
            dir: *const u16,
            show: i32,
        ) -> isize;
    }
    let wide: Vec<u16> = url.encode_utf16().chain([0]).collect();
    let ptr = std::ptr::null();
    unsafe { ShellExecuteW(0, ptr, wide.as_ptr(), ptr, ptr, 1) > 32 }
}
#[cfg(not(windows))]
fn open(url: &str) -> bool {
    println!("{url}");
    true
}

#[cfg(windows)]
fn error_dialog(message: &str) {
    #[link(name = "user32")]
    extern "system" {
        fn MessageBoxW(hwnd: isize, text: *const u16, title: *const u16, flags: u32) -> i32;
    }
    let text: Vec<u16> = message.encode_utf16().chain([0]).collect();
    let title: Vec<u16> = "SnapBridge".encode_utf16().chain([0]).collect();
    unsafe {
        MessageBoxW(0, text.as_ptr(), title.as_ptr(), 0x10);
    }
}
#[cfg(not(windows))]
fn error_dialog(message: &str) {
    eprintln!("{message}");
}

fn main() {
    let local = std::env::args().nth(1).as_deref() == Some("--test-local");
    if let Err(e) = run(local) {
        if local {
            eprintln!("{e}");
        } else {
            error_dialog(&e);
        }
        std::process::exit(1)
    }
}
fn run(local: bool) -> Result<(), String> {
    let server = Server::http(("127.0.0.1", 0)).map_err(|e| e.to_string())?;
    let host = server.server_addr().to_ip().unwrap().to_string();
    let key = secret()?;
    let url = format!("http://{host}/#{key}");
    let ip = if local {
        Some(Ipv4Addr::LOCALHOST)
    } else {
        preferred_ip()
    };
    let shared = Arc::new(Mutex::new(State::new(ip, local)));
    if local {
        let phone = open_session(&shared, Ipv4Addr::LOCALHOST)?;
        println!("{}", json!({"desktop":url,"phone":phone}));
        use std::io::Write;
        let _ = std::io::stdout().flush();
    } else if !open(&url) {
        return Err("Browser tidak dapat dibuka. Periksa browser default Windows.".into());
    }
    loop {
        if let Some(r) = server
            .recv_timeout(Duration::from_millis(500))
            .map_err(|e| e.to_string())?
        {
            serve(r, &host, &shared, Some(&key));
        }
        let mut state = shared.lock().unwrap();
        state.expire();
        if state.quit || state.idle() {
            break;
        }
    }
    Ok(())
}
