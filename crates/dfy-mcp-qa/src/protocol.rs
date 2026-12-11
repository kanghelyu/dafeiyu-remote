use serde_json::{json, Map, Value};
use std::io::{self, BufRead, Read, Write};

const MODERN_VERSION: &str = "2026-07-28";
const LEGACY_VERSION: &str = "2025-11-25";
const SERVER_NAME: &str = "dfy-mcp-qa";
const SERVER_VERSION: &str = env!("CARGO_PKG_VERSION");
const MAX_LINE_BYTES: usize = 16 * 1024;
const MAX_FRAMES: usize = 128;
const PLATFORMS: [&str; 4] = ["Windows", "macOS", "Linux", "Android"];

const ERR_PARSE: i64 = -32700;
const ERR_INVALID_REQUEST: i64 = -32600;
const ERR_METHOD_NOT_FOUND: i64 = -32601;
const ERR_INVALID_PARAMS: i64 = -32602;
const ERR_NOT_INITIALIZED: i64 = -32000;
const ERR_LEGACY_RESOURCE_NOT_FOUND: i64 = -32002;
const SERVICE_URI: &str = "dafeiyu://qa/service";
const PLATFORMS_URI: &str = "dafeiyu://qa/platforms";
const ERR_UNSUPPORTED_REVISION: i64 = -32022;

#[derive(Default)]
struct ServerState {
    legacy_initialized: bool,
    legacy_ready: bool,
}

enum IdKind {
    Notification,
    Response(Value),
}

struct RpcError {
    code: i64,
    message: &'static str,
    data: Option<Value>,
}

pub fn run() -> io::Result<()> {
    let stdin = io::stdin();
    let stdout = io::stdout();
    let mut reader = stdin.lock();
    let mut writer = io::BufWriter::new(stdout.lock());
    let mut state = ServerState::default();

    loop {
        let mut line = Vec::with_capacity(MAX_LINE_BYTES + 1);
        let n = {
            let mut limited = (&mut reader).take((MAX_LINE_BYTES + 1) as u64);
            limited.read_until(b'\n', &mut line)?
        };
        if n == 0 {
            break;
        }

        let overlong = if line.last() == Some(&b'\n') {
            line.len() > MAX_LINE_BYTES + 1
        } else {
            line.len() > MAX_LINE_BYTES
        };

        if overlong {
            write_json_line(&mut writer, &error_value(Value::Null, invalid_request()))?;
            break;
        }

        process_line(&line, &mut state, &mut writer)?;
    }

    writer.flush()
}

fn process_line<W: Write>(raw: &[u8], state: &mut ServerState, out: &mut W) -> io::Result<()> {
    let mut end = raw.len();
    if end > 0 && raw[end - 1] == b'\n' {
        end -= 1;
    }
    if end > 0 && raw[end - 1] == b'\r' {
        end -= 1;
    }

    let value = match serde_json::from_slice::<Value>(&raw[..end]) {
        Ok(value) => value,
        Err(_) => {
            write_json_line(out, &error_value(Value::Null, parse_error()))?;
            return Ok(());
        }
    };

    if let Some(response) = handle_value(value, state) {
        write_json_line(out, &response)?;
    }
    Ok(())
}

fn write_json_line<W: Write>(out: &mut W, value: &Value) -> io::Result<()> {
    let text = serde_json::to_string(value)
        .map_err(|_| io::Error::new(io::ErrorKind::InvalidData, "json serialization failed"))?;
    out.write_all(text.as_bytes())?;
    out.write_all(b"\n")?;
    out.flush()
}

fn handle_value(value: Value, state: &mut ServerState) -> Option<Value> {
    let obj = match value.as_object() {
        Some(obj) => obj,
        None => return Some(error_value(Value::Null, invalid_request())),
    };

    let id_kind = match classify_id(obj) {
        Ok(id) => id,
        Err(_) => return Some(error_value(Value::Null, invalid_request())),
    };

    if obj.get("jsonrpc").and_then(Value::as_str) != Some("2.0") {
        return error_response(id_kind, invalid_request());
    }

    if obj
        .keys()
        .any(|k| !matches!(k.as_str(), "jsonrpc" | "method" | "params" | "id"))
    {
        return error_response(id_kind, invalid_request());
    }

    let method = match obj.get("method").and_then(Value::as_str) {
        Some(method) => method,
        None => return error_response(id_kind, invalid_request()),
    };

    let params = obj.get("params").cloned().unwrap_or(Value::Null);

    if method == "notifications/initialized" {
        if matches!(id_kind, IdKind::Notification) {
            handle_initialized_notification(&params, state);
            return None;
        }
        return error_response(id_kind, invalid_request());
    }

    if matches!(id_kind, IdKind::Notification) {
        return None;
    }

    let id = match id_kind {
        IdKind::Response(id) => id,
        IdKind::Notification => return None,
    };

    dispatch_method(method, &params, state, id)
}

fn classify_id(obj: &Map<String, Value>) -> Result<IdKind, ()> {
    match obj.get("id") {
        None => Ok(IdKind::Notification),
        Some(Value::Null) => Ok(IdKind::Notification),
        Some(id @ Value::String(_)) => Ok(IdKind::Response(id.clone())),
        Some(Value::Number(n)) if n.is_i64() || n.is_u64() => {
            Ok(IdKind::Response(Value::Number(n.clone())))
        }
        _ => Err(()),
    }
}

fn error_response(id: IdKind, err: RpcError) -> Option<Value> {
    match id {
        IdKind::Notification => None,
        IdKind::Response(id) => Some(error_value(id, err)),
    }
}

fn error_value(id: Value, err: RpcError) -> Value {
    let mut error = Map::new();
    error.insert("code".to_string(), json!(err.code));
    error.insert("message".to_string(), json!(err.message));
    if let Some(data) = err.data {
        error.insert("data".to_string(), data);
    }

    let mut out = Map::new();
    out.insert("jsonrpc".to_string(), json!("2.0"));
    out.insert("id".to_string(), id);
    out.insert("error".to_string(), Value::Object(error));
    Value::Object(out)
}

fn result_value(id: Value, result: Value) -> Value {
    let mut out = Map::new();
    out.insert("jsonrpc".to_string(), json!("2.0"));
    out.insert("id".to_string(), id);
    out.insert("result".to_string(), result);
    Value::Object(out)
}

fn parse_error() -> RpcError {
    RpcError {
        code: ERR_PARSE,
        message: "Parse error",
        data: None,
    }
}

fn invalid_request() -> RpcError {
    RpcError {
        code: ERR_INVALID_REQUEST,
        message: "Invalid request",
        data: None,
    }
}

fn method_not_found() -> RpcError {
    RpcError {
        code: ERR_METHOD_NOT_FOUND,
        message: "Method not found",
        data: None,
    }
}

fn invalid_params() -> RpcError {
    RpcError {
        code: ERR_INVALID_PARAMS,
        message: "Invalid params",
        data: None,
    }
}

fn not_initialized() -> RpcError {
    RpcError {
        code: ERR_NOT_INITIALIZED,
        message: "Server not initialized",
        data: None,
    }
}

fn unsupported_version(requested: Value) -> RpcError {
    RpcError {
        code: ERR_UNSUPPORTED_REVISION,
        message: "Unsupported protocol revision",
        data: Some(json!({
            "supported": [MODERN_VERSION, LEGACY_VERSION],
            "requested": requested
        })),
    }
}

fn dispatch_method(
    method: &str,
    params: &Value,
    state: &mut ServerState,
    id: Value,
) -> Option<Value> {
    match method {
        "server/discover" => {
            let modern = match protocol_mode(params) {
                Ok(modern) => modern,
                Err(err) => return Some(error_value(id, err)),
            };
            if !modern || !empty_params_ok(params, true) {
                return Some(error_value(id, invalid_params()));
            }
            Some(result_value(id, discover_result()))
        }
        "initialize" => {
            let modern = match protocol_mode(params) {
                Ok(modern) => modern,
                Err(err) => return Some(error_value(id, err)),
            };
            if modern {
                return Some(error_value(id, method_not_found()));
            }
            handle_legacy_initialize(params, state, id)
        }
        "ping" => {
            let modern = match protocol_mode(params) {
                Ok(modern) => modern,
                Err(err) => return Some(error_value(id, err)),
            };
            handle_ping(params, state, id, modern)
        }
        "tools/list" => {
            let modern = match protocol_mode(params) {
                Ok(modern) => modern,
                Err(err) => return Some(error_value(id, err)),
            };
            handle_tools_list(params, state, id, modern)
        }
        "tools/call" => {
            let modern = match protocol_mode(params) {
                Ok(modern) => modern,
                Err(err) => return Some(error_value(id, err)),
            };
            handle_tools_call(params, state, id, modern)
        }
        "resources/list" | "resources/templates/list" | "resources/read" => {
            let modern = match protocol_mode(params) {
                Ok(modern) => modern,
                Err(err) => return Some(error_value(id, err)),
            };
            handle_resources(method, params, state, id, modern)
        }
        _ => Some(error_value(id, method_not_found())),
    }
}

fn protocol_mode(params: &Value) -> Result<bool, RpcError> {
    let obj = match params {
        Value::Null => None,
        Value::Object(obj) => Some(obj),
        _ => return Err(invalid_params()),
    };

    let meta = match obj.and_then(|o| o.get("_meta")) {
        Some(meta) => meta,
        None => return Ok(false),
    };

    let meta_obj = meta.as_object().ok_or_else(invalid_params)?;
    let Some(version) = meta_obj.get("io.modelcontextprotocol/protocolVersion") else {
        return Ok(false);
    };
    let version = version.as_str().ok_or_else(invalid_params)?;

    if version == MODERN_VERSION {
        Ok(true)
    } else {
        Err(unsupported_version(json!(version)))
    }
}

fn empty_params_ok(params: &Value, modern: bool) -> bool {
    match params {
        Value::Null => true,
        Value::Object(obj) => {
            if modern {
                obj.keys().all(|k| k.as_str() == "_meta")
            } else {
                obj.is_empty()
            }
        }
        _ => false,
    }
}

fn handle_initialized_notification(params: &Value, state: &mut ServerState) {
    if state.legacy_initialized && empty_params_ok(params, false) {
        state.legacy_ready = true;
    }
}

fn require_legacy_ready(state: &ServerState) -> Result<(), RpcError> {
    if state.legacy_ready {
        Ok(())
    } else {
        Err(not_initialized())
    }
}

fn handle_legacy_initialize(params: &Value, state: &mut ServerState, id: Value) -> Option<Value> {
    let obj = match params.as_object() {
        Some(obj) => obj,
        None => return Some(error_value(id, invalid_params())),
    };

    if obj.get("protocolVersion").and_then(Value::as_str) != Some(LEGACY_VERSION) {
        return Some(error_value(id, invalid_params()));
    }

    if obj.keys().any(|k| {
        !matches!(
            k.as_str(),
            "protocolVersion" | "capabilities" | "clientInfo"
        )
    }) {
        return Some(error_value(id, invalid_params()));
    }

    state.legacy_initialized = true;
    state.legacy_ready = false;

    Some(result_value(
        id,
        json!({
            "protocolVersion": LEGACY_VERSION,
            "capabilities": {"tools": {}, "resources": {}},
            "serverInfo": {
                "name": SERVER_NAME,
                "version": SERVER_VERSION
            }
        }),
    ))
}

fn handle_ping(params: &Value, state: &ServerState, id: Value, modern: bool) -> Option<Value> {
    if !empty_params_ok(params, modern) {
        return Some(error_value(id, invalid_params()));
    }
    if !modern {
        if let Err(err) = require_legacy_ready(state) {
            return Some(error_value(id, err));
        }
    }
    Some(result_value(id, json!({})))
}

fn handle_tools_list(
    params: &Value,
    state: &ServerState,
    id: Value,
    modern: bool,
) -> Option<Value> {
    if !empty_params_ok(params, modern) {
        return Some(error_value(id, invalid_params()));
    }
    if !modern {
        if let Err(err) = require_legacy_ready(state) {
            return Some(error_value(id, err));
        }
    }

    let mut result = json!({"tools": tool_list()});
    if modern {
        add_complete(&mut result);
    }
    Some(result_value(id, result))
}

fn service_status() -> Value {
    json!({
        "server": SERVER_NAME,
        "version": SERVER_VERSION,
        "target_os": std::env::consts::OS,
        "target_arch": std::env::consts::ARCH,
        "protocol_revisions": [LEGACY_VERSION, MODERN_VERSION],
        "transport": "local_stdio",
        "scope": "synthetic_qa_only",
        "device_or_session_access": false,
        "max_line_bytes": MAX_LINE_BYTES,
    })
}

fn handle_resources(
    method: &str,
    params: &Value,
    state: &ServerState,
    id: Value,
    modern: bool,
) -> Option<Value> {
    if !modern {
        if let Err(err) = require_legacy_ready(state) {
            return Some(error_value(id, err));
        }
    }

    let mut result = match method {
        "resources/list" | "resources/templates/list" if empty_params_ok(params, modern) => {
            if method == "resources/list" {
                json!({"resources": [
                    {"uri": SERVICE_URI, "name": "service", "mimeType": "application/json",
                     "description": "Build and local transport metadata; no runtime device state."},
                    {"uri": PLATFORMS_URI, "name": "platforms", "mimeType": "application/json",
                     "description": "The fixed synthetic QA platform contract."}
                ]})
            } else {
                json!({"resourceTemplates": []})
            }
        }
        "resources/read" => {
            let Some(obj) = params.as_object() else {
                return Some(error_value(id, invalid_params()));
            };
            if !obj.keys().all(|key| key == "uri" || key == "_meta") {
                return Some(error_value(id, invalid_params()));
            }
            let Some(uri) = obj.get("uri").and_then(Value::as_str) else {
                return Some(error_value(id, invalid_params()));
            };
            let content = match uri {
                SERVICE_URI => service_status(),
                PLATFORMS_URI => platform_contract(None),
                _ => {
                    return Some(error_value(
                        id,
                        RpcError {
                            code: if modern {
                                ERR_INVALID_PARAMS
                            } else {
                                ERR_LEGACY_RESOURCE_NOT_FOUND
                            },
                            message: "Resource not found",
                            data: None,
                        },
                    ))
                }
            };
            json!({"contents": [{"uri": uri, "mimeType": "application/json", "text": content.to_string()}]})
        }
        _ => return Some(error_value(id, invalid_params())),
    };
    if modern {
        add_complete(&mut result);
    }
    Some(result_value(id, result))
}

fn handle_tools_call(
    params: &Value,
    state: &ServerState,
    id: Value,
    modern: bool,
) -> Option<Value> {
    if !modern {
        if let Err(err) = require_legacy_ready(state) {
            return Some(error_value(id, err));
        }
    }

    let obj = match params.as_object() {
        Some(obj) => obj,
        None => return Some(error_value(id, invalid_params())),
    };

    if obj
        .keys()
        .any(|k| !matches!(k.as_str(), "name" | "arguments" | "_meta"))
    {
        return Some(error_value(id, invalid_params()));
    }

    let name = match obj.get("name").and_then(Value::as_str) {
        Some(name) => name,
        None => return Some(error_value(id, invalid_params())),
    };

    let args = obj.get("arguments").cloned().unwrap_or(Value::Null);

    let structured = match name {
        "qa_service_status" => {
            if !args.is_null() && !args.as_object().is_some_and(Map::is_empty) {
                return Some(error_value(id, invalid_params()));
            }
            service_status()
        }
        "qa_platform_contract" => match validate_platform_args(&args) {
            Ok(selected) => platform_contract(selected.as_deref()),
            Err(err) => return Some(error_value(id, err)),
        },
        "qa_validate_revocation" => match validate_revocation(&args) {
            Ok(result) => result,
            Err(err) => return Some(error_value(id, err)),
        },
        _ => return Some(error_value(id, invalid_params())),
    };

    let mut result = tool_result(structured);
    if modern {
        add_complete(&mut result);
    }
    Some(result_value(id, result))
}

fn add_complete(result: &mut Value) {
    if let Some(obj) = result.as_object_mut() {
        obj.insert("resultType".to_string(), json!("complete"));
    }
}

fn discover_result() -> Value {
    json!({
        "supportedVersions": [MODERN_VERSION],
        "capabilities": {"tools": {}, "resources": {}},
        "resultType": "complete",
        "_meta": {
            "io.modelcontextprotocol/serverInfo": {
                "name": SERVER_NAME,
                "version": SERVER_VERSION
            }
        }
    })
}

fn tool_list() -> Value {
    json!([
        {
            "name": "qa_service_status",
            "annotations": {"readOnlyHint": true, "openWorldHint": false},
            "description": "Read-only build/transport metadata. No filesystem, device, or session access.",
            "inputSchema": {"type": "object", "properties": {}, "additionalProperties": false}
        },
        {
            "name": "qa_platform_contract",
            "annotations": {"readOnlyHint": true, "openWorldHint": false},
            "description": "Read-only portable QA platform contract. Synthetic-only; no device access.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "platform": {
                        "type": "string",
                        "enum": ["Windows", "macOS", "Linux", "Android"]
                    }
                },
                "required": [],
                "additionalProperties": false
            }
        },
        {
            "name": "qa_validate_revocation",
            "annotations": {"readOnlyHint": true, "openWorldHint": false},
            "description": "Read-only validation of synthetic revocation frames; does not assert physical consent or actual device status.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "stopped_epoch": {"type": "integer", "minimum": 0, "maximum": u64::MAX},
                    "stop_seq": {"type": "integer", "minimum": 0, "maximum": u64::MAX},
                    "frames": {
                        "type": "array",
                        "maxItems": MAX_FRAMES,
                        "items": {
                            "type": "object",
                            "properties": {
                                "epoch": {"type": "integer", "minimum": 0, "maximum": u64::MAX},
                                "seq": {"type": "integer", "minimum": 0, "maximum": u64::MAX}
                            },
                            "required": ["epoch", "seq"],
                            "additionalProperties": false
                        }
                    }
                },
                "required": ["stopped_epoch", "stop_seq", "frames"],
                "additionalProperties": false
            }
        }
    ])
}

fn tool_result(structured: Value) -> Value {
    let text = serde_json::to_string(&structured).unwrap_or_else(|_| "{}".to_string());
    json!({
        "content": [{"type": "text", "text": text}],
        "structuredContent": structured
    })
}

fn validate_platform_args(args: &Value) -> Result<Option<String>, RpcError> {
    match args {
        Value::Null => Ok(None),
        Value::Object(obj) => {
            if obj.keys().any(|k| k.as_str() != "platform") {
                return Err(invalid_params());
            }
            match obj.get("platform") {
                None => Ok(None),
                Some(Value::String(platform)) if PLATFORMS.contains(&platform.as_str()) => {
                    Ok(Some(platform.clone()))
                }
                _ => Err(invalid_params()),
            }
        }
        _ => Err(invalid_params()),
    }
}

fn platform_contract(selected: Option<&str>) -> Value {
    let platforms: Vec<Value> = PLATFORMS.iter().map(|p| json!(*p)).collect();
    let selected_platforms: Vec<Value> = match selected {
        Some(platform) => vec![json!(platform)],
        None => PLATFORMS.iter().map(|p| json!(*p)).collect(),
    };

    let mut by_platform = Map::new();
    for platform in PLATFORMS.iter() {
        by_platform.insert(
            (*platform).to_string(),
            json!({
                "platform_specific_native_evidence_needed": true,
                "synthetic_only": true,
                "read_only": true
            }),
        );
    }

    json!({
        "tool": "qa_platform_contract",
        "platforms": platforms,
        "selected_platforms": selected_platforms,
        "capability_summary": {
            "platform_specific_native_evidence_needed": true,
            "synthetic_only": true,
            "by_platform": by_platform
        },
        "assertions": {
            "physical_consent_asserted": false,
            "actual_device_status_asserted": false
        }
    })
}

fn validate_revocation(args: &Value) -> Result<Value, RpcError> {
    let obj = args.as_object().ok_or_else(invalid_params)?;

    if obj
        .keys()
        .any(|k| !matches!(k.as_str(), "stopped_epoch" | "stop_seq" | "frames"))
    {
        return Err(invalid_params());
    }

    let stopped_value = obj.get("stopped_epoch").ok_or_else(invalid_params)?;
    let stop_value = obj.get("stop_seq").ok_or_else(invalid_params)?;
    let frames_value = obj
        .get("frames")
        .and_then(Value::as_array)
        .ok_or_else(invalid_params)?;

    let stopped = stopped_value.as_u64().ok_or_else(invalid_params)?;
    let stop_seq = stop_value.as_u64().ok_or_else(invalid_params)?;

    if frames_value.len() > MAX_FRAMES {
        return Err(invalid_params());
    }

    let mut matching_later_count = 0;
    let mut matching_not_later_count = 0;
    let mut other_epoch_count = 0;
    for frame in frames_value {
        let frame = frame.as_object().ok_or_else(invalid_params)?;
        if frame.len() != 2 {
            return Err(invalid_params());
        }
        let epoch = frame
            .get("epoch")
            .and_then(Value::as_u64)
            .ok_or_else(invalid_params)?;
        let seq = frame
            .get("seq")
            .and_then(Value::as_u64)
            .ok_or_else(invalid_params)?;
        if epoch != stopped {
            other_epoch_count += 1;
        } else if seq > stop_seq {
            matching_later_count += 1;
        } else {
            matching_not_later_count += 1;
        }
    }

    Ok(json!({
        "tool": "qa_validate_revocation",
        "synthetic_only": true,
        "frame_count": frames_value.len(),
        "matching_epoch_later_count": matching_later_count,
        "matching_epoch_later_frames_present": matching_later_count > 0,
        "matching_epoch_not_later_count": matching_not_later_count,
        "other_epoch_count": other_epoch_count,
        "distinction": {
            "matching_epoch_later": "epoch equals stopped_epoch and seq is greater than stop_seq",
            "matching_epoch_not_later": "epoch equals stopped_epoch and seq is less than or equal to stop_seq",
            "other_epoch": "epoch differs from stopped_epoch"
        },
        "assertions": {
            "physical_consent_asserted": false,
            "actual_device_status_asserted": false
        }
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn modern_meta() -> Value {
        json!({
            "_meta": {
                "io.modelcontextprotocol/protocolVersion": MODERN_VERSION
            }
        })
    }

    fn modern_call(name: &str, arguments: Value) -> Value {
        let mut params = modern_meta();
        let obj = params.as_object_mut().unwrap();
        obj.insert("name".to_string(), json!(name));
        obj.insert("arguments".to_string(), arguments);
        params
    }

    #[test]
    fn modern_discover_and_tools_are_complete() {
        let mut state = ServerState::default();

        let resp = handle_value(
            json!({
                "jsonrpc": "2.0",
                "id": 1,
                "method": "server/discover",
                "params": modern_meta()
            }),
            &mut state,
        )
        .expect("discover response");

        assert!(resp.get("error").is_none());
        assert_eq!(resp["id"].as_i64(), Some(1));
        assert_eq!(resp["result"]["resultType"].as_str(), Some("complete"));
        assert_eq!(
            resp["result"]["supportedVersions"].clone(),
            json!([MODERN_VERSION])
        );
        assert_eq!(
            resp["result"]["capabilities"].clone(),
            json!({"tools": {}, "resources": {}})
        );
        assert!(resp["result"]["_meta"]["io.modelcontextprotocol/serverInfo"].is_object());

        let resp = handle_value(
            json!({
                "jsonrpc": "2.0",
                "id": 2,
                "method": "tools/list",
                "params": modern_meta()
            }),
            &mut state,
        )
        .expect("tools/list response");

        assert_eq!(resp["result"]["resultType"].as_str(), Some("complete"));
        let tools = resp["result"]["tools"].as_array().unwrap();
        assert_eq!(tools.len(), 3);
        assert_eq!(tools[1]["name"].as_str(), Some("qa_platform_contract"));
        assert_eq!(tools[2]["name"].as_str(), Some("qa_validate_revocation"));

        let resp = handle_value(
            json!({
                "jsonrpc": "2.0",
                "id": 3,
                "method": "tools/call",
                "params": modern_call(
                    "qa_validate_revocation",
                    json!({
                        "stopped_epoch": 7,
                        "stop_seq": 10,
                        "frames": [
                            {"epoch": 7, "seq": 10},
                            {"epoch": 7, "seq": 11},
                            {"epoch": 8, "seq": 99}
                        ]
                    })
                )
            }),
            &mut state,
        )
        .expect("tools/call response");

        assert_eq!(resp["result"]["resultType"].as_str(), Some("complete"));
        assert_eq!(
            resp["result"]["structuredContent"]["matching_epoch_later_count"].as_u64(),
            Some(1)
        );
        assert_eq!(
            resp["result"]["structuredContent"]["matching_epoch_not_later_count"].as_u64(),
            Some(1)
        );
        assert_eq!(
            resp["result"]["structuredContent"]["other_epoch_count"].as_u64(),
            Some(1)
        );

        let text = resp["result"]["content"][0]["text"].as_str().unwrap();
        let parsed: Value = serde_json::from_str(text).unwrap();
        assert_eq!(parsed["matching_epoch_later_count"].as_u64(), Some(1));
    }

    #[test]
    fn legacy_initialize_notification_and_tools_have_no_result_type() {
        let mut state = ServerState::default();

        let resp = handle_value(
            json!({
                "jsonrpc": "2.0",
                "id": "init",
                "method": "initialize",
                "params": {
                    "protocolVersion": LEGACY_VERSION,
                    "capabilities": {},
                    "clientInfo": {"name": "test", "version": "1"}
                }
            }),
            &mut state,
        )
        .expect("initialize response");

        assert!(resp.get("error").is_none());
        assert_eq!(resp["id"].as_str(), Some("init"));
        assert_eq!(
            resp["result"]["protocolVersion"].as_str(),
            Some(LEGACY_VERSION)
        );
        assert_eq!(
            resp["result"]["capabilities"].clone(),
            json!({"tools": {}, "resources": {}})
        );
        assert!(resp["result"].get("resultType").is_none());

        let notice = handle_value(
            json!({
                "jsonrpc": "2.0",
                "method": "notifications/initialized",
                "params": {}
            }),
            &mut state,
        );
        assert!(notice.is_none());
        assert!(state.legacy_ready);

        let resp = handle_value(
            json!({"jsonrpc": "2.0", "id": 2, "method": "tools/list"}),
            &mut state,
        )
        .expect("tools/list response");
        assert!(resp["result"].get("resultType").is_none());

        let resp = handle_value(
            json!({
                "jsonrpc": "2.0",
                "id": 3,
                "method": "tools/call",
                "params": {
                    "name": "qa_platform_contract",
                    "arguments": {"platform": "Linux"}
                }
            }),
            &mut state,
        )
        .expect("tools/call response");

        assert!(resp["result"].get("resultType").is_none());
        assert_eq!(
            resp["result"]["structuredContent"]["selected_platforms"].clone(),
            json!(["Linux"])
        );
    }

    #[test]
    fn bad_input_fails_closed_and_notifications_are_silent() {
        let mut state = ServerState::default();

        let resp = handle_value(
            json!({
                "jsonrpc": "2.0",
                "id": 7,
                "method": "server/discover",
                "params": {
                    "_meta": {
                        "io.modelcontextprotocol/protocolVersion": "1999-01-01"
                    }
                }
            }),
            &mut state,
        )
        .expect("unsupported revision response");

        assert_eq!(
            resp["error"]["code"].as_i64(),
            Some(ERR_UNSUPPORTED_REVISION)
        );
        assert_eq!(
            resp["error"]["data"]["requested"].as_str(),
            Some("1999-01-01")
        );
        assert_eq!(
            resp["error"]["data"]["supported"].clone(),
            json!([MODERN_VERSION, LEGACY_VERSION])
        );

        let resp = handle_value(
            json!({
                "jsonrpc": "2.0",
                "id": 8,
                "method": "tools/call",
                "params": modern_call(
                    "qa_validate_revocation",
                    json!({
                        "stopped_epoch": 1,
                        "stop_seq": 1,
                        "frames": [{"epoch": 1, "seq": 2, "extra": true}]
                    })
                )
            }),
            &mut state,
        )
        .expect("invalid frame response");
        assert_eq!(resp["error"]["code"].as_i64(), Some(ERR_INVALID_PARAMS));

        let frames: Vec<Value> = (0..129)
            .map(|seq| json!({"epoch": 1, "seq": seq}))
            .collect();
        let resp = handle_value(
            json!({
                "jsonrpc": "2.0",
                "id": 9,
                "method": "tools/call",
                "params": modern_call(
                    "qa_validate_revocation",
                    json!({
                        "stopped_epoch": 1,
                        "stop_seq": 0,
                        "frames": frames
                    })
                )
            }),
            &mut state,
        )
        .expect("too many frames response");
        assert_eq!(resp["error"]["code"].as_i64(), Some(ERR_INVALID_PARAMS));

        let resp = handle_value(
            json!({
                "jsonrpc": "2.0",
                "id": {"secret": "leak-me"},
                "method": "ping"
            }),
            &mut state,
        )
        .expect("invalid id response");
        assert_eq!(resp["error"]["code"].as_i64(), Some(ERR_INVALID_REQUEST));
        assert!(resp["id"].is_null());
        let serialized = serde_json::to_string(&resp).unwrap();
        assert!(!serialized.contains("leak-me"));

        assert!(handle_value(json!({"jsonrpc": "2.0", "method": "ping"}), &mut state).is_none());
        assert!(handle_value(
            json!({"jsonrpc": "2.0", "id": null, "method": "tools/list"}),
            &mut state
        )
        .is_none());
    }

    #[test]
    fn no_unknown_capabilities_are_advertised() {
        let mut state = ServerState::default();

        let discover = handle_value(
            json!({
                "jsonrpc": "2.0",
                "id": 1,
                "method": "server/discover",
                "params": modern_meta()
            }),
            &mut state,
        )
        .expect("discover response");

        let caps = discover["result"]["capabilities"].as_object().unwrap();
        assert_eq!(caps.len(), 2);
        assert!(caps.contains_key("resources"));
        assert!(caps.contains_key("tools"));
        for unknown in ["prompts", "sampling", "roots", "logging", "completions"] {
            assert!(!caps.contains_key(unknown));
        }

        let initialized = handle_value(
            json!({
                "jsonrpc": "2.0",
                "id": 2,
                "method": "initialize",
                "params": {"protocolVersion": LEGACY_VERSION}
            }),
            &mut state,
        )
        .expect("initialize response");

        let caps = initialized["result"]["capabilities"].as_object().unwrap();
        assert_eq!(caps.len(), 2);
        assert!(caps.contains_key("resources"));
        assert!(caps.contains_key("tools"));
        for unknown in ["prompts", "sampling", "roots", "logging", "completions"] {
            assert!(!caps.contains_key(unknown));
        }

        let tools = tool_list();
        let tools = tools.as_array().unwrap();
        assert_eq!(tools.len(), 3);
        let names: Vec<&str> = tools.iter().map(|t| t["name"].as_str().unwrap()).collect();
        assert_eq!(
            names,
            vec![
                "qa_service_status",
                "qa_platform_contract",
                "qa_validate_revocation"
            ]
        );
    }
}
