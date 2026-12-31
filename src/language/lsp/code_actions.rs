use serde_json::{Value, json};

use super::documents::SyncedDocuments;
use super::edits::{LspRange, read_workspace_edit};
use super::positions::PositionConverter;
use crate::language::code_actions::{CodeAction, CodeActionKind, CodeActionRequest, CodeActionSteps};

const INVOKED_BY_USER: u8 = 1;

pub fn client_capabilities() -> Value {
    json!({
        "codeActionLiteralSupport": {"codeActionKind": {"valueSet": ["quickfix", "refactor", "source"]}},
        "isPreferredSupport": true,
        "disabledSupport": true,
        "dataSupport": true,
        "resolveSupport": {"properties": ["edit"]},
    })
}

/// `None` if the server does not know the file.
pub fn request_parameters(request: &CodeActionRequest, documents: &SyncedDocuments) -> Option<Value> {
    let converter = PositionConverter::new(documents.text(&request.path)?);
    let range = LspRange { start: converter.to_lsp(request.start)?, end: converter.to_lsp(request.end)? };
    let touches_range = |diagnostic: &&Value| {
        serde_json::from_value::<LspRange>(diagnostic["range"].clone()).is_ok_and(|other| other.touches(&range))
    };
    let diagnostics: Vec<&Value> = documents.diagnostics(&request.path).iter().filter(touches_range).collect();
    Some(json!({
        "textDocument": {"uri": documents.uri(&request.path)?},
        "range": range,
        "context": {"diagnostics": diagnostics, "triggerKind": INVOKED_BY_USER},
    }))
}

/// The best comes first. Leaves out what cannot be done at the moment.
pub fn read_code_actions(answer: Value) -> Vec<CodeAction> {
    let Value::Array(actions) = answer else {
        return Vec::new();
    };
    let mut actions: Vec<CodeAction> = actions.into_iter().filter_map(read_code_action).collect();
    actions.sort_by_key(|action| (action.kind, !action.is_preferred));
    actions
}

fn read_code_action(action: Value) -> Option<CodeAction> {
    if !action["disabled"].is_null() {
        return None;
    }
    let kind = match action["kind"].as_str().and_then(|kind| kind.split('.').next()) {
        Some("quickfix") => CodeActionKind::QuickFix,
        Some("refactor") => CodeActionKind::Refactoring,
        Some("source") => CodeActionKind::WholeFile,
        _ => CodeActionKind::Other,
    };
    Some(CodeAction {
        title: action["title"].as_str()?.to_owned(),
        kind,
        is_preferred: action["isPreferred"] == Value::Bool(true),
        handle: action,
    })
}

/// Servers can leave out the edit at first, because most actions are never chosen.
pub fn is_complete(action: &Value) -> bool {
    is_command(action) || !action["edit"].is_null()
}

/// Reads what a complete action does.
pub fn read_steps(mut action: Value, documents: &SyncedDocuments) -> Result<CodeActionSteps, String> {
    if is_command(&action) {
        return Ok(CodeActionSteps { files: Vec::new(), command: Some(action) });
    }
    let files = read_workspace_edit(action["edit"].take(), documents)?;
    let command = Some(action["command"].take()).filter(|command| !command.is_null());
    Ok(CodeActionSteps { files, command })
}

/// Instead of an action, servers can offer a mere command, which has its name in the same place.
fn is_command(action: &Value) -> bool {
    action["command"].is_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_best_actions_come_first_and_disabled_ones_are_left_out() {
        let actions = read_code_actions(json!([
            {"title": "Run", "command": "run"},
            {"title": "Sort imports", "kind": "source.organizeImports"},
            {"title": "Extract", "kind": "refactor.extract"},
            {"title": "Inline", "kind": "refactor.inline", "disabled": {"reason": "Used twice"}},
            {"title": "Allow", "kind": "quickfix"},
            {"title": "Fix", "kind": "quickfix", "isPreferred": true},
        ]));
        let titles: Vec<&str> = actions.iter().map(|action| action.title.as_str()).collect();
        assert_eq!(titles, ["Fix", "Allow", "Extract", "Sort imports", "Run"]);
        assert!(read_code_actions(Value::Null).is_empty());
    }

    #[test]
    fn commands_come_alone_or_after_an_edit() {
        let documents = SyncedDocuments::default();
        let command = json!({"title": "Run", "command": "run"});
        let alone = read_steps(command.clone(), &documents).unwrap();
        assert_eq!(alone, CodeActionSteps { files: Vec::new(), command: Some(command.clone()) });
        let inside = read_steps(json!({"title": "Fix", "command": command}), &documents).unwrap();
        assert_eq!(inside.command, Some(command));
        let nothing = read_steps(json!({"title": "Fix"}), &documents).unwrap();
        assert_eq!(nothing, CodeActionSteps { files: Vec::new(), command: None });
    }
}
