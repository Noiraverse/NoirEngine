//! Control channel: newline-delimited JSON over TCP, on loopback only.
//!
//! One client at a time. Each request line gets exactly one reply line.
//! Requests go to the game's thread through `deliver`, so the game only
//! changes between frames, never in the middle of one.

use std::io::{BufRead, BufReader, Read, Write};
use std::net::{SocketAddr, TcpListener, ToSocketAddrs};
use std::sync::mpsc;

/// One request line and where to send its reply.
pub struct Incoming {
    pub line: String,
    pub reply: mpsc::Sender<String>,
    /// Signalled once the reply is written to the client.
    pub written: mpsc::Receiver<()>,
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

/// The longest request line, in bytes. A longer one closes the connection,
/// so a client can't fill memory with a line that never ends.
pub const MAX_LINE: usize = 1 << 20;

/// True for an HTTP request line, such as a web page's `fetch` to the
/// port. The connection is closed before any line of it runs, since a
/// page's body lines would otherwise reach the game.
fn is_http(line: &str) -> bool {
    let mut words = line.split_whitespace();
    let method = words.next().unwrap_or("");
    method.bytes().all(|b| b.is_ascii_uppercase())
        && !method.is_empty()
        && words.nth(1).is_some_and(|v| v.starts_with("HTTP/"))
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
            let mut reader = BufReader::new(stream);
            loop {
                let mut buf = Vec::new();
                match (&mut reader)
                    .take(MAX_LINE as u64 + 1)
                    .read_until(b'\n', &mut buf)
                {
                    Ok(0) | Err(_) => break,
                    Ok(_) => {}
                }
                if buf.len() > MAX_LINE {
                    let _ = writeln!(
                        writer,
                        r#"{{"ok":false,"error":"a request line is over {MAX_LINE} bytes; closing."}}"#
                    );
                    break;
                }
                let line = String::from_utf8_lossy(&buf).trim_end().to_string();
                if is_http(&line) {
                    break;
                }
                if line.trim().is_empty() {
                    continue;
                }
                let (tx, rx) = mpsc::channel();
                let (wtx, written) = mpsc::channel();
                let reply = if deliver(Incoming {
                    line,
                    reply: tx,
                    written,
                }) {
                    rx.recv().unwrap_or_else(|_| ended())
                } else {
                    ended()
                };
                // One write, not `writeln!`'s two: the second would sit up to
                // 40 ms waiting for the client to acknowledge the first.
                if writer.write_all(format!("{reply}\n").as_bytes()).is_err() {
                    break;
                }
                let _ = wtx.send(());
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
    fn http_request_lines_are_spotted() {
        assert!(is_http("POST / HTTP/1.1"));
        assert!(is_http("GET /x?y=1 HTTP/1.0"));
        assert!(!is_http(r#"{"cmd":"step"}"#));
        assert!(!is_http("step HTTP/1.1"));
    }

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
