import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { listen } from "@tauri-apps/api/event";
import { api, errorMessage } from "../api";
import type {
  Excerpt,
  ExcerptSummary,
  LocalLookup,
  PublicSettings,
} from "../types";
import { buildExcerptMarkdown, hotkeyParts, snippet } from "../utils";
import { Icon } from "./Icon";
import { LookupView } from "./LookupView";

function formatStamp(ts: string): string {
  // stored as "YYYY-MM-DD HH:MM:SS"
  if (ts.length >= 16) return ts.slice(5, 16);
  return ts;
}

function HotkeyChips({ hotkey }: { hotkey: string }) {
  return (
    <span className="key-combo">
      {hotkeyParts(hotkey).map((k, i) => (
        <kbd key={i}>{k}</kbd>
      ))}
    </span>
  );
}

function ExcerptDetail({
  excerpt,
  local,
  localLoading,
  notify,
  onDeleted,
}: {
  excerpt: Excerpt;
  local: LocalLookup | null;
  localLoading: boolean;
  notify: (msg: string) => void;
  onDeleted: (id: number) => void;
}) {
  const [sourceTitle, setSourceTitle] = useState(excerpt.source_title);
  const [sourceLocator, setSourceLocator] = useState(excerpt.source_locator);
  const [tags, setTags] = useState(excerpt.tags);
  const [note, setNote] = useState(excerpt.note);
  const [saving, setSaving] = useState(false);
  const [deleteArmed, setDeleteArmed] = useState(false);
  const [copied, setCopied] = useState(false);
  const [deleting, setDeleting] = useState(false);

  const dirty =
    sourceTitle !== excerpt.source_title ||
    sourceLocator !== excerpt.source_locator ||
    tags !== excerpt.tags ||
    note !== excerpt.note;

  const handleSaveMeta = async () => {
    if (!dirty || saving) return;
    setSaving(true);
    try {
      await api.updateExcerpt({
        id: excerpt.id,
        source_title: sourceTitle,
        source_locator: sourceLocator,
        tags,
        note,
      });
      notify("出处与笔记已保存");
    } catch (e) {
      notify(errorMessage(e));
    } finally {
      setSaving(false);
    }
  };

  const handleDelete = async () => {
    if (!deleteArmed) {
      setDeleteArmed(true);
      window.setTimeout(() => setDeleteArmed(false), 3200);
      return;
    }
    setDeleting(true);
    try {
      await api.deleteExcerpt(excerpt.id);
      onDeleted(excerpt.id);
      notify("已删除这条摘抄");
    } catch (e) {
      notify(errorMessage(e));
      setDeleteArmed(false);
    } finally {
      setDeleting(false);
    }
  };

  const handleCopy = async () => {
    try {
      const md = buildExcerptMarkdown({
        text: excerpt.text,
        context: excerpt.context,
        local,
        analysis: excerpt.analysis,
        sourceApp: excerpt.source_app,
        windowTitle: excerpt.window_title,
        sourceTitle,
        sourceLocator,
        tags,
        note,
        createdAt: excerpt.created_at,
      });
      await api.copyText(md);
      setCopied(true);
      window.setTimeout(() => setCopied(false), 1800);
    } catch (e) {
      notify(errorMessage(e));
    }
  };

  const heading = sourceTitle.trim() || "未命名摘抄";

  return (
    <div className="detail-pane">
      <div className="detail-topbar">
        <span className="crumb">
          <Icon name="book" size={15} /> 摘抄详情
        </span>
        <div className="detail-actions">
          <button type="button" className="btn ghost small" onClick={() => void handleCopy()}>
            <Icon name={copied ? "check" : "copy"} size={15} />
            {copied ? "已复制" : "复制 Markdown"}
          </button>
          <button
            type="button"
            className={`btn ghost small danger${deleteArmed ? " armed" : ""}`}
            onClick={() => void handleDelete()}
            disabled={deleting}
          >
            <Icon name="trash" size={15} />
            {deleting ? "删除中…" : deleteArmed ? "再点一次确认删除" : "删除"}
          </button>
        </div>
      </div>

      <div className="detail-scroll">
        <div className="detail-heading">
          <h1>{heading}</h1>
          <div className="detail-meta">
            {excerpt.source_app && <span>取自 {excerpt.source_app}</span>}
            {excerpt.window_title && excerpt.source_app !== excerpt.window_title && (
              <span title={excerpt.window_title}>窗口：{snippet(excerpt.window_title, 36)}</span>
            )}
            <span>摘抄于 {excerpt.created_at}</span>
            {excerpt.analysis?.model && <span>AI · {excerpt.analysis.model}</span>}
          </div>
        </div>

        {!excerpt.analysis && !localLoading && (
          <div className="banner info">
            <Icon name="info" size={16} />
            <span>这条摘抄保存时没有生成 AI 解读，下面只显示本地词典内容。</span>
          </div>
        )}

        {localLoading && !local ? (
          <div className="lookup-skeleton">
            <div className="skeleton-line wide" />
            <div className="skeleton-char-row">
              {Array.from({ length: 10 }).map((_, i) => (
                <div key={i} className="skeleton-char" />
              ))}
            </div>
            <p className="muted small-text">正在加载注音与解读…</p>
          </div>
        ) : (
          <LookupView
            text={excerpt.text}
            context={excerpt.context}
            local={local}
            analysis={excerpt.analysis}
            captureNote={null}
          />
        )}

        <section className="meta-editor">
          <div className="section-head">
            <h3>
              <span className="section-mark amber" />
              出处与笔记
            </h3>
            <span className="section-note">仅保存在本机</span>
          </div>
          <div className="form-grid two">
            <label className="field">
              <span>书名 / 篇名</span>
              <input
                value={sourceTitle}
                onChange={(e) => setSourceTitle(e.target.value)}
                placeholder="如：《论语·学而》"
              />
            </label>
            <label className="field">
              <span>位置</span>
              <input
                value={sourceLocator}
                onChange={(e) => setSourceLocator(e.target.value)}
                placeholder="如：学而篇第一 / 第 12 页"
              />
            </label>
          </div>
          <label className="field">
            <span>标签</span>
            <input
              value={tags}
              onChange={(e) => setTags(e.target.value)}
              placeholder="用顿号或逗号分隔，如：通假字、论语、虚词"
            />
          </label>
          <label className="field">
            <span>我的笔记</span>
            <textarea
              value={note}
              onChange={(e) => setNote(e.target.value)}
              rows={4}
              placeholder="记下自己的理解、疑问或联想…"
            />
          </label>
          <div className="meta-actions">
            <button
              type="button"
              className="btn primary"
              onClick={() => void handleSaveMeta()}
              disabled={!dirty || saving}
            >
              {saving ? (
                <>
                  <span className="mini-spinner light" /> 保存中…
                </>
              ) : (
                <>
                  <Icon name="save" size={15} /> 保存修改
                </>
              )}
            </button>
            {dirty && (
              <button
                type="button"
                className="btn ghost"
                onClick={() => {
                  setSourceTitle(excerpt.source_title);
                  setSourceLocator(excerpt.source_locator);
                  setTags(excerpt.tags);
                  setNote(excerpt.note);
                }}
              >
                还原
              </button>
            )}
            <span className="meta-updated">最后修改：{excerpt.updated_at}</span>
          </div>
        </section>
      </div>
    </div>
  );
}

export function Notebook({
  settings,
  notify,
  onGoStudy,
}: {
  settings: PublicSettings | null;
  notify: (msg: string) => void;
  onGoStudy: () => void;
}) {
  const [query, setQuery] = useState("");
  const [list, setList] = useState<ExcerptSummary[]>([]);
  const [listLoading, setListLoading] = useState(true);
  const [selectedId, setSelectedId] = useState<number | null>(null);
  const [excerpt, setExcerpt] = useState<Excerpt | null>(null);
  const [local, setLocal] = useState<LocalLookup | null>(null);
  const [localLoading, setLocalLoading] = useState(false);
  const [detailError, setDetailError] = useState<string | null>(null);
  const [refreshTick, setRefreshTick] = useState(0);
  const listReqRef = useRef(0);
  const detailReqRef = useRef(0);
  const queryRef = useRef(query);
  queryRef.current = query;

  const loadList = useCallback(async (q: string, preferId?: number | null) => {
    const req = ++listReqRef.current;
    setListLoading(true);
    try {
      const data = await api.listExcerpts(q);
      if (req !== listReqRef.current) return;
      setList(data);
      setSelectedId((prev) => {
        const target = preferId !== undefined ? preferId : prev;
        if (target && data.some((d) => d.id === target)) return target;
        return data[0]?.id ?? null;
      });
    } catch (e) {
      if (req === listReqRef.current) notify(errorMessage(e));
    } finally {
      if (req === listReqRef.current) setListLoading(false);
    }
  }, [notify]);

  // Debounced search / initial load.
  useEffect(() => {
    const timer = window.setTimeout(() => {
      void loadList(query);
    }, query ? 180 : 0);
    return () => window.clearTimeout(timer);
  }, [query, loadList]);

  // React to saves/deletes from popup or elsewhere.
  useEffect(() => {
    let disposed = false;
    let unlisten: (() => void) | undefined;
    listen("excerpts-changed", () => {
      if (!disposed) {
        void loadList(queryRef.current);
        setRefreshTick((t) => t + 1);
      }
    }).then((u) => {
      if (disposed) u();
      else unlisten = u;
    });
    return () => {
      disposed = true;
      unlisten?.();
    };
  }, [loadList]);

  // Load selected excerpt + local lookup.
  useEffect(() => {
    if (selectedId == null) {
      setExcerpt(null);
      setLocal(null);
      setDetailError(null);
      return;
    }
    const req = ++detailReqRef.current;
    setDetailError(null);
    setLocalLoading(true);
    setExcerpt((prev) => (prev && prev.id === selectedId ? prev : null));
    setLocal(null);
    api
      .getExcerpt(selectedId)
      .then((ex) => {
        if (req !== detailReqRef.current) return;
        setExcerpt(ex);
        return api.localLookup(ex.text).then((l) => {
          if (req !== detailReqRef.current) return;
          setLocal(l);
        });
      })
      .catch((e) => {
        if (req === detailReqRef.current) setDetailError(errorMessage(e));
      })
      .finally(() => {
        if (req === detailReqRef.current) setLocalLoading(false);
      });
  }, [selectedId, refreshTick]);

  const handleDeleted = (id: number) => {
    setSelectedId((prev) => (prev === id ? null : prev));
    setExcerpt(null);
    void loadList(queryRef.current, null);
  };

  const hotkey = settings?.hotkey ?? "Alt+Q";
  const hasAny = list.length > 0;

  return (
    <div className="notebook-layout">
      <aside className="excerpt-sidebar">
        <div className="excerpt-sidebar-head">
          <div>
            <h2>我的摘抄</h2>
            <p>{hasAny ? `共 ${list.length} 条${query ? "匹配" : "摘抄"}` : "从一次划词开始"}</p>
          </div>
        </div>
        <div className="search-field">
          <Icon name="search" size={16} />
          <input
            value={query}
            onChange={(e) => setQuery(e.target.value)}
            placeholder="搜索原文、出处、标签或笔记"
            aria-label="搜索摘抄"
          />
          {query && (
            <button type="button" className="search-clear" onClick={() => setQuery("")} aria-label="清空搜索">
              <Icon name="close" size={14} />
            </button>
          )}
        </div>

        <div className="excerpt-list">
          {listLoading && list.length === 0 && (
            <>
              {[0, 1, 2].map((i) => (
                <div key={i} className="excerpt-item skeleton-item">
                  <div className="skeleton-line" style={{ width: "45%" }} />
                  <div className="skeleton-line" style={{ width: "92%" }} />
                  <div className="skeleton-line" style={{ width: "70%" }} />
                </div>
              ))}
            </>
          )}
          {!listLoading && !hasAny && (
            <div className="excerpt-empty">
              {query ? (
                <>
                  <Icon name="search" size={24} />
                  <p>没有找到匹配「{snippet(query, 16)}」的摘抄</p>
                  <button type="button" className="text-btn" onClick={() => setQuery("")}>
                    清空搜索
                  </button>
                </>
              ) : (
                <>
                  <div className="empty-seal small">抄</div>
                  <p>还没有摘抄</p>
                  <span>
                    在阅读器里选中古文后按 <kbd>{hotkey}</kbd>，浮窗里点“保存摘抄”即可收入这里。
                  </span>
                </>
              )}
            </div>
          )}
          {list.map((item) => (
            <button
              key={item.id}
              type="button"
              className={`excerpt-item${selectedId === item.id ? " active" : ""}`}
              onClick={() => setSelectedId(item.id)}
            >
              <div className="excerpt-item-top">
                <span className="excerpt-item-title">
                  {item.source_title.trim() || item.source_app || "未命名摘抄"}
                </span>
                <span className="excerpt-item-time">{formatStamp(item.updated_at)}</span>
              </div>
              <p className="excerpt-item-text">{snippet(item.text, 48)}</p>
              <div className="excerpt-item-meta">
                {item.source_locator && <span>{snippet(item.source_locator, 16)}</span>}
                {item.tags && <span className="tag-inline">{snippet(item.tags, 18)}</span>}
                {item.has_analysis ? (
                  <span className="dot-ai">AI 解读</span>
                ) : (
                  <span className="dot-local">本地词典</span>
                )}
              </div>
            </button>
          ))}
        </div>
        <div className="sidebar-tip">
          <Icon name="feather" size={16} />
          <div>
            <strong>继续精读</strong>
            <span>
              选中文字后按 <kbd>{hotkey}</kbd> 随时查词
            </span>
          </div>
        </div>
      </aside>

      <main className="notebook-main">
        {detailError && (
          <div className="center-state">
            <Icon name="alert" size={28} />
            <h3>读取摘抄失败</h3>
            <p>{detailError}</p>
          </div>
        )}
        {!detailError && excerpt && (
          <ExcerptDetail
            key={excerpt.id}
            excerpt={excerpt}
            local={local}
            localLoading={localLoading}
            notify={notify}
            onDeleted={handleDeleted}
          />
        )}
        {!detailError && !excerpt && !listLoading && !localLoading && (
          <div className="center-state">
            <div className="empty-seal">笺</div>
            <h3>{hasAny ? "从左侧选择一条摘抄" : "把读到的句子留下来"}</h3>
            <p>
              {hasAny
                ? "选中左侧摘抄，即可重新查看逐字拼音、语境解读与词典释义。"
                : "在 Readest、Reeden、WPS、Typora 或代码编辑器中选中古文，按热键即可生成带拼音的解读卡片，并保存到这里。"}
            </p>
            {!hasAny && (
              <div className="center-state-actions">
                <HotkeyChips hotkey={hotkey} />
                <button type="button" className="btn primary" onClick={onGoStudy}>
                  <Icon name="pen" size={15} /> 去精读页粘贴一段
                </button>
              </div>
            )}
          </div>
        )}
        {!detailError && !excerpt && (listLoading || localLoading) && (
          <div className="center-state">
            <span className="spinner dark" />
            <p>正在打开摘抄本…</p>
          </div>
        )}
      </main>
    </div>
  );
}
