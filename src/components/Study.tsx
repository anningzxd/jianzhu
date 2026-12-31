import { useRef, useState } from "react";
import { api, errorMessage } from "../api";
import type { Analysis, LocalLookup, PublicSettings } from "../types";
import { buildExcerptMarkdown, countHan } from "../utils";
import { Icon } from "./Icon";
import { LookupView } from "./LookupView";
import { RubyText } from "./RubyText";

const SAMPLE_TEXT =
  "学而时习之，不亦说乎？有朋自远方来，不亦乐乎？人不知而不愠，不亦君子乎？";

const HERO_READINGS = ["xué", "ér", "shí", "xí", "zhī", "bù", "yì", "yuè", "hū"];

export function Study({
  settings,
  notify,
  onGoSettings,
}: {
  settings: PublicSettings | null;
  notify: (msg: string) => void;
  onGoSettings: () => void;
}) {
  const [input, setInput] = useState("");
  const [activeText, setActiveText] = useState("");
  const [local, setLocal] = useState<LocalLookup | null>(null);
  const [analysis, setAnalysis] = useState<Analysis | null>(null);
  const [localLoading, setLocalLoading] = useState(false);
  const [aiLoading, setAiLoading] = useState(false);
  const [aiError, setAiError] = useState<string | null>(null);
  const [savedId, setSavedId] = useState<number | null>(null);
  const [saving, setSaving] = useState(false);
  const [copied, setCopied] = useState(false);
  const tokenRef = useRef(0);
  const activeTextRef = useRef("");
  const localRef = useRef<LocalLookup | null>(null);
  const analysisRef = useRef<Analysis | null>(null);
  activeTextRef.current = activeText;
  localRef.current = local;
  analysisRef.current = analysis;

  const submit = () => {
    const text = input.trim();
    if (!text) return;
    if (countHan(text) === 0) {
      notify("请输入包含汉字的古文片段");
      return;
    }
    const token = ++tokenRef.current;
    setActiveText(text);
    setLocal(null);
    setAnalysis(null);
    setAiError(null);
    setSavedId(null);
    setAiLoading(false);
    setCopied(false);

    setLocalLoading(true);
    api
      .localLookup(text)
      .then((l) => {
        if (tokenRef.current === token) setLocal(l);
      })
      .catch(() => {})
      .finally(() => {
        if (tokenRef.current === token) setLocalLoading(false);
      });

    setAiLoading(true);
    api
      .analyzeText(text, "", false)
      .then((a) => {
        if (tokenRef.current === token) setAnalysis(a);
      })
      .catch((e) => {
        if (tokenRef.current === token) setAiError(errorMessage(e));
      })
      .finally(() => {
        if (tokenRef.current === token) setAiLoading(false);
      });
  };

  const retryAI = () => {
    const text = activeTextRef.current;
    if (!text) return;
    const token = ++tokenRef.current;
    setAiError(null);
    setAiLoading(true);
    api
      .analyzeText(text, "", false)
      .then((a) => {
        if (tokenRef.current === token) setAnalysis(a);
      })
      .catch((e) => {
        if (tokenRef.current === token) setAiError(errorMessage(e));
      })
      .finally(() => {
        if (tokenRef.current === token) setAiLoading(false);
      });
  };

  const handleCopy = async () => {
    const text = activeTextRef.current;
    if (!text) return;
    try {
      const md = buildExcerptMarkdown({
        text,
        local: localRef.current,
        analysis: analysisRef.current,
      });
      await api.copyText(md);
      setCopied(true);
      window.setTimeout(() => setCopied(false), 1800);
    } catch (e) {
      notify(errorMessage(e));
    }
  };

  const handleSave = async () => {
    if (savedId) {
      await api.openMain("notebook");
      return;
    }
    const text = activeTextRef.current;
    if (!text || saving) return;
    setSaving(true);
    try {
      const id = await api.saveExcerpt({
        text,
        context: "",
        source_app: "精读页",
        window_title: "",
        source_title: "",
        source_locator: "",
        tags: "",
        note: "",
        analysis: analysisRef.current,
      });
      setSavedId(id);
      notify("已保存到摘抄本，可在“摘抄本”里补充出处与笔记");
    } catch (e) {
      notify(errorMessage(e));
    } finally {
      setSaving(false);
    }
  };

  const noKey = !!settings && !settings.has_api_key;
  const hanCount = countHan(input);

  return (
    <div className="study-page">
      <div className="study-inner">
        <div className="page-heading">
          <span className="eyebrow">精读 · 粘贴一段古文</span>
          <h1>逐字正音，按句意释义</h1>
          <p>把摘录的段落粘贴到下面，先看本地词典注音，再由 AI 结合语境校音、解词与串讲。</p>
        </div>

        <section className="composer">
          <textarea
            value={input}
            onChange={(e) => setInput(e.target.value)}
            onKeyDown={(e) => {
              if ((e.ctrlKey || e.metaKey) && e.key === "Enter") {
                e.preventDefault();
                submit();
              }
            }}
            placeholder="在这里粘贴古文段落，例如：学而时习之，不亦说乎？"
            rows={5}
            spellCheck={false}
            aria-label="古文输入框"
          />
          <div className="composer-bar">
            <div className="composer-meta">
              <span>{hanCount} 个汉字</span>
              <button type="button" className="text-btn" onClick={() => setInput(SAMPLE_TEXT)}>
                填入示例
              </button>
              {input && (
                <button
                  type="button"
                  className="text-btn muted"
                  onClick={() => {
                    setInput("");
                    tokenRef.current += 1;
                    setActiveText("");
                    setLocal(null);
                    setAnalysis(null);
                    setAiError(null);
                    setAiLoading(false);
                    setSavedId(null);
                  }}
                >
                  清空
                </button>
              )}
            </div>
            <div className="composer-actions">
              <span className="composer-hint">Ctrl + Enter</span>
              <button
                type="button"
                className="btn primary"
                onClick={submit}
                disabled={!input.trim() || aiLoading}
              >
                {aiLoading ? (
                  <>
                    <span className="mini-spinner light" /> 正在解读…
                  </>
                ) : (
                  <>
                    <Icon name="sparkles" size={16} /> 注音与解读
                  </>
                )}
              </button>
            </div>
          </div>
        </section>

        {noKey && (
          <div className="banner info study-key-banner">
            <Icon name="key" size={16} />
            <span>还没有配置 AI 接口：现在可以查看本地词典注音与释义，配置后 AI 会按句意校音和解读。</span>
            <button type="button" className="text-btn" onClick={onGoSettings}>
              去设置 <Icon name="arrowRight" size={14} />
            </button>
          </div>
        )}

        {!activeText ? (
          <section className="study-hero">
            <div className="hero-paper">
              <span className="eyebrow">示例 · 论语</span>
              <div className="hero-ruby">
                <RubyText text="学而时习之，不亦说乎？" readings={HERO_READINGS} size="lg" />
              </div>
              <p className="hero-caption">
                “说”通“悦”，在此读 <em>yuè</em>，不读 shuō。
              </p>
            </div>
            <div className="hero-features">
              <div className="feature">
                <div className="feature-icon">
                  <Icon name="sparkles" size={19} />
                </div>
                <div>
                  <strong>逐字拼音</strong>
                  <span>每个汉字上方标注带声调的拼音，多音字按语境校音。</span>
                </div>
              </div>
              <div className="feature">
                <div className="feature-icon warm">
                  <Icon name="book" size={19} />
                </div>
                <div>
                  <strong>语境释义</strong>
                  <span>AI 解词与串讲，配上本地词典原文，点击单字即可翻检。</span>
                </div>
              </div>
              <div className="feature">
                <div className="feature-icon green">
                  <Icon name="save" size={19} />
                </div>
                <div>
                  <strong>一键摘抄</strong>
                  <span>保存原文、注音与解读，随时重读，也可复制为 Markdown。</span>
                </div>
              </div>
            </div>
          </section>
        ) : (
          <section className="study-result">
            <div className="result-topbar">
              <span className="crumb">
                <Icon name="pen" size={15} /> 精读结果
              </span>
              <div className="detail-actions">
                <button
                  type="button"
                  className="btn ghost small"
                  onClick={() => void handleCopy()}
                  disabled={localLoading && !local && aiLoading}
                >
                  <Icon name={copied ? "check" : "copy"} size={15} />
                  {copied ? "已复制" : "复制 Markdown"}
                </button>
                <button
                  type="button"
                  className={`btn small ${savedId ? "primary saved" : "primary"}`}
                  onClick={() => void handleSave()}
                  disabled={saving || (!savedId && aiLoading)}
                >
                  {saving ? (
                    <>
                      <span className="mini-spinner light" /> 保存中…
                    </>
                  ) : savedId ? (
                    <>
                      <Icon name="check" size={15} /> 已保存 · 打开摘抄本
                    </>
                  ) : (
                    <>
                      <Icon name="save" size={15} /> 保存摘抄
                    </>
                  )}
                </button>
              </div>
            </div>
            {localLoading && !local ? (
              <div className="lookup-skeleton">
                <div className="skeleton-line wide" />
                <div className="skeleton-char-row">
                  {Array.from({ length: 12 }).map((_, i) => (
                    <div key={i} className="skeleton-char" />
                  ))}
                </div>
                <p className="muted small-text">正在翻检本地词典并生成注音…</p>
              </div>
            ) : (
              <LookupView
                text={activeText}
                local={local}
                analysis={analysis}
                aiLoading={aiLoading}
                aiError={aiError}
                onRetryAI={retryAI}
                onOpenSettings={onGoSettings}
              />
            )}
          </section>
        )}
      </div>
    </div>
  );
}
