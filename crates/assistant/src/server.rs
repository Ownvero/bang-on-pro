//! The loopback port the tools reach the editor through, open for one request.

use std::net::{TcpListener, TcpStream};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::Duration;

use base64::Engine as _;
use serde_json::{Value, json};

const MAX_LINE: usize = 1024 * 1024;
/// The longest a tool may take (listening to a long clip).
pub(crate) const TOOL_TIMEOUT: Duration = Duration::from_secs(45 * 60);

/// A call for the editor to answer on its main thread, with [`tool_list`] or [`tool_reply`].
pub struct ToolRequest {
    /// `None`: the AI app asks which tools there are.
    pub call: Option<(String, Value)>,
    pub reply: Sender<Value>,
}

pub struct Server {
    pub(crate) addr: String,
    pub(crate) token: String,
    open: Arc<AtomicBool>,
}

impl Drop for Server {
    fn drop(&mut self) {
        self.open.store(false, Ordering::Relaxed);
    }
}

impl Server {
    /// `wake` is called when a request is waiting in the returned queue.
    pub fn start(wake: impl Fn() + Send + Sync + 'static) -> std::io::Result<(Server, Receiver<ToolRequest>)> {
        let mut bytes = [0u8; 32];
        getrandom::fill(&mut bytes).map_err(|e| std::io::Error::other(e.to_string()))?;
        let token: String = bytes.iter().map(|b| format!("{b:02x}")).collect();
        let listener = TcpListener::bind(("127.0.0.1", 0))?;
        listener.set_nonblocking(true)?;
        let addr = listener.local_addr()?.to_string();
        let (tx, rx) = channel();
        let open = Arc::new(AtomicBool::new(true));
        let (running, key, wake) = (open.clone(), token.clone(), Arc::new(wake));
        std::thread::Builder::new().name("assistant-tools".into()).spawn(move || {
            while running.load(Ordering::Relaxed) {
                let Ok((stream, _)) = listener.accept() else {
                    std::thread::sleep(Duration::from_millis(30));
                    continue;
                };
                let (tx, key, wake, running) = (tx.clone(), key.clone(), wake.clone(), running.clone());
                let _ = std::thread::Builder::new().name("assistant-tool-conn".into()).spawn(move || serve(stream, &key, &tx, &*wake, &running));
            }
        })?;
        Ok((Server { addr, token, open }, rx))
    }
}

fn serve(stream: TcpStream, token: &str, tx: &Sender<ToolRequest>, wake: &dyn Fn(), open: &AtomicBool) {
    if stream.set_nonblocking(false).is_err() {
        return;
    }
    let Ok(read) = stream.try_clone() else { return };
    craft_control_protocol::serve_lines(read, stream, token, MAX_LINE, |method, params| {
        let call = match method.as_str() {
            "list" => None,
            "call" => Some((params["name"].as_str().unwrap_or_default().to_string(), params["arguments"].clone())),
            _ => return Some(json!({"ok": false, "error": "unknown method"})),
        };
        if !open.load(Ordering::Relaxed) {
            return None;
        }
        let (reply, answer) = channel();
        tx.send(ToolRequest { call, reply }).ok()?;
        wake();
        // an editor that stopped the request drops the reply
        answer.recv_timeout(TOOL_TIMEOUT).ok().map(|r| json!({"ok": true, "result": r}))
    });
}

/// The answer to a tool list request: `(name, title, description, input schema, read only)`.
pub fn tool_list<'a>(tools: impl IntoIterator<Item = (&'a str, &'a str, &'a str, Value, bool)>) -> Value {
    let tools: Vec<Value> = tools
        .into_iter()
        .map(|(name, title, description, schema, read_only)| {
            json!({
                "name": name, "title": title, "description": description, "inputSchema": schema,
                "annotations": {"readOnlyHint": read_only, "destructiveHint": false, "openWorldHint": false}
            })
        })
        .collect();
    json!({ "tools": tools })
}

/// The answer to a call: text and PNG pictures, or what went wrong.
pub fn tool_reply(r: Result<(String, Vec<Vec<u8>>), String>) -> Value {
    match r {
        Ok((text, images)) => {
            let mut content = vec![json!({"type": "text", "text": text})];
            content.extend(
                images.iter().map(|png| json!({"type": "image", "mimeType": "image/png", "data": base64::engine::general_purpose::STANDARD.encode(png)})),
            );
            json!({"content": content, "isError": false})
        }
        Err(e) => json!({"content": [{"type": "text", "text": e}], "isError": true}),
    }
}
