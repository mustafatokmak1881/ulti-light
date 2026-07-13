//! Minimal HTTP settings server on WIFI_HTTP_PORT (no heavy framework).

use core::str;

use embassy_net::tcp::TcpSocket;
use embassy_time::{Duration, Timer};
use esp_println::println;

use crate::constants::WIFI_HTTP_PORT;
use crate::games::cs2::gunshot_config;
use crate::idle_effect::IDLE_THEME_COUNT;
use crate::led_brightness::{self, set_fx_level, set_idle_level};
use crate::wifi_cred;
use crate::wifi_sta::NetStack;

const HTML: &str = include_str!("web_ui.html");

#[embassy_executor::task]
pub async fn web_task(stack: NetStack) -> ! {
    let mut rx_buf = [0u8; 2048];
    let mut tx_buf = [0u8; 2048];

    loop {
        if !stack.is_link_up() {
            Timer::after(Duration::from_millis(500)).await;
            continue;
        }

        let mut socket = TcpSocket::new(stack, &mut rx_buf, &mut tx_buf);
        socket.set_timeout(Some(Duration::from_secs(20)));

        println!("[wifi][http] listening :{}", WIFI_HTTP_PORT);
        if let Err(e) = socket.accept(WIFI_HTTP_PORT).await {
            println!("[wifi][http] accept err: {:?}", e);
            Timer::after(Duration::from_millis(200)).await;
            continue;
        }
        println!("[wifi][http] client connected");

        let mut req = [0u8; 1536];
        let n = match socket.read(&mut req).await {
            Ok(0) | Err(_) => {
                socket.close();
                continue;
            }
            Ok(n) => n,
        };

        let req_str = str::from_utf8(&req[..n]).unwrap_or("");
        let (status, body, content_type) = handle_request(req_str);

        let mut header = heapless::String::<160>::new();
        let _ = core::fmt::write(
            &mut header,
            format_args!(
                "HTTP/1.0 {status}\r\nContent-Type: {content_type}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                body.len()
            ),
        );

        let _ = embedded_io_async::Write::write_all(&mut socket, header.as_bytes()).await;
        let _ = embedded_io_async::Write::write_all(&mut socket, body.as_bytes()).await;
        socket.close();
        Timer::after(Duration::from_millis(50)).await;
    }
}

fn handle_request(req: &str) -> (&'static str, heapless::String<8192>, &'static str) {
    let line = req.lines().next().unwrap_or("");
    let mut parts = line.split_whitespace();
    let method = parts.next().unwrap_or("");
    let path = parts.next().unwrap_or("/");

    if method == "GET" && (path == "/" || path == "/ui") {
        let mut body = heapless::String::<8192>::new();
        let _ = body.push_str(HTML);
        return ("200 OK", body, "text/html; charset=utf-8");
    }

    if method == "GET" && path == "/api/status" {
        let mut body = heapless::String::<8192>::new();
        let _ = body.push_str("{\"phase\":\"");
        let _ = body.push_str(wifi_cred::phase().as_str());
        let _ = body.push_str("\",\"idle\":");
        push_u8(&mut body, led_brightness::idle_level());
        let _ = body.push_str(",\"fx\":");
        push_u8(&mut body, led_brightness::fx_level());
        let _ = body.push('}');
        return ("200 OK", body, "application/json");
    }

    if method == "POST" {
        if let Some(rest) = path.strip_prefix("/api/theme/") {
            if let Ok(id) = rest.parse::<u8>() {
                if id < IDLE_THEME_COUNT {
                    wifi_cred::queue_theme(id);
                    println!("[wifi][http] theme i{id}");
                    return ok_text();
                }
            }
            return bad();
        }
        if let Some(rest) = path.strip_prefix("/api/idle/") {
            if let Ok(level) = rest.parse::<u8>() {
                set_idle_level(level);
                println!("[wifi][http] idle Bi{level}");
                return ok_text();
            }
            return bad();
        }
        if let Some(rest) = path.strip_prefix("/api/fx/") {
            if let Ok(level) = rest.parse::<u8>() {
                set_fx_level(level);
                println!("[wifi][http] fx Bf{level}");
                return ok_text();
            }
            return bad();
        }
        if let Some(rest) = path.strip_prefix("/api/gunshot/") {
            let mut it = rest.split('/');
            if let (Some(rs), Some(gs), Some(bs)) = (it.next(), it.next(), it.next()) {
                if let (Ok(r), Ok(g), Ok(b)) = (rs.parse::<u8>(), gs.parse::<u8>(), bs.parse::<u8>()) {
                    gunshot_config::set_color(r, g, b);
                    println!("[wifi][http] gunshot {r},{g},{b}");
                    return ok_text();
                }
            }
            return bad();
        }
        if let Some(rest) = path.strip_prefix("/api/gunshot-random/") {
            if let Ok(v) = rest.parse::<u8>() {
                gunshot_config::set_random(v != 0);
                return ok_text();
            }
            return bad();
        }
        if let Some(rest) = path.strip_prefix("/api/gunshot-vivid/") {
            if let Ok(v) = rest.parse::<u8>() {
                gunshot_config::set_random_vivid(v != 0);
                return ok_text();
            }
            return bad();
        }
    }

    let mut body = heapless::String::<8192>::new();
    let _ = body.push_str("not found");
    ("404 Not Found", body, "text/plain")
}

fn ok_text() -> (&'static str, heapless::String<8192>, &'static str) {
    let mut body = heapless::String::<8192>::new();
    let _ = body.push_str("OK");
    ("200 OK", body, "text/plain")
}

fn bad() -> (&'static str, heapless::String<8192>, &'static str) {
    let mut body = heapless::String::<8192>::new();
    let _ = body.push_str("BAD");
    ("400 Bad Request", body, "text/plain")
}

fn push_u8(s: &mut heapless::String<8192>, v: u8) {
    if v >= 100 {
        let _ = s.push(char::from(b'0' + v / 100));
    }
    if v >= 10 {
        let _ = s.push(char::from(b'0' + (v / 10) % 10));
    }
    let _ = s.push(char::from(b'0' + v % 10));
}
