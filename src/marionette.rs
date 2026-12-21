use serde_json::{json, Value};
use std::fmt;
use std::io::{self, BufReader, Read, Write};
use std::net::{Shutdown, TcpStream, ToSocketAddrs};
use std::time::Duration;

#[derive(Debug)]
pub enum MarionetteError {
    ConnectionRefused { host: String, port: u16 },
    Protocol(String),
    Remote { error: String, message: String },
    Io(io::Error),
}

impl fmt::Display for MarionetteError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::ConnectionRefused { host, port } => write!(
                f,
                "Cannot connect to Zen Browser Marionette at {host}:{port}.\n\
                 Make sure Zen Browser is running with --marionette and MOZ_REMOTE_ALLOW_SYSTEM_ACCESS=1.\n\
                 Hint: run `zenctl init` to configure your launcher, or `zenctl launch --wait 10`."
            ),
            Self::Protocol(msg) => write!(f, "Marionette protocol error: {msg}"),
            Self::Remote { error, message } => write!(f, "{error}: {message}"),
            Self::Io(err) => write!(f, "I/O error: {err}"),
        }
    }
}

impl std::error::Error for MarionetteError {}

impl From<io::Error> for MarionetteError {
    fn from(err: io::Error) -> Self {
        Self::Io(err)
    }
}

pub type Result<T> = std::result::Result<T, MarionetteError>;

/// Maximum Marionette frame payload size (32 MiB) to prevent OOM on malformed/hostile frames.
const MAX_MARIONETTE_FRAME_BYTES: usize = 32 * 1024 * 1024;

/// Encode a JSON value into a Marionette v3 length-prefixed frame: `<byte_len>:<utf8_json>`.
pub fn encode_frame(value: &Value) -> Result<Vec<u8>> {
    let payload = serde_json::to_vec(value)
        .map_err(|e| MarionetteError::Protocol(format!("failed to serialize JSON: {e}")))?;
    let mut frame = Vec::with_capacity(payload.len() + 16);
    write!(&mut frame, "{}:", payload.len())?;
    frame.extend_from_slice(&payload);
    Ok(frame)
}

/// Decode a Marionette v3 length-prefixed frame from a reader.
pub fn decode_frame<R: Read>(reader: &mut R) -> Result<Value> {
    let mut len_buf = Vec::with_capacity(16);
    let mut byte = [0u8; 1];
    loop {
        let read = reader.read(&mut byte)?;
        if read == 0 {
            return Err(MarionetteError::Protocol(
                "connection closed while reading message length".to_string(),
            ));
        }
        if byte[0] == b':' {
            break;
        }
        if !byte[0].is_ascii_digit() {
            return Err(MarionetteError::Protocol(format!(
                "invalid length prefix byte: 0x{:02x}",
                byte[0]
            )));
        }
        len_buf.push(byte[0]);
        if len_buf.len() > 20 {
            return Err(MarionetteError::Protocol(
                "length prefix exceeds maximum allowed digits".to_string(),
            ));
        }
    }

    if len_buf.is_empty() {
        return Err(MarionetteError::Protocol(
            "empty message length prefix".to_string(),
        ));
    }

    let len_str = std::str::from_utf8(&len_buf)
        .map_err(|e| MarionetteError::Protocol(format!("invalid length UTF-8: {e}")))?;
    let len: usize = len_str
        .parse()
        .map_err(|e| MarionetteError::Protocol(format!("invalid length integer '{len_str}': {e}")))?;
    if len > MAX_MARIONETTE_FRAME_BYTES {
        return Err(MarionetteError::Protocol(format!(
            "frame size {len} exceeds maximum allowed {MAX_MARIONETTE_FRAME_BYTES} bytes"
        )));
    }

    let mut payload = vec![0u8; len];
    reader.read_exact(&mut payload).map_err(|e| {
        if e.kind() == io::ErrorKind::UnexpectedEof {
            MarionetteError::Protocol(format!(
                "connection closed while reading {len}-byte payload"
            ))
        } else {
            MarionetteError::Io(e)
        }
    })?;

    serde_json::from_slice(&payload)
        .map_err(|e| MarionetteError::Protocol(format!("invalid JSON payload: {e}")))
}

/// Check quickly whether a TCP Marionette server is accepting connections.
pub fn is_reachable(host: &str, port: u16, timeout_ms: u64) -> bool {
    let Ok(addrs) = (host, port).to_socket_addrs() else {
        return false;
    };
    let timeout = Duration::from_millis(timeout_ms);
    for addr in addrs {
        if TcpStream::connect_timeout(&addr, timeout).is_ok() {
            return true;
        }
    }
    false
}

pub struct MarionetteClient {
    reader: BufReader<TcpStream>,
    writer: TcpStream,
    msg_id: u64,
    session_started: bool,
}

impl MarionetteClient {
    pub fn connect(host: &str, port: u16, timeout_secs: u64) -> Result<Self> {
        let timeout = Duration::from_secs(timeout_secs.max(1));
        let addrs: Vec<_> = (host, port)
            .to_socket_addrs()
            .map_err(|e| {
                MarionetteError::Protocol(format!("failed to resolve {host}:{port}: {e}"))
            })?
            .collect();

        if addrs.is_empty() {
            return Err(MarionetteError::ConnectionRefused {
                host: host.to_string(),
                port,
            });
        }

        let mut last_err = None;
        let mut connected = None;
        for addr in addrs {
            match TcpStream::connect_timeout(&addr, timeout) {
                Ok(stream) => {
                    connected = Some(stream);
                    break;
                }
                Err(err) => last_err = Some(err),
            }
        }

        let stream = match connected {
            Some(s) => s,
            None => {
                if let Some(err) = last_err {
                    if err.kind() == io::ErrorKind::ConnectionRefused {
                        return Err(MarionetteError::ConnectionRefused {
                            host: host.to_string(),
                            port,
                        });
                    }
                    return Err(MarionetteError::Io(err));
                }
                return Err(MarionetteError::ConnectionRefused {
                    host: host.to_string(),
                    port,
                });
            }
        };

        stream.set_read_timeout(Some(timeout))?;
        stream.set_write_timeout(Some(timeout))?;
        stream.set_nodelay(true)?;

        let writer = stream.try_clone()?;
        let mut client = Self {
            reader: BufReader::new(stream),
            writer,
            msg_id: 0,
            session_started: false,
        };

        let greeting = client.recv_frame()?;
        if !greeting
            .as_object()
            .map(|m| m.contains_key("marionetteProtocol"))
            .unwrap_or(false)
        {
            return Err(MarionetteError::Protocol(format!(
                "unexpected Marionette greeting: {greeting}"
            )));
        }

        let script_timeout_ms = timeout_secs.max(1).saturating_mul(1000);
        client.call("WebDriver:NewSession", json!({}))?;
        client.session_started = true;
        client.call("WebDriver:SetTimeouts", json!({ "script": script_timeout_ms }))?;
        client.call("Marionette:SetContext", json!({ "value": "chrome" }))?;

        Ok(client)
    }

    fn recv_frame(&mut self) -> Result<Value> {
        decode_frame(&mut self.reader)
    }

    fn send_frame(&mut self, value: &Value) -> Result<()> {
        let frame = encode_frame(value)?;
        self.writer.write_all(&frame)?;
        self.writer.flush()?;
        Ok(())
    }

    pub fn call(&mut self, command: &str, params: Value) -> Result<Value> {
        self.msg_id += 1;
        let msg_id = self.msg_id;
        let req = json!([0, msg_id, command, params]);
        self.send_frame(&req)?;

        loop {
            let resp = self.recv_frame()?;
            let arr = resp.as_array().ok_or_else(|| {
                MarionetteError::Protocol(format!("malformed Marionette response: {resp}"))
            })?;
            if arr.len() != 4 {
                return Err(MarionetteError::Protocol(format!(
                    "expected 4-element response array, got {}",
                    arr.len()
                )));
            }
            let msg_type = arr[0].as_u64();
            let resp_id = arr[1].as_u64();
            if msg_type != Some(1) || resp_id != Some(msg_id) {
                continue;
            }
            if !arr[2].is_null() {
                if let Some(obj) = arr[2].as_object() {
                    let error = obj
                        .get("error")
                        .and_then(Value::as_str)
                        .unwrap_or("error")
                        .to_string();
                    let message = obj
                        .get("message")
                        .and_then(Value::as_str)
                        .map(str::to_string)
                        .unwrap_or_else(|| arr[2].to_string());
                    return Err(MarionetteError::Remote { error, message });
                }
                return Err(MarionetteError::Remote {
                    error: "error".to_string(),
                    message: arr[2].to_string(),
                });
            }
            return Ok(arr[3].clone());
        }
    }

    /// Execute an async-capable JavaScript body in Zen's privileged `chrome` context.
    pub fn exec_chrome_js(&mut self, body: &str, args: &[Value]) -> Result<Value> {
        let wrapped = format!(
            "const done = arguments[arguments.length - 1];\n\
             (async () => {{\n\
             {body}\n\
             }})().then(\n\
               value => done({{ ok: true, value: value === undefined ? null : value }}),\n\
               err => done({{ ok: false, error: String((err && err.stack) || err) }})\n\
             );\n"
        );
        let res = self.call(
            "WebDriver:ExecuteAsyncScript",
            json!({
                "script": wrapped,
                "args": args,
            }),
        )?;

        let payload = res.get("value").unwrap_or(&res);
        let ok = payload
            .get("ok")
            .and_then(Value::as_bool)
            .ok_or_else(|| {
                MarionetteError::Protocol(format!("unexpected script wrapper result: {payload}"))
            })?;
        if !ok {
            let err_msg = payload
                .get("error")
                .and_then(Value::as_str)
                .unwrap_or("JavaScript execution failed")
                .to_string();
            return Err(MarionetteError::Remote {
                error: "javascript error".to_string(),
                message: err_msg,
            });
        }
        Ok(payload.get("value").cloned().unwrap_or(Value::Null))
    }
}

impl Drop for MarionetteClient {
    fn drop(&mut self) {
        if self.session_started {
            self.session_started = false;
            let _ = self.writer.set_write_timeout(Some(Duration::from_secs(2)));
            let _ = self.reader.get_ref().set_read_timeout(Some(Duration::from_secs(2)));
            let _ = self.call("WebDriver:DeleteSession", json!({}));
        }
        let _ = self.writer.shutdown(Shutdown::Both);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    #[test]
    fn roundtrip_ascii_frame() {
        let value = json!([0, 1, "WebDriver:NewSession", {"ok": true}]);
        let frame = encode_frame(&value).unwrap();
        let text = std::str::from_utf8(&frame).unwrap();
        let (len_str, json_str) = text.split_once(':').unwrap();
        assert_eq!(len_str.parse::<usize>().unwrap(), json_str.len());

        let mut cursor = Cursor::new(frame);
        let decoded = decode_frame(&mut cursor).unwrap();
        assert_eq!(decoded, value);
    }

    #[test]
    fn roundtrip_utf8_emoji_frame() {
        let value = json!({
            "title": "🚀 TEST 2 — 日本語 café 🟢",
            "nested": [1, 2, 3],
        });
        let frame = encode_frame(&value).unwrap();
        // Verify length prefix counts UTF-8 bytes, not Unicode scalar values.
        let colon = frame.iter().position(|&b| b == b':').unwrap();
        let declared_len: usize = std::str::from_utf8(&frame[..colon]).unwrap().parse().unwrap();
        let body_len = frame.len() - colon - 1;
        assert_eq!(declared_len, body_len);
        assert!(body_len > std::str::from_utf8(&frame[colon + 1..]).unwrap().chars().count());

        let mut cursor = Cursor::new(frame);
        let decoded = decode_frame(&mut cursor).unwrap();
        assert_eq!(decoded, value);
    }

    #[test]
    fn reject_truncated_payload() {
        let mut cursor = Cursor::new(b"20:{\"a\":1}".to_vec());
        let err = decode_frame(&mut cursor).unwrap_err();
        assert!(matches!(err, MarionetteError::Protocol(_)));
    }

    #[test]
    fn reject_malformed_length_prefix() {
        let mut cursor = Cursor::new(b"abc:{}".to_vec());
        assert!(matches!(
            decode_frame(&mut cursor).unwrap_err(),
            MarionetteError::Protocol(_)
        ));

        let mut empty_len = Cursor::new(b":{}".to_vec());
        assert!(matches!(
            decode_frame(&mut empty_len).unwrap_err(),
            MarionetteError::Protocol(_)
        ));
    }

    #[test]
    fn reject_oversized_frame() {
        let oversized = format!("{}:{{}}", MAX_MARIONETTE_FRAME_BYTES + 1);
        let mut cursor = Cursor::new(oversized.into_bytes());
        assert!(matches!(
            decode_frame(&mut cursor).unwrap_err(),
            MarionetteError::Protocol(_)
        ));
    }
}
