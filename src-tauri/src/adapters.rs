//! Declarative adapter registry.
//!
//! Every tool is described as a list of *targeted* edits: (file, format, key path,
//! value). Steps are scalar wherever possible so that re-applying a provider never
//! clobbers sibling keys the user customised. Whole objects/arrays are only ever
//! written with `When::IfMissing`, except the app-owned Pi proxy model entry which
//! is refreshed on reapply.

use crate::{jsonc, yamlpatch};
use serde_json::Value;
use std::path::{Path, PathBuf};

#[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct ModelCheck {
    #[serde(default)]
    pub ts: u64,
    #[serde(default)]
    pub ok: bool,
    #[serde(default)]
    pub ms: u64,
    #[serde(default)]
    pub status: u16,
}

#[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct ApiKeyVersion {
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    pub label: String,
    /// Plaintext is available only while loading or editing and is zeroized on save.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub secret: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub secret_enc: String,
    #[serde(default)]
    pub fingerprint: String,
    #[serde(default)]
    pub created_at: u64,
    /// Unix millis. Zero means the key has no known expiry.
    #[serde(default)]
    pub expires_at: u64,
    #[serde(default)]
    pub last_tested_at: u64,
    #[serde(default)]
    pub last_ok_at: u64,
    #[serde(default)]
    pub last_status: u16,
    /// active, standby, expired, or retired.
    #[serde(default)]
    pub status: String,
    #[serde(default)]
    pub note: String,
}

#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct ModelProfile {
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub context_window: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_output: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reasoning: Option<bool>,
    /// Thinking levels advertised by the provider or known to the Harness.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub reasoning_levels: Vec<String>,
    /// The level written to the Harness when this model is active. Empty means
    /// "use the model/Harness default".
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub reasoning_level: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub vision: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tools: Option<bool>,
    /// Tool-specific model metadata. Unknown keys are preserved for display and
    /// future adapters instead of being discarded by a fixed schema.
    #[serde(default, skip_serializing_if = "Value::is_null")]
    pub metadata: Value,
    /// Recent low-cost endpoint checks for this exact model. Kept in the
    /// provider record so model switching and its health data travel together.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub checks: Vec<ModelCheck>,
    #[serde(default)]
    pub favorite: bool,
    /// Unix millis of the last switch to this model.
    #[serde(default)]
    pub last_used_at: u64,
    /// Unix millis when `/models` last returned this model.
    #[serde(default)]
    pub last_seen_at: u64,
    /// Explicitly hidden by the user. Archived models are never deleted by sync.
    #[serde(default)]
    pub archived: bool,
}

fn has_image_modality(value: &Value) -> bool {
    ["/input", "/modalities/input", "/inputModalities", "/input_modalities", "/architecture/input_modalities"]
        .iter()
        .any(|path| {
            value
                .pointer(path)
                .and_then(Value::as_array)
                .map(|items| {
                    items.iter().any(|item| {
                        item.as_str()
                            .map(|value| value.to_ascii_lowercase().starts_with("image"))
                            .unwrap_or(false)
                    })
                })
                .unwrap_or(false)
        })
}

pub fn model_supports_vision(model: &ModelProfile) -> bool {
    model.vision == Some(true) || has_image_modality(&model.metadata)
}

impl ModelProfile {
    pub fn new(id: impl Into<String>) -> Self {
        let id = id.into();
        Self {
            name: id.clone(),
            id,
            ..Self::default()
        }
    }
}

impl Default for ModelProfile {
    fn default() -> Self {
        Self {
            id: String::new(),
            name: String::new(),
            context_window: None,
            max_output: None,
            reasoning: None,
            reasoning_levels: Vec::new(),
            reasoning_level: String::new(),
            vision: None,
            tools: None,
            metadata: Value::Null,
            checks: Vec::new(),
            favorite: false,
            last_used_at: 0,
            last_seen_at: 0,
            archived: false,
        }
    }
}

#[derive(Clone, Debug, Default, serde::Serialize, serde::Deserialize)]
pub struct Provider {
    #[serde(default)]
    pub id: String,
    /// Identifier used inside the tool's own config file. Stable across applies.
    #[serde(default)]
    pub config_id: String,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub base_url: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub api_key: String,
    /// Encrypted key. Windows uses DPAPI; macOS/Linux use AES-256-GCM with a
    /// master key stored in Keychain or Secret Service.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub api_key_enc: String,
    /// The model currently selected for this provider. Kept as a scalar for
    /// backward compatibility with the adapter step templates and v0.9 data.
    #[serde(default)]
    pub model: String,
    /// All known models exposed by this provider. Older rows are upgraded from
    /// `model` during load, so existing backups continue to work.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub models: Vec<ModelProfile>,
    /// wire_api / protocol / api flavour, meaning depends on the tool.
    #[serde(default)]
    pub kind: String,
    /// Codex local gateway mode forwards the signed-in ChatGPT credential and
    /// serves a merged, provider-scoped model catalogue through the proxy.
    #[serde(default)]
    pub codex_gateway: bool,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub codex_catalog_url: String,
    #[serde(default)]
    pub note: String,
    /// Shared cross-Harness profile this provider was synchronised from.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub profile_id: String,
    /// Rotatable credentials. The active key is mirrored into `api_key` for
    /// the adapter layer, while older keys remain available for rollback.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub api_keys: Vec<ApiKeyVersion>,
    /// Unix millis of the last successful apply, used for sorting.
    #[serde(default)]
    pub last_used: u64,
    /// Unix millis of the last explicit model catalogue sync.
    #[serde(default)]
    pub model_synced_at: u64,
    /// Model selected before the current one, for one-click rollback.
    #[serde(default)]
    pub previous_model: String,
    /// Per-provider model catalogue schedule. Zero disables automatic sync.
    #[serde(default = "default_model_sync_interval_secs")]
    pub model_sync_interval_secs: u64,
    /// Maximum random delay added after a successful catalogue sync.
    #[serde(default = "default_model_sync_jitter_secs")]
    pub model_sync_jitter_secs: u64,
    /// Stored next scheduled sync, including jitter.
    #[serde(default)]
    pub model_sync_next_at: u64,
    /// Earliest retry after a failed catalogue sync.
    #[serde(default)]
    pub model_sync_retry_at: u64,
    #[serde(default)]
    pub model_sync_failures: u32,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub model_sync_last_error: String,
}

impl Provider {
    pub fn active_model_profile(&self) -> Option<&ModelProfile> {
        self.models.iter().find(|model| model.id == self.model)
    }

    pub fn active_reasoning_level(&self) -> &str {
        self.active_model_profile()
            .map(|model| model.reasoning_level.trim())
            .unwrap_or("")
    }
}

pub(crate) fn default_model_sync_interval_secs() -> u64 {
    24 * 60 * 60
}

pub(crate) fn default_model_sync_jitter_secs() -> u64 {
    5 * 60
}

pub fn canonical_reasoning_level(value: &str) -> Option<String> {
    let normalized = value.trim().to_ascii_lowercase().replace('_', "-").replace(' ', "-");
    let level = match normalized.as_str() {
        "none" | "disabled" | "disable" => "off",
        "minimum" => "minimal",
        "med" => "medium",
        "maximum" => "max",
        "x-high" => "xhigh",
        other => other,
    }
    .trim_matches('-');
    if level.is_empty() || level.len() > 32 {
        return None;
    }
    level
        .chars()
        .all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '-' | '_'))
        .then(|| level.to_string())
}

fn level_from_value(value: &Value) -> Option<String> {
    match value {
        Value::String(level) => canonical_reasoning_level(level),
        Value::Object(map) => ["id", "effort", "level", "name", "value"]
            .iter()
            .find_map(|key| map.get(*key).and_then(Value::as_str))
            .and_then(canonical_reasoning_level),
        _ => None,
    }
}

fn push_level(levels: &mut Vec<String>, level: Option<String>) {
    if let Some(level) = level {
        if !levels.iter().any(|item| item == &level) {
            levels.push(level);
        }
    }
}

/// Extract explicitly advertised thinking levels from provider/model metadata.
pub fn reasoning_levels_from_metadata(value: &Value) -> Vec<String> {
    if value.is_null() {
        return Vec::new();
    }
    let mut levels = Vec::new();
    for pointer in [
        "/reasoningLevels",
        "/reasoning_levels",
        "/reasoning_efforts",
        "/reasoningEfforts",
        "/supported_reasoning_efforts",
        "/supportedReasoningEfforts",
        "/thinkingLevels",
        "/thinking_levels",
        "/thinking_efforts",
        "/thinkingEfforts",
        "/capabilities/reasoning_levels",
        "/capabilities/reasoningLevels",
        "/capabilities/reasoning_efforts",
        "/capabilities/reasoningEfforts",
        "/capabilities/thinking_levels",
        "/capabilities/thinkingLevels",
        "/reasoning/levels",
        "/thinking/levels",
    ] {
        let Some(value) = value.pointer(pointer) else { continue };
        match value {
            Value::Array(items) => {
                for item in items {
                    push_level(&mut levels, level_from_value(item));
                }
            }
            Value::Object(items) => {
                for (level, enabled) in items {
                    if !enabled.is_null() && enabled != &Value::Bool(false) {
                        push_level(&mut levels, canonical_reasoning_level(level));
                    }
                }
            }
            other => push_level(&mut levels, level_from_value(other)),
        }
    }
    for pointer in ["/thinkingLevelMap", "/thinking_level_map", "/reasoningLevelMap", "/reasoning_level_map"] {
        let Some(Value::Object(items)) = value.pointer(pointer) else { continue };
        for (level, mapping) in items {
            if !mapping.is_null() && mapping != &Value::Bool(false) {
                push_level(&mut levels, canonical_reasoning_level(level));
            }
        }
    }
    levels
}

pub fn default_reasoning_level_from_metadata(value: &Value) -> Option<String> {
    ["/default_reasoning_level", "/default_reasoning_effort", "/reasoning/default", "/thinking/default"]
        .iter()
        .find_map(|pointer| value.pointer(pointer).and_then(level_from_value))
}

pub fn reasoning_levels_for_tool(tool: &str) -> &'static [&'static str] {
    match tool {
        "codex" => CODEX_REASONING_LEVELS,
        "claude" => CLAUDE_REASONING_LEVELS,
        "opencode" | "kilo" => OPENCODE_REASONING_LEVELS,
        "pi" => PI_REASONING_LEVELS,
        "omp" => OMP_REASONING_LEVELS,
        _ => EMPTY,
    }
}

pub fn reasoning_target_for_tool(tool: &str) -> &'static str {
    match tool {
        "codex" => "config.toml → model_reasoning_effort",
        "claude" => "settings.json → env.CLAUDE_CODE_EFFORT_LEVEL",
        "opencode" => "opencode.json → provider.models.*.options.reasoningEffort",
        "kilo" => "kilo.jsonc → provider.models.*.options.reasoningEffort",
        "pi" => "settings.json → modelThinkingLevels",
        "omp" => "config.yml → modelRoles.default",
        _ => "",
    }
}

fn normalize_model_reasoning(model: &mut ModelProfile) {
    let mut levels = std::mem::take(&mut model.reasoning_levels)
        .into_iter()
        .filter_map(|level| canonical_reasoning_level(&level))
        .collect::<Vec<_>>();
    for level in reasoning_levels_from_metadata(&model.metadata) {
        push_level(&mut levels, Some(level));
    }
    model.reasoning_level = model
        .reasoning_level
        .trim()
        .to_ascii_lowercase();
    if !model.reasoning_level.is_empty() && !levels.contains(&model.reasoning_level) {
        levels.insert(0, model.reasoning_level.clone());
    }
    model.reasoning_levels = levels;
}

/// Normalize legacy and edited model data without dropping metadata.
pub fn normalize_provider_models(provider: &mut Provider) {
    provider.model = provider.model.trim().to_string();
    let mut seen = std::collections::BTreeSet::new();
    let mut models = Vec::with_capacity(provider.models.len() + 1);
    for mut model in provider.models.drain(..) {
        model.id = model.id.trim().to_string();
        model.name = model.name.trim().to_string();
        if model.id.is_empty() {
            continue;
        }
        if model.name.is_empty() {
            model.name = model.id.clone();
        }
        normalize_model_reasoning(&mut model);
        if seen.insert(model.id.clone()) {
            models.push(model);
        }
    }
    if provider.model.is_empty() {
        if let Some(first) = models.first() {
            provider.model = first.id.clone();
        }
    } else if !seen.contains(&provider.model) {
        models.insert(0, ModelProfile::new(provider.model.clone()));
    }
    provider.models = models;
}


#[derive(Copy, Clone, PartialEq, Debug)]
pub enum Fmt {
    Toml,
    Json,
    Yaml,
    Env,
}

impl Fmt {
    pub fn label(self) -> &'static str {
        match self {
            Fmt::Toml => "TOML",
            Fmt::Json => "JSON",
            Fmt::Yaml => "YAML",
            Fmt::Env => "ENV",
        }
    }
}

#[derive(Copy, Clone)]
pub enum Val {
    /// String value; `{{...}}` placeholders are substituted.
    Str(&'static str),
    /// JSON value built from a template. Only used with `When::IfMissing`.
    Json(&'static str),
    /// YAML value built from a JSON template. Only used with `When::IfMissing`.
    Yaml(&'static str),
    Bool(bool),
    Int(i64),
}

#[derive(Copy, Clone, PartialEq)]
pub enum When {
    Always,
    HasModel,
    HasMaxOutput,
    HasReasoningLevel,
    /// Skip when the key already exists, so user customisations survive.
    IfMissing,
}

pub struct Step {
    pub file: &'static str,
    pub fmt: Fmt,
    pub path: &'static [&'static str],
    pub val: Val,
    pub when: When,
}

pub struct ToolSpec {
    pub id: &'static str,
    pub name: &'static str,
    pub blurb: &'static str,
    /// Directory relative to the user's home, e.g. ".codex".
    pub dir: &'static str,
    pub default_file: &'static str,
    pub alt_files: &'static [&'static str],
    pub env_override: Option<&'static str>,
    pub verified: bool,
    pub restart: &'static str,
    pub steps: &'static [Step],
    pub kind_choices: &'static [&'static str],
}

const fn s(text: &'static str) -> Val {
    Val::Str(text)
}

const QODER_PROTOCOLS: &[&str] = &["openai", "openai-responses"];
const CODEX_WIRE: &[&str] = &["responses"];
const DSH_API: &[&str] = &["openai-completions", "openai-responses", "anthropic-messages"];
const OPENCODE_API: &[&str] = &["openai", "anthropic", "responses"];
const PI_API: &[&str] = &["openai-completions", "openai-responses", "anthropic-messages", "google-generative-ai"];
const CODEX_REASONING_LEVELS: &[&str] = &["minimal", "low", "medium", "high", "xhigh", "max", "ultra"];
const CLAUDE_REASONING_LEVELS: &[&str] = &["low", "medium", "high", "xhigh", "max"];
const OPENCODE_REASONING_LEVELS: &[&str] = &["minimal", "low", "medium", "high", "xhigh", "max"];
const PI_REASONING_LEVELS: &[&str] = &["off", "minimal", "low", "medium", "high", "xhigh", "max"];
const OMP_REASONING_LEVELS: &[&str] = &["off", "minimal", "low", "medium", "high", "xhigh", "max", "auto", "inherit"];
const EMPTY: &[&str] = &[];

pub static TOOLS: &[ToolSpec] = &[
    ToolSpec {
        id: "codex",
        name: "Codex",
        blurb: "OpenAI Codex CLI",
        dir: ".codex",
        default_file: "config.toml",
        alt_files: &[],
        env_override: Some("CODEX_HOME"),
        verified: true,
        restart: "需要重開終端或 Codex 才會生效",
        steps: &[
            Step { file: "config.toml", fmt: Fmt::Toml, path: &["model_provider"], val: s("{{config_id}}"), when: When::Always },
            Step { file: "config.toml", fmt: Fmt::Toml, path: &["model"], val: s("{{model}}"), when: When::HasModel },
            Step { file: "config.toml", fmt: Fmt::Toml, path: &["model_reasoning_effort"], val: s("{{reasoning_level}}"), when: When::HasReasoningLevel },
            Step { file: "config.toml", fmt: Fmt::Toml, path: &["model_providers", "{{config_id}}", "name"], val: s("{{name}}"), when: When::Always },
            Step { file: "config.toml", fmt: Fmt::Toml, path: &["model_providers", "{{config_id}}", "base_url"], val: s("{{base_url}}"), when: When::Always },
            Step { file: "config.toml", fmt: Fmt::Toml, path: &["model_providers", "{{config_id}}", "wire_api"], val: s("{{kind}}"), when: When::Always },
            Step { file: "config.toml", fmt: Fmt::Toml, path: &["model_providers", "{{config_id}}", "experimental_bearer_token"], val: s("{{api_key}}"), when: When::Always },
            Step { file: "config.toml", fmt: Fmt::Toml, path: &["model_providers", "{{config_id}}", "requires_openai_auth"], val: Val::Bool(false), when: When::Always },
        ],
        kind_choices: CODEX_WIRE,
    },
    ToolSpec {
        id: "claude",
        name: "Claude Code",
        blurb: "Anthropic Claude Code CLI",
        dir: ".claude",
        default_file: "settings.json",
        alt_files: &[],
        env_override: Some("CLAUDE_CONFIG_DIR"),
        verified: true,
        restart: "Claude Code 支援熱切換，新開的 session 即生效",
        steps: &[
            Step { file: "settings.json", fmt: Fmt::Json, path: &["env", "ANTHROPIC_BASE_URL"], val: s("{{base_url}}"), when: When::Always },
            Step { file: "settings.json", fmt: Fmt::Json, path: &["env", "ANTHROPIC_AUTH_TOKEN"], val: s("{{api_key}}"), when: When::Always },
            Step { file: "settings.json", fmt: Fmt::Json, path: &["env", "ANTHROPIC_MODEL"], val: s("{{model}}"), when: When::HasModel },
            // Max output comes from the model metadata we already fetched, and the
            // subagent model follows the main one so subagents stop drifting.
            Step { file: "settings.json", fmt: Fmt::Json, path: &["env", "CLAUDE_CODE_MAX_OUTPUT_TOKENS"], val: s("{{max_output}}"), when: When::HasMaxOutput },
            Step { file: "settings.json", fmt: Fmt::Json, path: &["env", "CLAUDE_CODE_SUBAGENT_MODEL"], val: s("{{model}}"), when: When::HasModel },
            Step { file: "settings.json", fmt: Fmt::Json, path: &["env", "CLAUDE_CODE_EFFORT_LEVEL"], val: s("{{reasoning_level}}"), when: When::HasReasoningLevel },
        ],
        kind_choices: EMPTY,
    },
    ToolSpec {
        id: "gemini",
        name: "Gemini CLI",
        blurb: "Google Gemini CLI",
        dir: ".gemini",
        default_file: "settings.json",
        alt_files: &[],
        env_override: Some("GEMINI_CLI_HOME"),
        verified: true,
        restart: "需要重開終端",
        steps: &[
            Step { file: "settings.json", fmt: Fmt::Json, path: &["selectedAuthType"], val: s("gemini-api-key"), when: When::Always },
            Step { file: "settings.json", fmt: Fmt::Json, path: &["model", "name"], val: s("{{model}}"), when: When::HasModel },
            Step { file: ".env", fmt: Fmt::Env, path: &["GOOGLE_GEMINI_BASE_URL"], val: s("{{base_url}}"), when: When::Always },
            Step { file: ".env", fmt: Fmt::Env, path: &["GEMINI_API_KEY"], val: s("{{api_key}}"), when: When::Always },
        ],
        kind_choices: EMPTY,
    },
    ToolSpec {
        id: "grok",
        name: "Grok Build",
        blurb: "xAI Grok Build CLI",
        dir: ".grok",
        default_file: "config.toml",
        alt_files: &[],
        env_override: None,
        verified: true,
        restart: "需要重開終端",
        steps: &[
            Step { file: "config.toml", fmt: Fmt::Toml, path: &["model", "{{config_id}}", "model"], val: s("{{model}}"), when: When::HasModel },
            Step { file: "config.toml", fmt: Fmt::Toml, path: &["model", "{{config_id}}", "base_url"], val: s("{{base_url}}"), when: When::Always },
            Step { file: "config.toml", fmt: Fmt::Toml, path: &["model", "{{config_id}}", "api_key"], val: s("{{api_key}}"), when: When::Always },
            Step { file: "config.toml", fmt: Fmt::Toml, path: &["models", "default"], val: s("{{config_id}}"), when: When::Always },
        ],
        kind_choices: EMPTY,
    },
    ToolSpec {
        id: "opencode",
        name: "OpenCode",
        blurb: "sst/opencode",
        dir: ".config/opencode",
        default_file: "opencode.json",
        alt_files: &["opencode.jsonc"],
        env_override: Some("OPENCODE_CONFIG"),
        verified: true,
        restart: "需要重開終端",
        steps: &[
            Step { file: "opencode.json", fmt: Fmt::Json, path: &["provider", "{{config_id}}", "npm"], val: s("@ai-sdk/openai-compatible"), when: When::IfMissing },
            Step { file: "opencode.json", fmt: Fmt::Json, path: &["provider", "{{config_id}}", "name"], val: s("{{name}}"), when: When::Always },
            Step { file: "opencode.json", fmt: Fmt::Json, path: &["provider", "{{config_id}}", "options", "baseURL"], val: s("{{base_url}}"), when: When::Always },
            Step { file: "opencode.json", fmt: Fmt::Json, path: &["provider", "{{config_id}}", "options", "apiKey"], val: s("{{api_key}}"), when: When::Always },
            Step { file: "opencode.json", fmt: Fmt::Json, path: &["provider", "{{config_id}}", "models", "{{model}}", "name"], val: s("{{model}}"), when: When::IfMissing },
            Step { file: "opencode.json", fmt: Fmt::Json, path: &["provider", "{{config_id}}", "models", "{{model}}", "options", "reasoningEffort"], val: s("{{reasoning_level}}"), when: When::HasReasoningLevel },
            Step { file: "opencode.json", fmt: Fmt::Json, path: &["model"], val: s("{{config_id}}/{{model}}"), when: When::HasModel },
        ],
        kind_choices: OPENCODE_API,
    },
    ToolSpec {
        id: "qoder",
        name: "Qoder",
        blurb: "Qoder CLI 自訂模型",
        dir: ".qoder",
        default_file: "settings.json",
        alt_files: &[],
        env_override: None,
        verified: true,
        restart: "改完在 Qoder 重新載入模型設定",
        steps: &[
            Step { file: "settings.json", fmt: Fmt::Json, path: &["providers", "{{config_id}}", "displayName"], val: s("{{name}}"), when: When::Always },
            Step { file: "settings.json", fmt: Fmt::Json, path: &["providers", "{{config_id}}", "baseUrl"], val: s("{{base_url}}"), when: When::Always },
            Step { file: "settings.json", fmt: Fmt::Json, path: &["providers", "{{config_id}}", "apiKey"], val: s("{{api_key}}"), when: When::Always },
            Step { file: "settings.json", fmt: Fmt::Json, path: &["providers", "{{config_id}}", "type"], val: s("openai-compatible"), when: When::IfMissing },
            Step { file: "settings.json", fmt: Fmt::Json, path: &["providers", "{{config_id}}", "protocol"], val: s("{{kind}}"), when: When::Always },
            Step { file: "settings.json", fmt: Fmt::Json, path: &["providers", "{{config_id}}", "authType"], val: s("bearer"), when: When::IfMissing },
            Step { file: "settings.json", fmt: Fmt::Json, path: &["providers", "{{config_id}}", "model"], val: s("{{model}}"), when: When::HasModel },
            Step {
                file: "settings.json",
                fmt: Fmt::Json,
                path: &["providers", "{{config_id}}", "models"],
                val: Val::Json(r#"[{"model":"{{model}}","displayName":"{{name}}"}]"#),
                when: When::IfMissing,
            },
        ],
        kind_choices: QODER_PROTOCOLS,
    },
    ToolSpec {
        id: "zcode",
        name: "ZCode",
        blurb: "Z.ai ZCode CLI",
        dir: ".zcode",
        default_file: "v2/provider_config.json",
        alt_files: &[],
        env_override: Some("ZCODE_PERSONAL_PROVIDER_CONFIG_FILE"),
        verified: true,
        restart: "需要重開終端",
        steps: &[
            Step { file: "v2/provider_config.json", fmt: Fmt::Json, path: &["config", "providerConfigRules", "providerRules", "{{index}}", "providerId"], val: s("{{config_id}}"), when: When::Always },
            Step { file: "v2/provider_config.json", fmt: Fmt::Json, path: &["config", "providerConfigRules", "providerRules", "{{index}}", "providerName"], val: s("{{name}}"), when: When::Always },
            Step { file: "v2/provider_config.json", fmt: Fmt::Json, path: &["config", "providerConfigRules", "providerRules", "{{index}}", "enabled"], val: Val::Bool(true), when: When::Always },
            Step { file: "v2/provider_config.json", fmt: Fmt::Json, path: &["config", "providerConfigRules", "providerRules", "{{index}}", "config", "access", "type"], val: s("api-key"), when: When::IfMissing },
            Step { file: "v2/provider_config.json", fmt: Fmt::Json, path: &["config", "providerConfigRules", "providerRules", "{{index}}", "config", "access", "apiKey"], val: s("{{api_key}}"), when: When::Always },
            Step { file: "v2/provider_config.json", fmt: Fmt::Json, path: &["config", "providerConfigRules", "providerRules", "{{index}}", "config", "api", "type"], val: s("openai-chat-completions"), when: When::IfMissing },
            Step { file: "v2/provider_config.json", fmt: Fmt::Json, path: &["config", "providerConfigRules", "providerRules", "{{index}}", "config", "api", "baseUrl"], val: s("{{base_url}}"), when: When::Always },
            Step {
                file: "v2/provider_config.json",
                fmt: Fmt::Json,
                path: &["config", "providerConfigRules", "providerRules", "{{index}}", "config", "personalModelIds"],
                val: Val::Json(r#"["{{model}}"]"#),
                when: When::IfMissing,
            },
            Step {
                file: "v2/provider_config.json",
                fmt: Fmt::Json,
                path: &["config", "defaultModelSelection"],
                val: Val::Json(r#"{"providerId":"{{config_id}}","modelId":"{{model}}"}"#),
                when: When::HasModel,
            },
        ],
        kind_choices: EMPTY,
    },
    ToolSpec {
        id: "hermes",
        name: "Hermes",
        blurb: "Nous Research Hermes CLI",
        dir: ".hermes",
        default_file: "config.yaml",
        alt_files: &[],
        env_override: None,
        verified: true,
        restart: "需要重開終端",
        steps: &[
            Step { file: "config.yaml", fmt: Fmt::Yaml, path: &["providers", "{{config_id}}", "api"], val: s("{{base_url}}"), when: When::Always },
            Step { file: "config.yaml", fmt: Fmt::Yaml, path: &["providers", "{{config_id}}", "key"], val: s("{{api_key}}"), when: When::Always },
            Step { file: "config.yaml", fmt: Fmt::Yaml, path: &["providers", "{{config_id}}", "key_env"], val: s("KUMOSWITCH_{{config_id}}_KEY"), when: When::IfMissing },
            Step { file: "config.yaml", fmt: Fmt::Yaml, path: &["providers", "{{config_id}}", "transport"], val: s("chat_completions"), when: When::IfMissing },
            Step { file: "config.yaml", fmt: Fmt::Yaml, path: &["providers", "{{config_id}}", "default_model"], val: s("{{model}}"), when: When::HasModel },
            Step {
                file: "config.yaml",
                fmt: Fmt::Yaml,
                path: &["providers", "{{config_id}}", "models"],
                val: Val::Yaml(r#"{"{{model}}":{"context_length":128000}}"#),
                when: When::IfMissing,
            },
            Step { file: "config.yaml", fmt: Fmt::Yaml, path: &["model", "provider"], val: s("custom:{{config_id}}"), when: When::Always },
            Step { file: "config.yaml", fmt: Fmt::Yaml, path: &["model", "default"], val: s("{{model}}"), when: When::HasModel },
        ],
        kind_choices: EMPTY,
    },
    ToolSpec {
        id: "commandcode",
        name: "Command Code",
        blurb: "Command Code CLI",
        dir: ".commandcode",
        default_file: "providers.json",
        alt_files: &[],
        env_override: None,
        verified: true,
        restart: "需要重開終端",
        steps: &[
            Step { file: "providers.json", fmt: Fmt::Json, path: &["provider", "{{config_id}}", "name"], val: s("{{name}}"), when: When::Always },
            Step { file: "providers.json", fmt: Fmt::Json, path: &["provider", "{{config_id}}", "baseURL"], val: s("{{base_url}}"), when: When::Always },
            Step { file: "providers.json", fmt: Fmt::Json, path: &["provider", "{{config_id}}", "apiKey"], val: s("{{api_key}}"), when: When::Always },
            Step { file: "providers.json", fmt: Fmt::Json, path: &["provider", "{{config_id}}", "api"], val: s("openai-completions"), when: When::IfMissing },
            Step { file: "providers.json", fmt: Fmt::Json, path: &["provider", "{{config_id}}", "models", "{{model}}", "contextWindow"], val: Val::Json("128000"), when: When::IfMissing },
        ],
        kind_choices: EMPTY,
    },
    ToolSpec {
        id: "crush",
        name: "Crush",
        blurb: "Charmbracelet Crush",
        dir: ".config/crush",
        default_file: "crush.json",
        alt_files: &[],
        env_override: None,
        verified: true,
        restart: "需要重開終端",
        steps: &[
            Step { file: "crush.json", fmt: Fmt::Json, path: &["providers", "{{config_id}}", "type"], val: s("openai-compat"), when: When::IfMissing },
            Step { file: "crush.json", fmt: Fmt::Json, path: &["providers", "{{config_id}}", "base_url"], val: s("{{base_url}}"), when: When::Always },
            Step { file: "crush.json", fmt: Fmt::Json, path: &["providers", "{{config_id}}", "api_key"], val: s("{{api_key}}"), when: When::Always },
            Step {
                file: "crush.json",
                fmt: Fmt::Json,
                path: &["providers", "{{config_id}}", "models"],
                val: Val::Json(r#"[{"id":"{{model}}","name":"{{model}}"}]"#),
                when: When::IfMissing,
            },
        ],
        kind_choices: EMPTY,
    },
    ToolSpec {
        id: "qwen",
        name: "Qwen Code",
        blurb: "QwenLM qwen-code",
        dir: ".qwen",
        default_file: "settings.json",
        alt_files: &[],
        env_override: None,
        verified: true,
        restart: "需要重開終端",
        steps: &[
            Step {
                file: "settings.json",
                fmt: Fmt::Json,
                path: &["modelProviders", "{{config_id}}"],
                val: Val::Json(r#"[{"id":"{{model}}","baseUrl":"{{base_url}}","envKey":"OPENAI_API_KEY"}]"#),
                when: When::IfMissing,
            },
            Step { file: "settings.json", fmt: Fmt::Json, path: &["model", "name"], val: s("{{model}}"), when: When::HasModel },
            Step { file: ".env", fmt: Fmt::Env, path: &["OPENAI_BASE_URL"], val: s("{{base_url}}"), when: When::Always },
            Step { file: ".env", fmt: Fmt::Env, path: &["OPENAI_API_KEY"], val: s("{{api_key}}"), when: When::Always },
            Step { file: ".env", fmt: Fmt::Env, path: &["OPENAI_MODEL"], val: s("{{model}}"), when: When::HasModel },
        ],
        kind_choices: EMPTY,
    },
    ToolSpec {
        id: "kilo",
        name: "Kilo Code",
        blurb: "Kilo-Org kilocode CLI",
        dir: ".config/kilo",
        default_file: "kilo.jsonc",
        alt_files: &["kilo.json"],
        env_override: None,
        verified: true,
        restart: "需要重開終端",
        steps: &[
            Step { file: "kilo.jsonc", fmt: Fmt::Json, path: &["provider", "{{config_id}}", "name"], val: s("{{name}}"), when: When::Always },
            Step { file: "kilo.jsonc", fmt: Fmt::Json, path: &["provider", "{{config_id}}", "options", "baseURL"], val: s("{{base_url}}"), when: When::Always },
            Step { file: "kilo.jsonc", fmt: Fmt::Json, path: &["provider", "{{config_id}}", "options", "apiKey"], val: s("{{api_key}}"), when: When::Always },
            Step { file: "kilo.jsonc", fmt: Fmt::Json, path: &["provider", "{{config_id}}", "models", "{{model}}", "name"], val: s("{{model}}"), when: When::IfMissing },
            Step { file: "kilo.jsonc", fmt: Fmt::Json, path: &["provider", "{{config_id}}", "models", "{{model}}", "options", "reasoningEffort"], val: s("{{reasoning_level}}"), when: When::HasReasoningLevel },
            Step { file: "kilo.jsonc", fmt: Fmt::Json, path: &["model"], val: s("{{config_id}}/{{model}}"), when: When::HasModel },
        ],
        kind_choices: EMPTY,
    },
    ToolSpec {
        id: "dsh",
        name: "DSH",
        blurb: "DeepSeek Harness",
        dir: ".dsh",
        default_file: "settings.yaml",
        alt_files: &[],
        env_override: None,
        verified: true,
        restart: "需要重開 DSH 桌面端",
        steps: &[
            Step { file: "settings.yaml", fmt: Fmt::Yaml, path: &["llm-pi-ai", "providers", "{{config_id}}", "displayName"], val: s("{{name}}"), when: When::Always },
            Step { file: "settings.yaml", fmt: Fmt::Yaml, path: &["llm-pi-ai", "providers", "{{config_id}}", "apiKey"], val: s("{{api_key}}"), when: When::Always },
            Step { file: "settings.yaml", fmt: Fmt::Yaml, path: &["llm-pi-ai", "providers", "{{config_id}}", "api"], val: s("{{kind}}"), when: When::Always },
            Step { file: "settings.yaml", fmt: Fmt::Yaml, path: &["llm-pi-ai", "providers", "{{config_id}}", "baseURL"], val: s("{{base_url}}"), when: When::Always },
            Step {
                file: "settings.yaml",
                fmt: Fmt::Yaml,
                path: &["llm-pi-ai", "providers", "{{config_id}}", "models"],
                val: Val::Yaml(r#"[{"id":"{{model}}","name":"{{model}}"}]"#),
                when: When::IfMissing,
            },
            Step { file: "settings.yaml", fmt: Fmt::Yaml, path: &["agent-default-model", "provider"], val: s("{{config_id}}"), when: When::Always },
            Step { file: "settings.yaml", fmt: Fmt::Yaml, path: &["agent-default-model", "model"], val: s("{{model}}"), when: When::HasModel },
        ],
        kind_choices: DSH_API,
    },
    ToolSpec {
        id: "pi",
        name: "Pi",
        blurb: "Pi coding agent",
        dir: ".pi/agent",
        default_file: "models.json",
        alt_files: &[],
        env_override: Some("PI_CODING_AGENT_DIR"),
        verified: true,
        restart: "重新啟動 Pi，或在目前 session 執行 /reload",
        steps: &[
            Step { file: "models.json", fmt: Fmt::Json, path: &["providers", "{{config_id}}", "name"], val: s("{{name}}"), when: When::Always },
            Step { file: "models.json", fmt: Fmt::Json, path: &["providers", "{{config_id}}", "baseUrl"], val: s("{{base_url}}"), when: When::Always },
            Step { file: "models.json", fmt: Fmt::Json, path: &["providers", "{{config_id}}", "apiKey"], val: s("{{api_key}}"), when: When::Always },
            Step { file: "models.json", fmt: Fmt::Json, path: &["providers", "{{config_id}}", "api"], val: s("{{kind}}"), when: When::Always },
            Step { file: "models.json", fmt: Fmt::Json, path: &["providers", "{{config_id}}", "authHeader"], val: Val::Bool(true), when: When::IfMissing },
            Step {
                file: "models.json",
                fmt: Fmt::Json,
                path: &["providers", "{{config_id}}", "models"],
                val: Val::Json(r#"[{"id":"{{model}}","name":"{{model}}","reasoning":true,"input":["text","image"],"contextWindow":128000,"maxTokens":16384}]"#),
                when: When::IfMissing,
            },
            Step { file: "settings.json", fmt: Fmt::Json, path: &["defaultProvider"], val: s("{{config_id}}"), when: When::Always },
            Step { file: "settings.json", fmt: Fmt::Json, path: &["defaultModel"], val: s("{{model}}"), when: When::HasModel },
            Step { file: "settings.json", fmt: Fmt::Json, path: &["modelThinkingLevels", "{{config_id}}/{{model}}"], val: s("{{reasoning_level}}"), when: When::HasReasoningLevel },
        ],
        kind_choices: PI_API,
    },
    ToolSpec {
        id: "omp",
        name: "Oh My Pi",
        blurb: "Oh My Pi (omp) coding agent",
        dir: ".omp/agent",
        default_file: "models.yml",
        alt_files: &["models.yaml", "config.yaml"],
        env_override: None,
        verified: true,
        restart: "重新啟動 omp／Oh My Pi session",
        steps: &[
            Step { file: "models.yml", fmt: Fmt::Yaml, path: &["providers", "{{config_id}}", "name"], val: s("{{name}}"), when: When::Always },
            Step { file: "models.yml", fmt: Fmt::Yaml, path: &["providers", "{{config_id}}", "baseUrl"], val: s("{{base_url}}"), when: When::Always },
            Step { file: "models.yml", fmt: Fmt::Yaml, path: &["providers", "{{config_id}}", "apiKey"], val: s("{{api_key}}"), when: When::Always },
            Step { file: "models.yml", fmt: Fmt::Yaml, path: &["providers", "{{config_id}}", "api"], val: s("{{kind}}"), when: When::Always },
            Step { file: "models.yml", fmt: Fmt::Yaml, path: &["providers", "{{config_id}}", "authHeader"], val: Val::Bool(true), when: When::IfMissing },
            Step { file: "models.yml", fmt: Fmt::Yaml, path: &["providers", "{{config_id}}", "auth"], val: s("apiKey"), when: When::IfMissing },
            Step {
                file: "models.yml",
                fmt: Fmt::Yaml,
                path: &["providers", "{{config_id}}", "models"],
                val: Val::Yaml(r#"[{"id":"{{model}}","name":"{{model}}","reasoning":true,"input":["text","image"],"contextWindow":128000,"maxTokens":16384}]"#),
                when: When::IfMissing,
            },
            Step { file: "config.yml", fmt: Fmt::Yaml, path: &["modelRoles", "default"], val: s("{{config_id}}/{{model_with_reasoning}}"), when: When::HasModel },
        ],
        kind_choices: PI_API,
    },
];

pub fn find(id: &str) -> Option<&'static ToolSpec> {
    TOOLS.iter().find(|t| t.id == id)
}

pub fn home() -> PathBuf {
    if let Ok(p) = std::env::var("USERPROFILE") {
        if !p.is_empty() {
            return PathBuf::from(p);
        }
    }
    if let Ok(p) = std::env::var("HOME") {
        if !p.is_empty() {
            return PathBuf::from(p);
        }
    }
    PathBuf::from(".")
}

pub fn tool_dir(spec: &ToolSpec) -> PathBuf {
    if let Some(var) = spec.env_override {
        if !var.contains("FILE") && !var.contains("CONFIG") {
            if let Ok(p) = std::env::var(var) {
                if !p.is_empty() {
                    return PathBuf::from(p);
                }
            }
        }
    }
    home().join(spec.dir)
}

/// Resolve a file mentioned by a step, honouring the tool's alternate filenames.
pub fn resolve_file(spec: &ToolSpec, file: &str) -> PathBuf {
    resolve_file_in(spec, file, &tool_dir(spec))
}

fn base_stem(name: &str) -> &str {
    name.rsplit_once('.').map(|(stem, _)| stem).unwrap_or(name)
}

pub fn resolve_file_in(spec: &ToolSpec, file: &str, base: &Path) -> PathBuf {
    let base = base.to_path_buf();
    let primary = base.join(file);
    if primary.exists() {
        return primary;
    }
    for alt in spec.alt_files {
        if (file == spec.default_file || base_stem(file) == base_stem(alt)) && base.join(alt).exists() {
            return base.join(alt);
        }
    }
    primary
}

pub fn display_path(path: &Path) -> String {
    let h = home();
    if let Ok(rest) = path.strip_prefix(&h) {
        return format!("~/{}", rest.to_string_lossy().replace('\\', "/"));
    }
    path.to_string_lossy().replace('\\', "/")
}

fn subst(template: &str, provider: &Provider, index: usize) -> String {
    let reasoning_level = provider.active_reasoning_level();
    let model_with_reasoning = if reasoning_level.is_empty() {
        provider.model.clone()
    } else {
        format!("{}:{reasoning_level}", provider.model)
    };
    let max_output = provider
        .active_model_profile()
        .and_then(|model| model.max_output)
        .map(|tokens| tokens.to_string())
        .unwrap_or_default();
    template
        .replace("{{index}}", &index.to_string())
        .replace("{{config_id}}", &provider.config_id)
        .replace("{{name}}", &provider.name)
        .replace("{{base_url}}", provider.base_url.trim_end_matches('/'))
        .replace("{{api_key}}", &provider.api_key)
        .replace("{{model_with_reasoning}}", &model_with_reasoning)
        .replace("{{max_output}}", &max_output)
        .replace("{{model}}", &provider.model)
        .replace("{{reasoning_level}}", reasoning_level)
        .replace("{{kind}}", &provider.kind)
        .replace("{{codex_catalog_url}}", &provider.codex_catalog_url)
}

fn path_segments(path: &[&'static str], provider: &Provider, index: usize) -> Vec<String> {
    path.iter().map(|p| subst(p, provider, index)).collect()
}

fn read_raw(text: &str, fmt: Fmt, path: &[String]) -> Option<String> {
    match fmt {
        Fmt::Json => jsonc::get(text, path).map(|v| match v {
            Value::String(s) => s,
            other => other.to_string(),
        }),
        Fmt::Toml => {
            let doc = text.parse::<toml_edit::DocumentMut>().ok()?;
            let mut item: &toml_edit::Item = doc.as_item();
            for seg in path {
                item = item.get(seg)?;
            }
            Some(item.as_str().map(|s| s.to_string()).unwrap_or_else(|| item.to_string().trim().to_string()))
        }
        Fmt::Yaml => yamlpatch::get_scalar(text, path),
        Fmt::Env => {
            let key = path.first()?;
            text.lines().find_map(|line| {
                let line = line.trim();
                let (k, v) = line.split_once('=')?;
                if k.trim() == key {
                    Some(v.trim().trim_matches('"').to_string())
                } else {
                    None
                }
            })
        }
    }
}

fn key_exists(text: &str, fmt: Fmt, path: &[String]) -> bool {
    match fmt {
        Fmt::Yaml => yamlpatch::exists(text, path),
        _ => read_raw(text, fmt, path).is_some(),
    }
}

fn set_env(text: &str, key: &str, value: &str) -> String {
    let mut out: Vec<String> = Vec::new();
    let mut replaced = false;
    for line in text.lines() {
        let trimmed = line.trim();
        if let Some((k, _)) = trimmed.split_once('=') {
            if k.trim() == key && !trimmed.starts_with('#') {
                out.push(format!("{key}={value}"));
                replaced = true;
                continue;
            }
        }
        out.push(line.to_string());
    }
    if !replaced {
        out.push(format!("{key}={value}"));
    }
    let mut joined = out.join("\n");
    joined.push('\n');
    joined
}

fn set_toml(text: &str, path: &[String], val: Val, provider: &Provider, index: usize) -> Result<String, String> {
    let mut doc = if text.trim().is_empty() {
        toml_edit::DocumentMut::new()
    } else {
        text.parse::<toml_edit::DocumentMut>()
            .map_err(|e| format!("TOML 解析失敗：{e}"))?
    };
    let mut tbl: &mut toml_edit::Table = doc.as_table_mut();
    for seg in &path[..path.len() - 1] {
        let entry = tbl.entry(seg).or_insert(toml_edit::Item::Table(toml_edit::Table::new()));
        if !entry.is_table() {
            if entry.is_inline_table() {
                let inline = entry.as_inline_table().unwrap().clone().into_table();
                *entry = toml_edit::Item::Table(inline);
            } else {
                *entry = toml_edit::Item::Table(toml_edit::Table::new());
            }
        }
        if let Some(t) = entry.as_table_mut() {
            t.set_implicit(true);
            tbl = t;
        } else {
            return Err(format!("`{seg}` 不是表格"));
        }
    }
    let last = path.last().cloned().unwrap_or_default();
    let new_value: toml_edit::Value = match val {
        Val::Bool(b) => b.into(),
        Val::Int(i) => i.into(),
        Val::Str(t) => subst(t, provider, index).into(),
        Val::Json(_) | Val::Yaml(_) => return Err("TOML 步驟不支援 JSON/YAML 模板值".into()),
    };
    // Replacing the whole item would drop its decor, i.e. the comment lines that
    // sit above the key. Swap the value and carry the decor over instead.
    if let Some(existing) = tbl.get_mut(&last).and_then(|item| item.as_value_mut()) {
        let decor = existing.decor().clone();
        *existing = new_value;
        *existing.decor_mut() = decor;
    } else {
        tbl.insert(&last, toml_edit::Item::Value(new_value));
    }
    Ok(doc.to_string())
}

fn set_json(text: &str, path: &[String], val: Val, provider: &Provider, index: usize) -> Result<String, String> {
    let value = match val {
        Val::Str(t) => Value::String(subst(t, provider, index)),
        Val::Bool(b) => Value::Bool(b),
        Val::Int(i) => Value::Number(i.into()),
        Val::Json(t) => serde_json::from_str(&subst(t, provider, index))
            .map_err(|e| format!("JSON 模板無效：{e}"))?,
        Val::Yaml(_) => return Err("JSON 檔案不支援 YAML 模板值".into()),
    };
    jsonc::set(text, path, &value)
}

fn set_yaml(text: &str, path: &[String], val: Val, provider: &Provider, index: usize) -> Result<String, String> {
    match val {
        Val::Str(t) => yamlpatch::set_scalar(text, path, &subst(t, provider, index)),
        Val::Yaml(t) | Val::Json(t) => {
            let value: Value = serde_json::from_str(&subst(t, provider, index))
                .map_err(|e| format!("模板無效：{e}"))?;
            yamlpatch::set_block(text, path, &value)
        }
        Val::Bool(b) => yamlpatch::set_scalar(text, path, &b.to_string()),
        Val::Int(i) => yamlpatch::set_scalar(text, path, &i.to_string()),
    }
}

pub fn read_value(spec: &ToolSpec, file: &str, fmt: Fmt, path: &[String]) -> Option<String> {
    let full = resolve_file(spec, file);
    let text = std::fs::read_to_string(&full).ok()?;
    read_raw(&text, fmt, path)
}

fn p(parts: &[&str]) -> Vec<String> {
    parts.iter().map(|s| s.to_string()).collect()
}

#[derive(Default, Clone, Debug, serde::Serialize)]
pub struct CurrentState {
    pub base_url: String,
    pub model: String,
    pub api_key_tail: String,
    /// Which key the reading came from, for display in the UI.
    pub source: String,
}

fn mask_tail(raw: &str) -> String {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return String::new();
    }
    let tail: String = trimmed.chars().rev().take(4).collect::<Vec<_>>().into_iter().rev().collect();
    format!("••••{tail}")
}

fn strip_thinking_suffix(model: &str) -> &str {
    for suffix in [":off", ":minimal", ":low", ":medium", ":high", ":xhigh", ":max", ":auto", ":inherit"] {
        if let Some(stripped) = model.strip_suffix(suffix) {
            return stripped;
        }
    }
    model
}

/// Read what the tool is *actually* configured to use right now.
pub fn read_current(spec: &ToolSpec) -> CurrentState {
    let mut st = CurrentState::default();
    let rd = |file: &str, fmt: Fmt, path: &[&str]| read_value(spec, file, fmt, &p(path));

    match spec.id {
        "codex" => {
            if let Some(id) = rd("config.toml", Fmt::Toml, &["model_provider"]) {
                st.base_url = rd("config.toml", Fmt::Toml, &["model_providers", &id, "base_url"]).unwrap_or_default();
                st.api_key_tail = mask_tail(&rd("config.toml", Fmt::Toml, &["model_providers", &id, "experimental_bearer_token"]).unwrap_or_default());
                st.source = format!("model_providers.{id}.base_url");
            }
            st.model = rd("config.toml", Fmt::Toml, &["model"]).unwrap_or_default();
        }
        "grok" => {
            if let Some(id) = rd("config.toml", Fmt::Toml, &["models", "default"]) {
                st.base_url = rd("config.toml", Fmt::Toml, &["model", &id, "base_url"]).unwrap_or_default();
                st.api_key_tail = mask_tail(&rd("config.toml", Fmt::Toml, &["model", &id, "api_key"]).unwrap_or_default());
                st.model = rd("config.toml", Fmt::Toml, &["model", &id, "model"]).unwrap_or_default();
                st.source = format!("model.{id}.base_url");
            }
        }
        "opencode" => {
            if let Some(full) = rd("opencode.json", Fmt::Json, &["model"]) {
                if let Some((id, model)) = full.split_once('/') {
                    st.base_url = rd("opencode.json", Fmt::Json, &["provider", id, "options", "baseURL"]).unwrap_or_default();
                    st.api_key_tail = mask_tail(&rd("opencode.json", Fmt::Json, &["provider", id, "options", "apiKey"]).unwrap_or_default());
                    st.model = model.to_string();
                    st.source = format!("provider.{id}.options.baseURL");
                }
            }
        }
        "pi" => {
            st.model = rd("settings.json", Fmt::Json, &["defaultModel"]).unwrap_or_default();
            if let Some(provider) = rd("settings.json", Fmt::Json, &["defaultProvider"]) {
                if !provider.is_empty() {
                    st.base_url = rd("models.json", Fmt::Json, &["providers", &provider, "baseUrl"]).unwrap_or_default();
                    st.api_key_tail = mask_tail(
                        &rd("models.json", Fmt::Json, &["providers", &provider, "apiKey"]).unwrap_or_default(),
                    );
                    st.source = format!("providers.{provider}.baseUrl");
                }
            }
        }
        "omp" => {
            let selector = rd("config.yml", Fmt::Yaml, &["modelRoles", "default"]).unwrap_or_default();
            let first = selector.split(',').next().unwrap_or("").trim();
            if let Some((provider, model)) = first.split_once('/') {
                let model = strip_thinking_suffix(model);
                st.model = model.to_string();
                st.base_url = rd("models.yml", Fmt::Yaml, &["providers", provider, "baseUrl"]).unwrap_or_default();
                st.api_key_tail = mask_tail(
                    &rd("models.yml", Fmt::Yaml, &["providers", provider, "apiKey"]).unwrap_or_default(),
                );
                st.source = format!("providers.{provider}.baseUrl");
            }
        }
        "dsh" => {
            if let Some(id) = rd("settings.yaml", Fmt::Yaml, &["agent-default-model", "provider"]) {
                st.base_url = rd("settings.yaml", Fmt::Yaml, &["llm-pi-ai", "providers", &id, "baseURL"]).unwrap_or_default();
                st.api_key_tail = mask_tail(&rd("settings.yaml", Fmt::Yaml, &["llm-pi-ai", "providers", &id, "apiKey"]).unwrap_or_default());
                st.source = format!("llm-pi-ai.providers.{id}.baseURL");
            }
            st.model = rd("settings.yaml", Fmt::Yaml, &["agent-default-model", "model"]).unwrap_or_default();
        }
        "claude" => {
            st.base_url = rd("settings.json", Fmt::Json, &["env", "ANTHROPIC_BASE_URL"]).unwrap_or_default();
            st.api_key_tail = mask_tail(&rd("settings.json", Fmt::Json, &["env", "ANTHROPIC_AUTH_TOKEN"]).unwrap_or_default());
            st.model = rd("settings.json", Fmt::Json, &["env", "ANTHROPIC_MODEL"]).unwrap_or_default();
            st.source = "env.ANTHROPIC_BASE_URL".into();
        }
        "gemini" => {
            st.base_url = rd(".env", Fmt::Env, &["GOOGLE_GEMINI_BASE_URL"]).unwrap_or_default();
            st.api_key_tail = mask_tail(&rd(".env", Fmt::Env, &["GEMINI_API_KEY"]).unwrap_or_default());
            st.model = rd("settings.json", Fmt::Json, &["model", "name"]).unwrap_or_default();
            st.source = ".env GOOGLE_GEMINI_BASE_URL".into();
        }
        "hermes" => {
            if let Some(pointer) = rd("config.yaml", Fmt::Yaml, &["model", "provider"]) {
                let id = pointer.strip_prefix("custom:").unwrap_or(&pointer);
                st.base_url = rd("config.yaml", Fmt::Yaml, &["providers", id, "api"]).unwrap_or_default();
                st.api_key_tail = mask_tail(&rd("config.yaml", Fmt::Yaml, &["providers", id, "key"]).unwrap_or_default());
                st.source = format!("providers.{id}.api");
            }
            st.model = rd("config.yaml", Fmt::Yaml, &["model", "default"]).unwrap_or_default();
        }
        _ => {
            st.source = "由工具介面選擇".into();
        }
    }
    if st.base_url.is_empty() && st.source != "由工具介面選擇" {
        st.source = "尚未設定".into();
    }
    st
}

#[derive(Clone, Debug, serde::Serialize)]
pub struct FileChange {
    pub file: String,
    pub fmt: &'static str,
    pub existed: bool,
    pub before: String,
    pub after: String,
    #[serde(skip)]
    pub path: PathBuf,
}

pub fn plan(spec: &ToolSpec, provider: &Provider) -> Result<Vec<FileChange>, String> {
    plan_in(spec, provider, &tool_dir(spec))
}

/// Same as [`plan`] but against an explicit directory, which keeps end-to-end
/// tests away from the user's real configuration.
/// ZCode keeps providers in an array; find the slot for this provider, or append.
fn zcode_index(spec: &ToolSpec, provider: &Provider, dir: &Path) -> usize {
    let path = resolve_file_in(spec, spec.default_file, dir);
    let Ok(text) = std::fs::read_to_string(&path) else {
        return 0;
    };
    let segs = p(&["config", "providerConfigRules", "providerRules"]);
    let Some(Value::Array(items)) = jsonc::get(&text, &segs) else {
        return 0;
    };
    items
        .iter()
        .position(|item| item.get("providerId").and_then(|v| v.as_str()) == Some(provider.config_id.as_str()))
        .unwrap_or(items.len())
}

pub fn plan_in(spec: &ToolSpec, provider: &Provider, dir: &Path) -> Result<Vec<FileChange>, String> {
    let index = if spec.id == "zcode" { zcode_index(spec, provider, dir) } else { 0 };
    let mut files: Vec<FileChange> = Vec::new();
    for step in spec.steps {
        if step.when == When::HasModel && provider.model.trim().is_empty() {
            continue;
        }
        if step.when == When::HasReasoningLevel && provider.active_reasoning_level().is_empty() {
            continue;
        }
        if step.when == When::HasMaxOutput
            && provider.active_model_profile().and_then(|model| model.max_output).is_none()
        {
            continue;
        }
        let path = resolve_file_in(spec, step.file, dir);
        let display = display_path(&path);
        let idx = match files.iter().position(|f| f.file == display) {
            Some(i) => i,
            None => {
                let before = std::fs::read_to_string(&path).unwrap_or_default();
                files.push(FileChange {
                    file: display,
                    fmt: step.fmt.label(),
                    existed: path.exists(),
                    before,
                    after: String::new(),
                    path,
                });
                files.len() - 1
            }
        };
        let current = if files[idx].after.is_empty() {
            files[idx].before.clone()
        } else {
            files[idx].after.clone()
        };
        let segs = path_segments(step.path, provider, index);
        let refresh_managed_pi_proxy_models = spec.id == "pi"
            && provider.config_id == "kumoswitch-proxy"
            && !provider.model.trim().is_empty()
            && step.file == "models.json"
            && step.path.len() == 3
            && step.path[0] == "providers"
            && step.path[2] == "models";
        if step.when == When::IfMissing
            && !refresh_managed_pi_proxy_models
            && key_exists(&current, step.fmt, &segs)
        {
            continue;
        }
        let step_val = step.val;
        let updated = match step.fmt {
            Fmt::Toml => set_toml(&current, &segs, step_val, provider, index)?,
            Fmt::Json => set_json(&current, &segs, step.val, provider, index)?,
            Fmt::Yaml => set_yaml(&current, &segs, step.val, provider, index)?,
            Fmt::Env => match step.val {
                Val::Str(t) => set_env(&current, &segs[0], &subst(t, provider, index)),
                _ => return Err("ENV 只支援字串值".into()),
            },
        };
        files[idx].after = updated;
    }
    if spec.id == "codex" && provider.config_id == "kumoswitch-proxy" {
        let idx = match files.iter().position(|file| file.file == display_path(&resolve_file_in(spec, "config.toml", dir))) {
            Some(i) => i,
            None => {
                let path = resolve_file_in(spec, "config.toml", dir);
                let display = display_path(&path);
                let before = std::fs::read_to_string(&path).unwrap_or_default();
                files.push(FileChange {
                    file: display,
                    fmt: Fmt::Toml.label(),
                    existed: path.exists(),
                    before: before.clone(),
                    after: before,
                    path,
                });
                files.len() - 1
            }
        };
        let mut text = files[idx].after.clone();
        let provider_path = p(&["model_providers", &provider.config_id]);
        if provider.codex_gateway {
            text = remove_toml_key(&text, &p(&["model_catalog_json"]));
            text = remove_toml_key(&text, &[
                "model_providers".into(), provider.config_id.clone(), "env_key".into(),
            ]);
            text = remove_toml_key(&text, &[
                "model_providers".into(), provider.config_id.clone(), "auth".into(),
            ]);
            if !provider.codex_catalog_url.trim().is_empty() {
                let mut catalog_path = provider_path;
                catalog_path.push("model_catalog_url".into());
                text = set_toml(&text, &catalog_path, s("{{codex_catalog_url}}"), provider, 0)?;
            }
            let mut websocket_path = p(&["model_providers", &provider.config_id]);
            websocket_path.push("supports_websockets".into());
            text = set_toml(&text, &websocket_path, Val::Bool(false), provider, 0)?;
            let mut idle_path = p(&["model_providers", &provider.config_id]);
            idle_path.push("stream_idle_timeout_ms".into());
            text = set_toml(&text, &idle_path, Val::Int(600_000), provider, 0)?;
            let mut retries_path = p(&["model_providers", &provider.config_id]);
            retries_path.push("stream_max_retries".into());
            text = set_toml(&text, &retries_path, Val::Int(2), provider, 0)?;
        } else {
            let mut catalog_path = provider_path;
            catalog_path.push("model_catalog_url".into());
            text = remove_toml_key(&text, &catalog_path);
        }
        files[idx].after = text;
    }
    Ok(files)
}

fn remove_toml_key(text: &str, path: &[String]) -> String {
    if path.is_empty() {
        return text.to_string();
    }
    let Ok(mut doc) = text.parse::<toml_edit::DocumentMut>() else {
        return text.to_string();
    };
    let mut table = doc.as_table_mut();
    for segment in &path[..path.len() - 1] {
        let Some(item) = table.get_mut(segment) else { return text.to_string() };
        let Some(next) = item.as_table_mut() else { return text.to_string() };
        table = next;
    }
    table.remove(path.last().unwrap());
    doc.to_string()
}

// ---------------------------------------------------------------------------
// Importing providers that already exist in the tool's own config file.
// ---------------------------------------------------------------------------

fn toml_keys(text: &str, path: &[String]) -> Vec<String> {
    let Ok(doc) = text.parse::<toml_edit::DocumentMut>() else {
        return Vec::new();
    };
    let mut item: &toml_edit::Item = doc.as_item();
    for seg in path {
        match item.get(seg) {
            Some(i) => item = i,
            None => return Vec::new(),
        }
    }
    if let Some(t) = item.as_table() {
        return t.iter().map(|(k, _)| k.to_string()).collect();
    }
    item.as_inline_table()
        .map(|t| t.iter().map(|(k, _)| k.to_string()).collect())
        .unwrap_or_default()
}

fn map_keys(spec: &ToolSpec, file: &str, fmt: Fmt, path: &[&str]) -> Vec<String> {
    let full = resolve_file(spec, file);
    let Ok(text) = std::fs::read_to_string(&full) else {
        return Vec::new();
    };
    let segs = p(path);
    match fmt {
        Fmt::Toml => toml_keys(&text, &segs),
        Fmt::Json => jsonc::get(&text, &segs)
            .and_then(|v| v.as_object().map(|m| m.keys().cloned().collect()))
            .unwrap_or_default(),
        Fmt::Yaml => yamlpatch::list_keys(&text, &segs),
        Fmt::Env => Vec::new(),
    }
}

pub(crate) fn model_profile_from_value(id: String, value: &Value) -> ModelProfile {
    let number = |paths: &[&str]| -> Option<u64> {
        paths.iter().find_map(|pointer| {
            value
                .pointer(pointer)
                .and_then(|item| item.as_u64().or_else(|| item.as_str().and_then(|text| text.parse().ok())))
        })
    };
    let boolean = |paths: &[&str]| -> Option<bool> {
        paths.iter().find_map(|pointer| value.pointer(pointer).and_then(Value::as_bool))
    };
    ModelProfile {
        name: value
            .get("display_name")
            .or_else(|| value.get("displayName"))
            .or_else(|| value.get("label"))
            .or_else(|| value.get("name"))
            .and_then(Value::as_str)
            .filter(|name| !name.trim().is_empty())
            .unwrap_or(&id)
            .to_string(),
        id,
        context_window: number(&[
            "/context_window",
            "/contextWindow",
            "/context_length",
            "/max_context_length",
            "/input_token_limit",
            "/inputTokenLimit",
            "/limit/context",
            "/top_provider/context_length",
            "/top_provider/context_window",
            "/model_spec/context_window",
        ]),
        max_output: number(&[
            "/max_output",
            "/maxOutput",
            "/max_output_tokens",
            "/max_tokens",
            "/maxTokens",
            "/output_token_limit",
            "/outputTokenLimit",
            "/limit/output",
            "/top_provider/max_completion_tokens",
            "/max_completion_tokens",
            "/output_tokens",
            "/model_spec/max_output",
        ]),
        reasoning: boolean(&["/reasoning", "/capabilities/reasoning", "/supports_reasoning"]),
        reasoning_levels: reasoning_levels_from_metadata(value),
        reasoning_level: default_reasoning_level_from_metadata(value).unwrap_or_default(),
        vision: boolean(&["/vision", "/capabilities/vision", "/attachment"])
            .or_else(|| has_image_modality(value).then_some(true)),
        tools: boolean(&["/tools", "/tool_call", "/capabilities/tools"]),
        metadata: value.clone(),
        checks: Vec::new(),
        favorite: false,
        last_used_at: 0,
        last_seen_at: 0,
        archived: false,
    }
}

fn json_model_profiles(spec: &ToolSpec, file: &str, path: &[&str]) -> Vec<ModelProfile> {
    let full = resolve_file(spec, file);
    let Ok(text) = std::fs::read_to_string(full) else {
        return Vec::new();
    };
    let Some(value) = jsonc::get(&text, &p(path)) else {
        return Vec::new();
    };
    match value {
        Value::Object(map) => map
            .into_iter()
            .map(|(id, value)| model_profile_from_value(id, &value))
            .collect(),
        Value::Array(items) => items
            .into_iter()
            .filter_map(|value| {
                let id = value
                    .get("id")
                    .or_else(|| value.get("model"))
                    .and_then(Value::as_str)?
                    .to_string();
                Some(model_profile_from_value(id, &value))
            })
            .collect(),
        _ => Vec::new(),
    }
}

fn yaml_model_profiles(spec: &ToolSpec, file: &str, path: &[&str]) -> Vec<ModelProfile> {
    map_keys(spec, file, Fmt::Yaml, path)
        .into_iter()
        .map(ModelProfile::new)
        .collect()
}

fn with_models(mut provider: Provider, models: Vec<ModelProfile>) -> Provider {
    if !models.is_empty() {
        provider.models = models;
        normalize_provider_models(&mut provider);
    }
    provider
}

fn imported(config_id: &str, name: String, base_url: String, api_key: String, model: String, kind: String) -> Provider {
    let models = if model.trim().is_empty() {
        Vec::new()
    } else {
        vec![ModelProfile::new(model.clone())]
    };
    let mut provider = Provider {
        id: String::new(),
        config_id: config_id.to_string(),
        name: if name.is_empty() { config_id.to_string() } else { name },
        base_url,
        api_key,
        api_key_enc: String::new(),
        model,
        models,
        kind,
        codex_gateway: false,
        codex_catalog_url: String::new(),
        note: "從設定檔導入".into(),
        profile_id: String::new(),
        api_keys: Vec::new(),
        last_used: 0,
            model_synced_at: 0,
            previous_model: String::new(),
            model_sync_interval_secs: default_model_sync_interval_secs(),
            model_sync_jitter_secs: default_model_sync_jitter_secs(),
            model_sync_next_at: 0,
            model_sync_retry_at: 0,
            model_sync_failures: 0,
            model_sync_last_error: String::new(),
    };
    normalize_provider_models(&mut provider);
    provider
}

/// Read every provider already present in the tool's config file.
pub fn discover(spec: &ToolSpec) -> Vec<Provider> {
    let rd = |file: &str, fmt: Fmt, path: &[&str]| read_value(spec, file, fmt, &p(path)).unwrap_or_default();
    let mut out = Vec::new();

    match spec.id {
        "codex" => {
            let active = rd("config.toml", Fmt::Toml, &["model_provider"]);
            let global_model = rd("config.toml", Fmt::Toml, &["model"]);
            for id in map_keys(spec, "config.toml", Fmt::Toml, &["model_providers"]) {
                let base = rd("config.toml", Fmt::Toml, &["model_providers", &id, "base_url"]);
                if base.is_empty() {
                    continue;
                }
                out.push(imported(
                    &id,
                    rd("config.toml", Fmt::Toml, &["model_providers", &id, "name"]),
                    base,
                    rd("config.toml", Fmt::Toml, &["model_providers", &id, "experimental_bearer_token"]),
                    if active == id { global_model.clone() } else { String::new() },
                    rd("config.toml", Fmt::Toml, &["model_providers", &id, "wire_api"]),
                ));
            }
        }
        "grok" => {
            let active = rd("config.toml", Fmt::Toml, &["models", "default"]);
            for id in map_keys(spec, "config.toml", Fmt::Toml, &["model"]) {
                let base = rd("config.toml", Fmt::Toml, &["model", &id, "base_url"]);
                if base.is_empty() {
                    continue;
                }
                out.push(imported(
                    &id,
                    id.clone(),
                    base,
                    rd("config.toml", Fmt::Toml, &["model", &id, "api_key"]),
                    if active == id { rd("config.toml", Fmt::Toml, &["model", &id, "model"]) } else { String::new() },
                    String::new(),
                ));
            }
        }
        "opencode" => {
            let active = rd("opencode.json", Fmt::Json, &["model"]);
            for id in map_keys(spec, "opencode.json", Fmt::Json, &["provider"]) {
                let base = rd("opencode.json", Fmt::Json, &["provider", &id, "options", "baseURL"]);
                if base.is_empty() {
                    continue;
                }
                let model = active
                    .split_once('/')
                    .filter(|(pid, _)| *pid == id)
                    .map(|(_, m)| m.to_string())
                    .unwrap_or_default();
                let provider = with_models(
                    imported(
                        &id,
                        rd("opencode.json", Fmt::Json, &["provider", &id, "name"]),
                        base,
                        rd("opencode.json", Fmt::Json, &["provider", &id, "options", "apiKey"]),
                        model,
                        String::new(),
                    ),
                    json_model_profiles(spec, "opencode.json", &["provider", &id, "models"]),
                );
                out.push(provider);
            }
        }
        "qoder" => {
            for id in map_keys(spec, "settings.json", Fmt::Json, &["providers"]) {
                let base = rd("settings.json", Fmt::Json, &["providers", &id, "baseUrl"]);
                if base.is_empty() {
                    continue;
                }
                let provider = with_models(
                    imported(
                        &id,
                        rd("settings.json", Fmt::Json, &["providers", &id, "displayName"]),
                        base,
                        rd("settings.json", Fmt::Json, &["providers", &id, "apiKey"]),
                        rd("settings.json", Fmt::Json, &["providers", &id, "model"]),
                        rd("settings.json", Fmt::Json, &["providers", &id, "protocol"]),
                    ),
                    json_model_profiles(spec, "settings.json", &["providers", &id, "models"]),
                );
                out.push(provider);
            }
        }
        "zcode" => {
            let full = resolve_file(spec, spec.default_file);
            if let Ok(text) = std::fs::read_to_string(&full) {
                if let Some(Value::Array(items)) = jsonc::get(&text, &p(&["config", "providerConfigRules", "providerRules"])) {
                    for item in items {
                        let id = item.get("providerId").and_then(|v| v.as_str()).unwrap_or("");
                        let base = item.pointer("/config/api/baseUrl").and_then(|v| v.as_str()).unwrap_or("");
                        if id.is_empty() || base.is_empty() {
                            continue;
                        }
                        out.push(imported(
                            id,
                            item.get("providerName").and_then(|v| v.as_str()).unwrap_or("").to_string(),
                            base.to_string(),
                            item.pointer("/config/access/apiKey").and_then(|v| v.as_str()).unwrap_or("").to_string(),
                            String::new(),
                            String::new(),
                        ));
                    }
                }
            }
        }
        "pi" => {
            let active_provider = rd("settings.json", Fmt::Json, &["defaultProvider"]);
            let active_model = rd("settings.json", Fmt::Json, &["defaultModel"]);
            for id in map_keys(spec, "models.json", Fmt::Json, &["providers"]) {
                let base = rd("models.json", Fmt::Json, &["providers", &id, "baseUrl"]);
                if base.is_empty() {
                    continue;
                }
                let mut provider = imported(
                    &id,
                    rd("models.json", Fmt::Json, &["providers", &id, "name"]),
                    base,
                    rd("models.json", Fmt::Json, &["providers", &id, "apiKey"]),
                    if active_provider == id { active_model.clone() } else { String::new() },
                    rd("models.json", Fmt::Json, &["providers", &id, "api"]),
                );
                provider = with_models(
                    provider,
                    json_model_profiles(spec, "models.json", &["providers", &id, "models"]),
                );
                out.push(provider);
            }
        }
        "omp" => {
            let selector = rd("config.yml", Fmt::Yaml, &["modelRoles", "default"]);
            let selector = selector.split(',').next().unwrap_or("").trim().to_string();
            let active = selector
                .split_once('/')
                .map(|(provider, model)| (provider.to_string(), strip_thinking_suffix(model).to_string()));
            for id in map_keys(spec, "models.yml", Fmt::Yaml, &["providers"]) {
                let base = rd("models.yml", Fmt::Yaml, &["providers", &id, "baseUrl"]);
                if base.is_empty() {
                    continue;
                }
                let model = active
                    .as_ref()
                    .filter(|(provider, _)| provider == &id)
                    .map(|(_, model)| model.clone())
                    .unwrap_or_default();
                out.push(imported(
                    &id,
                    rd("models.yml", Fmt::Yaml, &["providers", &id, "name"]),
                    base,
                    rd("models.yml", Fmt::Yaml, &["providers", &id, "apiKey"]),
                    model,
                    rd("models.yml", Fmt::Yaml, &["providers", &id, "api"]),
                ));
            }
        }
        "dsh" => {
            let active = rd("settings.yaml", Fmt::Yaml, &["agent-default-model", "provider"]);
            let active_model = rd("settings.yaml", Fmt::Yaml, &["agent-default-model", "model"]);
            for id in map_keys(spec, "settings.yaml", Fmt::Yaml, &["llm-pi-ai", "providers"]) {
                let base = rd("settings.yaml", Fmt::Yaml, &["llm-pi-ai", "providers", &id, "baseURL"]);
                let key = rd("settings.yaml", Fmt::Yaml, &["llm-pi-ai", "providers", &id, "apiKey"]);
                if base.is_empty() && key.is_empty() {
                    continue;
                }
                out.push(imported(
                    &id,
                    rd("settings.yaml", Fmt::Yaml, &["llm-pi-ai", "providers", &id, "displayName"]),
                    base,
                    key,
                    if active == id { active_model.clone() } else { String::new() },
                    rd("settings.yaml", Fmt::Yaml, &["llm-pi-ai", "providers", &id, "api"]),
                ));
            }
        }
        "crush" => {
            for id in map_keys(spec, "crush.json", Fmt::Json, &["providers"]) {
                let base = rd("crush.json", Fmt::Json, &["providers", &id, "base_url"]);
                if base.is_empty() {
                    continue;
                }
                let provider = with_models(
                    imported(
                        &id,
                        id.clone(),
                        base,
                        rd("crush.json", Fmt::Json, &["providers", &id, "api_key"]),
                        String::new(),
                        String::new(),
                    ),
                    json_model_profiles(spec, "crush.json", &["providers", &id, "models"]),
                );
                out.push(provider);
            }
        }
        "kilo" => {
            let active = rd("kilo.jsonc", Fmt::Json, &["model"]);
            for id in map_keys(spec, "kilo.jsonc", Fmt::Json, &["provider"]) {
                let base = rd("kilo.jsonc", Fmt::Json, &["provider", &id, "options", "baseURL"]);
                if base.is_empty() {
                    continue;
                }
                let model = active
                    .split_once('/')
                    .filter(|(pid, _)| *pid == id)
                    .map(|(_, m)| m.to_string())
                    .unwrap_or_default();
                let provider = with_models(
                    imported(
                        &id,
                        rd("kilo.jsonc", Fmt::Json, &["provider", &id, "name"]),
                        base,
                        rd("kilo.jsonc", Fmt::Json, &["provider", &id, "options", "apiKey"]),
                        model,
                        String::new(),
                    ),
                    json_model_profiles(spec, "kilo.jsonc", &["provider", &id, "models"]),
                );
                out.push(provider);
            }
        }
        "qwen" => {
            let base = rd(".env", Fmt::Env, &["OPENAI_BASE_URL"]);
            if !base.is_empty() {
                out.push(imported(
                    "current",
                    "目前設定".into(),
                    base,
                    rd(".env", Fmt::Env, &["OPENAI_API_KEY"]),
                    rd(".env", Fmt::Env, &["OPENAI_MODEL"]),
                    String::new(),
                ));
            }
        }
        "claude" => {
            let base = rd("settings.json", Fmt::Json, &["env", "ANTHROPIC_BASE_URL"]);
            if !base.is_empty() {
                out.push(imported(
                    "current",
                    "目前設定".into(),
                    base,
                    rd("settings.json", Fmt::Json, &["env", "ANTHROPIC_AUTH_TOKEN"]),
                    rd("settings.json", Fmt::Json, &["env", "ANTHROPIC_MODEL"]),
                    String::new(),
                ));
            }
        }
        "gemini" => {
            let base = rd(".env", Fmt::Env, &["GOOGLE_GEMINI_BASE_URL"]);
            if !base.is_empty() {
                out.push(imported(
                    "current",
                    "目前設定".into(),
                    base,
                    rd(".env", Fmt::Env, &["GEMINI_API_KEY"]),
                    rd("settings.json", Fmt::Json, &["model", "name"]),
                    String::new(),
                ));
            }
        }
        "hermes" => {
            for id in map_keys(spec, "config.yaml", Fmt::Yaml, &["providers"]) {
                let base = rd("config.yaml", Fmt::Yaml, &["providers", &id, "api"]);
                if base.is_empty() {
                    continue;
                }
                let provider = with_models(
                    imported(
                        &id,
                        id.clone(),
                        base,
                        rd("config.yaml", Fmt::Yaml, &["providers", &id, "key"]),
                        rd("config.yaml", Fmt::Yaml, &["providers", &id, "default_model"]),
                        String::new(),
                    ),
                    yaml_model_profiles(spec, "config.yaml", &["providers", &id, "models"]),
                );
                out.push(provider);
            }
        }
        "commandcode" => {
            for id in map_keys(spec, "providers.json", Fmt::Json, &["provider"]) {
                let base = rd("providers.json", Fmt::Json, &["provider", &id, "baseURL"]);
                if base.is_empty() {
                    continue;
                }
                let provider = with_models(
                    imported(
                        &id,
                        rd("providers.json", Fmt::Json, &["provider", &id, "name"]),
                        base,
                        rd("providers.json", Fmt::Json, &["provider", &id, "apiKey"]),
                        String::new(),
                        rd("providers.json", Fmt::Json, &["provider", &id, "api"]),
                    ),
                    json_model_profiles(spec, "providers.json", &["provider", &id, "models"]),
                );
                out.push(provider);
            }
        }
        _ => {}
    }
    out
}

#[cfg(test)]
mod real_config_checks {
    //! Read-only checks against whatever config files exist on this machine.
    //! They prove the non-destructive promise on real data instead of fixtures.

    use super::*;
    use std::collections::BTreeMap;

    fn probe_provider() -> Provider {
        Provider {
            id: "selftest".into(),
            config_id: "kumoswitch-selftest".into(),
            name: "kumoSwitch Selftest".into(),
            base_url: "https://selftest.invalid/v1".into(),
            api_key: "sk-selftest".into(),
            api_key_enc: String::new(),
            model: "selftest-model".into(),
            models: vec![ModelProfile::new("selftest-model")],
            kind: "responses".into(),
            codex_gateway: false,
            codex_catalog_url: String::new(),
            note: String::new(),
            profile_id: String::new(),
            api_keys: Vec::new(),
            last_used: 0,
            model_synced_at: 0,
            previous_model: String::new(),
            model_sync_interval_secs: default_model_sync_interval_secs(),
            model_sync_jitter_secs: default_model_sync_jitter_secs(),
            model_sync_next_at: 0,
            model_sync_retry_at: 0,
            model_sync_failures: 0,
            model_sync_last_error: String::new(),
        }
    }

    fn json_map(text: &str) -> BTreeMap<String, Value> {
        serde_json::from_str::<Value>(&jsonc::strip_comments(text))
            .map(|v| v.as_object().cloned().unwrap_or_default().into_iter().collect())
            .unwrap_or_default()
    }

    #[test]
    fn codex_keeps_every_unrelated_section() {
        let spec = find("codex").unwrap();
        let path = resolve_file(spec, "config.toml");
        let Ok(before) = std::fs::read_to_string(&path) else {
            return;
        };
        // The CLI may be writing this file concurrently; skip rather than fail on
        // a half-written document.
        if before.parse::<toml_edit::DocumentMut>().is_err() {
            return;
        }
        let after = plan(spec, &probe_provider()).unwrap()[0].after.clone();

        // Only sections that actually exist today must survive; the user may have
        // cleaned some of them out since this test was written.
        for section in ["[desktop", "[marketplaces.", "[plugins.", "[mcp_servers.", "[windows"] {
            if before.contains(section) {
                assert!(after.contains(section), "Codex 計畫把 `{section}` 區塊吃掉了");
            }
        }
        let sections_before = before.matches("\n[").count();
        let sections_after = after.matches("\n[").count();
        assert!(sections_after >= sections_before, "TOML 區塊數量變少：{sections_before} -> {sections_after}");
        let changed = before.lines().filter(|l| !after.lines().any(|a| a == *l)).count();
        assert!(changed <= 12, "非預期的大量改動：{changed} 行");
        assert!(after.parse::<toml_edit::DocumentMut>().is_ok(), "產生的 TOML 無法解析");
    }

    #[test]
    fn codex_gateway_sets_stream_idle_timeout() {
        let spec = find("codex").unwrap();
        let mut provider = probe_provider();
        provider.config_id = "kumoswitch-proxy".into();
        provider.codex_gateway = true;
        let dir = std::env::temp_dir().join(format!(
            "kumoswitch-codex-plan-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("config.toml"), "model_provider = \"custom\"\n").unwrap();
        let after = plan_in(spec, &provider, &dir).unwrap()[0].after.clone();
        let _ = std::fs::remove_dir_all(&dir);
        assert!(after.contains("stream_idle_timeout_ms = 600000"), "缺少 10 分鐘 SSE 閒置逾時");
        assert!(after.contains("stream_max_retries = 2"), "缺少串流重試上限");
    }

    #[test]
    fn claude_only_touches_three_env_keys() {
        let spec = find("claude").unwrap();
        let path = resolve_file(spec, "settings.json");
        let Ok(before) = std::fs::read_to_string(&path) else {
            return;
        };
        let after = plan(spec, &probe_provider()).unwrap()[0].after.clone();
        let a = json_map(&before);
        let b = json_map(&after);

        for key in a.keys() {
            if key == "env" {
                continue;
            }
            assert_eq!(a.get(key), b.get(key), "頂層鍵 `{key}` 被改動了");
        }
        let env_a = a.get("env").and_then(|v| v.as_object()).cloned().unwrap_or_default();
        let env_b = b.get("env").and_then(|v| v.as_object()).cloned().unwrap_or_default();
        let allowed = [
            "ANTHROPIC_BASE_URL",
            "ANTHROPIC_AUTH_TOKEN",
            "ANTHROPIC_MODEL",
            "CLAUDE_CODE_MAX_OUTPUT_TOKENS",
            "CLAUDE_CODE_SUBAGENT_MODEL",
            "CLAUDE_CODE_EFFORT_LEVEL",
        ];
        for (k, v) in &env_a {
            if allowed.contains(&k.as_str()) {
                continue;
            }
            assert_eq!(Some(v), env_b.get(k), "env.{k} 被改動了");
        }
        assert_eq!(
            env_b.get("ANTHROPIC_BASE_URL").and_then(|v| v.as_str()),
            Some("https://selftest.invalid/v1")
        );
    }

    #[test]
    fn claude_writes_max_output_and_subagent_from_the_model() {
        let spec = find("claude").unwrap();
        let mut provider = probe_provider();
        provider.models = vec![ModelProfile {
            id: "selftest-model".into(),
            max_output: Some(64_000),
            ..ModelProfile::new("selftest-model")
        }];

        let plan = plan(spec, &provider).unwrap();
        let settings = plan
            .iter()
            .find(|file| file.file.ends_with("settings.json"))
            .expect("claude writes settings.json");
        let value: serde_json::Value = serde_json::from_str(&settings.after).unwrap();

        assert_eq!(value["env"]["CLAUDE_CODE_MAX_OUTPUT_TOKENS"], "64000");
        // Subagents follow the main model.
        assert_eq!(value["env"]["CLAUDE_CODE_SUBAGENT_MODEL"], "selftest-model");
    }

    #[test]
    fn qoder_keeps_existing_providers() {
        let spec = find("qoder").unwrap();
        let path = resolve_file(spec, "settings.json");
        let Ok(before) = std::fs::read_to_string(&path) else {
            return;
        };
        let after = plan(spec, &probe_provider()).unwrap()[0].after.clone();
        let a = json_map(&before);
        let b = json_map(&after);
        let pa = a.get("providers").and_then(|v| v.as_object()).cloned().unwrap_or_default();
        let pb = b.get("providers").and_then(|v| v.as_object()).cloned().unwrap_or_default();
        for (k, v) in &pa {
            assert_eq!(Some(v), pb.get(k), "既有 provider `{k}` 被改動了");
        }
        assert!(pb.contains_key("kumoswitch-selftest"));
        assert_eq!(
            b.get("enabledPlugins").and_then(|v| v.as_object()).map(|m| m.len()),
            a.get("enabledPlugins").and_then(|v| v.as_object()).map(|m| m.len())
        );
    }

    #[test]
    fn dsh_keeps_unrelated_top_level_blocks() {
        let spec = find("dsh").unwrap();
        let path = resolve_file(spec, "settings.yaml");
        let Ok(_before) = std::fs::read_to_string(&path) else {
            return;
        };
        let after = plan(spec, &probe_provider()).unwrap()[0].after.clone();
        for block in ["permission:", "ui-theme:", "agent-presets:"] {
            assert!(after.contains(block), "DSH 計畫把 `{block}` 吃掉了");
        }
        assert!(after.contains("kumoswitch-selftest:"));
    }

    #[test]
    fn image_modalities_enable_vision() {
        let value = serde_json::json!({"modalities": {"input": ["text", "image/png"]}});
        assert!(has_image_modality(&value));
        let text_only = serde_json::json!({"input_modalities": ["text"]});
        assert!(!has_image_modality(&text_only));
    }

    #[test]
    fn reapplying_qoder_preserves_custom_models_array() {
        let spec = find("qoder").unwrap();
        let existing = r#"{
  "providers": {
    "qoder-custom-x": {
      "displayName": "Old",
      "baseUrl": "https://old/v1",
      "apiKey": "sk-old",
      "models": [{ "model": "m", "contextWindow": 999, "capabilities": { "vision": true } }]
    }
  }
}
"#;
        let mut provider = probe_provider();
        provider.config_id = "qoder-custom-x".into();
        let steps: Vec<_> = spec
            .steps
            .iter()
            .filter(|st| st.when != When::HasModel || !provider.model.is_empty())
            .collect();
        let mut text = existing.to_string();
        for step in steps {
            let segs = path_segments(step.path, &provider, 0);
            if step.when == When::IfMissing && key_exists(&text, step.fmt, &segs) {
                continue;
            }
            text = set_json(&text, &segs, step.val, &provider, 0).unwrap();
        }
        let parsed: Value = serde_json::from_str(&text).unwrap();
        let models = &parsed["providers"]["qoder-custom-x"]["models"];
        assert_eq!(models[0]["contextWindow"], serde_json::json!(999), "自訂 models 被覆蓋了");
        assert_eq!(models[0]["capabilities"]["vision"], serde_json::json!(true));
        assert_eq!(parsed["providers"]["qoder-custom-x"]["baseUrl"], serde_json::json!("https://selftest.invalid/v1"));
    }

    #[test]
    fn reapplying_dsh_preserves_compat_block() {
        let spec = find("dsh").unwrap();
        let existing = "llm-pi-ai:\n  providers:\n    keep-me:\n      apiKey: sk-old\n      baseURL: https://old/v1\n      compat:\n        supportsDeveloperRole: false\n      models:\n        - id: custom\n          contextWindow: 12345\nagent-default-model:\n  provider: keep-me\n  model: custom\n";
        let mut provider = probe_provider();
        provider.config_id = "keep-me".into();
        provider.kind = "openai-completions".into();
        let mut text = existing.to_string();
        for step in spec.steps {
            if step.when == When::HasModel && provider.model.is_empty() {
                continue;
            }
            let segs = path_segments(step.path, &provider, 0);
            if step.when == When::IfMissing && key_exists(&text, step.fmt, &segs) {
                continue;
            }
            text = set_yaml(&text, &segs, step.val, &provider, 0).unwrap();
        }
        assert!(text.contains("supportsDeveloperRole: false"), "compat 被覆蓋了：{text}");
        assert!(text.contains("contextWindow: 12345"), "自訂 models 被覆蓋了：{text}");
        assert!(text.contains("baseURL: https://selftest.invalid/v1"));
        assert_eq!(text.matches("llm-pi-ai:").count(), 1);
    }

    #[test]
    fn discover_finds_real_providers() {
        for spec in TOOLS {
            let found = discover(spec);
            for provider in &found {
                assert!(!provider.config_id.is_empty(), "{} 導入的 config_id 是空的", spec.id);
            }
        }
    }
}


#[cfg(test)]
mod model_profile_tests {
    use super::*;

    #[test]
    fn normalizes_legacy_and_multi_model_data_without_losing_metadata() {
        let mut provider = Provider {
            model: "active-model".into(),
            models: vec![
                ModelProfile {
                    id: "other".into(),
                    name: String::new(),
                    context_window: Some(128000),
                    max_output: Some(16384),
                    reasoning: Some(true),
                    metadata: serde_json::json!({"keep": true}),
                    ..ModelProfile::default()
                },
                ModelProfile::new("other"),
                ModelProfile::new("active-model"),
            ],
            ..Provider::default()
        };
        normalize_provider_models(&mut provider);
        assert_eq!(provider.models.len(), 2);
        assert_eq!(provider.models[0].id, "other");
        assert_eq!(provider.models[0].name, "other");
        assert_eq!(provider.models[0].context_window, Some(128000));
        assert_eq!(provider.models[0].reasoning, Some(true));
        assert_eq!(provider.models[1].id, "active-model");
    }
}
