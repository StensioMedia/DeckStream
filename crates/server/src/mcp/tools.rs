use rmcp::model::{Tool, ToolAnnotations};
use serde_json::{Value, json};

pub(super) fn definitions() -> Vec<Tool> {
    vec![
        tool(
            "deckstream_status",
            "Read connection, page, sessions and queue status; excludes credentials and command configuration.",
            json!({}),
            &[],
            true,
        ),
        tool(
            "deckstream_get_layout",
            "Read the current layout and revision for an optimistic update.",
            json!({}),
            &[],
            true,
        ),
        tool(
            "deckstream_update_layout",
            "Validate and save a layout with backup. Configuration, commands and credentials cannot be changed through this tool.",
            json!({"layout":{"type":"object"},"revision":{"type":"integer","minimum":1}}),
            &["layout", "revision"],
            false,
        ),
        tool(
            "deckstream_show_page",
            "Show an existing page on the deck; does not execute any button.",
            json!({"id":{"type":"string"}}),
            &["id"],
            false,
        ),
        tool(
            "deckstream_set_brightness",
            "Set the running deck's brightness, from 0 to 100 percent.",
            json!({"percent":{"type":"integer","minimum":0,"maximum":100}}),
            &["percent"],
            false,
        ),
    ]
}

fn tool(
    name: &'static str,
    description: &'static str,
    properties: Value,
    required: &[&str],
    read: bool,
) -> Tool {
    let mut schema = serde_json::Map::new();
    schema.insert("type".into(), json!("object"));
    schema.insert("properties".into(), properties);
    schema.insert("required".into(), json!(required));
    schema.insert("additionalProperties".into(), json!(false));
    let mut result = Tool::new(name, description, schema);
    let mut hints = ToolAnnotations::default();
    hints.read_only_hint = Some(read);
    hints.destructive_hint = Some(!read);
    hints.open_world_hint = Some(false);
    result.annotations = Some(hints);
    result
}
