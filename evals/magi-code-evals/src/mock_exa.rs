use std::io::{Read, Write};
use std::net::TcpListener;
use std::sync::mpsc::{self, Receiver};
use std::thread::{self, JoinHandle};
use std::time::Duration;

pub struct MockExaServer {
    base_url: String,
    requests: Receiver<String>,
    handle: JoinHandle<()>,
}

impl MockExaServer {
    pub fn start(responses: Vec<MockExaResponse>) -> std::io::Result<Self> {
        let listener = TcpListener::bind("127.0.0.1:0")?;
        let address = listener.local_addr()?;
        let (tx, requests) = mpsc::channel();
        let handle = thread::spawn(move || {
            for response in responses {
                let Ok((mut stream, _)) = listener.accept() else {
                    return;
                };
                let mut buf = [0_u8; 16384];
                let Ok(n) = stream.read(&mut buf) else {
                    return;
                };
                if tx
                    .send(String::from_utf8_lossy(&buf[..n]).to_string())
                    .is_err()
                {
                    return;
                }
                if !response.delay.is_zero() {
                    thread::sleep(response.delay);
                }
                if stream.write_all(response.raw_http.as_bytes()).is_err() {
                    return;
                }
            }
        });

        Ok(Self {
            base_url: format!("http://{address}"),
            requests,
            handle,
        })
    }

    pub fn base_url(&self) -> &str {
        &self.base_url
    }

    pub fn recv_request(&self) -> Result<String, mpsc::RecvError> {
        self.requests.recv()
    }

    pub fn try_recv_request(&self) -> Result<String, mpsc::TryRecvError> {
        self.requests.try_recv()
    }

    pub fn finish(self) -> thread::Result<()> {
        self.handle.join()
    }
}

pub struct MockExaResponse {
    raw_http: String,
    delay: Duration,
}

impl MockExaResponse {
    pub fn search_results(results: Vec<MockExaResult>) -> Self {
        let body = serde_json::json!({"results": results}).to_string();
        Self::json_ok(body)
    }

    pub fn single_result(title: &str, url: &str, text: &str) -> Self {
        Self::search_results(vec![MockExaResult::new(title, url).text(text)])
    }

    pub fn empty_results() -> Self {
        Self::search_results(Vec::new())
    }

    pub fn missing_api_key() -> Self {
        Self::status(401, r#"{"error":"missing API key"}"#)
    }

    pub fn malformed_json() -> Self {
        Self::ok_with_body("not-json")
    }

    pub fn large_result(bytes: usize) -> Self {
        Self::single_result("Large", "https://large.example", &"x".repeat(bytes))
    }

    pub fn with_delay(mut self, delay: Duration) -> Self {
        self.delay = delay;
        self
    }

    pub fn ok_with_body(body: &str) -> Self {
        Self::json_ok(body.to_owned())
    }

    pub fn status(status: u16, body: &str) -> Self {
        let reason = match status {
            400 => "Bad Request",
            401 => "Unauthorized",
            429 => "Too Many Requests",
            500 => "Internal Server Error",
            _ => "Mock Status",
        };
        Self {
            raw_http: format!(
                "HTTP/1.1 {status} {reason}\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{body}",
                body.len()
            ),
            delay: Duration::ZERO,
        }
    }

    fn json_ok(body: String) -> Self {
        Self {
            raw_http: format!(
                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{body}",
                body.len()
            ),
            delay: Duration::ZERO,
        }
    }
}

#[derive(serde::Serialize)]
pub struct MockExaResult {
    title: String,
    url: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    text: Option<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    highlights: Vec<String>,
}

impl MockExaResult {
    pub fn new(title: &str, url: &str) -> Self {
        Self {
            title: title.to_owned(),
            url: url.to_owned(),
            text: None,
            highlights: Vec::new(),
        }
    }

    pub fn text(mut self, text: &str) -> Self {
        self.text = Some(text.to_owned());
        self
    }

    pub fn highlight(mut self, highlight: &str) -> Self {
        self.highlights.push(highlight.to_owned());
        self
    }
}
