//! TCP control plane — reliable host commands (theme, brightness, game FX, Ls, CF/CU…).
//!
//! Port **42426**. Music stays on UDP 42424; discovery on UDP 42425.
//!
//! Protocol: same CRLF text lines as USB/BLE. `ULTI-LIGHT:PROBE` → `ULTI-LIGHT:OK\r\n`.
//! Bytes are pushed into `BLE_RX` so `device_loop` dispatches identically.

use embassy_net::tcp::TcpSocket;
use embassy_net::Stack;
use embassy_time::{Duration, Timer};
use esp_println::println;
use static_cell::StaticCell;

use crate::ble_nus::BLE_RX;

/// Host control TCP port (music remains UDP 42424).
pub const CONTROL_PORT: u16 = 42426;

static RX_BUF: StaticCell<[u8; 1024]> = StaticCell::new();
static TX_BUF: StaticCell<[u8; 512]> = StaticCell::new();

pub async fn run_tcp_control(stack: Stack<'_>) {
    loop {
        if stack.config_v4().is_some() {
            break;
        }
        Timer::after(Duration::from_millis(400)).await;
    }

    if let Some(cfg) = stack.config_v4() {
        let o = cfg.address.address().octets();
        crate::ulti_log::ok("tcp", "control server listening");
        println!(
            "[tcp] control listen {}.{}.{}.{}:{}",
            o[0], o[1], o[2], o[3], CONTROL_PORT
        );
    }

    let rx = RX_BUF.init([0; 1024]);
    let tx = TX_BUF.init([0; 512]);
    let mut socket = TcpSocket::new(stack, rx, tx);
    // Idle clients still heartbeated from host; keep socket alive longer than HTTP page.
    socket.set_timeout(Some(Duration::from_secs(30)));

    loop {
        // Wait for link/IP again after loss.
        if !stack.is_link_up() || stack.config_v4().is_none() {
            Timer::after(Duration::from_millis(400)).await;
            continue;
        }

        match socket.accept(CONTROL_PORT).await {
            Ok(()) => {
                println!("[tcp] client connected");
                crate::idle_effect::note_host_activity();
            }
            Err(e) => {
                println!("[tcp] accept: {:?}", e);
                Timer::after(Duration::from_millis(250)).await;
                continue;
            }
        }

        // Session loop — read until peer closes or link dies.
        let mut line_buf = [0u8; 192];
        let mut line_len: usize = 0;
        loop {
            if !stack.is_link_up() {
                break;
            }
            let mut chunk = [0u8; 256];
            let n = match socket
                .read_with(|buf| {
                    let n = buf.len().min(chunk.len());
                    chunk[..n].copy_from_slice(&buf[..n]);
                    (n, n)
                })
                .await
            {
                Ok(n) => n,
                Err(_) => break,
            };
            if n == 0 {
                // EOF
                break;
            }

            for &b in &chunk[..n] {
                // Feed device_loop the same way UDP/BLE do.
                let _ = BLE_RX.try_send(b);

                // Local PROBE handling for immediate ACK (also handled in dispatch).
                if b == b'\n' {
                    let trimmed = trim_line(&line_buf[..line_len]);
                    if eq_ignore_ascii_case(trimmed, b"ULTI-LIGHT:PROBE")
                        || eq_ignore_ascii_case(trimmed, b"PING")
                    {
                        let reply: &[u8] = if eq_ignore_ascii_case(trimmed, b"PING") {
                            b"PONG\r\n"
                        } else {
                            b"ULTI-LIGHT:OK\r\n"
                        };
                        let _ = write_all(&mut socket, reply).await;
                    }
                    line_len = 0;
                } else if b != b'\r' {
                    if line_len < line_buf.len() {
                        line_buf[line_len] = b;
                        line_len += 1;
                    } else {
                        line_len = 0;
                    }
                }
            }
            crate::idle_effect::note_host_activity();
        }

        println!("[tcp] client disconnected");
        socket.abort();
        Timer::after(Duration::from_millis(50)).await;
    }
}

fn trim_line(s: &[u8]) -> &[u8] {
    let mut a = 0;
    let mut b = s.len();
    while a < b && (s[a] == b' ' || s[a] == b'\t') {
        a += 1;
    }
    while b > a && (s[b - 1] == b' ' || s[b - 1] == b'\t') {
        b -= 1;
    }
    &s[a..b]
}

fn eq_ignore_ascii_case(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    a.iter().zip(b.iter()).all(|(x, y)| x.to_ascii_uppercase() == y.to_ascii_uppercase())
}

async fn write_all(socket: &mut TcpSocket<'_>, data: &[u8]) -> Result<(), ()> {
    let mut sent = 0usize;
    while sent < data.len() {
        match socket
            .write_with(|buf| {
                let n = buf.len().min(data.len() - sent);
                buf[..n].copy_from_slice(&data[sent..sent + n]);
                (n, n)
            })
            .await
        {
            Ok(n) if n > 0 => sent += n,
            _ => return Err(()),
        }
    }
    Ok(())
}
