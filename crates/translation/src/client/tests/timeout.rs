use super::*;
use std::{
    io::{Read, Write},
    net::TcpListener,
    thread,
};

#[test]
fn timed_out_body_returns_an_error_without_a_second_request() {
    let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
    let address = listener.local_addr().unwrap();
    let peer = thread::spawn(move || {
        listener.set_nonblocking(true).unwrap();
        let start = Instant::now();
        let mut socket = loop {
            match listener.accept() {
                Ok((socket, _)) => break socket,
                Err(e)
                    if e.kind() == std::io::ErrorKind::WouldBlock
                        && start.elapsed() < Duration::from_secs(3) =>
                {
                    thread::sleep(Duration::from_millis(4))
                }
                _ => panic!("missing expected local request"),
            }
        };
        socket.set_nonblocking(false).unwrap();
        socket
            .set_read_timeout(Some(Duration::from_secs(2)))
            .unwrap();
        let mut bytes = [0; 4096];
        assert!(socket.read(&mut bytes).unwrap() > 0);
        socket
            .write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 100\r\nConnection: close\r\n\r\n{")
            .unwrap();
        thread::sleep(Duration::from_millis(450));
        assert!(listener.accept().is_err());
    });
    let dir = tempfile::tempdir().unwrap();
    let store = Store::isolated(dir.path().to_owned());
    let config = store.load().unwrap();
    let mut draft = config.draft(Provider::Ollama);
    draft.current_mut().base_url = format!("http://{address}");
    let connection = store.prepare_connection(&config, &draft).unwrap();
    let mut client = Client::new().unwrap();
    client.discovery = Duration::from_millis(170);
    let outcome = client.check(&connection, &Cancel::new());
    peer.join().unwrap();
    assert_eq!(outcome, Err(Error::Timeout));
}
