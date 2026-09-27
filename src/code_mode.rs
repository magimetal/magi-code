pub(crate) mod audit;
pub(crate) mod catalog;
pub(crate) mod engine;
pub mod limits;
pub(crate) mod usage;

pub(crate) const TOOL_NAME: &str = "code_mode";

pub(crate) fn definition() -> serde_json::Value {
    serde_json::json!({
        "type": "function",
        "name": TOOL_NAME,
        "description": "Run sandboxed JavaScript to orchestrate Magi-Code tools without sending every intermediate result to the model.\n\nUse for deterministic/mechanical work: repeated/batched calls; repository/file traversal; filtering, sorting, grouping, counting, deduplication; pagination; fan-out/fan-in queries (sequential calls); result-based branching; mechanical retries/validation passes; multi-step read/search/edit/check workflows; reducing large results to small summaries.\n\nSynchronous SDK: tools.list(), tools.search(query), tools.describe(name), tools.call(name, args). Calls return {success, content} or {success:false, error}.\n\nKeep intermediate data here; return only what further model reasoning needs. Prefer direct tools when results require semantic judgment before choosing the next step.\n\nNo filesystem, process, network, or environment APIs except through exposed Magi-Code tools. Completed actions are not rolled back after failure or cancellation.",
        "parameters": {
            "type": "object", "properties": {"code": {"type": "string"}},
            "required": ["code"], "additionalProperties": false
        }
    })
}
