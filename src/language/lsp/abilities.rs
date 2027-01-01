use std::collections::HashMap;

use serde_json::{Value, json};

use super::code_actions;
use super::problems;
use super::progress;
use super::semantic_tokens::{self, TokenLegend};
use super::suggestions;
use crate::language::suggestions::TypingTriggers;
use crate::language::tokens::TokenKind;

/// What the editor tells servers about itself.
pub fn client_capabilities() -> Value {
    json!({
        "general": {"positionEncodings": ["utf-16"]},
        "workspace": {
            "configuration": true,
            "workspaceFolders": true,
            "applyEdit": true,
            "workspaceEdit": {"documentChanges": true},
            "executeCommand": {},
            "semanticTokens": {"refreshSupport": true},
        },
        "textDocument": {
            "synchronization": {"didSave": true},
            "publishDiagnostics": problems::client_capabilities(),
            "rename": {},
            "semanticTokens": semantic_tokens::client_capabilities(),
            "completion": suggestions::client_capabilities(),
            "definition": {},
            "references": {},
            "formatting": {},
            "codeAction": code_actions::client_capabilities(),
            "hover": {"contentFormat": ["markdown", "plaintext"]},
            "signatureHelp": {
                "contextSupport": false,
                "signatureInformation": {
                    "documentationFormat": ["markdown", "plaintext"],
                    "parameterInformation": {"labelOffsetSupport": true},
                    "activeParameterSupport": true,
                },
            },
        },
        "window": progress::client_capabilities(),
        "experimental": {"serverStatusNotification": true},
    })
}

/// What a server has announced that it can do.
#[derive(Default)]
pub struct Abilities {
    pub can_rename: bool,
    pub can_suggest: bool,
    pub can_describe_suggestions: bool,
    pub can_explain: bool,
    pub can_find_definitions: bool,
    pub can_find_references: bool,
    pub can_format: bool,
    pub can_offer_code_actions: bool,
    pub can_complete_code_actions: bool,
    /// Names of the commands that run in the server.
    pub commands: Vec<String>,
    pub can_hint_parameters: bool,
    /// Whether the server wants to know when a file has been saved.
    pub follows_saving: bool,
    pub typing_triggers: TypingTriggers,
    /// Only for servers that classify tokens.
    pub token_legend: Option<TokenLegend>,
}

impl Abilities {
    pub fn read(capabilities: &Value, token_kinds: &HashMap<String, TokenKind>) -> Self {
        let has = |provider: &str| {
            let provider = &capabilities[provider];
            provider.is_object() || provider == &Value::Bool(true)
        };
        Self {
            can_rename: has("renameProvider"),
            can_suggest: has("completionProvider"),
            can_describe_suggestions: capabilities["completionProvider"]["resolveProvider"] == Value::Bool(true),
            can_explain: has("hoverProvider"),
            can_find_definitions: has("definitionProvider"),
            can_find_references: has("referencesProvider"),
            can_format: has("documentFormattingProvider"),
            can_offer_code_actions: has("codeActionProvider"),
            can_complete_code_actions: capabilities["codeActionProvider"]["resolveProvider"] == Value::Bool(true),
            commands: strings(&capabilities["executeCommandProvider"]["commands"]).map(str::to_owned).collect(),
            can_hint_parameters: has("signatureHelpProvider"),
            follows_saving: matches!(&capabilities["textDocumentSync"]["save"], Value::Bool(true) | Value::Object(_)),
            typing_triggers: TypingTriggers {
                suggestions: trigger_characters(&capabilities["completionProvider"]),
                parameters: trigger_characters(&capabilities["signatureHelpProvider"]),
            },
            token_legend: TokenLegend::read(capabilities, token_kinds),
        }
    }
}

fn trigger_characters(provider: &Value) -> Vec<char> {
    strings(&provider["triggerCharacters"]).filter_map(|trigger| trigger.chars().next()).collect()
}

fn strings(list: &Value) -> impl Iterator<Item = &str> {
    list.as_array().into_iter().flatten().filter_map(Value::as_str)
}
