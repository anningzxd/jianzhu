import { useCallback, useEffect, useRef, useState, type MouseEvent as ReactMouseEvent } from "react";
import { listen } from "@tauri-apps/api/event";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { api, errorMessage } from "../api";
import type { Analysis, AnnotationFormat, LocalLookup, LookupRequest } from "../types";
import { buildAnnotatedText, buildExcerptMarkdown, countHan, resolveReadings } from "../utils";
import { Icon } from "./Icon";
import { LookupView } from "./LookupView";

export function PopupApp() {
  const [req, setReq] = useState<LookupRequest | null>(null);
  const [local, setLocal] = useState<LocalLookup | null>(null);
  const [analysis, setAnalysis] = useState<Analysis | null>(null);
  const [localLoading, setLocalLoading] = useState(false);
  const [aiLoading, setAiLoading] = useState(false);
  const [aiError, setAiError] = useState<string | null>(null);
  const [saving, setSaving] = useState(false);
  const [savedId, setSavedId] = useState<number | null>(null);
  const [saveError, setSaveError] = useState<string | null>(null);
  const [copied, setCopied] = useState(false);
  const [annotationFormat, setAnnotationFormat] = useState<AnnotationFormat>("paren");
  const [annotating, setAnnotating] = useState(false);
  const [annotateError, setAnnotateError] = useState<string | null>(null);
  const [annotateArmed, setAnnotateArmed] = useState(false);
  const [annotateWarn, setAnnotateWarn] = useState<string | null>(null);
  const annotateArmTimerRef = useRef<number | null>(null);

  const tokenRef = useRef(0);
  const lastTsRef = useRef<number | null>(null);
  const reqRef = useRef<LookupRequest | null>(null);
  const localRef = useRef<LocalLookup | null>(null);
  const analysisRef = useRef<Analysis | null>(null);
  reqRef.current = req;
  localRef.current = local;
  analysisRef.current = analysis;

  const processRequest = useCallback((r: LookupRequest) => {
    if (lastTsRef.current === r.timestamp) return;
    lastTsRef.current = r.timestamp;
    const token = ++tokenRef.current;

    setReq(r);
    setLocal(null);
    setAnalysis(null);
    setAiError(null);
    setSavedId(null);
    setSaveError(null);
    setAiLoading(false);
    setLocalLoading(false);
    setCopied(false);
    setAnnotating(false);
    setAnnotateError(null);
    setAnnotateArmed(false);
    setAnnotateWarn(null);
    if (annotateArmTimerRef.current) {
      window.clearTimeout(annotateArmTimerRef.current);
      annotateArmTimerRef.current = null;
    }

    // Always read the latest annotation format from settings (it may have changed in the main window).
    api
      .getSettings()
      .then((s) => {
        if (tokenRef.current === token) {
          setAnnotationFormat(s.annotation_format === "ruby" ? "ruby" : "paren");
        }
      })
      .catch(() => {});

    if (!r.text.trim()) return;

    setLocalLoading(true);
    api
      .localLookup(r.text)
      .then((l) => {
        if (tokenRef.current === token) setLocal(l);
      })
      .catch(() => {
        /* local dictionary failures are non-fatal; AI can still answer */
      })
      .finally(() => {
        if (tokenRef.current === token) setLocalLoading(false);
      });

    setAiLoading(true);
    api
      .analyzeText(r.text, r.context, false)
      .then((a) => {
        if (tokenRef.current === token) setAnalysis(a);
      })
      .catch((e) => {
        if (tokenRef.current === token) setAiError(errorMessage(e));
      })
      .finally(() => {
        if (tokenRef.current === token) setAiLoading(false);
      });
  }, []);

  const retryAI = useCallback(() => {
    const r = reqRef.current;
    if (!r || !r.text.trim()) return;
    const token = ++tokenRef.current;
    setAiError(null);
    setAiLoading(true);
    api
      .analyzeText(r.text, r.context, false)
      .then((a) => {
        if (tokenRef.current === token) setAnalysis(a);
      })
      .catch((e) => {
        if (tokenRef.current === token) setAiError(errorMessage(e));
      })
      .finally(() => {
        if (tokenRef.current === token) setAiLoading(false);
      });
  }, []);

  useEffect(() => {
    let disposed = false;
    let unlisten: (() => void) | undefined;
    listen<LookupRequest>("lookup-request", (event) => {
      if (!disposed) processRequest(event.payload);
    }).then((u) => {
      if (disposed) u();
      else unlisten = u;
    });
    api
      .getPendingLookup()
      .then((r) => {
        if (!disposed && r) processRequest(r);
      })
      .catch(() => {});
    const onKeyDown = (e: KeyboardEvent) => {
      if (e.key === "Escape") {
        e.preventDefault();
        void api.hidePopup();
      }
    };
    window.addEventListener("keydown", onKeyDown);
    return () => {
      disposed = true;
      unlisten?.();
      window.removeEventListener("keydown", onKeyDown);
    };
  }, [processRequest]);

  const handleCopy = async () => {
    const r = reqRef.current;
    if (!r || !r.text.trim()) return;
    const md = buildExcerptMarkdown({
      text: r.text,
      context: r.context,
      local: localRef.current,
      analysis: analysisRef.current,
      sourceApp: r.source_app,
      windowTitle: r.window_title,
    });
    try {
      await api.copyText(md);
      setCopied(true);
      window.setTimeout(() => setCopied(false), 1800);
    } catch (e) {
      setSaveError(errorMessage(e));
    }
  };

  const handleSaveOrOpen = async () => {
    if (savedId) {
      await api.openMain("notebook");
      return;
    }
    const r = reqRef.current;
    if (!r || !r.text.trim() || saving) return;
    setSaving(true);
    setSaveError(null);
    try {
      const id = await api.saveExcerpt({
        text: r.text,
        context: r.context,
        source_app: r.source_app,
        window_title: r.window_title,
        source_title: "",
        source_locator: "",
        tags: "",
        note: "",
        analysis: analysisRef.current,
      });
      setSavedId(id);
    } catch (e) {
      setSaveError(errorMessage(e));
    } finally {
      setSaving(false);
    }
  };

  const handleAnnotate = async () => {
    const r = reqRef.current;
    if (!r || !r.text.trim() || !r.can_replace || annotating || aiLoading) return;
    const ruby = resolveReadings(r.text, localRef.current, analysisRef.current);
    const readings = ruby.readings;
    if (!readings.some((p) => p && p.trim().length > 0)) {
      setAnnotateError("还没有可用的读音，无法注音。请稍候或点击单字查看本地词典。");
      return;
    }
    const localAmbiguous = ruby.mode !== "ai" && ruby.ambiguous.some(Boolean);
    if (localAmbiguous && !annotateArmed) {
      // Local dictionary readings can pick the wrong tone for polyphonic characters
      // (e.g. 说 in 不亦说乎). Require a second click unless AI provided contextual readings.
      setAnnotateArmed(true);
      setAnnotateError(null);
      setAnnotateWarn(
        "当前是本地词典首选读音（未经 AI 按语境校音），多音字可能注错。确认按这些读音写入请再点一次“一键注音”；建议先在设置中配置 AI 接口。",
      );
      if (annotateArmTimerRef.current) window.clearTimeout(annotateArmTimerRef.current);
      annotateArmTimerRef.current = window.setTimeout(() => {
        setAnnotateArmed(false);
        setAnnotateWarn(null);
      }, 9000);
      return;
    }
    setAnnotateArmed(false);
    setAnnotateWarn(null);
    if (annotateArmTimerRef.current) {
      window.clearTimeout(annotateArmTimerRef.current);
      annotateArmTimerRef.current = null;
    }
    const raw = r.raw_text && countHan(r.raw_text) === countHan(r.text) ? r.raw_text : r.text;
    const annotated = buildAnnotatedText(raw, readings, annotationFormat);
    setAnnotating(true);
    setAnnotateError(null);
    try {
      // The backend hides this popup, focuses the original window, pastes the annotated text
      // over the still-active selection, and restores the previous clipboard text.
      await api.annotateSelection(annotated, r.timestamp);
    } catch (e) {
      setAnnotateError(errorMessage(e));
    } finally {
      setAnnotating(false);
    }
  };

  const hasText = !!req && !!req.text.trim();
  const hanCount = hasText && req ? countHan(req.text) : 0;
  const canAct = hanCount > 0;
  const previewRuby = req && hasText ? resolveReadings(req.text, local, analysis) : null;
  const previewReadings = previewRuby?.readings ?? [];
  const hasAnyReading = previewReadings.some((p) => p && p.trim().length > 0);
  const localAmbiguous =
    !!previewRuby && previewRuby.mode !== "ai" && previewRuby.ambiguous.some(Boolean);
  const annotateDisabled =
    !req?.can_replace || !canAct || aiLoading || annotating || !hasAnyReading;
  const annotateTitle = !req?.can_replace
    ? "请先在 ArcMD/编辑器中选中文字再按热键；剪贴板直接查询或超长选区不支持写回"
    : aiLoading
      ? "AI 正在按句意校音，请稍候…"
      : !hasAnyReading
        ? "没有可用的读音"
        : localAmbiguous
          ? "尚未按语境校音：将按本地词典首选读音写入（多音字可能不准），点击后需再次确认；配置 AI 后可精确校音"
          : annotationFormat === "ruby"
            ? "把选中的文字替换为带 <ruby> 注音的 Markdown（ArcMD 会自动保存）"
            : "把选中的文字替换为带括号拼音的 Markdown（ArcMD 会自动保存）";

  const handleHeaderMouseDown = (e: ReactMouseEvent<HTMLElement>) => {
    if (e.button !== 0) return;
    const target = e.target as HTMLElement;
    if (target.closest("button")) return;
    e.preventDefault();
    void getCurrentWindow().startDragging();
  };

  return (
    <div className="popup-shell">
      <div className="popup-card">
        <header
          className="popup-header"
          onMouseDown={handleHeaderMouseDown}
          title="按住标题栏可拖动浮窗"
        >
          <div className="popup-brand">
            <span className="seal-mark small">注</span>
            <div className="popup-title-wrap">
              <span className="popup-title">古文注音</span>
              {req?.source_app && (
                <span className="source-pill" title={req.window_title || req.source_app}>
                  {req.method === "clipboard" ? "剪贴板" : req.method === "uia" ? "直读" : "取词"} ·{" "}
                  {req.source_app}
                </span>
              )}
            </div>
          </div>
          <div className="popup-header-right">
            <span className="drag-grip" aria-hidden="true">
              <i />
              <i />
              <i />
              <i />
              <i />
              <i />
            </span>
            <button
              type="button"
              className="icon-btn"
              onClick={() => void api.hidePopup()}
              title="关闭（Esc）"
              aria-label="关闭"
            >
              <Icon name="close" size={18} />
            </button>
          </div>
        </header>

        {!req ? (
          <div className="popup-empty">
            <div className="empty-seal">注</div>
            <h2>准备就绪</h2>
            <p>在阅读器中选中古文，按下热键即可划词注音。</p>
          </div>
        ) : !hasText ? (
          <div className="popup-error-state">
            <div className="error-orb">
              <Icon name="search" size={28} />
            </div>
            <h2>没有取到选中的文字</h2>
            <p className="error-lead">{req.warning || "请先选中一段文字。"}</p>
            <ul className="tip-list">
              <li>
                <strong>ArcMD：</strong>先点回正文，用鼠标拖选文字（出现选区高亮），再直接按 Alt+Q。浮窗打开时再按
                Alt+Q 不会重新取词；请关闭本浮窗，或在正文里重新拖选后再按。
              </li>
              <li>在 Readest、Reeden、WPS、Typora 或编辑器中先拖选一个分句或词语，再按热键。</li>
              <li>如果选中的是单个字，改选整句能让 AI 判断更准确。</li>
              <li>Reeden 需要在设置中开启“Ctrl+C 复制选中文本”；管理员权限软件需要同样以管理员身份运行本工具。</li>
              <li>也可以先在阅读器中手动复制，再点下面的“改查剪贴板文字”。</li>
            </ul>
            <div className="error-actions">
              <button type="button" className="btn primary" onClick={() => void api.hidePopup()}>
                <Icon name="pen" size={16} /> 关闭并重新选择
              </button>
              <button type="button" className="btn ghost" onClick={() => void api.lookupClipboard()}>
                <Icon name="copy" size={15} /> 改查剪贴板文字
              </button>
            </div>
            <button
              type="button"
              className="text-btn error-notebook-link"
              onClick={() => void api.openMain("notebook")}
            >
              打开摘抄本
            </button>
          </div>
        ) : (
          <>
            <div className="popup-scroll">
              {localLoading && !local ? (
                <div className="lookup-skeleton">
                  <div className="skeleton-line wide" />
                  <div className="skeleton-char-row">
                    {Array.from({ length: 9 }).map((_, i) => (
                      <div key={i} className="skeleton-char" />
                    ))}
                  </div>
                  <p className="muted small-text">正在翻检本地词典并生成注音…</p>
                </div>
              ) : (
                <LookupView
                  text={req.text}
                  context={req.context}
                  local={local}
                  analysis={analysis}
                  aiLoading={aiLoading}
                  aiError={aiError}
                  captureNote={req.warning}
                  contextTip={
                    canAct && !req.context.trim() && hanCount <= 12
                      ? "未获取到所在句子：只选单字或短词时，多音字与义项容易判偏；改选整句再按热键会更准确。"
                      : null
                  }
                  onRetryAI={retryAI}
                  onOpenSettings={() => void api.openMain("settings")}
                />
              )}
            </div>
            <footer className="popup-footer">
              {(saveError || annotateError) && (
                <div className="popup-save-error">{annotateError || saveError}</div>
              )}
              {!annotateError && annotateWarn && (
                <div className="popup-annotate-warn">{annotateWarn}</div>
              )}
              <div className="popup-footer-row">
                <span className="footer-hint">
                  <kbd>Esc</kbd> 关闭
                </span>
                <div className="footer-actions">
                  <button
                    type="button"
                    className="btn ghost"
                    onClick={() => void handleCopy()}
                    disabled={!canAct || (!local && !analysis && aiLoading)}
                    title="复制带拼音的 Markdown 到剪贴板"
                  >
                    <Icon name={copied ? "check" : "copy"} size={15} />
                    {copied ? "已复制" : "复制"}
                  </button>
                  <button
                    type="button"
                    className={`btn ghost${savedId ? " saved" : ""}`}
                    onClick={() => void handleSaveOrOpen()}
                    disabled={saving || (!savedId && (aiLoading || !canAct))}
                    title={savedId ? "打开摘抄本" : "把这条古文与解读保存到本地摘抄本"}
                  >
                    {saving ? (
                      <>
                        <span className="mini-spinner" /> 保存中…
                      </>
                    ) : savedId ? (
                      <>
                        <Icon name="check" size={15} /> 查看摘抄
                      </>
                    ) : (
                      <>
                        <Icon name="save" size={15} /> 保存摘抄
                      </>
                    )}
                  </button>
                  <button
                    type="button"
                    className="btn primary"
                    onClick={() => void handleAnnotate()}
                    disabled={annotateDisabled}
                    title={annotateTitle}
                  >
                    {annotating ? (
                      <>
                        <span className="mini-spinner light" /> 写入中…
                      </>
                    ) : (
                      <>
                        <Icon name="pen" size={15} /> 一键注音
                      </>
                    )}
                  </button>
                </div>
              </div>
            </footer>
          </>
        )}
      </div>
    </div>
  );
}
