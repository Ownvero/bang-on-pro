//! The MCP server the AI app talks to: this program, started again by that app. It knows nothing of
//! editing; each call is passed to the running editor.

use std::io::{BufRead, BufReader, Write};
use std::net::TcpStream;

use serde_json::{Value, json};

use crate::{ADDR_VAR, TOKEN_VAR};

struct Editor {
    read: BufReader<TcpStream>,
    write: TcpStream,
    token: String,
}

impl Editor {
    fn connect() -> Result<Self, String> {
        let get = |k| std::env::var(k).map_err(|_| "start this from the editor's AI panel".to_string());
        let (addr, token) = (get(ADDR_VAR)?, get(TOKEN_VAR)?);
        let write = TcpStream::connect(addr).map_err(|_| "the editor is no longer waiting for this request".to_string())?;
        let read = BufReader::new(write.try_clone().map_err(|e| e.to_string())?);
        Ok(Editor { read, write, token })
    }
    fn ask(&mut self, method: &str, params: &Value) -> Result<Value, String> {
        const ENDED: &str = "the editor ended this request";
        self.write.write_all(craft_control_protocol::request_line(1, Some(&self.token), method, params).as_bytes()).map_err(|_| ENDED.to_string())?;
        let mut line = String::new();
        if self.read.read_line(&mut line).map_err(|_| ENDED.to_string())? == 0 {
            return Err(ENDED.into());
        }
        craft_control_protocol::reply_result(&serde_json::from_str(&line).map_err(|e| e.to_string())?)
    }
}

/// Serve MCP on stdio until the AI app closes it. Returns the exit code.
pub fn serve_tools() -> i32 {
    let mut editor = match Editor::connect() {
        Ok(e) => e,
        Err(e) => {
            let _ = writeln!(std::io::stderr(), "{e}");
            return 1;
        }
    };
    answer(std::io::stdin().lock(), std::io::stdout().lock(), |method, params| editor.ask(method, params));
    0
}

fn answer(read: impl BufRead, mut out: impl Write, mut ask: impl FnMut(&str, &Value) -> Result<Value, String>) {
    for line in read.lines() {
        let Ok(line) = line else { return };
        if line.trim().is_empty() {
            continue;
        }
        let reply = match serde_json::from_str::<Value>(&line) {
            Err(_) => json!({"jsonrpc": "2.0", "id": null, "error": {"code": -32700, "message": "parse error"}}),
            // a notification wants no answer
            Ok(m) if m.get("id").is_none() => continue,
            Ok(m) => {
                let none = json!({});
                let params = m.get("params").unwrap_or(&none);
                let r = match m["method"].as_str().unwrap_or_default() {
                    "initialize" => Ok(json!({
                        "protocolVersion": params["protocolVersion"].as_str().unwrap_or("2025-06-18"),
                        "capabilities": {"tools": {}},
                        "serverInfo": {"name": crate::SERVER, "version": env!("CARGO_PKG_VERSION")}
                    })),
                    "ping" => Ok(json!({})),
                    "tools/list" => ask("list", &none).map_err(|e| (-32000, e)),
                    "tools/call" => ask("call", params).map_err(|e| (-32000, e)),
                    other => Err((-32601, format!("no method `{other}`"))),
                };
                match r {
                    Ok(result) => json!({"jsonrpc": "2.0", "id": m["id"], "result": result}),
                    Err((code, message)) => json!({"jsonrpc": "2.0", "id": m["id"], "error": {"code": code, "message": message}}),
                }
            }
        };
        if writeln!(out, "{reply}").and_then(|()| out.flush()).is_err() {
            return;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn speaks_mcp() {
        let input = [
            r#"{"jsonrpc":"2.0","id":0,"method":"initialize","params":{"protocolVersion":"2025-11-25"}}"#,
            r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#,
            r#"{"jsonrpc":"2.0","id":1,"method":"tools/call","params":{"name":"cut","arguments":{"a":1}}}"#,
            r#"{"jsonrpc":"2.0","id":2,"method":"resources/list"}"#,
            "junk",
        ]
        .join("\n");
        let mut out = Vec::new();
        answer(input.as_bytes(), &mut out, |m, p| Ok(json!([m, p["name"], p["arguments"]["a"]])));
        let lines: Vec<Value> = String::from_utf8(out).unwrap().lines().map(|l| serde_json::from_str(l).unwrap()).collect();
        assert_eq!(lines.len(), 4);
        assert_eq!(lines[0]["result"]["protocolVersion"], "2025-11-25");
        assert_eq!(lines[1]["result"], json!(["call", "cut", 1]));
        assert_eq!(lines[2]["error"]["code"], -32601);
        assert_eq!(lines[3]["error"]["code"], -32700);
    }
}
