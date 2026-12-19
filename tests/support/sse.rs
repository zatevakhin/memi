#![allow(dead_code)]

use std::time::Duration;

use serde_json::Value;

pub struct Frame {
    pub name: String,
    pub id: Option<i64>,
    pub data: Value,
}

pub struct TestSse {
    response: reqwest::Response,
    buffer: Vec<u8>,
}

impl TestSse {
    pub async fn connect(url: &str, since: Option<i64>) -> Self {
        let http = reqwest::Client::builder()
            .tls_certs_only([]) // Plain HTTP; the Nix build sandbox has no CA certificates.
            .no_proxy()
            .connect_timeout(Duration::from_secs(2))
            .build()
            .unwrap();
        let mut request = http.get(format!("{url}/ui/api/events"));
        if let Some(seq) = since {
            request = request.header("Last-Event-ID", seq.to_string());
        }
        let response = tokio::time::timeout(Duration::from_secs(2), request.send())
            .await
            .unwrap()
            .unwrap()
            .error_for_status()
            .unwrap();
        assert_eq!(response.headers()["content-type"], "text/event-stream");
        Self {
            response,
            buffer: Vec::new(),
        }
    }

    pub async fn next(&mut self) -> Option<Frame> {
        while let Some(chunk) = {
            if let Some(end) = self.buffer.windows(2).position(|bytes| bytes == b"\n\n") {
                let lines = String::from_utf8(self.buffer.drain(..end + 2).collect()).unwrap();
                let mut frame = Frame {
                    name: "message".into(),
                    id: None,
                    data: Value::Null,
                };
                for line in lines.lines() {
                    if let Some(id) = line.strip_prefix("id: ") {
                        frame.id = Some(id.parse().unwrap());
                    } else if let Some(name) = line.strip_prefix("event: ") {
                        frame.name = name.to_owned();
                    } else if let Some(data) = line.strip_prefix("data: ") {
                        frame.data = serde_json::from_str(data).unwrap();
                    }
                }
                return Some(frame);
            }
            self.response.chunk().await.unwrap()
        } {
            self.buffer.extend_from_slice(&chunk);
        }
        assert!(self.buffer.is_empty());
        None
    }

    pub async fn recv(&mut self) -> Option<Frame> {
        tokio::time::timeout(Duration::from_secs(2), self.next())
            .await
            .expect("SSE frame not delivered promptly")
    }
}
