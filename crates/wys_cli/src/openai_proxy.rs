//! `wys llm-proxy-openai`（ADR-0035）: OpenAI 互換の Chat Completions API の adapter。
//!
//! 生成した実行ファイルのランタイムが `WYS_LLM_PROVIDER=openai` でこの副コマンドを子プロセスとして起動し、
//! `wys llm-proxy` と同じ JSON 行のプロトコル（v1、`docs/design/ai-sdk.md` 8.2）でやり取りする。
//! 接続先は `WYS_LLM_OPENAI_BASE_URL`（既定 `https://api.openai.com/v1`）、キーは `OPENAI_API_KEY`。
//! キーを読むのはこの副コマンドだけで、要求・応答・キー・接続先の URL はどこにも書かない（論点 2・3・8）。

use std::io::{BufRead, Write};
use std::time::Duration;

const DEFAULT_BASE_URL: &str = "https://api.openai.com/v1";
/// `error` 行の文面の上限（論点 3）
const MAX_ERROR_LEN: usize = 1024;

/// 検証した接続先: 要求を送る URL と、ホストがループバックか。
#[derive(Debug)]
struct Endpoint {
    url: String,
    loopback: bool,
}

/// 接続先の検証（論点 2）。文面に URL を出さない。
fn endpoint(base: &str) -> Result<Endpoint, String> {
    let url = url::Url::parse(base)
        .map_err(|_| "WYS_LLM_OPENAI_BASE_URL is not a valid URL".to_string())?;
    if !url.username().is_empty()
        || url.password().is_some()
        || url.query().is_some()
        || url.fragment().is_some()
    {
        return Err(
            "WYS_LLM_OPENAI_BASE_URL must not contain a user name, password, query or fragment"
                .into(),
        );
    }
    // パーサが返すホストで判定する。名前は解決しない（`localhost` との完全一致だけ）
    let loopback = match url.host() {
        Some(url::Host::Domain(d)) => d.eq_ignore_ascii_case("localhost"),
        Some(url::Host::Ipv4(a)) => a.is_loopback(),
        Some(url::Host::Ipv6(a)) => a.is_loopback(),
        None => return Err("WYS_LLM_OPENAI_BASE_URL has no host".into()),
    };
    match url.scheme() {
        "https" => {}
        "http" if loopback => {}
        _ => {
            return Err("WYS_LLM_OPENAI_BASE_URL must use https (http is allowed only for localhost, 127.0.0.0/8 and ::1)".into());
        }
    }
    Ok(Endpoint {
        url: format!("{}/chat/completions", url.as_str().trim_end_matches('/')),
        loopback,
    })
}

/// 接続先とキー（論点 2・3）。ループバックでない接続先にはキーが要る。
fn config(base: Option<&str>, key: Option<&str>) -> Result<(Endpoint, Option<String>), String> {
    let ep = endpoint(base.filter(|b| !b.is_empty()).unwrap_or(DEFAULT_BASE_URL))?;
    let key = key.filter(|k| !k.is_empty()).map(str::to_string);
    if key.is_none() && !ep.loopback {
        return Err("OPENAI_API_KEY is not set".into());
    }
    Ok((ep, key))
}

/// ツールがある要求で、`response_format` の代わりに system に書く指示（1ppe1/wys#49）。続けてスキーマを書く。
/// 出力を文法で縛るサーバー（Ollama など）は、`response_format` があるとツールを呼べなくなる。答えは
/// いつもどおりランタイムが型として検査する（モデルの出力は信頼しない）。
const SCHEMA_INSTRUCTION: &str = "When you give your final answer instead of calling a tool, reply with only a JSON value that matches this JSON Schema, with no code fences and no other text:";

/// スキーマが strict の制約を満たすか（論点 5）。最上位が record で、`dict`（スキーマの
/// `additionalProperties`）と `Unknown`（`{}`）を含まないときだけ真。
fn strict_ok(schema: &serde_json::Value) -> bool {
    schema["type"] == "object" && schema["properties"].is_object() && strict_node(schema)
}

fn strict_node(v: &serde_json::Value) -> bool {
    let Some(obj) = v.as_object() else {
        return false;
    };
    if obj.is_empty() {
        return false;
    }
    if let Some(any) = obj.get("anyOf") {
        return any
            .as_array()
            .is_some_and(|a| !a.is_empty() && a.iter().all(strict_node));
    }
    match v["type"].as_str() {
        Some("object") => {
            let Some(props) = v["properties"].as_object() else {
                return false;
            };
            let required: Vec<&str> = v["required"]
                .as_array()
                .map(|r| r.iter().filter_map(|x| x.as_str()).collect())
                .unwrap_or_default();
            v["additionalProperties"] == false
                && required.len() == props.len()
                && props.keys().all(|k| required.contains(&k.as_str()))
                && props.values().all(strict_node)
        }
        Some("array") => strict_node(&v["items"]),
        Some(_) => true,
        None => false,
    }
}

fn content_str(v: &serde_json::Value) -> String {
    match v {
        serde_json::Value::String(s) => s.clone(),
        serde_json::Value::Null => String::new(),
        other => other.to_string(),
    }
}

/// ランタイムの要求を Chat Completions の本文にする（論点 4・5）。
fn request_body(
    req: &serde_json::Value,
    env_model: Option<&str>,
) -> Result<serde_json::Value, String> {
    let model = req["model"]
        .as_str()
        .filter(|m| !m.is_empty())
        .or(env_model.filter(|m| !m.is_empty()))
        .ok_or("set WYS_LLM_MODEL to the model name")?;
    let has_tools = req["tools"].as_array().is_some_and(|t| !t.is_empty());
    let schema_in_system = has_tools && req["schema"].is_object();
    let mut system = req["system"].as_str().unwrap_or("").to_string();
    if schema_in_system {
        if !system.is_empty() {
            system.push_str("\n\n");
        }
        system.push_str(&format!("{SCHEMA_INSTRUCTION}\n{}", req["schema"]));
    }
    let mut messages = Vec::new();
    if !system.is_empty() {
        // 互換サーバーの多くは `developer` を解さないので `system` のまま
        messages.push(serde_json::json!({"role": "system", "content": system}));
    }
    for m in req["messages"].as_array().map_or(&[][..], Vec::as_slice) {
        match m["role"].as_str() {
            Some("tool") => {
                let mut content = content_str(&m["content"]);
                if m["is_error"].as_bool() == Some(true) {
                    content = format!("error: {content}");
                }
                messages.push(serde_json::json!({
                    "role": "tool", "tool_call_id": m["id"], "content": content
                }));
            }
            // 前の応答の `assistant`（proxy が入れた `message`）はそのまま戻す。文字列は利用者が書いた履歴
            Some("assistant") => match &m["content"] {
                serde_json::Value::Object(_) => messages.push(m["content"].clone()),
                other => messages
                    .push(serde_json::json!({"role": "assistant", "content": content_str(other)})),
            },
            _ => messages
                .push(serde_json::json!({"role": "user", "content": content_str(&m["content"])})),
        }
    }
    let mut body = serde_json::json!({"model": model, "messages": messages});
    if let Some(n) = req["max_tokens"].as_i64().filter(|&n| n > 0) {
        body["max_completion_tokens"] = n.into();
    }
    if let Some(tools) = req["tools"].as_array().filter(|t| !t.is_empty()) {
        let tools: Vec<serde_json::Value> = tools
            .iter()
            .map(|t| {
                serde_json::json!({"type": "function", "function": {
                    "name": t["name"], "description": t["description"], "parameters": t["input_schema"]
                }})
            })
            .collect();
        body["tools"] = tools.into();
        // ランタイムは 1 つずつ検査して実行する（無視するサーバーでも性質は変わらない）
        body["parallel_tool_calls"] = false.into();
    }
    if req["schema"].is_object() && !schema_in_system {
        body["response_format"] = serde_json::json!({"type": "json_schema", "json_schema": {
            "name": "output", "schema": req["schema"], "strict": strict_ok(&req["schema"])
        }});
    }
    Ok(body)
}

/// Chat Completions の応答を、ランタイムへの 1 行にする（論点 6）。`turn` は要求の中の `assistant` の発話の数
/// （振る `id` をターンをまたいで重複させない）。
fn reply_line(resp: &serde_json::Value, turn: usize) -> serde_json::Value {
    let u = &resp["usage"];
    let (input, output) = (u["prompt_tokens"].as_u64(), u["completion_tokens"].as_u64());
    let (Some(input), Some(output)) = (input, output) else {
        // 読めた数は残し、読めない数は "unknown"（0 以上の整数でない値）にする。ランタイムはこれを「トークン数が
        // 分からない」として課金ありとみなし、以後の max_tokens を閉じる（Codex のレビュー）
        let known = |n: Option<u64>| n.map_or_else(|| "unknown".into(), serde_json::Value::from);
        return serde_json::json!({
            "error": "malformed API response: no usage",
            "usage": {"input_tokens": known(input), "output_tokens": known(output)}
        });
    };
    let usage = serde_json::json!({"input_tokens": input, "output_tokens": output});
    // 200 の応答から作る `error` 行には、すべて使用量を添える（課金されている）
    let error = |m: &str| serde_json::json!({"error": m, "usage": usage});
    let choice = &resp["choices"][0];
    let message = &choice["message"];
    if !message.is_object() {
        return error("malformed API response: no message");
    }
    let finish = choice["finish_reason"].as_str().unwrap_or_default();
    if message["refusal"].as_str().is_some_and(|r| !r.is_empty()) {
        return error("the model declined the request (refusal)");
    }
    if finish == "content_filter" {
        return error("the model declined the request (content_filter)");
    }
    if !message["function_call"].is_null() {
        return error("malformed API response: function_call is not supported");
    }
    // 本文: 文字列、null（空）、または text のパーツの配列
    let text = match &message["content"] {
        serde_json::Value::String(t) => t.clone(),
        serde_json::Value::Null => String::new(),
        serde_json::Value::Array(parts)
            if parts
                .iter()
                .all(|p| p["type"] == "text" && p["text"].is_string()) =>
        {
            parts.iter().filter_map(|p| p["text"].as_str()).collect()
        }
        _ => return error("malformed API response: content"),
    };
    let mut calls = Vec::new();
    let mut echoed = Vec::new();
    for (n, tc) in message["tool_calls"]
        .as_array()
        .map_or(&[][..], Vec::as_slice)
        .iter()
        .enumerate()
    {
        if !tc.is_object() {
            return error("malformed API response: tool call");
        }
        let f = &tc["function"];
        // arguments は JSON の文字列。オブジェクトで返すサーバーもある。欠落・null・空の文字列は {}
        let args = match &f["arguments"] {
            serde_json::Value::Null => serde_json::json!({}),
            serde_json::Value::String(raw) if raw.trim().is_empty() => serde_json::json!({}),
            serde_json::Value::String(raw) => {
                match serde_json::from_str::<serde_json::Value>(raw) {
                    Ok(v) => v,
                    Err(_) => return error("malformed tool arguments"),
                }
            }
            serde_json::Value::Object(_) => f["arguments"].clone(),
            _ => return error("malformed tool arguments"),
        };
        let id = tc["id"]
            .as_str()
            .filter(|i| !i.is_empty())
            .map_or_else(|| format!("call_{turn}_{n}"), str::to_string);
        calls.push(serde_json::json!({"id": id, "name": f["name"], "args": args}));
        let mut e = tc.clone();
        e["id"] = id.into();
        echoed.push(e);
    }
    if calls.is_empty() && finish == "tool_calls" {
        return error("malformed API response: finish_reason is tool_calls without tool calls");
    }
    let mut assistant = serde_json::json!({"role": "assistant", "content": message["content"]});
    if !echoed.is_empty() {
        assistant["tool_calls"] = echoed.into();
    }
    let stop = match finish {
        "stop" => "end_turn",
        "tool_calls" => "tool_use",
        "length" => "max_tokens",
        other => other,
    };
    serde_json::json!({
        "text": text,
        "tool_calls": calls,
        "usage": usage,
        "stop": stop,
        "assistant": assistant,
    })
}

/// `error` 行の文面: キーを伏せ、長さを切り詰める（論点 3）。
fn scrub(msg: &str, key: Option<&str>) -> String {
    let mut s = match key {
        Some(k) if !k.is_empty() => msg.replace(k, "[redacted]"),
        _ => msg.to_string(),
    };
    if s.len() > MAX_ERROR_LEN {
        let mut end = MAX_ERROR_LEN;
        while !s.is_char_boundary(end) {
            end -= 1;
        }
        s.truncate(end);
    }
    s
}

/// HTTP のエラーの本文から、`error.type`・`error.message`・`error.code` だけを取り出す。
fn status_error(code: u16, body: Option<&str>, key: Option<&str>) -> String {
    let detail = body
        .and_then(|t| serde_json::from_str::<serde_json::Value>(t).ok())
        .map(|v| {
            let e = &v["error"];
            // `{"error": "..."}` の形（Ollama など）。オブジェクトでなければ詳細を付けない
            if let Some(m) = e.as_str() {
                return format!(" {m}");
            }
            if !e.is_object() {
                return String::new();
            }
            let code = match &e["code"] {
                serde_json::Value::String(s) => format!(" ({s})"),
                serde_json::Value::Number(n) => format!(" ({n})"),
                _ => String::new(),
            };
            format!(
                " {}: {}{code}",
                e["type"].as_str().unwrap_or(""),
                e["message"].as_str().unwrap_or("")
            )
        })
        .unwrap_or_default();
    scrub(&format!("HTTP {code}{detail}"), key)
}

fn call(
    agent: &ureq::Agent,
    cfg: &Result<(Endpoint, Option<String>), String>,
    req: &serde_json::Value,
) -> serde_json::Value {
    if req["v"] != 1 {
        return serde_json::json!({"error": format!("unsupported protocol version {}", req["v"])});
    }
    let (ep, key) = match cfg {
        Ok(c) => c,
        Err(m) => return serde_json::json!({"error": m}),
    };
    let env_model = std::env::var("WYS_LLM_MODEL").ok();
    let body = match request_body(req, env_model.as_deref()) {
        Ok(b) => b,
        Err(m) => return serde_json::json!({"error": m}),
    };
    let turn = req["messages"]
        .as_array()
        .map_or(0, |m| m.iter().filter(|x| x["role"] == "assistant").count());
    let mut r = agent
        .post(&ep.url)
        .timeout(crate::llm_proxy::request_timeout(req))
        .set("content-type", "application/json");
    if let Some(k) = key {
        r = r.set("authorization", &format!("Bearer {k}"));
    }
    let key = key.as_deref();
    match r.send_string(&body.to_string()) {
        // リダイレクトは追わない（別のホストにキーを送らない）。`Location` は書かない
        Ok(resp) if (300..400).contains(&resp.status()) => serde_json::json!({
            "error": format!("HTTP {} (redirects are not followed)", resp.status())
        }),
        Ok(resp) => match resp
            .into_string()
            .map(|t| serde_json::from_str::<serde_json::Value>(&t))
        {
            Ok(Ok(v)) => reply_line(&v, turn),
            Ok(Err(_)) => serde_json::json!({"error": "malformed API response: not JSON"}),
            // 本文の途中の時間切れも、ヘッダの前と同じ文面にする（Fable のレビュー）
            Err(e) if is_timeout(&e) => serde_json::json!({"error": "request failed: timed out"}),
            Err(_) => serde_json::json!({"error": "cannot read the API response"}),
        },
        Err(ureq::Error::Status(code, resp)) => {
            let text = resp.into_string().ok();
            serde_json::json!({"error": status_error(code, text.as_deref(), key)})
        }
        // ureq の `Transport` の表示は URL で始まるので、種類だけを書く
        Err(ureq::Error::Transport(t)) => {
            serde_json::json!({"error": format!("request failed: {}", transport_kind(&t))})
        }
    }
}

fn is_timeout(e: &std::io::Error) -> bool {
    matches!(
        e.kind(),
        std::io::ErrorKind::TimedOut | std::io::ErrorKind::WouldBlock
    )
}

/// 接続の失敗の種類。時間切れは ureq では `Network Error`（入出力の誤り）になるので、区別して書く。
fn transport_kind(t: &ureq::Transport) -> String {
    let timed_out = std::error::Error::source(t)
        .and_then(|e| e.downcast_ref::<std::io::Error>())
        .is_some_and(is_timeout);
    if timed_out {
        "timed out".into()
    } else {
        t.kind().to_string()
    }
}

/// stdin の要求を 1 行ずつ処理する。stdin が閉じたら終わる。設定の誤りは要求ごとの `error` 行で返す。
pub fn run() -> Result<(), String> {
    let base = std::env::var("WYS_LLM_OPENAI_BASE_URL").ok();
    let key = std::env::var("OPENAI_API_KEY").ok();
    let cfg = config(base.as_deref(), key.as_deref());
    let agent = ureq::AgentBuilder::new()
        .timeout_connect(Duration::from_secs(10))
        .timeout(crate::llm_proxy::MAX_TIMEOUT)
        .redirects(0)
        .try_proxy_from_env(false)
        .build();
    let stdin = std::io::stdin();
    let mut stdout = std::io::stdout();
    for line in stdin.lock().lines() {
        let line = line.map_err(|e| format!("llm-proxy-openai: {e}"))?;
        if line.trim().is_empty() {
            continue;
        }
        let out = match serde_json::from_str::<serde_json::Value>(&line) {
            Ok(req) => call(&agent, &cfg, &req),
            Err(e) => serde_json::json!({"error": format!("malformed request: {e}")}),
        };
        writeln!(stdout, "{out}").map_err(|e| format!("llm-proxy-openai: {e}"))?;
        stdout
            .flush()
            .map_err(|e| format!("llm-proxy-openai: {e}"))?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn https_anywhere_and_http_only_on_loopback() {
        for ok in [
            "https://api.openai.com/v1",
            "https://example.com/v1/",
            "http://localhost:11434/v1",
            "http://LOCALHOST:8000/v1",
            "http://127.0.0.1:8080/v1",
            "http://127.1.2.3/v1",
            "http://[::1]:8000/v1",
        ] {
            assert!(endpoint(ok).is_ok(), "{ok}");
        }
        assert_eq!(
            endpoint("http://localhost:11434/v1/").unwrap().url,
            "http://localhost:11434/v1/chat/completions"
        );
        for bad in [
            "http://example.com/v1",
            "http://localhost.example.com/v1",
            "http://127.0.0.1.nip.io/v1",
            "http://[::ffff:127.0.0.1]/v1",
            "http://localhost@evil.example/v1",
            "https://user:pass@api.example.com/v1",
            "https://api.example.com/v1?x=1",
            "https://api.example.com/v1#f",
            "ftp://localhost/v1",
            "file:///tmp/x",
            "not a url",
        ] {
            let e = endpoint(bad).unwrap_err();
            assert!(
                !e.contains("example") && !e.contains("nip.io"),
                "{bad}: {e}"
            );
        }
    }

    #[test]
    fn a_key_is_needed_except_on_loopback() {
        assert_eq!(config(None, None).unwrap_err(), "OPENAI_API_KEY is not set");
        assert!(config(Some(""), Some("k")).is_ok());
        let (ep, key) = config(Some("http://localhost:11434/v1"), None).unwrap();
        assert!(ep.loopback && key.is_none());
        assert!(config(Some("https://api.example.com/v1"), Some("")).is_err());
    }

    #[test]
    fn requests_map_to_chat_completions() {
        let schema = serde_json::json!({"type": "object", "properties": {"a": {"type": "integer"}, "b": {"anyOf": [{"type": "string"}, {"type": "null"}]}}, "required": ["a", "b"], "additionalProperties": false});
        let req = serde_json::json!({
            "v": 1, "model": "", "system": "Be brief.",
            "messages": [
                {"role": "user", "content": "plan"},
                {"role": "assistant", "content": {"role": "assistant", "content": null, "tool_calls": [{"id": "c1", "type": "function", "function": {"name": "add", "arguments": "{}"}}]}},
                {"role": "tool", "id": "c1", "content": "3", "is_error": false},
                {"role": "tool", "id": "c2", "content": "denied by approver", "is_error": true},
                {"role": "assistant", "content": "a string from the user's history"},
            ],
            "tools": [{"name": "add", "description": "d", "input_schema": {"type": "object"}}],
            "schema": schema, "max_tokens": 0, "timeout_ms": 0,
        });
        assert_eq!(
            request_body(&req, None).unwrap_err(),
            "set WYS_LLM_MODEL to the model name"
        );
        let b = request_body(&req, Some("llama3.2")).unwrap();
        assert_eq!(b["model"], "llama3.2");
        assert!(b.get("max_completion_tokens").is_none());
        assert!(b.get("max_tokens").is_none());
        let m = b["messages"].as_array().unwrap();
        assert_eq!(m[0]["role"], "system");
        assert!(
            m[0]["content"]
                .as_str()
                .unwrap()
                .starts_with("Be brief.\n\n")
        );
        assert_eq!(m[1], serde_json::json!({"role": "user", "content": "plan"}));
        assert_eq!(m[2]["tool_calls"][0]["id"], "c1");
        assert_eq!(
            m[3],
            serde_json::json!({"role": "tool", "tool_call_id": "c1", "content": "3"})
        );
        assert_eq!(m[4]["content"], "error: denied by approver");
        assert_eq!(
            m[5],
            serde_json::json!({"role": "assistant", "content": "a string from the user's history"})
        );
        assert_eq!(b["tools"][0]["type"], "function");
        assert_eq!(
            b["tools"][0]["function"]["parameters"],
            serde_json::json!({"type": "object"})
        );
        assert_eq!(b["parallel_tool_calls"], false);
        // ツールがあるときは response_format を送らず、スキーマを system に書く（1ppe1/wys#49。Ollama は
        // response_format で出力を縛り、ツールを呼べなくなる）
        assert!(b.get("response_format").is_none());
        let mut req_schema_only = req.clone();
        req_schema_only["tools"] = serde_json::json!([]);
        let b = request_body(&req_schema_only, Some("llama3.2")).unwrap();
        assert_eq!(b["response_format"]["json_schema"]["strict"], true);
        assert_eq!(b["response_format"]["json_schema"]["name"], "output");
        assert_eq!(
            b["messages"][0],
            serde_json::json!({"role": "system", "content": "Be brief."})
        );
        let mut req2 = req.clone();
        req2["model"] = "gpt-x".into();
        req2["max_tokens"] = 100.into();
        req2["tools"] = serde_json::json!([]);
        req2["schema"] = serde_json::Value::Null;
        let b = request_body(&req2, Some("ignored")).unwrap();
        assert_eq!(b["model"], "gpt-x");
        assert_eq!(b["max_completion_tokens"], 100);
        assert!(b.get("tools").is_none() && b.get("parallel_tool_calls").is_none());
        assert!(b.get("response_format").is_none());
    }

    #[test]
    fn with_tools_the_schema_goes_into_the_system_message() {
        let schema = serde_json::json!({"type": "object", "properties": {"n": {"type": "integer"}}, "required": ["n"], "additionalProperties": false});
        let tools = serde_json::json!([{"name": "add", "description": "d", "input_schema": {"type": "object"}}]);
        let req = serde_json::json!({"v": 1, "model": "m", "system": "Be brief.", "messages": [{"role": "user", "content": "go"}], "tools": tools, "schema": schema});
        let b = request_body(&req, None).unwrap();
        assert!(b.get("response_format").is_none());
        assert_eq!(b["tools"][0]["function"]["name"], "add");
        let sys = b["messages"][0]["content"].as_str().unwrap();
        assert_eq!(
            sys,
            format!("Be brief.\n\n{SCHEMA_INSTRUCTION}\n{schema}"),
            "{sys}"
        );
        // system がなければ、指示だけの system を先頭に置く
        let mut req2 = req.clone();
        req2["system"] = "".into();
        let b = request_body(&req2, None).unwrap();
        let m = b["messages"].as_array().unwrap();
        assert_eq!(m.len(), 2);
        assert_eq!(m[0]["role"], "system");
        assert_eq!(m[0]["content"], format!("{SCHEMA_INSTRUCTION}\n{schema}"));
        assert_eq!(m[1]["role"], "user");
    }

    #[test]
    fn strict_only_for_records_without_dicts_or_unknown() {
        let rec = |props: serde_json::Value, req: &[&str]| serde_json::json!({"type": "object", "properties": props, "required": req, "additionalProperties": false});
        assert!(strict_ok(&rec(
            serde_json::json!({"xs": {"type": "array", "items": rec(serde_json::json!({"n": {"type": "integer"}}), &["n"])}}),
            &["xs"]
        )));
        // dict（スキーマの additionalProperties）
        assert!(!strict_ok(&rec(
            serde_json::json!({"d": {"type": "object", "additionalProperties": {"type": "integer"}}}),
            &["d"]
        )));
        // Unknown（{}）
        assert!(!strict_ok(&rec(serde_json::json!({"u": {}}), &["u"])));
        // 最上位が record でない
        assert!(!strict_ok(
            &serde_json::json!({"type": "array", "items": {"type": "integer"}})
        ));
        assert!(!strict_ok(&serde_json::json!({"type": "string"})));
        assert!(!strict_ok(
            &serde_json::json!({"anyOf": [{"type": "string"}, {"type": "null"}]})
        ));
        // required が全項目でない
        assert!(!strict_ok(&rec(
            serde_json::json!({"a": {"type": "integer"}}),
            &[]
        )));
    }

    #[test]
    fn replies_carry_tool_calls_usage_and_the_echoed_message() {
        let resp = serde_json::json!({
            "choices": [{"finish_reason": "tool_calls", "message": {"role": "assistant", "content": null, "tool_calls": [
                {"type": "function", "function": {"name": "add", "arguments": "{\"a\": 1}"}},
                {"id": "c9", "type": "function", "function": {"name": "now", "arguments": ""}}
            ]}}],
            "usage": {"prompt_tokens": 10, "completion_tokens": 2, "prompt_tokens_details": {"cached_tokens": 4}}
        });
        let line = reply_line(&resp, 3);
        assert_eq!(line["text"], "");
        assert_eq!(line["stop"], "tool_use");
        assert_eq!(
            line["usage"],
            serde_json::json!({"input_tokens": 10, "output_tokens": 2})
        );
        assert_eq!(
            line["tool_calls"][0],
            serde_json::json!({"id": "call_3_0", "name": "add", "args": {"a": 1}})
        );
        assert_eq!(
            line["tool_calls"][1],
            serde_json::json!({"id": "c9", "name": "now", "args": {}})
        );
        // 振った id は、戻す message にも入る
        assert_eq!(line["assistant"]["tool_calls"][0]["id"], "call_3_0");
        assert_eq!(line["assistant"]["role"], "assistant");
        assert!(line.get("cost_usd").is_none());
        let text = reply_line(
            &serde_json::json!({"choices": [{"finish_reason": "length", "message": {"content": "hi"}}], "usage": {"prompt_tokens": 1, "completion_tokens": 1}}),
            0,
        );
        assert_eq!(text["text"], "hi");
        assert_eq!(text["stop"], "max_tokens");
        assert!(text["assistant"].get("tool_calls").is_none());
    }

    #[test]
    fn broken_or_refused_replies_are_errors_with_usage() {
        let usage = serde_json::json!({"prompt_tokens": 5, "completion_tokens": 1});
        let no_usage = reply_line(
            &serde_json::json!({"choices": [{"message": {"content": "x"}}]}),
            0,
        );
        // 使用量が読めなければ、読めた数は残し、読めない数は "unknown" にする（ランタイムが「トークン数が分からない」
        // として以後の max_tokens を閉じる。Codex のレビュー）
        assert_eq!(
            no_usage,
            serde_json::json!({"error": "malformed API response: no usage", "usage": {"input_tokens": "unknown", "output_tokens": "unknown"}})
        );
        let bad_usage = reply_line(
            &serde_json::json!({"choices": [{"message": {"content": "x"}}], "usage": {"prompt_tokens": -1, "completion_tokens": 1}}),
            0,
        );
        assert_eq!(
            bad_usage["usage"],
            serde_json::json!({"input_tokens": "unknown", "output_tokens": 1})
        );
        for (resp, msg) in [
            (
                serde_json::json!({"choices": [], "usage": usage}),
                "malformed API response: no message",
            ),
            (
                serde_json::json!({"choices": [{"message": {"content": null, "refusal": "no"}}], "usage": usage}),
                "the model declined the request (refusal)",
            ),
            (
                serde_json::json!({"choices": [{"finish_reason": "content_filter", "message": {"content": ""}}], "usage": usage}),
                "the model declined the request (content_filter)",
            ),
            (
                serde_json::json!({"choices": [{"message": {"tool_calls": [{"id": "c", "function": {"name": "f", "arguments": "{oops"}}]}}], "usage": usage}),
                "malformed tool arguments",
            ),
        ] {
            let line = reply_line(&resp, 0);
            assert_eq!(line["error"], msg);
            assert_eq!(
                line["usage"],
                serde_json::json!({"input_tokens": 5, "output_tokens": 1}),
                "{msg}"
            );
        }
    }

    /// Fable のレビュー: 壊れた形の応答で proxy が死なず、引数や本文を黙って捨てない。
    #[test]
    fn odd_reply_shapes_are_handled_or_rejected() {
        let usage = serde_json::json!({"prompt_tokens": 5, "completion_tokens": 1});
        let reply = |message: serde_json::Value, finish: &str| {
            reply_line(
                &serde_json::json!({"choices": [{"finish_reason": finish, "message": message}], "usage": usage}),
                0,
            )
        };
        // オブジェクトでないツールの要求（panic しない）
        let line = reply(serde_json::json!({"tool_calls": ["x"]}), "tool_calls");
        assert_eq!(line["error"], "malformed API response: tool call");
        assert_eq!(line["usage"]["input_tokens"], 5);
        // arguments がオブジェクト（互換サーバー）ならそのまま使う。欠落と null は {}、ほかは壊れた引数
        let line = reply(
            serde_json::json!({"tool_calls": [{"id": "c", "function": {"name": "add", "arguments": {"a": 2}}}]}),
            "tool_calls",
        );
        assert_eq!(line["tool_calls"][0]["args"], serde_json::json!({"a": 2}));
        let line = reply(
            serde_json::json!({"tool_calls": [{"id": "c", "function": {"name": "now"}}]}),
            "tool_calls",
        );
        assert_eq!(line["tool_calls"][0]["args"], serde_json::json!({}));
        let line = reply(
            serde_json::json!({"tool_calls": [{"id": "c", "function": {"name": "f", "arguments": 3}}]}),
            "tool_calls",
        );
        assert_eq!(line["error"], "malformed tool arguments");
        // content がパーツの配列なら text を連結する。ほかの形は壊れた応答
        let line = reply(
            serde_json::json!({"content": [{"type": "text", "text": "he"}, {"type": "text", "text": "llo"}]}),
            "stop",
        );
        assert_eq!(line["text"], "hello");
        let line = reply(
            serde_json::json!({"content": [{"type": "image_url"}]}),
            "stop",
        );
        assert_eq!(line["error"], "malformed API response: content");
        let line = reply(serde_json::json!({"content": 3}), "stop");
        assert_eq!(line["error"], "malformed API response: content");
        // 旧式の function_call と、tool_calls のない finish_reason=tool_calls
        let line = reply(
            serde_json::json!({"content": null, "function_call": {"name": "f", "arguments": "{}"}}),
            "function_call",
        );
        assert_eq!(
            line["error"],
            "malformed API response: function_call is not supported"
        );
        let line = reply(serde_json::json!({"content": null}), "tool_calls");
        assert_eq!(
            line["error"],
            "malformed API response: finish_reason is tool_calls without tool calls"
        );
    }

    #[test]
    fn http_errors_with_other_body_shapes_keep_their_detail() {
        assert_eq!(
            status_error(404, Some(r#"{"error": "model 'x' not found"}"#), None),
            "HTTP 404 model 'x' not found"
        );
        assert_eq!(
            status_error(422, Some(r#"{"detail": "bad"}"#), None),
            "HTTP 422"
        );
        assert_eq!(
            status_error(400, Some(r#"{"error": "key sk-1 bad"}"#), Some("sk-1")),
            "HTTP 400 key [redacted] bad"
        );
    }

    #[test]
    fn error_text_hides_the_key_and_is_capped() {
        let body = r#"{"error": {"type": "invalid_request_error", "message": "Incorrect API key provided: sk-secret-123", "code": "invalid_api_key"}}"#;
        assert_eq!(
            status_error(401, Some(body), Some("sk-secret-123")),
            "HTTP 401 invalid_request_error: Incorrect API key provided: [redacted] (invalid_api_key)"
        );
        // vLLM は code を数値で返す
        assert_eq!(
            status_error(
                400,
                Some(r#"{"error": {"type": "BadRequestError", "message": "m", "code": 400}}"#),
                None
            ),
            "HTTP 400 BadRequestError: m (400)"
        );
        assert_eq!(status_error(502, Some("<html>"), None), "HTTP 502");
        let long = format!(
            r#"{{"error": {{"type": "t", "message": "{}"}}}}"#,
            "é".repeat(2000)
        );
        assert!(status_error(500, Some(&long), None).len() <= MAX_ERROR_LEN);
    }
}
