use serde::{Deserialize, Serialize};

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
pub struct Definition {
    pub def: String,
    #[serde(rename = "type", default, skip_serializing_if = "Option::is_none")]
    pub kind: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub example: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub quote: Option<Vec<String>>,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
pub struct Heteronym {
    #[serde(default)]
    pub pinyin: String,
    #[serde(default)]
    pub bopomofo: String,
    #[serde(default)]
    pub definitions: Vec<Definition>,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct CharHint {
    pub char: String,
    pub readings: Vec<String>,
    pub primary: String,
    pub source: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub traditional: Option<String>,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct LocalTerm {
    pub term: String,
    pub pinyin: String,
    pub meaning: String,
    pub definitions: Vec<Definition>,
    pub source: String,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct LocalLookup {
    pub text: String,
    pub char_hints: Vec<CharHint>,
    pub terms: Vec<LocalTerm>,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct CharDetailEntry {
    pub matched_char: String,
    pub source: String,
    pub heteronyms: Vec<Heteronym>,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct UnihanInfo {
    pub pinyin: Vec<String>,
    pub definition: String,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct CharDetail {
    pub char: String,
    pub entries: Vec<CharDetailEntry>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub unihan: Option<UnihanInfo>,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct LookupRequest {
    pub text: String,
    pub context: String,
    pub source_app: String,
    pub window_title: String,
    pub method: String,
    pub warning: Option<String>,
    pub timestamp: i64,
    /// Original selected text (before whitespace cleanup) used when writing an annotation back.
    #[serde(default)]
    pub raw_text: Option<String>,
    /// True only when the popup was opened from a real selection that can be replaced via paste.
    #[serde(default)]
    pub can_replace: bool,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
pub struct AiTerm {
    #[serde(default)]
    pub term: String,
    #[serde(default)]
    pub pinyin: String,
    #[serde(default)]
    pub meaning: String,
    #[serde(default)]
    pub tag: String,
    #[serde(default)]
    pub note: String,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
pub struct AiChar {
    pub char: String,
    pub pinyin: String,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct Analysis {
    pub char_readings: Vec<AiChar>,
    pub annotation_ok: bool,
    pub terms: Vec<AiTerm>,
    pub translation: String,
    pub uncertain: Vec<String>,
    pub warning: Option<String>,
    pub model: String,
    pub cached: bool,
}

#[derive(Deserialize)]
pub struct AiRaw {
    #[serde(default)]
    pub char_pinyin: Vec<String>,
    #[serde(default)]
    pub terms: Vec<AiTerm>,
    #[serde(default)]
    pub translation: String,
    #[serde(default)]
    pub uncertain: Vec<String>,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct PublicSettings {
    pub base_url: String,
    pub model: String,
    pub hotkey: String,
    pub has_api_key: bool,
    pub data_dir: String,
    pub dict_source: String,
    pub annotation_format: String,
}

#[derive(Deserialize)]
pub struct SettingsInput {
    pub base_url: String,
    pub model: String,
    pub hotkey: String,
    #[serde(default)]
    pub api_key: Option<String>,
    #[serde(default)]
    pub clear_api_key: bool,
    #[serde(default)]
    pub annotation_format: Option<String>,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct ExcerptSummary {
    pub id: i64,
    pub text: String,
    pub context: String,
    pub source_app: String,
    pub window_title: String,
    pub source_title: String,
    pub source_locator: String,
    pub tags: String,
    pub note: String,
    pub created_at: String,
    pub updated_at: String,
    pub has_analysis: bool,
    pub model: Option<String>,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct Excerpt {
    pub id: i64,
    pub text: String,
    pub context: String,
    pub source_app: String,
    pub window_title: String,
    pub source_title: String,
    pub source_locator: String,
    pub tags: String,
    pub note: String,
    pub created_at: String,
    pub updated_at: String,
    pub analysis: Option<Analysis>,
}

#[derive(Deserialize)]
pub struct SaveExcerptInput {
    pub text: String,
    #[serde(default)]
    pub context: String,
    #[serde(default)]
    pub source_app: String,
    #[serde(default)]
    pub window_title: String,
    #[serde(default)]
    pub source_title: String,
    #[serde(default)]
    pub source_locator: String,
    #[serde(default)]
    pub tags: String,
    #[serde(default)]
    pub note: String,
    #[serde(default)]
    pub analysis: Option<Analysis>,
}

#[derive(Deserialize)]
pub struct UpdateExcerptInput {
    pub id: i64,
    #[serde(default)]
    pub source_title: String,
    #[serde(default)]
    pub source_locator: String,
    #[serde(default)]
    pub tags: String,
    #[serde(default)]
    pub note: String,
}
