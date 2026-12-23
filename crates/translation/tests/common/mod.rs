//! Only dedicated ephemeral loopback listeners see these synthetic bodies.
use lexift_translation::*;
use serde_json::Value;
use std::{
    io::{Read, Write},
    net::{IpAddr, Ipv4Addr, SocketAddr, TcpListener, TcpStream},
    sync::{
        Arc,
        mpsc::{self, Receiver},
    },
    thread::{self, JoinHandle},
    time::Duration,
};

pub struct Reply {
    status: u16,
    mime: &'static str,
    bytes: Vec<u8>,
    pub delay: Duration,
    /// A fixture can hold the response until the caller has verified that
    /// this request reached the peer. Always bounded, even on test failure.
    pub release: Option<Receiver<()>>,
    pub excess: usize,
    pub redirect: bool,
}

impl Reply {
    pub fn body(status: u16, body: impl Into<Vec<u8>>) -> Self {
        Self {
            status,
            mime: "application/json",
            bytes: body.into(),
            delay: Duration::ZERO,
            release: None,
            excess: 0,
            redirect: false,
        }
    }
    pub fn json(value: Value) -> Self {
        Self::body(200, value.to_string())
    }
    pub fn stream(body: String, ollama: bool) -> Self {
        Self {
            mime: if ollama {
                "application/x-ndjson"
            } else {
                "text/event-stream; charset=utf-8"
            },
            ..Self::body(200, body)
        }
    }
}

pub struct Capture {
    pub method: String,
    pub path: String,
    pub body: Value,
    headers: Vec<(String, String)>,
}

impl Capture {
    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(key, _)| key.eq_ignore_ascii_case(name))
            .map(|(_, v)| v.as_str())
    }
}

fn receive(socket: &mut TcpStream) -> Option<Capture> {
    socket
        .set_read_timeout(Some(Duration::from_secs(2)))
        .unwrap();
    let mut message = Vec::new();
    let mut buffer = [0; 4096];
    let index = loop {
        let size = socket.read(&mut buffer).ok()?;
        if size == 0 || message.len() > 256 * 1024 {
            return None;
        }
        message.extend_from_slice(&buffer[..size]);
        if let Some(end) = message.windows(4).position(|window| window == b"\r\n\r\n") {
            break end + 4;
        }
    };
    let mut lines = std::str::from_utf8(&message[..index]).ok()?.lines();
    let mut head = lines.next()?.split_ascii_whitespace();
    let method = head.next()?.to_owned();
    let path = head.next()?.to_owned();
    let headers: Vec<_> = lines
        .filter_map(|line| line.split_once(':'))
        .map(|(key, value)| (key.to_owned(), value.trim().to_owned()))
        .collect();
    let mut capture = Capture {
        method,
        path,
        headers,
        body: Value::Null,
    };
    let count = capture
        .header("content-length")
        .unwrap_or("0")
        .parse::<usize>()
        .ok()?;
    if count > 256 * 1024 {
        return None;
    }
    let start = message.len();
    if start < index + count {
        message.resize(index + count, 0);
        socket.read_exact(&mut message[start..]).ok()?;
    }
    if count > 0 {
        capture.body = serde_json::from_slice(&message[index..index + count]).ok()?;
    }
    Some(capture)
}

pub struct Server {
    addr: SocketAddr,
    queue: Receiver<Capture>,
    task: Option<JoinHandle<()>>,
}

impl Server {
    fn new(loopback: IpAddr, replies: Vec<Reply>) -> Self {
        assert!(loopback.is_loopback());
        let server =
            TcpListener::bind((loopback, 0)).expect("required loopback family unavailable");
        let addr = server.local_addr().unwrap();
        let (sender, queue) = mpsc::sync_channel(replies.len().max(1));
        let task = thread::spawn(move || {
            for reply in replies {
                let Ok((mut socket, _)) = server.accept() else {
                    return;
                };
                socket
                    .set_write_timeout(Some(Duration::from_secs(2)))
                    .unwrap();
                let Some(request) = receive(&mut socket) else {
                    return;
                };
                if sender.send(request).is_err() {
                    return;
                }
                if let Some(gate) = &reply.release
                    && gate.recv_timeout(Duration::from_secs(5)).is_err()
                {
                    return;
                }
                let redirect = if reply.redirect {
                    format!("Location: http://{addr}/must-not-follow\r\n")
                } else {
                    String::new()
                };
                let head = format!(
                    "HTTP/1.1 {} Test\r\nContent-Type: {}\r\nContent-Length: {}\r\n{redirect}Connection: close\r\n\r\n",
                    reply.status,
                    reply.mime,
                    reply.bytes.len() + reply.excess
                );
                if socket.write_all(head.as_bytes()).is_err() {
                    continue;
                }
                if !reply.delay.is_zero() {
                    thread::sleep(reply.delay);
                }
                for part in reply.bytes.chunks(7) {
                    if socket.write_all(part).is_err() {
                        break;
                    }
                }
            }
        });
        Self {
            addr,
            queue,
            task: Some(task),
        }
    }
    pub fn port(&self) -> u16 {
        self.addr.port()
    }
    pub fn url(&self) -> String {
        format!("http://{}", self.addr)
    }
    pub fn take(&self) -> Capture {
        self.queue
            .recv_timeout(Duration::from_secs(2))
            .expect("missing controlled request")
    }
    pub fn no_extra(&self) {
        assert!(self.queue.recv_timeout(Duration::from_millis(60)).is_err());
    }
}
impl Drop for Server {
    fn drop(&mut self) {
        // If an expected request never arrived, wake that listener without
        // payload. The peer is the exact loopback address owned by this test.
        if let Some(task) = self.task.take() {
            if !task.is_finished() {
                drop(TcpStream::connect_timeout(
                    &self.addr,
                    Duration::from_millis(200),
                ));
            }
            let _ = task.join();
        }
    }
}

pub fn credential() -> Arc<Secret> {
    Arc::new(Secret::new(uuid::Uuid::new_v4().simple().to_string().into_bytes()).unwrap())
}

pub fn request() -> Request {
    Request {
        text: "Line one\n桔子 🧩".into(),
        source: SourceLanguage::Auto,
        target: TargetLanguage::SimplifiedChinese,
    }
}

pub struct Fixture {
    pub _dir: tempfile::TempDir,
    pub store: Store,
    pub config: Config,
    pub client: Client,
    pub server: Server,
}

impl Fixture {
    pub fn new(replies: Vec<Reply>) -> Self {
        Self::loopback(Ipv4Addr::LOCALHOST.into(), replies)
    }

    pub fn loopback(address: IpAddr, replies: Vec<Reply>) -> Self {
        let server = Server::new(address, replies);
        let dir = tempfile::tempdir().unwrap();
        let mut store = Store::isolated(dir.path().to_owned());
        // The DeepL test endpoint is intentionally fixed to 127.0.0.1.
        if address == IpAddr::V4(Ipv4Addr::LOCALHOST) {
            store = store.with_deepl_fixture(server.port()).unwrap();
        }
        Self {
            _dir: dir,
            config: store.load().unwrap(),
            store,
            client: Client::new().unwrap(),
            server,
        }
    }
    pub fn save(&mut self, change: Change) {
        self.config = self.store.save(&self.config, &change).unwrap();
    }
    pub fn connect(&mut self, provider: Provider, protocol: Protocol) {
        let mut draft = self.config.draft(provider);
        draft.protocol = protocol;
        draft.current_mut().base_url = if protocol == Protocol::Native {
            self.server.url()
        } else {
            format!("{}/deployment/v1", self.server.url())
        };
        self.save(Change::Connection(draft));
    }
    pub fn select(&mut self, p: Provider, id: &str) {
        let endpoint = self
            .store
            .prepare_connection(&self.config, &self.config.draft(p))
            .unwrap();
        let discovery = self.client.discover(&endpoint, &Cancel::new()).unwrap();
        self.save(Change::Catalog(discovery));
        self.save(Change::ModelEnabled(p, id.into(), true));
        self.save(Change::Select(p, Some(id.into())));
    }
    pub fn translate(&self) -> Result<Translation> {
        self.client.translate(
            self.store.prepare(&self.config)?,
            request(),
            &Cancel::new(),
            |_| {},
        )
    }
}
