import { useEffect, useState } from "react";
import { api, errorMessage } from "../api";
import type { AnnotationFormat, PublicSettings } from "../types";
import { Icon } from "./Icon";

export function Settings({
  settings,
  settingsError,
  onRetrySettings,
  onSaved,
  notify,
}: {
  settings: PublicSettings | null;
  settingsError: string | null;
  onRetrySettings: () => void;
  onSaved: (s: PublicSettings) => void;
  notify: (msg: string) => void;
}) {
  const [baseUrl, setBaseUrl] = useState(settings?.base_url ?? "");
  const [model, setModel] = useState(settings?.model ?? "");
  const [hotkey, setHotkey] = useState(settings?.hotkey ?? "");
  const [annotationFormat, setAnnotationFormat] = useState<AnnotationFormat>(
    settings?.annotation_format === "ruby" ? "ruby" : "paren",
  );
  const [apiKey, setApiKey] = useState("");
  const [showKey, setShowKey] = useState(false);
  const [saving, setSaving] = useState(false);
  const [testing, setTesting] = useState(false);
  const [formError, setFormError] = useState<string | null>(null);
  const [testResult, setTestResult] = useState<{ ok: boolean; message: string } | null>(null);
  const [clearArmed, setClearArmed] = useState(false);

  useEffect(() => {
    if (!settings) return;
    setBaseUrl(settings.base_url);
    setModel(settings.model);
    setHotkey(settings.hotkey);
    setAnnotationFormat(settings.annotation_format === "ruby" ? "ruby" : "paren");
  }, [settings]);

  if (!settings) {
    return (
      <div className="settings-page">
        <div className="center-state">
          {settingsError ? (
            <>
              <p>读取设置失败：{settingsError}</p>
              <button type="button" className="btn primary" onClick={onRetrySettings}>
                <Icon name="refresh" size={15} /> 重试
              </button>
            </>
          ) : (
            <>
              <span className="spinner dark" />
              <p>正在读取设置…</p>
            </>
          )}
        </div>
      </div>
    );
  }

  const savedFormat: AnnotationFormat =
    settings.annotation_format === "ruby" ? "ruby" : "paren";
  const dirty =
    baseUrl !== settings.base_url ||
    model !== settings.model ||
    hotkey !== settings.hotkey ||
    annotationFormat !== savedFormat ||
    apiKey.trim().length > 0;

  const handleSave = async () => {
    setFormError(null);
    setTestResult(null);
    if (!baseUrl.trim().startsWith("http")) {
      setFormError("接口地址需要以 https:// 或 http:// 开头。");
      return;
    }
    if (!model.trim()) {
      setFormError("请填写模型名称，例如 deepseek-chat。");
      return;
    }
    if (!hotkey.trim()) {
      setFormError("请填写全局热键，例如 Alt+Q。");
      return;
    }
    setSaving(true);
    try {
      const updated = await api.saveSettings({
        base_url: baseUrl.trim(),
        model: model.trim(),
        hotkey: hotkey.trim(),
        api_key: apiKey.trim() ? apiKey.trim() : null,
        clear_api_key: false,
        annotation_format: annotationFormat,
      });
      setApiKey("");
      onSaved(updated);
      notify("设置已保存");
    } catch (e) {
      setFormError(errorMessage(e));
    } finally {
      setSaving(false);
    }
  };

  const handleTest = async () => {
    setFormError(null);
    setTestResult(null);
    // Test the values currently in the form (no need to save first). A blank API Key field
    // means "keep the saved key", matching the placeholder shown when a key is configured.
    const base = baseUrl.trim();
    const m = model.trim();
    const key = apiKey.trim();
    const fail = (message: string) => setTestResult({ ok: false, message });
    if (!base) {
      fail("请填写接口地址 Base URL（例如 https://api.deepseek.com/v1）。");
      return;
    }
    if (!/^https?:\/\//i.test(base)) {
      fail("接口地址需以 https:// 或 http:// 开头。");
      return;
    }
    if (!m) {
      fail("请填写模型名称，例如 deepseek-chat。");
      return;
    }
    if (!key && !settings.has_api_key) {
      fail("请填写 API Key 后再测试连接。");
      return;
    }
    setTesting(true);
    try {
      const msg = await api.testAi(base, m, key ? key : null);
      setTestResult({ ok: true, message: msg });
    } catch (e) {
      setTestResult({ ok: false, message: errorMessage(e) });
    } finally {
      setTesting(false);
    }
  };

  const editAiField = (setter: (value: string) => void) => (value: string) => {
    setter(value);
    setTestResult(null);
  };

  const handleClearKey = async () => {
    if (!clearArmed) {
      setClearArmed(true);
      window.setTimeout(() => setClearArmed(false), 3200);
      return;
    }
    setClearArmed(false);
    setFormError(null);
    setTestResult(null);
    try {
      const updated = await api.saveSettings({
        base_url: settings.base_url,
        model: settings.model,
        hotkey: settings.hotkey,
        api_key: null,
        clear_api_key: true,
        annotation_format: savedFormat,
      });
      setApiKey("");
      onSaved(updated);
      notify("已清除保存的 API Key");
    } catch (e) {
      setFormError(errorMessage(e));
    }
  };

  return (
    <div className="settings-page">
      <div className="settings-inner">
        <div className="page-heading">
          <span className="eyebrow">设置</span>
          <h1>接口、热键与本地数据</h1>
          <p>AI 接口只用于语境校音与释义；词典、摘抄和缓存都保存在这台电脑上。</p>
        </div>

        <form
          className="settings-form"
          onSubmit={(e) => {
            e.preventDefault();
            void handleSave();
          }}
        >
          <section className="settings-card">
            <div className="settings-card-head">
              <div className="settings-icon">
                <Icon name="sparkles" size={19} />
              </div>
              <div>
                <h2>AI 接口</h2>
                <p>兼容 OpenAI Chat Completions 格式的服务，如 DeepSeek、通义千问、OpenAI 等。</p>
              </div>
              <span className={`status-pill ${settings.has_api_key ? "ok" : "warn"}`}>
                {settings.has_api_key ? "已配置密钥" : "未配置密钥"}
              </span>
            </div>

            <div className="form-grid two">
              <label className="field">
                <span>接口地址 Base URL</span>
                <input
                  value={baseUrl}
                  onChange={(e) => editAiField(setBaseUrl)(e.target.value)}
                  placeholder="https://api.deepseek.com/v1"
                  spellCheck={false}
                  autoComplete="off"
                />
                <small>一般以 /v1 结尾，程序会自动补全 /chat/completions。</small>
              </label>
              <label className="field">
                <span>模型名称</span>
                <input
                  value={model}
                  onChange={(e) => editAiField(setModel)(e.target.value)}
                  placeholder="deepseek-chat"
                  spellCheck={false}
                  autoComplete="off"
                />
                <small>需要支持 JSON 输出效果较好的对话模型。</small>
              </label>
            </div>

            <label className="field">
              <span>API Key</span>
              <div className="key-input-wrap">
                <input
                  type={showKey ? "text" : "password"}
                  value={apiKey}
                  onChange={(e) => editAiField(setApiKey)(e.target.value)}
                  placeholder={
                    settings.has_api_key ? "已安全保存，留空则保持不变" : "粘贴你的 API Key"
                  }
                  spellCheck={false}
                  autoComplete="off"
                />
                <button
                  type="button"
                  className="key-toggle"
                  onClick={() => setShowKey((v) => !v)}
                >
                  {showKey ? "隐藏" : "显示"}
                </button>
              </div>
              <small>
                <Icon name="shield" size={13} /> 密钥通过 Windows DPAPI 加密后保存在本机，不写入日志，也不会随摘抄导出。
              </small>
            </label>

            {settings.has_api_key && (
              <div className="key-actions">
                <button
                  type="button"
                  className={`text-btn danger-text${clearArmed ? " armed" : ""}`}
                  onClick={() => void handleClearKey()}
                >
                  {clearArmed ? "再点一次确认清除密钥" : "清除已保存的 API Key"}
                </button>
              </div>
            )}

            <div className="ai-test-row">
              <button
                type="button"
                className="btn ghost"
                onClick={() => void handleTest()}
                disabled={testing}
                title="用上方当前填写的接口配置发送一次最小请求，无需先保存"
              >
                {testing ? (
                  <>
                    <span className="mini-spinner" /> 测试中…
                  </>
                ) : (
                  <>
                    <Icon name="refresh" size={15} /> 测试连接
                  </>
                )}
              </button>
              <span className="ai-test-hint">直接使用上方当前填写的内容测试，无需先保存。</span>
            </div>
            {testResult && (
              <div className={`banner ${testResult.ok ? "success" : "error"} ai-test-banner`}>
                <Icon name={testResult.ok ? "check" : "alert"} size={16} />
                <span>{testResult.message}</span>
              </div>
            )}
          </section>

          <section className="settings-card">
            <div className="settings-card-head">
              <div className="settings-icon warm">
                <Icon name="pen" size={19} />
              </div>
              <div>
                <h2>划词热键</h2>
                <p>在任意本地软件中选中文字后，按下这个热键即可弹出注音浮窗。</p>
              </div>
            </div>
            <div className="form-grid two">
              <label className="field">
                <span>全局热键</span>
                <input
                  value={hotkey}
                  onChange={(e) => setHotkey(e.target.value)}
                  placeholder="Alt+Q"
                  spellCheck={false}
                  autoComplete="off"
                />
                <small>例如 Alt+Q、Ctrl+Alt+Q、Alt+Shift+D。若与其他软件冲突，换一个组合即可。</small>
              </label>
              <div className="hotkey-preview">
                <span>当前组合</span>
                <div>
                  {hotkey
                    .split("+")
                    .map((p) => p.trim())
                    .filter(Boolean)
                    .map((p, i) => (
                      <kbd key={i}>{p}</kbd>
                    ))}
                </div>
              </div>
            </div>
          </section>

          <section className="settings-card">
            <div className="settings-card-head">
              <div className="settings-icon green">
                <Icon name="book" size={19} />
              </div>
              <div>
                <h2>一键注音写入格式</h2>
                <p>
                  在浮窗点击“一键注音”时，把注音后的文本写回当前编辑器选区。ArcMD 会自动保存到 Markdown
                  文件；VS Code 等编辑器请按 Ctrl+S 保存。
                </p>
              </div>
            </div>
            <div className="format-options" role="radiogroup" aria-label="注音写入格式">
              <label className={`format-option${annotationFormat === "paren" ? " active" : ""}`}>
                <input
                  type="radio"
                  name="annotation-format"
                  value="paren"
                  checked={annotationFormat === "paren"}
                  onChange={() => setAnnotationFormat("paren")}
                />
                <span className="format-radio" aria-hidden="true" />
                <span className="format-body">
                  <strong>括号拼音 · 推荐</strong>
                  <code>学（xué）而（ér）时（shí）习（xí）之（zhī）</code>
                  <small>任何 Markdown 编辑器都能直接阅读，ArcMD 中显示效果最好。</small>
                </span>
              </label>
              <label className={`format-option${annotationFormat === "ruby" ? " active" : ""}`}>
                <input
                  type="radio"
                  name="annotation-format"
                  value="ruby"
                  checked={annotationFormat === "ruby"}
                  onChange={() => setAnnotationFormat("ruby")}
                />
                <span className="format-radio" aria-hidden="true" />
                <span className="format-body">
                  <strong>Ruby 标签 · 拼音在字上方</strong>
                  <code>&lt;ruby&gt;学&lt;rt&gt;xué&lt;/rt&gt;&lt;/ruby&gt;…</code>
                  <small>
                    适合支持内联 HTML 的 Markdown 阅读器（如 Obsidian、Typora 预览、GitHub、Markdown
                    Preview Enhanced）；ArcMD 原生编辑器会把标签显示为源码。
                  </small>
                </span>
              </label>
            </div>
          </section>

          {formError && (
            <div className="banner error">
              <Icon name="alert" size={16} />
              <span>{formError}</span>
            </div>
          )}
          <div className="settings-actions">
            {dirty ? (
              <span className="dirty-hint">
                <span className="dot-warm" /> 有未保存的修改
              </span>
            ) : (
              <span className="muted small-text">修改后请保存，热键会立即重新注册。</span>
            )}
            <div className="settings-action-buttons">
              <button type="submit" className="btn primary" disabled={saving}>
                {saving ? (
                  <>
                    <span className="mini-spinner light" /> 保存中…
                  </>
                ) : (
                  <>
                    <Icon name="save" size={15} /> 保存设置
                  </>
                )}
              </button>
            </div>
          </div>
        </form>

        <div className="settings-info-grid">
          <section className="info-card">
            <div className="info-card-head">
              <Icon name="shield" size={18} />
              <h3>数据与隐私</h3>
            </div>
            <ul>
              <li>划词时只把选中的文字、前后文和词典候选读音发送给 AI 接口，不会上传整本书或摘抄本。</li>
              <li>API Key 使用 Windows 数据保护接口（DPAPI）加密，仅当前 Windows 用户可解密。</li>
              <li>
                摘抄、缓存与配置保存在本机：
                <code className="path-code">{settings.data_dir}</code>
              </li>
              <li>取词优先读取系统选区；失败时模拟 Ctrl+C，并尽量还原原来的文本剪贴板。</li>
            </ul>
          </section>
          <section className="info-card">
            <div className="info-card-head">
              <Icon name="book" size={18} />
              <h3>词典与版权</h3>
            </div>
            <ul>
              <li>
                本地词典来源：{settings.dict_source}。其中《重編國語辭典修訂本》以 CC BY-ND 3.0 TW 授权发布，本工具原文照录并注明来源。
              </li>
              <li>Unihan 数据采用 Unicode License v3，用于冷僻字读音与字形兜底。</li>
              <li>AI 生成内容可能存在错误，古文读音与释义请以权威辞书和教材为准。</li>
            </ul>
          </section>
        </div>

        <div className="settings-foot">
          <span>笺注 v0.1.11</span>
          <span>本地优先 · 古汉语精读工具</span>
        </div>
      </div>
    </div>
  );
}
