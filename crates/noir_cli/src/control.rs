//! Control channel: newline-delimited JSON over TCP, on loopback only.
//!
//! One client at a time. Each request line gets exactly one reply line.
//! Requests go to the game's thread through `deliver`, so the game only
//! changes between frames, never in the middle of one.

use std::io::{BufRead, BufReader, Write};
use std::net::{SocketAddr, TcpListener, ToSocketAddrs};
use std::sync::mpsc;

/// One request line and where to send its reply.
pub struct Incoming {
    pub line: String,
    pub reply: mpsc::Sender<String>,
}

/// Resolves `addr` and refuses anything but a loopback address, since the
/// channel has no authentication.
pub fn parse_addr(addr: &str) -> Result<SocketAddr, String> {
    let resolved: Vec<SocketAddr> = addr
        .to_socket_addrs()
        .map_err(|e| {
            format!("`--control` needs HOST:PORT such as 127.0.0.1:7777, got `{addr}` ({e}).")
        })?
        .collect();
    resolved
        .iter()
        .find(|a| a.ip().is_loopback())
        .copied()
        .filter(|_| resolved.iter().all(|a| a.ip().is_loopback()))
        .ok_or_else(|| {
            format!(
                "`--control {addr}` is not a loopback address. The control channel has no \
                 password, so it only listens on this machine: use 127.0.0.1:PORT."
            )
        })
}

pub fn bind(addr: SocketAddr) -> Result<TcpListener, String> {
    TcpListener::bind(addr).map_err(|e| {
        format!("cannot listen on {addr}: {e}. Pick another port, or use port 0 for any free one.")
    })
}

/// Serves clients on a background thread. `deliver` hands each request to
/// the game and returns false once the game is gone.
pub fn serve(listener: TcpListener, deliver: impl Fn(Incoming) -> bool + Send + 'static) {
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(stream) = stream else { continue };
            let Ok(mut writer) = stream.try_clone() else {
                continue;
            };
            for line in BufReader::new(stream).lines() {
                let Ok(line) = line else { break };
                if line.trim().is_empty() {
                    continue;
                }
                let (tx, rx) = mpsc::channel();
                let reply = if deliver(Incoming { line, reply: tx }) {
                    rx.recv().unwrap_or_else(|_| ended())
                } else {
                    ended()
                };
                if writeln!(writer, "{reply}").is_err() {
                    break;
                }
            }
        }
    });
}

fn ended() -> String {
    r#"{"ok":false,"error":"the game has ended."}"#.into()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_loopback_is_allowed() {
        assert!(parse_addr("127.0.0.1:7777").is_ok());
        assert!(parse_addr("[::1]:7777").is_ok());
        assert!(parse_addr("0.0.0.0:7777").unwrap_err().contains("loopback"));
        assert!(
            parse_addr("192.168.1.5:7777")
                .unwrap_err()
                .contains("loopback")
        );
        assert!(parse_addr("nonsense").unwrap_err().contains("HOST:PORT"));
    }
}
