//! Upload one screenshot to gambar and get its public link.
//!
//! gambar has no plain upload API; agents use its MCP endpoint. An upload is two HTTPS requests:
//! an MCP `create_upload_session` call with the bearer token, then a multipart POST of the file to
//! the session URL it returns. gambar's MCP endpoint is stateless and answers in plain JSON, so no
//! MCP library is needed.

pub mod geometry;
pub mod recent;
pub mod style;

use std::fmt;
use std::path::Path;
use std::time::Duration;

use serde::Deserialize;
use serde_json::{json, Value};

/// The default gambar server.
pub const DEFAULT_SERVER: &str = "https://gambar.taurelio.dev";

/// The tag every potret upload carries in gambar.
pub const TAG: &str = "potret";

const MCP_PROTOCOL: &str = "2025-06-18";

/// A gambar client. Its `Debug` output never shows the token.
pub struct Client {
    server: String,
    token: String,
    temporary: bool,
    agent: ureq::Agent,
}

/// An uploaded image.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Link {
    pub code: String,
    pub url: String,
}

/// Why an upload failed. Messages are written for a notification and never contain the token or
/// the upload-session URL.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Error {
    /// gambar refused the token (HTTP 401).
    BadToken,
    /// The server could not be reached, or the connection failed.
    Network(String),
    /// gambar answered but refused the request or the file, with its reason.
    Gambar(String),
    /// The screenshot file could not be read.
    File(String),
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Error::BadToken => write!(
                f,
                "gambar refused the token; make a new one on gambar's Connect page"
            ),
            Error::Network(why) => write!(f, "could not reach gambar: {why}"),
            Error::Gambar(why) => write!(f, "gambar refused the upload: {why}"),
            Error::File(why) => write!(f, "could not read the screenshot: {why}"),
        }
    }
}

impl std::error::Error for Error {}

impl fmt::Debug for Client {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Client")
            .field("server", &self.server)
            .field("token", &"<hidden>")
            .field("temporary", &self.temporary)
            .finish()
    }
}

impl Client {
    /// A client for `server` (for example [`DEFAULT_SERVER`]) using an agent `token`.
    pub fn new(server: &str, token: &str) -> Client {
        // The system TLS library and trust store (Security.framework on macOS).
        let tls = ureq::tls::TlsConfig::builder()
            .provider(ureq::tls::TlsProvider::NativeTls)
            .root_certs(ureq::tls::RootCerts::PlatformVerifier)
            .build();
        let agent = ureq::Agent::config_builder()
            .tls_config(tls)
            .http_status_as_error(false)
            .timeout_global(Some(Duration::from_secs(60)))
            .user_agent(concat!("potret/", env!("CARGO_PKG_VERSION")))
            .build()
            .new_agent();
        Client {
            server: server.trim().trim_end_matches('/').to_string(),
            token: token.trim().to_string(),
            temporary: false,
            agent,
        }
    }

    /// Mark uploads as temporary, so the same token may permanently delete them (test runs).
    pub fn temporary(mut self, yes: bool) -> Client {
        self.temporary = yes;
        self
    }

    /// Check that the server answers and accepts the token.
    pub fn check(&self) -> Result<(), Error> {
        self.mcp("tools/list", json!({})).map(|_| ())
    }

    /// Upload the image at `path` with `title`; it is public by link and tagged [`TAG`].
    pub fn upload(&self, path: &Path, title: &str) -> Result<Link, Error> {
        let data = std::fs::read(path).map_err(|e| Error::File(e.kind().to_string()))?;
        let name = path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("screenshot.png");
        self.upload_bytes(name, &data, title)
    }

    /// Upload `data` as a file called `name` with `title`.
    pub fn upload_bytes(&self, name: &str, data: &[u8], title: &str) -> Result<Link, Error> {
        let mut args = json!({"max_files": 1, "public": true, "tags": [TAG], "title": title});
        if self.temporary {
            args["temporary"] = json!(true);
        }
        let result = self.mcp(
            "tools/call",
            json!({"name": "create_upload_session", "arguments": args}),
        )?;
        let upload_url = result
            .get("structuredContent")
            .and_then(|s| s.get("upload_url"))
            .and_then(Value::as_str)
            .ok_or_else(|| Error::Gambar("no upload address in gambar's reply".into()))?
            .to_string();
        self.send_file(&upload_url, name, data)
    }

    /// One MCP JSON-RPC request; returns `result`.
    fn mcp(&self, method: &str, params: Value) -> Result<Value, Error> {
        let body = json!({"jsonrpc": "2.0", "id": 1, "method": method, "params": params});
        let mut resp = self
            .agent
            .post(format!("{}/mcp", self.server))
            .header("Authorization", format!("Bearer {}", self.token))
            .header("Accept", "application/json, text/event-stream")
            .header("Mcp-Protocol-Version", MCP_PROTOCOL)
            .send_json(&body)
            .map_err(network)?;
        match resp.status().as_u16() {
            200 => {}
            401 | 403 => return Err(Error::BadToken),
            429 => return Err(Error::Gambar("too many attempts; wait a minute".into())),
            s => return Err(Error::Gambar(format!("HTTP {s}"))),
        }
        let v: Value = resp
            .body_mut()
            .read_json()
            .map_err(|_| Error::Gambar("unreadable reply".into()))?;
        if let Some(e) = v.get("error") {
            let msg = e.get("message").and_then(Value::as_str).unwrap_or("error");
            return Err(Error::Gambar(msg.to_string()));
        }
        let result = v.get("result").cloned().unwrap_or(Value::Null);
        if result.get("isError").and_then(Value::as_bool) == Some(true) {
            let msg = result
                .pointer("/content/0/text")
                .and_then(Value::as_str)
                .unwrap_or("error");
            return Err(Error::Gambar(msg.to_string()));
        }
        Ok(result)
    }

    fn send_file(&self, url: &str, name: &str, data: &[u8]) -> Result<Link, Error> {
        let boundary = format!("potret-{:016x}", nonce());
        let safe_name: String = name
            .chars()
            .filter(|c| !matches!(c, '"' | '\r' | '\n' | '\\'))
            .collect();
        let mut body = Vec::with_capacity(data.len() + 256);
        body.extend_from_slice(
            format!(
                "--{boundary}\r\nContent-Disposition: form-data; name=\"file\"; filename=\"{safe_name}\"\r\nContent-Type: application/octet-stream\r\n\r\n"
            )
            .as_bytes(),
        );
        body.extend_from_slice(data);
        body.extend_from_slice(format!("\r\n--{boundary}--\r\n").as_bytes());

        let mut resp = self
            .agent
            .post(url)
            .header(
                "Content-Type",
                format!("multipart/form-data; boundary={boundary}"),
            )
            .send(&body[..])
            .map_err(network)?;
        let status = resp.status().as_u16();
        let v: Value = resp.body_mut().read_json().unwrap_or(Value::Null);
        if status != 200 {
            let why = v
                .get("error")
                .and_then(Value::as_str)
                .map(str::to_string)
                .unwrap_or_else(|| format!("HTTP {status}"));
            return Err(Error::Gambar(why));
        }
        let reply: UploadReply =
            serde_json::from_value(v).map_err(|_| Error::Gambar("unreadable reply".into()))?;
        let first = reply
            .images
            .into_iter()
            .next()
            .ok_or_else(|| Error::Gambar("empty reply".into()))?;
        match (first.error, first.code, first.url) {
            (Some(e), _, _) if !e.is_empty() => Err(Error::Gambar(e)),
            (_, Some(code), Some(url)) => Ok(Link { code, url }),
            _ => Err(Error::Gambar("no link in reply".into())),
        }
    }
}

#[derive(Deserialize)]
struct UploadReply {
    images: Vec<UploadResult>,
}

#[derive(Deserialize)]
struct UploadResult {
    code: Option<String>,
    url: Option<String>,
    error: Option<String>,
}

/// Describe a transport failure without echoing URLs (the session URL is a secret).
fn network(e: ureq::Error) -> Error {
    let why = match e {
        ureq::Error::Timeout(_) => "timed out".to_string(),
        ureq::Error::HostNotFound => "server not found".to_string(),
        ureq::Error::ConnectionFailed => "connection failed".to_string(),
        ureq::Error::Io(io) => io.kind().to_string(),
        ureq::Error::Tls(_) => "secure connection failed".to_string(),
        ureq::Error::BadUri(_) => "bad server address".to_string(),
        _ => "connection error".to_string(),
    };
    Error::Network(why)
}

fn nonce() -> u64 {
    use std::collections::hash_map::RandomState;
    use std::hash::{BuildHasher, Hasher};
    let mut h = RandomState::new().build_hasher();
    h.write_u128(
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0),
    );
    h.finish()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn debug_hides_token() {
        let c = Client::new(DEFAULT_SERVER, "s3cret-token-value");
        assert!(!format!("{c:?}").contains("s3cret-token-value"));
    }

    #[test]
    fn server_is_normalised() {
        let c = Client::new(" https://example.test/ ", "t");
        assert_eq!(c.server, "https://example.test");
    }
}
