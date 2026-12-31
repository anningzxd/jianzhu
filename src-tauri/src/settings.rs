use base64::{engine::general_purpose::STANDARD as B64, Engine as _};
use serde::{Deserialize, Serialize};
use std::ffi::c_void;
use std::path::Path;
use windows_sys::Win32::Security::Cryptography::{CryptProtectData, CryptUnprotectData, CRYPT_INTEGER_BLOB};
use windows_sys::Win32::Foundation::LocalFree;

pub const DEFAULT_BASE_URL: &str = "https://api.deepseek.com/v1";
pub const DEFAULT_MODEL: &str = "deepseek-chat";
pub const DEFAULT_HOTKEY: &str = "Alt+Q";
pub const DEFAULT_ANNOTATION_FORMAT: &str = "paren";

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct StoredSettings {
    #[serde(default = "default_base_url")]
    pub base_url: String,
    #[serde(default = "default_model")]
    pub model: String,
    #[serde(default = "default_hotkey")]
    pub hotkey: String,
    #[serde(default)]
    pub api_key_enc: Option<String>,
    /// Markdown annotation style: "paren" (字（pinyin）) or "ruby" (<ruby>字<rt>pinyin</rt></ruby>).
    #[serde(default = "default_annotation_format")]
    pub annotation_format: String,
}

fn default_base_url() -> String {
    DEFAULT_BASE_URL.to_string()
}
fn default_model() -> String {
    DEFAULT_MODEL.to_string()
}
fn default_hotkey() -> String {
    DEFAULT_HOTKEY.to_string()
}
fn default_annotation_format() -> String {
    DEFAULT_ANNOTATION_FORMAT.to_string()
}

impl Default for StoredSettings {
    fn default() -> Self {
        Self {
            base_url: default_base_url(),
            model: default_model(),
            hotkey: default_hotkey(),
            api_key_enc: None,
            annotation_format: default_annotation_format(),
        }
    }
}

fn dpapi_protect(plain: &str) -> Result<String, String> {
    let bytes = plain.as_bytes();
    let input = CRYPT_INTEGER_BLOB {
        cbData: bytes.len() as u32,
        pbData: bytes.as_ptr() as *mut u8,
    };
    let mut output = CRYPT_INTEGER_BLOB {
        cbData: 0,
        pbData: std::ptr::null_mut(),
    };
    let ok = unsafe {
        CryptProtectData(
            &input,
            std::ptr::null(),
            std::ptr::null(),
            std::ptr::null(),
            std::ptr::null(),
            0x1, // CRYPTPROTECT_UI_FORBIDDEN
            &mut output,
        )
    };
    if ok == 0 {
        return Err("无法使用 Windows 凭据保护加密 API Key。".to_string());
    }
    let encrypted = unsafe {
        let slice = std::slice::from_raw_parts(output.pbData, output.cbData as usize);
        let v = slice.to_vec();
        LocalFree(output.pbData as *mut c_void);
        v
    };
    Ok(B64.encode(encrypted))
}

fn dpapi_unprotect(enc: &str) -> Result<String, String> {
    let bytes = B64.decode(enc).map_err(|_| "已保存的 API Key 数据损坏。".to_string())?;
    let input = CRYPT_INTEGER_BLOB {
        cbData: bytes.len() as u32,
        pbData: bytes.as_ptr() as *mut u8,
    };
    let mut output = CRYPT_INTEGER_BLOB {
        cbData: 0,
        pbData: std::ptr::null_mut(),
    };
    let ok = unsafe {
        CryptUnprotectData(
            &input,
            std::ptr::null_mut(),
            std::ptr::null(),
            std::ptr::null(),
            std::ptr::null(),
            0x1,
            &mut output,
        )
    };
    if ok == 0 {
        return Err("无法解密 API Key（可能更换了 Windows 用户或设备）。请在设置中重新填写。".to_string());
    }
    let plain = unsafe {
        let slice = std::slice::from_raw_parts(output.pbData, output.cbData as usize);
        let v = slice.to_vec();
        LocalFree(output.pbData as *mut c_void);
        v
    };
    String::from_utf8(plain).map_err(|_| "API Key 解密失败。".to_string())
}

impl StoredSettings {
    pub fn load(config_dir: &Path) -> Self {
        let path = config_dir.join("settings.json");
        std::fs::read_to_string(path)
            .ok()
            .and_then(|s| serde_json::from_str::<StoredSettings>(&s).ok())
            .unwrap_or_default()
    }

    pub fn persist(&self, config_dir: &Path) -> Result<(), String> {
        std::fs::create_dir_all(config_dir).map_err(|e| format!("无法创建配置目录：{e}"))?;
        let path = config_dir.join("settings.json");
        let json = serde_json::to_string_pretty(self).map_err(|e| e.to_string())?;
        std::fs::write(path, json).map_err(|e| format!("无法保存设置：{e}"))
    }

    pub fn set_api_key(&mut self, key: &str) -> Result<(), String> {
        let key = key.trim();
        if key.is_empty() {
            self.api_key_enc = None;
            return Ok(());
        }
        self.api_key_enc = Some(dpapi_protect(key)?);
        Ok(())
    }

    pub fn api_key(&self) -> Result<String, String> {
        match &self.api_key_enc {
            Some(enc) if !enc.is_empty() => dpapi_unprotect(enc),
            _ => Err("尚未配置 AI 接口。请在「设置」中填写 API Key。".to_string()),
        }
    }

    pub fn has_api_key(&self) -> bool {
        self.api_key_enc.as_ref().map(|k| !k.is_empty()).unwrap_or(false)
    }
}
