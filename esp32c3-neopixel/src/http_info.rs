//! Tiny HTTP status page on TCP port 80.
//! Browser: http://<device-ip>/  → device info (IP, UDP port, WiFi phase, name).
//!
//! Uses TcpSocket inherent `read_with` / `write_with` (no embedded-io-async version pin).

use core::fmt::Write as _;

use embassy_net::tcp::TcpSocket;
use embassy_net::Stack;
use embassy_time::{Duration, Timer};
use esp_println::println;
use heapless::String;
use static_cell::StaticCell;

const HTTP_PORT: u16 = 80;

static RX_BUF: StaticCell<[u8; 1024]> = StaticCell::new();
static TX_BUF: StaticCell<[u8; 2048]> = StaticCell::new();

pub async fn run_http(stack: Stack<'_>) {
    loop {
        if stack.config_v4().is_some() {
            break;
        }
        Timer::after(Duration::from_millis(400)).await;
    }

    if let Some(cfg) = stack.config_v4() {
        let o = cfg.address.address().octets();
        crate::ulti_log::ok("http", "status server listening");
        println!(
            "[http] open http://{}.{}.{}.{}:{}/ for status",
            o[0], o[1], o[2], o[3], HTTP_PORT
        );
    }

    let rx = RX_BUF.init([0; 1024]);
    let tx = TX_BUF.init([0; 2048]);
    let mut socket = TcpSocket::new(stack, rx, tx);
    socket.set_timeout(Some(Duration::from_secs(8)));

    loop {
        match socket.accept(HTTP_PORT).await {
            Ok(()) => {}
            Err(e) => {
                println!("[http] accept: {:?}", e);
                Timer::after(Duration::from_millis(250)).await;
                continue;
            }
        }

        // Drain a bit of the request (path ignored — one page only).
        let mut req = [0u8; 128];
        let _ = socket
            .read_with(|buf| {
                let n = buf.len().min(req.len());
                req[..n].copy_from_slice(&buf[..n]);
                (n, n)
            })
            .await;

        let mut body: String<900> = String::new();
        let _ = write_body(&mut body, stack);

        let mut resp: String<1100> = String::new();
        let _ = write!(
            &mut resp,
            "HTTP/1.1 200 OK\r\nContent-Type: text/html; charset=utf-8\r\nConnection: close\r\nContent-Length: {}\r\n\r\n{}",
            body.len(),
            body.as_str()
        );

        let bytes = resp.as_bytes();
        let mut sent = 0usize;
        while sent < bytes.len() {
            match socket
                .write_with(|buf| {
                    let n = buf.len().min(bytes.len() - sent);
                    buf[..n].copy_from_slice(&bytes[sent..sent + n]);
                    (n, n)
                })
                .await
            {
                Ok(n) => sent += n,
                Err(_) => break,
            }
        }

        socket.close();
        Timer::after(Duration::from_millis(30)).await;
        socket.abort();
    }
}

fn write_body(out: &mut String<900>, stack: Stack<'_>) -> core::fmt::Result {
    let phase = crate::wifi_status::phase_name();
    let activity = crate::device_activity::name();
    let mut ip = String::<24>::new();
    if let Some(cfg) = stack.config_v4() {
        let o = cfg.address.address().octets();
        let _ = write!(&mut ip, "{}.{}.{}.{}", o[0], o[1], o[2], o[3]);
    } else {
        let _ = ip.push_str("no-ip");
    }

    let mut ssid = heapless::String::<32>::new();
    let mut pass = heapless::String::<64>::new();
    crate::wifi_creds::copy_creds(&mut ssid, &mut pass);
    let _ = pass;

    write!(
        out,
        "<!DOCTYPE html><html><head><meta charset=utf-8>\
<meta name=viewport content=\"width=device-width,initial-scale=1\">\
<title>ULTI-LIGHT</title>\
<style>body{{font-family:system-ui,sans-serif;background:#0f1115;color:#e8eaed;padding:1.5rem}}\
h1{{color:#7dd3fc;margin:0 0 .5rem}} .ok{{color:#4ade80}} .bad{{color:#f87171}} .muted{{color:#9ca3af}}\
table{{border-collapse:collapse;margin-top:1rem}} td{{padding:.35rem .8rem .35rem 0}}\
code{{background:#1f2937;padding:.15rem .4rem;border-radius:4px}}</style></head><body>\
<h1>ULTI-LIGHT</h1>\
<p class=muted>NeoPixel ESP32-C3 status</p>\
<table>\
<tr><td class=muted>Name</td><td><code>ULTI-LIGHT</code></td></tr>\
<tr><td class=muted>IP</td><td><code>{}</code></td></tr>\
<tr><td class=muted>HTTP</td><td><code>{}:{}</code></td></tr>\
<tr><td class=muted>UDP music</td><td><code>{}:42424</code></td></tr>\
<tr><td class=muted>TCP control</td><td><code>{}:42426</code></td></tr>\
<tr><td class=muted>Announce</td><td><code>ULTI-HERE → :42425</code></td></tr>\
<tr><td class=muted>WiFi SSID</td><td><code>{}</code></td></tr>\
<tr><td class=muted>Activity</td><td><code>{}</code></td></tr>\
<tr><td class=muted>WiFi phase</td><td class={}><code>{}</code></td></tr>\
<tr><td class=muted>Link</td><td class={}><code>{}</code></td></tr>\
</table>\
<p class=muted style=\"margin-top:1.5rem\">PC discovers this unit via UDP <code>ULTI-HERE</code> on port 42425. \
Music on UDP 42424; commands on TCP 42426.</p>\
</body></html>",
        ip.as_str(),
        ip.as_str(),
        HTTP_PORT,
        ip.as_str(),
        ip.as_str(),
        ssid.as_str(),
        activity,
        if phase == "ok" {
            "ok"
        } else if phase == "fail" {
            "bad"
        } else {
            "muted"
        },
        phase,
        if stack.is_link_up() { "ok" } else { "bad" },
        if stack.is_link_up() { "up" } else { "down" },
    )
}
