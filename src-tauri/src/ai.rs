use crate::dictionary::{han_chars, prompt_reference};
use crate::models::{AiChar, AiRaw, AiTerm, Analysis, LocalLookup};
use sha2::{Digest, Sha256};

#[derive(Clone, Debug)]
pub struct AiConfig {
    pub base_url: String,
    pub model: String,
    pub api_key: String,
}

const SYSTEM_PROMPT: &str = r#"你是一位严谨的古汉语老师，帮助学习者精读古文。你必须只输出一个合法的 JSON 对象，不要输出 Markdown 代码块或任何额外文字。

任务：阅读【原文】和【上下文】，完成以下四项：

1. char_pinyin：按【原文】中汉字的先后顺序（不含标点、空格、数字和字母），给出每个汉字的现代通行诵读读音（现代汉语拼音，带声调符号）。数组长度必须等于 N（N 为逐字索引中的汉字个数），并与逐字索引一一对应。多音字、通假字、古今异读必须按本句语境定音，例如“说”通“悦”时读 yuè。每项只写小写拼音，不加空格、数字或说明。原文是简体就按简体语境定音，原文是繁体就按繁体语境定音。

2. terms：列出 1–10 个理解本句最关键的字词或短语，每项为 {"term","pinyin","meaning","tag","note"}：
   - term 必须是【原文】中连续出现的字词（原样摘取）；
   - pinyin 是该词在本句中的拼音，带声调，音节之间可以用空格；
   - meaning 是结合本句语境的简明白话释义（简体中文，一句话说清）；
   - tag 取以下之一："通假字"、"词类活用"、"古今异义"、"重点字词"、"虚词"、"人名"、"地名"、"其他"；
   - note 写必要的语法、字形或出处提示，没有就留空字符串。
   如果原文只是一个字或一个词，terms 必须解释它在句中的含义；如果原文是一个完整句子，terms 必须覆盖影响理解的关键字词或短语，不能只给整句翻译。

3. translation：整段原文的白话串讲（简体中文）。如果原文只是一个字或词，可以说明它在句中的意思或翻译它所在的分句，不要硬译。

4. uncertain：如果某字的读音或某词的释义确有争议或你没有把握，把该字词列入此数组，并在对应 note 中说明；没有就填 []。不要编造典故、人名或读音。

补充规则：
- 本地词典给出的候选读音可能不完整或有误，仅供参考；但任何读音都必须是真实存在的汉语拼音，不能生造音节。
- 输出必须是严格 JSON，结构为 {"char_pinyin":["..."],"terms":[{"term":"...","pinyin":"...","meaning":"...","tag":"...","note":""}],"translation":"...","uncertain":[]}，不要包含注释、Markdown 或尾随逗号。"#;

fn truncate_chars(s: &str, max: usize) -> String {
    let mut out: String = s.chars().take(max).collect();
    if s.chars().count() > max {
        out.push('…');
    }
    out
}

pub fn build_user_prompt(text: &str, context: &str, local: &LocalLookup) -> String {
    let n = local.char_hints.len();
    let ctx = if context.trim().is_empty() || context.trim() == text.trim() {
        "（未提供）".to_string()
    } else {
        truncate_chars(context.trim(), 420)
    };
    format!(
        "【原文】（共 {n} 个汉字需要注音）\n{}\n\n【上下文（原文所在段落，仅供判断语境）】\n{}\n\n{}\n请严格按上述 JSON 结构输出。",
        text.trim(),
        ctx,
        prompt_reference(local)
    )
}

pub fn cache_key(base_url: &str, model: &str, text: &str, context: &str) -> String {
    let mut hasher = Sha256::new();
    hasher.update(b"zhuyin-prompt-v1\n");
    hasher.update(base_url.trim().as_bytes());
    hasher.update(b"\n");
    hasher.update(model.trim().as_bytes());
    hasher.update(b"\n");
    hasher.update(text.trim().as_bytes());
    hasher.update(b"\n");
    hasher.update(context.trim().as_bytes());
    format!("{:x}", hasher.finalize())
}

fn chat_url(base_url: &str) -> String {
    let base = base_url.trim().trim_end_matches('/');
    if base.ends_with("/chat/completions") {
        base.to_string()
    } else {
        format!("{base}/chat/completions")
    }
}

async fn send_chat(
    client: &reqwest::Client,
    cfg: &AiConfig,
    body: serde_json::Value,
) -> Result<(reqwest::StatusCode, String), String> {
    let resp = client
        .post(chat_url(&cfg.base_url))
        .header("Authorization", format!("Bearer {}", cfg.api_key))
        .header("Content-Type", "application/json")
        .json(&body)
        .send()
        .await
        .map_err(|e| {
            if e.is_timeout() {
                "AI 请求超时，请稍后重试。".to_string()
            } else if e.is_connect() {
                "无法连接 AI 接口，请检查网络与接口地址。".to_string()
            } else {
                format!("AI 请求失败：{e}")
            }
        })?;
    let status = resp.status();
    let text = resp.text().await.unwrap_or_default();
    Ok((status, text))
}

fn status_error(status: reqwest::StatusCode, body: &str) -> String {
    let snippet = truncate_chars(body.trim(), 260);
    match status.as_u16() {
        401 | 403 => "AI 接口鉴权失败，请检查 API Key 是否正确。".to_string(),
        404 => format!("AI 接口地址或模型不存在（HTTP 404）。{snippet}"),
        429 => "AI 接口请求过于频繁或额度不足，请稍后再试。".to_string(),
        400 | 422 => format!("AI 接口拒绝了请求（HTTP {}）。{snippet}", status.as_u16()),
        _ if status.is_server_error() => {
            format!("AI 服务暂时不可用（HTTP {}），请稍后重试。", status.as_u16())
        }
        _ => format!("AI 接口返回错误（HTTP {}）。{snippet}", status.as_u16()),
    }
}

fn has_reasoning_content(v: &serde_json::Value) -> bool {
    v.pointer("/choices/0/message/reasoning_content")
        .and_then(|c| c.as_str())
        .map(|s| !s.trim().is_empty())
        .unwrap_or(false)
}

/// True when the provider stopped at the output-token limit before writing any final answer.
/// Reasoning models spend this budget on `reasoning_content` first, so `content` stays empty.
fn truncated_without_content(body: &str) -> bool {
    let Ok(v) = serde_json::from_str::<serde_json::Value>(body) else {
        return false;
    };
    if v.pointer("/choices/0/finish_reason").and_then(|f| f.as_str()) != Some("length") {
        return false;
    }
    match v.pointer("/choices/0/message/content") {
        None | Some(serde_json::Value::Null) => true,
        Some(serde_json::Value::String(s)) => s.trim().is_empty(),
        Some(serde_json::Value::Array(arr)) => arr.iter().all(|p| {
            p.get("text")
                .and_then(|t| t.as_str())
                .map(|t| t.trim().is_empty())
                .unwrap_or(true)
        }),
        _ => false,
    }
}

fn extract_content(body: &str) -> Result<String, String> {
    let v: serde_json::Value =
        serde_json::from_str(body).map_err(|_| format!("AI 接口返回了无法解析的内容：{}", truncate_chars(body, 180)))?;
    if let Some(msg) = v.pointer("/choices/0/message/content").and_then(|c| c.as_str()) {
        if !msg.trim().is_empty() {
            return Ok(msg.to_string());
        }
    }
    if let Some(arr) = v.pointer("/choices/0/message/content").and_then(|c| c.as_array()) {
        let joined: String = arr
            .iter()
            .filter_map(|p| p.get("text").and_then(|t| t.as_str()))
            .collect::<Vec<_>>()
            .join("");
        if !joined.trim().is_empty() {
            return Ok(joined);
        }
    }
    if let Some(err) = v.pointer("/error/message").and_then(|e| e.as_str()) {
        return Err(format!("AI 接口报错：{}", truncate_chars(err, 240)));
    }
    if v.pointer("/choices/0/finish_reason").and_then(|f| f.as_str()) == Some("length") {
        return Err(if has_reasoning_content(&v) {
            "AI 的思考过程用尽了输出长度上限，未能生成最终回答。请重试，或在设置中换用非推理模型。".to_string()
        } else {
            "AI 输出达到长度上限，未能生成完整回答。请重试或缩短选区。".to_string()
        });
    }
    Err("AI 返回内容为空。".to_string())
}

const ANALYSIS_MAX_TOKENS: u64 = 8192;
const ANALYSIS_RETRY_MAX_TOKENS: u64 = 32768;

async fn send_analysis_request(
    client: &reqwest::Client,
    cfg: &AiConfig,
    mut body: serde_json::Value,
) -> Result<(reqwest::StatusCode, String), String> {
    let (mut status, mut resp_text) = send_chat(client, cfg, body.clone()).await?;
    // Some OpenAI-compatible providers/models reject response_format or temperature.
    if status.as_u16() == 400 || status.as_u16() == 422 {
        if let Some(obj) = body.as_object_mut() {
            obj.remove("response_format");
            obj.remove("temperature");
        }
        let retry = send_chat(client, cfg, body.clone()).await?;
        status = retry.0;
        resp_text = retry.1;
    }
    // Some models cap max_tokens below 8192; fall back to the old conservative budget.
    if status.as_u16() == 400 || status.as_u16() == 422 {
        if let Some(obj) = body.as_object_mut() {
            obj.insert("max_tokens".to_string(), serde_json::json!(2600));
        }
        let retry = send_chat(client, cfg, body).await?;
        status = retry.0;
        resp_text = retry.1;
    }
    Ok((status, resp_text))
}

pub async fn analyze_with_ai(
    client: &reqwest::Client,
    cfg: &AiConfig,
    text: &str,
    context: &str,
    local: &LocalLookup,
) -> Result<Analysis, String> {
    let user = build_user_prompt(text, context, local);
    let mut body = serde_json::json!({
        "model": cfg.model,
        "messages": [
            {"role": "system", "content": SYSTEM_PROMPT},
            {"role": "user", "content": user}
        ],
        "temperature": 0.2,
        "max_tokens": ANALYSIS_MAX_TOKENS,
        "response_format": {"type": "json_object"},
        "stream": false
    });
    let (mut status, mut resp_text) = send_analysis_request(client, cfg, body.clone()).await?;
    // Reasoning models (e.g. deepseek-flash/deepseek-reasoner) may spend the whole budget on
    // reasoning_content and leave the final content empty. Retry once with a much larger budget.
    if status.is_success()
        && truncated_without_content(&resp_text)
        && body.pointer("/max_tokens").is_some()
    {
        if let Some(obj) = body.as_object_mut() {
            obj.insert(
                "max_tokens".to_string(),
                serde_json::json!(ANALYSIS_RETRY_MAX_TOKENS),
            );
        }
        let retry = send_analysis_request(client, cfg, body).await?;
        status = retry.0;
        resp_text = retry.1;
    }
    if !status.is_success() {
        return Err(status_error(status, &resp_text));
    }
    let content = extract_content(&resp_text)?;
    parse_analysis(&content, text, &cfg.model)
}

pub async fn test_ai(client: &reqwest::Client, cfg: &AiConfig) -> Result<String, String> {
    let body = serde_json::json!({
        "model": cfg.model,
        "messages": [
            {"role": "system", "content": "你是一个连接测试助手。"},
            {"role": "user", "content": "请只回复四个字：连接成功"}
        ],
        "max_tokens": 64,
        "stream": false
    });
    let (status, resp_text) = send_chat(client, cfg, body).await?;
    if !status.is_success() {
        return Err(status_error(status, &resp_text));
    }
    let content = extract_content(&resp_text)?;
    Ok(truncate_chars(content.trim(), 80))
}

fn extract_json_object(content: &str) -> Result<&str, String> {
    let start = content.find('{').ok_or_else(|| "AI 没有返回 JSON 对象。".to_string())?;
    let end = content.rfind('}').ok_or_else(|| "AI 返回的 JSON 不完整。".to_string())?;
    if end <= start {
        return Err("AI 返回的 JSON 不完整。".to_string());
    }
    Ok(&content[start..=end])
}

fn valid_pinyin(raw: &str) -> Option<String> {
    let p = raw.trim().to_lowercase();
    if p.is_empty() || p.chars().count() > 10 {
        return None;
    }
    const TONE_CHARS: &str = "āáǎàēéěèīíǐìōóǒòūúǔùǖǘǚǜüńňǹḿêếềểễệ";
    if p.chars().all(|c| (c.is_ascii_lowercase() && c != 'v') || TONE_CHARS.contains(c)) {
        Some(p)
    } else {
        None
    }
}

pub fn parse_analysis(content: &str, text: &str, model: &str) -> Result<Analysis, String> {
    let json_part = extract_json_object(content)?;
    let raw: AiRaw = serde_json::from_str(json_part)
        .map_err(|e| format!("AI 返回的 JSON 结构不符合要求：{e}"))?;

    let expected = han_chars(text);
    let mut annotation_ok = true;
    let mut warning: Option<String> = None;
    let mut char_readings: Vec<AiChar> = Vec::new();

    if raw.char_pinyin.len() != expected.len() {
        annotation_ok = false;
        warning = Some(format!(
            "AI 给出的拼音数量（{}）与原文汉字数（{}）不一致，已回退为本地词典读音。",
            raw.char_pinyin.len(),
            expected.len()
        ));
    } else {
        for (ch, py) in expected.iter().zip(raw.char_pinyin.iter()) {
            match valid_pinyin(py) {
                Some(p) => char_readings.push(AiChar {
                    char: ch.to_string(),
                    pinyin: p,
                }),
                None => {
                    annotation_ok = false;
                    warning = Some(format!("AI 返回了无效拼音「{}」，已回退为本地词典读音。", py.trim()));
                    break;
                }
            }
        }
        if !annotation_ok {
            char_readings.clear();
        }
    }

    let mut terms: Vec<AiTerm> = Vec::new();
    let mut seen = std::collections::HashSet::new();
    for t in raw.terms.into_iter().take(16) {
        let term = t.term.trim().to_string();
        let meaning = t.meaning.trim().to_string();
        if term.is_empty()
            || meaning.is_empty()
            || term.chars().count() > 30
            || !text.contains(&term)
            || !seen.insert(term.clone())
        {
            continue;
        }
        let tag = match t.tag.trim() {
            "通假字" | "词类活用" | "古今异义" | "重点字词" | "虚词" | "人名" | "地名" | "其他" => t.tag.trim().to_string(),
            _ => "重点字词".to_string(),
        };
        terms.push(AiTerm {
            term,
            pinyin: truncate_chars(t.pinyin.trim(), 60),
            meaning: truncate_chars(&meaning, 200),
            tag,
            note: truncate_chars(t.note.trim(), 240),
        });
        if terms.len() >= 12 {
            break;
        }
    }

    let mut uncertain: Vec<String> = Vec::new();
    for u in raw.uncertain.into_iter().take(10) {
        let u = truncate_chars(u.trim(), 60);
        if !u.is_empty() && !uncertain.contains(&u) {
            uncertain.push(u);
        }
    }

    Ok(Analysis {
        char_readings,
        annotation_ok,
        terms,
        translation: truncate_chars(raw.translation.trim(), 1200),
        uncertain,
        warning,
        model: model.to_string(),
        cached: false,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validates_aligned_pinyin() {
        let content = r#"```json
        {"char_pinyin":["xué","ér","shí","xí","zhī","bù","yì","yuè","hū"],
         "terms":[{"term":"不亦","pinyin":"bù yì","meaning":"不也是，表示反问","tag":"虚词","note":""},
                  {"term":"说","pinyin":"yuè","meaning":"同“悦”，愉快","tag":"通假字","note":"通“悦”"}],
         "translation":"学了并按时温习，不也是很愉快吗？","uncertain":["说"]}
        ```"#;
        let a = parse_analysis(content, "学而时习之，不亦说乎？", "test-model").unwrap();
        assert!(a.annotation_ok);
        assert_eq!(a.char_readings.len(), 9);
        assert_eq!(a.char_readings[7].pinyin, "yuè");
        assert_eq!(a.terms.len(), 2);
    }

    #[test]
    fn rejects_wrong_count_and_bad_terms() {
        let content = r#"{"char_pinyin":["xué","ér"],"terms":[{"term":"不存在","pinyin":"x","meaning":"y","tag":"其他","note":""}],"translation":"t","uncertain":[]}"#;
        let a = parse_analysis(content, "学而时习之", "test-model").unwrap();
        assert!(!a.annotation_ok);
        assert!(a.char_readings.is_empty());
        assert!(a.terms.is_empty());
        assert!(a.warning.is_some());
    }

    #[test]
    fn detects_reasoning_truncated_without_content() {
        let body = r#"{"choices":[{"finish_reason":"length","message":{"role":"assistant","content":"","reasoning_content":"thinking..."}}]}"#;
        assert!(truncated_without_content(body));
        let err = extract_content(body).unwrap_err();
        assert!(err.contains("思考过程"));
    }

    #[test]
    fn does_not_retry_normal_empty_or_complete_response() {
        let empty = r#"{"choices":[{"finish_reason":"stop","message":{"role":"assistant","content":"","reasoning_content":""}}]}"#;
        assert!(!truncated_without_content(empty));
        assert_eq!(extract_content(empty).unwrap_err(), "AI 返回内容为空。");
        let complete = r#"{"choices":[{"finish_reason":"length","message":{"role":"assistant","content":"{\"ok\":1}"}}]}"#;
        assert!(!truncated_without_content(complete));
    }
}
