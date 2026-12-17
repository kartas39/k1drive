//! An HTTP/1.1 server on the loopback that takes the bodies of requests and drops them
//! ([`UploadSink`]): what a service's test sends a part of an upload to, to measure what the
//! sending side holds. It reads each body into one buffer of [`UploadSink::READ`] bytes and
//! answers every request with the same answer, as the service would answer that part. Built
//! with the feature `testing` alone.
//!
//! **State owned:** the answer it gives, and how many body bytes it took.
//!
//! **Tested without the rest:** through the services' tests of what a part holds.

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;

use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::net::{TcpListener, TcpStream};

/// The server, listening until it is dropped.
pub struct UploadSink {
    address: String,
    received: Arc<AtomicU64>,
    accepting: tokio::task::JoinHandle<()>,
}

impl UploadSink {
    /// What one read of a body takes.
    pub const READ: usize = 64 * 1024;

    /// A server that answers every request with `answer`: its status line, its headers, a blank
    /// line and its body, as they go on the wire.
    pub async fn start(answer: String) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").await.expect("a port on the loopback");
        let address = format!("http://{}", listener.local_addr().expect("the port"));
        let (received, answer) = (Arc::new(AtomicU64::new(0)), Arc::new(answer));
        let accepting = tokio::spawn({
            let received = Arc::clone(&received);
            async move {
                while let Ok((stream, _)) = listener.accept().await {
                    tokio::spawn(serve(stream, Arc::clone(&answer), Arc::clone(&received)));
                }
            }
        });
        Self { address, received, accepting }
    }

    /// `http://127.0.0.1:<port>`.
    pub fn address(&self) -> &str {
        &self.address
    }

    /// The body bytes taken so far, of every request.
    pub fn received(&self) -> u64 {
        self.received.load(Ordering::SeqCst)
    }
}

impl Drop for UploadSink {
    fn drop(&mut self) {
        self.accepting.abort();
    }
}

/// The requests of one connection, one after another, until it closes.
async fn serve(stream: TcpStream, answer: Arc<String>, received: Arc<AtomicU64>) {
    let mut stream = BufReader::new(stream);
    let mut body = vec![0; UploadSink::READ];
    loop {
        let mut length = 0u64;
        let mut line = String::new();
        loop {
            line.clear();
            match stream.read_line(&mut line).await {
                Ok(0) | Err(_) => return,
                Ok(_) => {}
            }
            if line == "\r\n" {
                break;
            }
            if let Some((name, value)) = line.split_once(':') {
                if name.eq_ignore_ascii_case("content-length") {
                    length = value.trim().parse().unwrap_or(0);
                }
            }
        }
        while length > 0 {
            let asked = length.min(UploadSink::READ as u64) as usize;
            match stream.read(&mut body[..asked]).await {
                Ok(0) | Err(_) => return,
                Ok(read) => {
                    length -= read as u64;
                    received.fetch_add(read as u64, Ordering::SeqCst);
                }
            }
        }
        if stream.get_mut().write_all(answer.as_bytes()).await.is_err() {
            return;
        }
    }
}
