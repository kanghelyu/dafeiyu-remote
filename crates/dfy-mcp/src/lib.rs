//! Minimal local-stdio MCP surface for fixed, non-sensitive build diagnostics.
use serde_json::{json, Map, Value};
use std::io::{self, BufRead, Read, Write};

const PROTOCOL_VERSION: &str = "2025-11-25";
const SERVER_NAME: &str = "dafeiyu-local-diagnostics";
const PRODUCT_VERSION: &str = env!("CARGO_PKG_VERSION");
const MAX_LINE_BYTES: usize = 16 * 1024;
const ERR_PARSE: i64 = -32700;
const ERR_INVALID_REQUEST: i64 = -32600;
const ERR_METHOD_NOT_FOUND: i64 = -32601;
const ERR_INVALID_PARAMS: i64 = -32602;
const ERR_NOT_INITIALIZED: i64 = -32000;

#[derive(Default)]
struct ServerState {
    initialized: bool,
    ready: bool,
}

#[derive(Clone, Copy)]
struct RpcError {
    code: i64,
    message: &'static str,
}

/// Run the opt-in MCP server over the process's standard input and output only.
pub fn run_stdio() -> io::Result<()> {
    let stdin = io::stdin();
    let stdout = io::stdout();
    let mut reader = stdin.lock();
    let mut writer = io::BufWriter::new(stdout.lock());
    serve(&mut reader, &mut writer)
}

fn serve<R: BufRead, W: Write>(reader: &mut R, writer: &mut W) -> io::Result<()> {
    let mut state = ServerState::default();
    loop {
        let mut line = Vec::with_capacity(MAX_LINE_BYTES + 1);
        let count = {
            let mut limited = (&mut *reader).take((MAX_LINE_BYTES + 1) as u64);
            limited.read_until(b'\n', &mut line)?
        };
        if count == 0 {
            break;
        }
        if line.len() > MAX_LINE_BYTES {
            write_json_line(writer, &error_value(Value::Null, invalid_request()))?;
            break;
        }
        if let Some(response) = process_line(&line, &mut state) {
            write_json_line(writer, &response)?;
        }
    }
    writer.flush()
}

fn write_json_line<W: Write>(writer: &mut W, value: &Value) -> io::Result<()> {
    let encoded = serde_json::to_vec(value)
        .map_err(|_| io::Error::new(io::ErrorKind::InvalidData, "JSON encoding failed"))?;
    writer.write_all(&encoded)?;
    writer.write_all(b"\n")?;
    writer.flush()
}

fn process_line(raw: &[u8], state: &mut ServerState) -> Option<Value> {
    let mut end = raw.len();
    if raw.last() == Some(&b'\n') {
        end -= 1;
    }
    if end > 0 && raw[end - 1] == b'\r' {
        end -= 1;
    }
    let value = match serde_json::from_slice::<Value>(&raw[..end]) {
        Ok(value) => value,
        Err(_) => {
            return Some(error_value(
                Value::Null,
                RpcError {
                    code: ERR_PARSE,
                    message: "Parse error",
                },
            ))
        }
    };
    handle_value(value, state)
}

fn handle_value(value: Value, state: &mut ServerState) -> Option<Value> {
    let Some(object) = value.as_object() else {
        return Some(error_value(Value::Null, invalid_request()));
    };
    let id = match request_id(object) {
        Ok(id) => id,
        Err(()) => return Some(error_value(Value::Null, invalid_request())),
    };
    if object
        .keys()
        .any(|key| !matches!(key.as_str(), "jsonrpc" | "method" | "params" | "id"))
    {
        return respond(id, invalid_request());
    }
    if object.get("jsonrpc").and_then(Value::as_str) != Some("2.0") {
        return respond(id, invalid_request());
    }
    let Some(method) = object.get("method").and_then(Value::as_str) else {
        return respond(id, invalid_request());
    };
    if method == "notifications/initialized" {
        if let Some(id) = id {
            return Some(error_value(id, invalid_request()));
        }
        if state.initialized && optional_empty_object(object.get("params")) {
            state.ready = true;
        }
        return None;
    }
    let Some(id) = id else {
        // JSON-RPC notifications never receive a response and cannot invoke tools.
        return None;
    };
    let params = object.get("params").unwrap_or(&Value::Null);
    match method {
        "initialize" => initialize(params, state, id),
        "ping" => {
            if !require_ready(state) {
                return Some(error_value(id, not_initialized()));
            }
            if !optional_empty_object(object.get("params")) {
                return Some(error_value(id, invalid_params()));
            }
            Some(result_value(id, json!({})))
        }
        "tools/list" => {
            if !require_ready(state) {
                return Some(error_value(id, not_initialized()));
            }
            if !optional_empty_object(object.get("params")) {
                return Some(error_value(id, invalid_params()));
            }
            Some(result_value(id, json!({"tools": tool_list()})))
        }
        "tools/call" => {
            if !require_ready(state) {
                return Some(error_value(id, not_initialized()));
            }
            call_tool(params, id)
        }
        _ => Some(error_value(
            id,
            RpcError {
                code: ERR_METHOD_NOT_FOUND,
                message: "Method not found",
            },
        )),
    }
}

fn request_id(object: &Map<String, Value>) -> Result<Option<Value>, ()> {
    match object.get("id") {
        None | Some(Value::Null) => Ok(None),
        Some(id @ Value::String(_)) => Ok(Some(id.clone())),
        Some(id @ Value::Number(number)) if number.is_i64() || number.is_u64() => {
            Ok(Some(id.clone()))
        }
        _ => Err(()),
    }
}

fn respond(id: Option<Value>, error: RpcError) -> Option<Value> {
    id.map(|id| error_value(id, error))
}

fn initialize(params: &Value, state: &mut ServerState, id: Value) -> Option<Value> {
    let Some(object) = params.as_object() else {
        return Some(error_value(id, invalid_params()));
    };
    if object.len() != 3
        || object.keys().any(|key| {
            !matches!(
                key.as_str(),
                "protocolVersion" | "capabilities" | "clientInfo"
            )
        })
    {
        return Some(error_value(id, invalid_params()));
    }
    if object.get("protocolVersion").and_then(Value::as_str) != Some(PROTOCOL_VERSION) {
        return Some(error_value(id, invalid_params()));
    }
    let Some(capabilities) = object.get("capabilities").and_then(Value::as_object) else {
        return Some(error_value(id, invalid_params()));
    };
    if capabilities.keys().any(|key| {
        !matches!(
            key.as_str(),
            "roots" | "sampling" | "elicitation" | "tasks" | "experimental"
        )
    }) || capabilities.values().any(|value| !value.is_object())
    {
        return Some(error_value(id, invalid_params()));
    }
    let Some(client) = object.get("clientInfo").and_then(Value::as_object) else {
        return Some(error_value(id, invalid_params()));
    };
    if client.keys().any(|key| {
        !matches!(
            key.as_str(),
            "name" | "title" | "version" | "description" | "icons" | "websiteUrl"
        )
    }) || client.get("name").and_then(Value::as_str).is_none()
        || client.get("version").and_then(Value::as_str).is_none()
        || client.get("title").is_some_and(|value| !value.is_string())
        || client
            .get("description")
            .is_some_and(|value| !value.is_string())
        || client
            .get("websiteUrl")
            .is_some_and(|value| !value.is_string())
        || client.get("icons").is_some_and(|value| !value.is_array())
    {
        return Some(error_value(id, invalid_params()));
    }
    state.initialized = true;
    state.ready = false;
    Some(result_value(
        id,
        json!({
            "protocolVersion": PROTOCOL_VERSION,
            "capabilities": {"tools": {}},
            "serverInfo": {"name": SERVER_NAME, "version": PRODUCT_VERSION}
        }),
    ))
}

fn call_tool(params: &Value, id: Value) -> Option<Value> {
    let Some(object) = params.as_object() else {
        return Some(error_value(id, invalid_params()));
    };
    if object.len() != 2
        || object
            .keys()
            .any(|key| !matches!(key.as_str(), "name" | "arguments"))
        || object.get("name").and_then(Value::as_str) != Some("get_diagnostics")
        || !object.get("arguments").is_some_and(empty_object_value)
    {
        return Some(error_value(id, invalid_params()));
    }
    let payload =
        serde_json::to_string(&diagnostics()).expect("serializing fixed JSON diagnostics");
    Some(result_value(
        id,
        json!({"content": [{"type": "text", "text": payload}]}),
    ))
}

fn tool_list() -> Value {
    json!([{
        "name": "get_diagnostics",
        "description": "Read fixed product version and local stdio diagnostic scope. No machine or session inspection.",
        "inputSchema": {"type": "object", "properties": {}, "additionalProperties": false},
        "annotations": {"readOnlyHint": true, "openWorldHint": false}
    }])
}

fn diagnostics() -> Value {
    json!({
        "product": "Dafeiyu",
        "version": PRODUCT_VERSION,
        "transport": "stdio",
        "access": "diagnostics_only"
    })
}

fn empty_object(value: Option<&Value>) -> bool {
    value.is_some_and(empty_object_value)
}

fn optional_empty_object(value: Option<&Value>) -> bool {
    value.is_none() || empty_object(value)
}

fn empty_object_value(value: &Value) -> bool {
    value.as_object().is_some_and(Map::is_empty)
}

fn require_ready(state: &ServerState) -> bool {
    state.initialized && state.ready
}

fn invalid_request() -> RpcError {
    RpcError {
        code: ERR_INVALID_REQUEST,
        message: "Invalid request",
    }
}

fn invalid_params() -> RpcError {
    RpcError {
        code: ERR_INVALID_PARAMS,
        message: "Invalid params",
    }
}

fn not_initialized() -> RpcError {
    RpcError {
        code: ERR_NOT_INITIALIZED,
        message: "Server not initialized",
    }
}

fn error_value(id: Value, error: RpcError) -> Value {
    json!({"jsonrpc": "2.0", "id": id, "error": {"code": error.code, "message": error.message}})
}

fn result_value(id: Value, result: Value) -> Value {
    json!({"jsonrpc": "2.0", "id": id, "result": result})
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ready_state() -> ServerState {
        let mut state = ServerState::default();
        initialize(
            &json!({
                "protocolVersion": PROTOCOL_VERSION,
                "capabilities": {},
                "clientInfo": {"name": "test", "version": "1"}
            }),
            &mut state,
            json!(1),
        );
        state.ready = true;
        state
    }

    #[test]
    fn advertises_only_the_legacy_revision_and_one_closed_read_only_tool() {
        let mut state = ServerState::default();
        let response = initialize(
            &json!({
                "protocolVersion": PROTOCOL_VERSION,
                "capabilities": {},
                "clientInfo": {"name": "test", "version": "1"}
            }),
            &mut state,
            json!(1),
        )
        .unwrap();
        assert_eq!(response["result"]["protocolVersion"], PROTOCOL_VERSION);
        assert_eq!(response["result"]["serverInfo"]["version"], PRODUCT_VERSION);
        assert_eq!(response["result"]["capabilities"], json!({"tools": {}}));
        let tools = tool_list();
        assert_eq!(tools.as_array().unwrap().len(), 1);
        assert_eq!(tools[0]["name"], "get_diagnostics");
        assert_eq!(tools[0]["annotations"]["readOnlyHint"], true);
        assert_eq!(tools[0]["annotations"]["openWorldHint"], false);
        assert_eq!(tools[0]["inputSchema"]["additionalProperties"], false);
        assert!(tools[0]["inputSchema"]["properties"]
            .as_object()
            .unwrap()
            .is_empty());
    }

    #[test]
    fn diagnostics_have_only_the_four_fixed_values() {
        let info = diagnostics();
        assert_eq!(info.as_object().unwrap().len(), 4);
        assert_eq!(
            info,
            json!({
                "product": "Dafeiyu", "version": PRODUCT_VERSION,
                "transport": "stdio", "access": "diagnostics_only"
            })
        );
        for forbidden in [
            "path",
            "machine_id",
            "hostname",
            "peer",
            "session",
            "token",
            "profile",
            "clipboard",
            "screenshot",
        ] {
            assert!(info.get(forbidden).is_none());
        }
    }

    #[test]
    fn unsupported_versions_and_expanded_initialization_are_rejected() {
        let mut state = ServerState::default();
        let unsupported = initialize(
            &json!({
                "protocolVersion": "2026-07-28", "capabilities": {},
                "clientInfo": {"name": "test", "version": "1"}
            }),
            &mut state,
            json!(2),
        )
        .unwrap();
        assert_eq!(unsupported["error"]["code"], ERR_INVALID_PARAMS);
        let expanded = initialize(
            &json!({
                "protocolVersion": PROTOCOL_VERSION, "capabilities": {"unknown": {}},
                "clientInfo": {"name": "test", "version": "1"}
            }),
            &mut state,
            json!(3),
        )
        .unwrap();
        assert_eq!(expanded["error"]["code"], ERR_INVALID_PARAMS);
        let extra = initialize(
            &json!({
                "protocolVersion": PROTOCOL_VERSION, "capabilities": {},
                "clientInfo": {"name": "test", "version": "1"}, "extra": "secret"
            }),
            &mut state,
            json!(4),
        )
        .unwrap();
        assert_eq!(extra["error"]["code"], ERR_INVALID_PARAMS);
    }

    #[test]
    fn accepts_standard_legacy_client_metadata_without_echoing_it() {
        let marker = "SYNTHETIC_CLIENT_TITLE_MARKER";
        let mut state = ServerState::default();
        let response = initialize(
            &json!({
                "protocolVersion": PROTOCOL_VERSION,
                "capabilities": {"roots": {"listChanged": true}, "sampling": {}},
                "clientInfo": {"name": "test", "title": marker, "version": "1"}
            }),
            &mut state,
            json!(5),
        )
        .unwrap();
        assert_eq!(response["result"]["protocolVersion"], PROTOCOL_VERSION);
        assert!(!response.to_string().contains(marker));
        assert!(state.initialized);
    }

    #[test]
    fn accepts_object_experimental_capability_without_echoing_contents() {
        let marker = "SYNTHETIC_EXPERIMENTAL_MARKER";
        let mut state = ServerState::default();
        let response = initialize(
            &json!({
                "protocolVersion": PROTOCOL_VERSION,
                "capabilities": {"experimental": {"private": marker}},
                "clientInfo": {"name": "test", "version": "1"}
            }),
            &mut state,
            json!(6),
        )
        .unwrap();
        assert!(!response.to_string().contains(marker));

        let wrong_type = initialize(
            &json!({
                "protocolVersion": PROTOCOL_VERSION,
                "capabilities": {"experimental": "not-an-object"},
                "clientInfo": {"name": "test", "version": "1"}
            }),
            &mut state,
            json!(7),
        )
        .unwrap();
        assert_eq!(wrong_type["error"]["code"], ERR_INVALID_PARAMS);
        assert!(!wrong_type.to_string().contains("not-an-object"));
    }

    #[test]
    fn calls_are_strict_and_never_echo_supplied_arguments() {
        let id = json!(7);
        let secret = "SYNTHETIC_SECRET_MARKER";
        let rejected = call_tool(
            &json!({"name":"get_diagnostics","arguments":{"path":secret}}),
            id.clone(),
        )
        .unwrap();
        assert_eq!(rejected["error"]["code"], ERR_INVALID_PARAMS);
        assert!(!rejected.to_string().contains(secret));
        let unknown =
            call_tool(&json!({"name":"forward","arguments":{"token":secret}}), id).unwrap();
        assert_eq!(unknown["error"]["code"], ERR_INVALID_PARAMS);
        assert!(!unknown.to_string().contains(secret));
        let valid = call_tool(&json!({"name":"get_diagnostics","arguments":{}}), json!(8)).unwrap();
        let report: Value =
            serde_json::from_str(valid["result"]["content"][0]["text"].as_str().unwrap()).unwrap();
        assert_eq!(report, diagnostics());
    }

    #[test]
    fn requests_require_initialization_and_fail_closed_on_unknown_methods() {
        let mut state = ServerState::default();
        let before = handle_value(
            json!({"jsonrpc":"2.0","id":1,"method":"tools/list","params":{}}),
            &mut state,
        )
        .unwrap();
        assert_eq!(before["error"]["code"], ERR_NOT_INITIALIZED);
        let mut state = ready_state();
        let unknown = handle_value(
            json!({"jsonrpc":"2.0","id":2,"method":"shell/run","params":{}}),
            &mut state,
        )
        .unwrap();
        assert_eq!(unknown["error"]["code"], ERR_METHOD_NOT_FOUND);
        let extra = handle_value(
            json!({"jsonrpc":"2.0","id":3,"method":"ping","params":{},"extra":"secret"}),
            &mut state,
        )
        .unwrap();
        assert_eq!(extra["error"]["code"], ERR_INVALID_REQUEST);
        assert!(!extra.to_string().contains("secret"));
        let bad_id = handle_value(
            json!({"jsonrpc":"2.0","id":{"secret":"leak"},"method":"ping","params":{}}),
            &mut state,
        )
        .unwrap();
        assert!(bad_id["id"].is_null());
        assert!(!bad_id.to_string().contains("leak"));
        assert!(handle_value(
            json!({"jsonrpc":"2.0","method":"shell/run","params":{"token":"secret"}}),
            &mut state
        )
        .is_none());
    }

    #[test]
    fn framing_returns_parse_error_and_closes_on_oversized_line() {
        let mut state = ServerState::default();
        let parse = process_line(b"{broken\n", &mut state).unwrap();
        assert_eq!(parse["error"]["code"], ERR_PARSE);
        let mut input = std::io::Cursor::new(vec![b' '; MAX_LINE_BYTES + 1]);
        let mut output = Vec::new();
        serve(&mut input, &mut output).unwrap();
        let response: Value = serde_json::from_slice(&output[..output.len() - 1]).unwrap();
        assert_eq!(response["error"]["code"], ERR_INVALID_REQUEST);
        const _: () = assert!(MAX_LINE_BYTES >= 1024);
    }
}
