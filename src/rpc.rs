//! `serve`: the contract's long-lived transport, JSON-RPC 2.0 over stdio.
//!
//! One JSON object per line in each direction, which is what makes the transport
//! something an agent can drive with a pipe ([toolchain-api.md] §9). This module
//! owns the framing and the handshake; the methods it dispatches to gain their
//! bodies as the parser, the tree, and the checker land.
//!
//! [toolchain-api.md]: https://github.com/warp-lang/warp/blob/main/docs/toolchain-api.md

use std::io::{BufRead, Write};
use std::path::PathBuf;

use serde_json::{Value, json};

use crate::contract;
use crate::merge_check;
use crate::spec;

/// JSON-RPC's parse error: the line was not JSON.
pub const PARSE_ERROR: i64 = -32700;
/// JSON-RPC's invalid request: JSON, but not a request object.
pub const INVALID_REQUEST: i64 = -32600;
/// JSON-RPC's method not found.
pub const METHOD_NOT_FOUND: i64 = -32601;
/// JSON-RPC's invalid params: the request's params are not the ones the method takes.
pub const INVALID_PARAMS: i64 = -32602;
/// The client asked for a contract version this compiler does not speak.
pub const CONTRACT_NOT_SPOKEN: i64 = -32001;

/// What a session does after answering one line.
#[derive(Debug, PartialEq, Eq)]
enum Step {
    /// Keep reading.
    Continue,
    /// Answer, then stop.
    Stop,
}

/// Runs the session until the client shuts it down or closes the pipe.
///
/// Returns the process exit status the contract assigns to what happened.
pub fn serve(input: impl BufRead, mut output: impl Write) -> std::io::Result<u8> {
    let mut exit = crate::cli::EXIT_OK;

    for line in input.lines() {
        let line = line?;
        if line.trim().is_empty() {
            continue;
        }

        let (response, step) = handle(&line, &mut exit);
        if let Some(response) = response {
            writeln!(output, "{response}")?;
            output.flush()?;
        }

        if step == Step::Stop || exit != crate::cli::EXIT_OK {
            break;
        }
    }

    Ok(exit)
}

/// Answers one line. `None` means the client asked for no answer, which is what
/// a notification is.
fn handle(line: &str, exit: &mut u8) -> (Option<Value>, Step) {
    let request: Value = match serde_json::from_str(line) {
        Ok(request) => request,
        Err(_) => {
            return (
                Some(error(Value::Null, PARSE_ERROR, "the line is not JSON")),
                Step::Continue,
            );
        }
    };

    let id = request.get("id").cloned();
    let Some(method) = request.get("method").and_then(Value::as_str) else {
        return match id {
            Some(id) => (
                Some(error(id, INVALID_REQUEST, "no method")),
                Step::Continue,
            ),
            None => (None, Step::Continue),
        };
    };
    let Some(id) = id else {
        return (None, Step::Continue);
    };

    match method {
        "initialize" => {
            if let Some(asked) = request.pointer("/params/contract").and_then(Value::as_str) {
                if let Err(why) = contract::accept_contract(asked) {
                    *exit = crate::cli::EXIT_USAGE;
                    return (
                        Some(error(id, CONTRACT_NOT_SPOKEN, &why.to_string())),
                        Step::Stop,
                    );
                }
            }

            let body = json!({
                "contract": contract::CONTRACT,
                "language": contract::LANGUAGE,
                "spec": spec::pinned_commit(),
            });
            (Some(result(id, body)), Step::Continue)
        }
        "merge-check" => {
            let params = request.get("params").cloned().unwrap_or(Value::Null);
            match merge_request(&params) {
                Ok(request) => {
                    let answer = merge_check::check(&request);
                    (Some(result(id, answer.to_json())), Step::Continue)
                }
                Err(message) => (Some(error(id, INVALID_PARAMS, &message)), Step::Continue),
            }
        }
        "shutdown" => {
            *exit = crate::cli::EXIT_OK;
            (Some(result(id, Value::Null)), Step::Stop)
        }
        other => (
            Some(error(
                id,
                METHOD_NOT_FOUND,
                &format!(
                    "method `{other}` is not part of contract {}",
                    contract::CONTRACT
                ),
            )),
            Step::Continue,
        ),
    }
}

/// Answers `merge-check`'s request, or says why its params are not it.
///
/// The params are the CLI's arguments by another name — `base`, `head`, and
/// `merge` when there is a merge to check — so the two transports answer the same
/// question with the same object (contract §9).
fn merge_request(params: &Value) -> Result<merge_check::Request, String> {
    let tree = |name: &str| {
        params
            .get(name)
            .and_then(Value::as_str)
            .map(PathBuf::from)
            .ok_or_else(|| format!("`merge-check` needs a `{name}` path"))
    };

    let common = tree("common")?;
    let ours = tree("ours")?;
    let theirs = tree("theirs")?;
    let merge = match params.get("merge") {
        None | Some(Value::Null) => None,
        Some(Value::String(path)) => Some(PathBuf::from(path)),
        Some(_) => return Err("`merge` is a path or null".to_owned()),
    };

    if let Some(asked) = params.get("contract").and_then(Value::as_str) {
        contract::accept_contract(asked).map_err(|why| why.to_string())?;
    }

    Ok(merge_check::Request {
        common,
        ours,
        theirs,
        merge,
    })
}

fn result(id: Value, result: Value) -> Value {
    json!({ "jsonrpc": "2.0", "id": id, "result": result })
}

fn error(id: Value, code: i64, message: &str) -> Value {
    json!({ "jsonrpc": "2.0", "id": id, "error": { "code": code, "message": message } })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn session(input: &str) -> (String, u8) {
        let mut output = Vec::new();
        let exit = serve(input.as_bytes(), &mut output).expect("a session should run");
        (String::from_utf8(output).expect("UTF-8"), exit)
    }

    #[test]
    fn initialize_names_the_versions_it_speaks() {
        let (out, exit) = session(r#"{"jsonrpc":"2.0","id":1,"method":"initialize"}"#);
        let response: Value = serde_json::from_str(out.trim()).expect("one object per line");

        assert_eq!(exit, 0);
        assert_eq!(response["id"], 1);
        assert_eq!(response["result"]["contract"], contract::CONTRACT);
        assert_eq!(response["result"]["language"], contract::LANGUAGE);
    }

    #[test]
    fn a_major_it_does_not_speak_is_refused_and_exits_2() {
        let next = format!(
            "{}.0.0",
            contract::major(contract::CONTRACT).expect("a version") + 1
        );
        let request = format!(
            r#"{{"jsonrpc":"2.0","id":7,"method":"initialize","params":{{"contract":"{next}"}}}}"#
        );
        let (out, exit) = session(&request);
        let response: Value = serde_json::from_str(out.trim()).expect("one object per line");

        assert_eq!(exit, 2);
        assert_eq!(response["error"]["code"], CONTRACT_NOT_SPOKEN);
        assert!(
            response["error"]["message"]
                .as_str()
                .is_some_and(|m| m.contains(&next)),
            "{response}"
        );
    }

    #[test]
    fn an_unknown_method_is_method_not_found() {
        let (out, exit) = session(r#"{"jsonrpc":"2.0","id":2,"method":"summary"}"#);
        let response: Value = serde_json::from_str(out.trim()).expect("one object per line");

        assert_eq!(exit, 0);
        assert_eq!(response["error"]["code"], METHOD_NOT_FOUND);
    }

    #[test]
    fn a_line_that_is_not_json_is_a_parse_error() {
        let (out, _exit) = session("not json at all");
        let response: Value = serde_json::from_str(out.trim()).expect("one object per line");

        assert_eq!(response["error"]["code"], PARSE_ERROR);
    }

    #[test]
    fn a_notification_gets_no_answer() {
        let (out, exit) = session(r#"{"jsonrpc":"2.0","method":"initialize"}"#);

        assert_eq!(exit, 0);
        assert_eq!(out, "");
    }

    #[test]
    fn shutdown_ends_the_session() {
        let (out, exit) = session(concat!(
            r#"{"jsonrpc":"2.0","id":1,"method":"shutdown"}"#,
            "\n",
            r#"{"jsonrpc":"2.0","id":2,"method":"initialize"}"#,
            "\n"
        ));

        assert_eq!(exit, 0);
        assert_eq!(out.lines().count(), 1, "nothing is answered after shutdown");
    }
}
