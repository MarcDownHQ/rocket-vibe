use super::*;
use crate::delivery::{self, Worker};
use rv_client::NativeClient;
use std::{
    io::{Read as _, Write as _},
    net::{TcpListener, TcpStream},
    sync::atomic::AtomicBool,
    thread,
    time::Duration,
};

fn wall() -> std::result::Result<u64, delivery::Error> {
    Ok(now())
}

#[derive(Default)]
struct Book {
    lookup: u16,
    lookups: usize,
    posts: Vec<PublishKeyPackages>,
}
struct Server {
    url: String,
    book: Arc<Mutex<Book>>,
    stopped: Arc<AtomicBool>,
    join: Option<thread::JoinHandle<()>>,
}
fn receive(stream: &mut TcpStream) -> (String, String, Vec<u8>) {
    stream.set_nonblocking(false).unwrap();
    stream
        .set_read_timeout(Some(Duration::from_secs(15)))
        .unwrap();
    let mut bytes = Vec::new();
    let mut buffer = [0; 4096];
    loop {
        let n = stream.read(&mut buffer).unwrap();
        assert!(n > 0);
        bytes.extend_from_slice(&buffer[..n]);
        let Some(end) = bytes.windows(4).position(|w| w == b"\r\n\r\n") else {
            continue;
        };
        let headers = std::str::from_utf8(&bytes[..end]).unwrap();
        let length = headers
            .lines()
            .find_map(|h| {
                let (name, value) = h.split_once(':')?;
                name.eq_ignore_ascii_case("content-length")
                    .then(|| value.trim().parse::<usize>().unwrap())
            })
            .unwrap_or(0);
        if bytes.len() < end + 4 + length {
            continue;
        }
        let mut first = headers.lines().next().unwrap().split_whitespace();
        return (
            first.next().unwrap().into(),
            first.next().unwrap().into(),
            bytes[end + 4..end + 4 + length].to_vec(),
        );
    }
}
impl Server {
    fn new(account: &Account) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        listener.set_nonblocking(true).unwrap();
        let book = Arc::new(Mutex::new(Book {
            lookup: 404,
            ..Book::default()
        }));
        let stopped = Arc::new(AtomicBool::new(false));
        let (closed, stored, manager) = (stopped.clone(), book.clone(), account.manager.clone());
        let user = account.root.user.clone();
        let join = thread::spawn(move || {
            while !closed.load(Ordering::Acquire) {
                let mut stream = match listener.accept() {
                    Ok((stream, _)) => stream,
                    Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {
                        thread::sleep(Duration::from_millis(2));
                        continue;
                    }
                    Err(error) => panic!("fixture accept failed: {error}"),
                };
                let (method, path, body) = receive(&mut stream);
                let mut book = stored.lock().unwrap();
                let (status, reply) = match (method.as_str(), path.as_str()) {
                    (_, "/.well-known/vibez") => (
                        200,
                        serde_json::to_value(rv_protocol::Discovery {
                            product: "vibez".into(),
                            instance_id: "instance".into(),
                            data_epoch: "epoch".into(),
                            server_version: "fixture".into(),
                            protocol_versions: vec![1],
                            api_path: "/api/v1".into(),
                            capabilities: rv_protocol::Capabilities::default(),
                            icon_revision: None,
                        })
                        .unwrap(),
                    ),
                    (_, "/api/v1/me") => (
                        200,
                        serde_json::to_value(rv_protocol::User {
                            id: user.clone(),
                            username: user.clone(),
                            display_name: user.clone(),
                            ..Default::default()
                        })
                        .unwrap(),
                    ),
                    (_, "/api/v1/me/sessions") => (
                        200,
                        serde_json::to_value(vec![rv_protocol::parity::DeviceSession {
                            id: manager.scope().device.clone(),
                            label: "fixture".into(),
                            created_at: "0".into(),
                            last_seen_at: "0".into(),
                            expires_at: "0".into(),
                            current: true,
                        }])
                        .unwrap(),
                    ),
                    ("GET", path) if path.starts_with("/api/v1/e2ee/operations/") => {
                        book.lookups += 1;
                        let code = if book.lookup == 404 {
                            "not_found"
                        } else {
                            "unavailable"
                        };
                        (
                            book.lookup,
                            serde_json::json!({"code": code, "request_id": "packages-fixture"}),
                        )
                    }
                    ("POST", "/api/v1/e2ee/key-packages") => {
                        book.posts.push(serde_json::from_slice(&body).unwrap());
                        let receipt = manager
                            .inspect(|_, records| {
                                let state: State =
                                    serde_json::from_slice(records.get(RECORD).unwrap()).unwrap();
                                Ok(state.pending.unwrap().expected)
                            })
                            .unwrap();
                        (200, serde_json::to_value(receipt).unwrap())
                    }
                    (method, path) => panic!("unexpected fixture route {method} {path}"),
                };
                drop(book);
                let body = serde_json::to_vec(&reply).unwrap();
                write!(
                    stream,
                    "HTTP/1.1 {status} fixture\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                    body.len()
                )
                .unwrap();
                stream.write_all(&body).unwrap();
            }
        });
        Self {
            url,
            book,
            stopped,
            join: Some(join),
        }
    }
    fn worker(&self, account: &Account) -> Worker {
        let client = NativeClient::new(&self.url).unwrap();
        client.update_token("fixture-token".into());
        Worker::new(account.manager.clone(), account.root.clone(), client)
            .unwrap()
            .with_clock(wall)
    }
}
impl Drop for Server {
    fn drop(&mut self) {
        self.stopped.store(true, Ordering::Release);
        if let Err(error) = self.join.take().unwrap().join()
            && !thread::panicking()
        {
            std::panic::resume_unwind(error);
        }
    }
}

#[tokio::test]
async fn a_batch_for_an_older_device_revision_is_abandoned_on_404_and_replaced() {
    let account = Account::new("bob", "bob-mobile", [2; 16]);
    let original = account.coordinator().prepare("1", 1, account.now).unwrap();
    let abandoned = retained(&account);
    let server = Server::new(&account);
    let receipt = server
        .worker(&account)
        .publish_packages("2".into(), 1)
        .await
        .unwrap();
    let book = server.book.lock().unwrap();
    assert_eq!(book.lookups, 2);
    assert_eq!(book.posts.len(), 1);
    assert_eq!(book.posts[0].device_revision, "2");
    assert_ne!(book.posts[0].operation_id, original.operation_id);
    assert_eq!(receipt.operation_id, book.posts[0].operation_id);
    assert!(destroyed(&account, &abandoned));
    assert!(matches!(
        account.coordinator().pending_lookup(),
        Err(Error::NotPending)
    ));
}

#[tokio::test]
async fn a_still_valid_batch_is_posted_again_on_404_before_a_new_one() {
    let account = Account::new("bob", "bob-mobile", [2; 16]);
    let original = account.coordinator().prepare("1", 1, account.now).unwrap();
    let server = Server::new(&account);
    server
        .worker(&account)
        .publish_packages("1".into(), 2)
        .await
        .unwrap();
    let book = server.book.lock().unwrap();
    assert_eq!(book.posts.len(), 2);
    assert_eq!(bytes(&book.posts[0]), bytes(&original));
    assert_eq!(book.posts[1].packages.len(), 2);
    assert_eq!(retained(&account).len(), 3);
    assert!(!destroyed(&account, &retained(&account)));
}

#[tokio::test]
async fn a_lookup_failure_other_than_404_never_abandons() {
    let account = Account::new("bob", "bob-mobile", [2; 16]);
    let original = account.coordinator().prepare("1", 1, account.now).unwrap();
    let server = Server::new(&account);
    server.book.lock().unwrap().lookup = 503;
    let worker = server.worker(&account);
    assert!(matches!(
        worker.publish_packages("2".into(), 1).await,
        Err(delivery::Error::Network(rv_client::Error::Server {
            status: 503,
            ..
        }))
    ));
    assert!(matches!(
        worker.resume_packages().await,
        Err(delivery::Error::Network(rv_client::Error::Server {
            status: 503,
            ..
        }))
    ));
    assert!(server.book.lock().unwrap().posts.is_empty());
    assert_eq!(
        account.coordinator().pending_lookup().unwrap().operation_id,
        original.operation_id
    );
    assert!(!destroyed(&account, &retained(&account)));
}
