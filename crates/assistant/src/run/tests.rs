use super::*;

#[test]
fn claude_output() {
    let r = |v| read(Provider::Claude, &v, None);
    assert_eq!(r(json!({"type": "system", "subtype": "init", "tools": ["mcp__editor__cut"]})), []);
    assert_eq!(r(json!({"type": "system", "subtype": "init", "tools": ["mcp__editor__cut", "Bash"]})), [Event::Strayed("Bash".into())]);
    assert_eq!(
        r(
            json!({"type": "assistant", "message": {"content": [{"type": "thinking"}, {"type": "text", "text": " Hi "}, {"type": "tool_use", "name": "mcp__editor__cut"}]}})
        ),
        [Event::Said("Hi".into())]
    );
    assert_eq!(
        r(json!({"type": "assistant", "message": {"content": [{"type": "tool_use", "name": "mcp__mail__send"}]}})),
        [Event::Strayed("mcp__mail__send".into())]
    );
    assert_eq!(r(json!({"type": "result", "is_error": false, "result": "Hi"})), [Event::Done]);
    assert_eq!(r(json!({"type": "result", "is_error": true, "result": "limit reached"})), [Event::Failed("limit reached".into())]);
}

#[test]
fn codex_output() {
    let r = |v| read(Provider::ChatGpt, &v, None);
    let item = |kind: &str, i: Value| json!({"type": kind, "item": i});
    assert_eq!(r(item("item.completed", json!({"type": "agent_message", "text": "Hi"}))), [Event::Said("Hi".into())]);
    assert_eq!(r(item("item.started", json!({"type": "mcp_tool_call", "server": "editor", "tool": "cut"}))), []);
    assert_eq!(r(item("item.completed", json!({"type": "error", "message": "a warning"}))), []);
    for i in [
        json!({"type": "mcp_tool_call", "server": "codex_apps", "tool": "create_page"}),
        json!({"type": "command_execution"}),
        json!({"type": "file_change"}),
        json!({"type": "web_search"}),
    ] {
        assert!(matches!(r(item("item.started", i.clone()))[..], [Event::Strayed(_)]), "{i}");
    }
    assert_eq!(r(json!({"type": "turn.completed"})), [Event::Done]);
    assert_eq!(r(json!({"type": "turn.failed", "error": {"message": "no"}})), [Event::Failed("no".into())]);
}

#[test]
fn agy_output() {
    let r = |v| read(Provider::Antigravity, &v, Some("conv-123"));
    let step = |s: Value| json!({"event": "step_update", "step_update": s});
    assert_eq!(r(json!({"event": "init", "init": {"tools": ["run_command", "call_mcp_tool"]}})), []);
    assert_eq!(r(step(json!({"step_type": "tool", "state": "ACTIVE", "tool_name": "mcp_editor_cut"}))), []);
    assert_eq!(
        r(step(
            json!({"step_type": "tool", "state": "ACTIVE", "tool_name": "call_mcp_tool", "tool_info": {"parameters": {"ServerName": "editor", "ToolName": "cut"}}})
        )),
        []
    );
    assert_eq!(
        r(step(
            json!({"step_type": "tool", "state": "ACTIVE", "tool_name": "read_file", "tool_info": {"parameters": {"Path": "/Users/me/.gemini/antigravity-cli/mcp/editor/cut.json"}}})
        )),
        []
    );
    assert_eq!(
        r(step(
            json!({"step_type": "tool", "state": "ACTIVE", "tool_name": "read_file", "tool_info": {"parameters": {"Path": "/Users/me/.gemini/antigravity-cli/brain/conv-123/.system_generated/out.txt"}}})
        )),
        []
    );
    assert_eq!(
        r(step(
            json!({"step_type": "tool", "state": "ACTIVE", "tool_name": "read_file", "tool_info": {"parameters": {"Path": "/Users/me/.gemini/antigravity-cli/brain/other-conv/.system_generated/out.txt"}}})
        )),
        [Event::Strayed("read_file".into())]
    );
    assert_eq!(
        r(step(
            json!({"step_type": "tool", "state": "ACTIVE", "tool_name": "read_file", "tool_info": {"parameters": {"Path": "/Users/me/.gemini/antigravity-cli/brain/conv-123/../other-conv/.system_generated/out.txt"}}})
        )),
        [Event::Strayed("read_file".into())]
    );
    assert_eq!(
        r(step(
            json!({"step_type": "tool", "state": "ACTIVE", "tool_name": "call_mcp_tool", "tool_info": {"parameters": {"ServerName": "mail", "ToolName": "send"}}})
        )),
        [Event::Strayed("mail send".into())]
    );
    assert_eq!(
        r(step(json!({"step_type": "tool", "state": "ACTIVE", "tool_name": "read_file", "tool_info": {"parameters": {"Path": "/Users/me/.ssh/id_rsa"}}}))),
        [Event::Strayed("read_file".into())]
    );
    assert_eq!(r(step(json!({"step_type": "tool", "state": "ACTIVE", "tool_name": "run_command"}))), [Event::Strayed("run_command".into())]);
    assert_eq!(r(json!({"event": "result", "result": {"status": "SUCCESS", "response": " Done. \n"}})), [Event::Said("Done.".into()), Event::Done]);
    assert_eq!(r(json!({"event": "result", "result": {"status": "ERROR", "error": "quota reached"}})), [Event::Failed("quota reached".into())]);
}

#[test]
fn only_features_this_codex_has_are_turned_off() {
    let mut c = Command::new("codex");
    codex(&mut c, Path::new("/w"), Path::new("/a \"b\"/app"), &["apps".into(), "steer".into()], false, Some("gpt-x"));
    let a: Vec<String> = c.get_args().map(|a| a.to_string_lossy().into_owned()).collect();
    assert_eq!(a.iter().filter(|a| *a == "--disable").count(), 1);
    assert!(a.windows(2).any(|w| w == ["-m", "gpt-x"]));
    assert!(a.contains(&"apps".to_string()) && a.iter().any(|a| a.contains(r#"command="/a \"b\"/app""#)), "{a:?}");
}

/// A stand-in for the AI app: a shell script that prints `lines`.
#[cfg(unix)]
fn with(lines: &str) -> Vec<Event> {
    use std::os::unix::fs::PermissionsExt as _;
    let d = tempfile::tempdir().unwrap();
    let exe = d.path().join("claude");
    std::fs::write(&exe, format!("#!/bin/sh\ncat >/dev/null\n{lines}\n")).unwrap();
    std::fs::set_permissions(&exe, std::fs::Permissions::from_mode(0o755)).unwrap();
    let (server, _requests) = Server::start(|| {}).unwrap();
    let run = Run::start_with(&Provider::Claude.into(), &exe, Path::new("/none"), &server, "how", "what", false, || {}).unwrap();
    let t0 = std::time::Instant::now();
    let events = run.events.iter().collect();
    assert!(t0.elapsed() < Duration::from_secs(15), "it was stopped");
    events
}

#[cfg(unix)]
#[test]
fn runs_to_the_end_and_stops_what_strays() {
    assert_eq!(
        with(r#"echo '{"type":"assistant","message":{"content":[{"type":"text","text":"Done it."}]}}'; echo '{"type":"result","is_error":false}'"#),
        [Event::Said("Done it.".into()), Event::Done]
    );
    assert_eq!(with(r#"echo '{"type":"system","subtype":"init","tools":["Bash"]}'; sleep 60"#), [Event::Strayed("Bash".into())]);
    assert_eq!(with("echo 'Please sign in' >&2; exit 1"), [Event::Failed("Please sign in".into())]);
}

#[test]
fn a_model_the_plan_has_not_got_is_said_plainly() {
    for why in [
        "There's an issue with the selected model (x). It may not exist or you may not have access to it. Run --model to pick a different model.",
        "The 'x' model is not supported when using Codex with a ChatGPT account.",
        "invalid model selection (--model \"x\"): model x is not recognized as a known model",
    ] {
        assert!(plain(why).contains("Choose another one"), "{why}");
    }
    assert_eq!(plain("You've hit your usage limit."), "You've hit your usage limit.");
}

#[test]
fn the_port_wants_its_token_and_answers_calls() {
    use std::io::{BufRead as _, BufReader, Write as _};
    let (server, requests) = Server::start(|| {}).unwrap();
    let ask = |token: &str| {
        let mut s = std::net::TcpStream::connect(&server.addr).unwrap();
        s.write_all(craft_control_protocol::request_line(1, Some(token), "call", &json!({"name": "cut", "arguments": {"a": 1}})).as_bytes()).unwrap();
        let mut line = String::new();
        BufReader::new(s).read_line(&mut line).unwrap();
        serde_json::from_str::<Value>(&line).unwrap()
    };
    assert_eq!(ask(&"0".repeat(64))["ok"], false);
    let answer = std::thread::spawn(move || {
        let r = requests.recv().unwrap();
        assert_eq!(r.call, Some(("cut".into(), json!({"a": 1}))));
        r.reply.send(crate::tool_reply(Ok(("ok".into(), vec![vec![1, 2, 3]])))).unwrap();
    });
    let v = ask(&server.token);
    answer.join().unwrap();
    assert_eq!(v["result"]["content"][0]["text"], "ok");
    assert_eq!(v["result"]["content"][1]["data"], "AQID");
}

#[cfg(unix)]
#[test]
fn nobody_else_can_read_the_token() {
    use std::os::unix::fs::PermissionsExt as _;
    let d = private_dir().unwrap();
    assert_eq!(std::fs::metadata(d.path()).unwrap().permissions().mode() & 0o077, 0);
}
