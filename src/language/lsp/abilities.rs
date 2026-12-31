use std::collections::HashMap;

use serde_json::{Value, json};

use super::problems;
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
            "workspaceEdit": {"documentChanges": true},
            "semanticTokens": {"refreshSupport": true},
        },
        "textDocument": {
            "synchronization": {"didSave": true},
            "publishDiagnostics": problems::client_capabilities(),
            "rename": {},
            "semanticTokens": semantic_tokens::client_capabilities(),
            "completion": suggestions::client_capabilities(),
            "definition": {},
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
    let triggers = provider["triggerCharacters"].as_array().map_or(&[][..], Vec::as_slice);
    triggers.iter().filter_map(|trigger| trigger.as_str()?.chars().next()).collect()
}
