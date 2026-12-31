import { useEffect, useMemo, useState } from "react";
import { api, errorMessage } from "../api";
import type { AiTerm, Analysis, CharDetail, Definition, Heteronym, LocalLookup } from "../types";
import { countHan, resolveReadings } from "../utils";
import { Icon } from "./Icon";
import { RubyText } from "./RubyText";

interface LookupViewProps {
  text: string;
  context?: string;
  local: LocalLookup | null;
  analysis: Analysis | null;
  aiLoading?: boolean;
  aiError?: string | null;
  captureNote?: string | null;
  contextTip?: string | null;
  onRetryAI?: () => void;
  onOpenSettings?: () => void;
}

function tagClass(tag: string): string {
  if (["通假字", "词类活用", "古今异义"].includes(tag)) return "tag-special";
  if (["人名", "地名"].includes(tag)) return "tag-name";
  if (tag === "虚词") return "tag-function";
  return "tag-neutral";
}

function TermCards({ terms, activeChar }: { terms: AiTerm[]; activeChar?: string }) {
  return (
    <div className="term-list">
      {terms.map((t, i) => (
        <article
          key={`${t.term}-${i}`}
          className={`term-card${activeChar && t.term.includes(activeChar) ? " related" : ""}`}
        >
          <div className="term-head">
            <span className="term-word">{t.term}</span>
            {t.pinyin && <span className="term-py">{t.pinyin}</span>}
            {t.tag && <span className={`tag ${tagClass(t.tag)}`}>{t.tag}</span>}
          </div>
          <p className="term-meaning">{t.meaning}</p>
          {t.note && <p className="term-note">{t.note}</p>}
        </article>
      ))}
    </div>
  );
}

function DefinitionList({
  definition,
  showAll,
  defIndex,
}: {
  definition: Definition;
  showAll: boolean;
  defIndex: number;
}) {
  const examples = (definition.example ?? []).slice(0, showAll ? 3 : 0);
  const quotes = (definition.quote ?? []).slice(0, showAll ? 2 : 0);
  return (
    <li className="def-item">
      <div className="def-line">
        <span className="def-num">{defIndex}.</span>
        <span className="def-text">{definition.def}</span>
        {definition.type && <span className="pos">{definition.type}</span>}
      </div>
      {examples.map((ex, i) => (
        <div key={`e${i}`} className="def-example">
          例：{ex}
        </div>
      ))}
      {quotes.map((q, i) => (
        <div key={`q${i}`} className="def-quote">
          书证：{q}
        </div>
      ))}
    </li>
  );
}

function HeteronymBlock({
  h,
  showAll,
  forceAll,
}: {
  h: Heteronym;
  showAll: boolean;
  forceAll?: boolean;
}) {
  const defs = h.definitions ?? [];
  const limit = showAll || forceAll ? defs.length : 4;
  const shown = defs.slice(0, limit);
  return (
    <div className="heteronym">
      <div className="heteronym-head">
        <span className="heteronym-pinyin">{h.pinyin || "—"}</span>
        {h.bopomofo && <span className="heteronym-bopo">{h.bopomofo}</span>}
        <span className="heteronym-count">{defs.length} 个义项</span>
      </div>
      <ol className="def-list">
        {shown.map((d, i) => (
          <DefinitionList key={i} definition={d} defIndex={i + 1} showAll={showAll} />
        ))}
      </ol>
    </div>
  );
}

function CharFocusPanel({
  ch,
  hanIndex,
  rubyReading,
  rubyCandidates,
  aiReading,
  analysis,
  aiLoading,
  detail,
  detailLoading,
  detailError,
  onClose,
}: {
  ch: string;
  hanIndex: number;
  rubyReading: string;
  rubyCandidates: string[];
  aiReading: string | null;
  analysis: Analysis | null;
  aiLoading: boolean;
  detail: CharDetail | null;
  detailLoading: boolean;
  detailError: string | null;
  onClose: () => void;
}) {
  const [showAll, setShowAll] = useState(false);
  useEffect(() => {
    setShowAll(false);
  }, [ch, hanIndex]);

  const related = useMemo(
    () => (analysis ? analysis.terms.filter((t) => t.term.includes(ch)) : []),
    [analysis, ch],
  );
  const readings = useMemo(() => {
    const set = new Set<string>();
    if (rubyReading) set.add(rubyReading);
    rubyCandidates.forEach((r) => set.add(r));
    if (aiReading) set.add(aiReading);
    return Array.from(set);
  }, [rubyReading, rubyCandidates, aiReading]);

  const totalDefs = useMemo(
    () =>
      detail?.entries.reduce(
        (sum, e) => sum + e.heteronyms.reduce((s, h) => s + (h.definitions?.length ?? 0), 0),
        0,
      ) ?? 0,
    [detail],
  );

  return (
    <section className="focus-panel">
      <div className="focus-head">
        <div className="focus-char-wrap">
          <div className="focus-char">{ch}</div>
          <div className="focus-readings">
            {readings.length > 0 ? (
              readings.map((r) => (
                <span key={r} className={`reading-chip${r === aiReading ? " primary" : ""}`}>
                  {r}
                </span>
              ))
            ) : (
              <span className="muted">暂无读音线索</span>
            )}
            {aiReading && <span className="focus-source">AI 按语境定音</span>}
          </div>
        </div>
        <button type="button" className="ghost-btn small" onClick={onClose}>
          收起 <Icon name="close" size={14} />
        </button>
      </div>

      <div className="focus-block">
        <div className="focus-block-title">
          <Icon name="sparkles" size={15} /> 语境解读
        </div>
        {related.length > 0 ? (
          <TermCards terms={related} />
        ) : aiLoading ? (
          <p className="muted small-text">AI 正在解读这一句…</p>
        ) : analysis ? (
          <p className="muted small-text">AI 没有单独列出这个字，可参考下方本地词典释义。</p>
        ) : (
          <p className="muted small-text">配置 AI 接口后，会结合本句语境解释这个字。</p>
        )}
      </div>

      <div className="focus-block">
        <div className="focus-block-title">
          <Icon name="book" size={15} /> 本地词典
          <span className="focus-block-note">教育部《重編國語辭典修訂本》原文</span>
        </div>
        {detailLoading && <div className="dict-skeleton">正在翻检词典…</div>}
        {detailError && <div className="banner warn small-text">{detailError}</div>}
        {detail && (
          <>
            {detail.entries.length === 0 && !detail.unihan && (
              <p className="muted small-text">本地词典没有收录这个字。以上注音与释义请谨慎参考。</p>
            )}
            {detail.entries.map((entry, idx) => (
              <div key={`${entry.matched_char}-${idx}`} className="dict-entry">
                {detail.entries.length > 1 && (
                  <div className="dict-entry-head">
                    对应字：<span className="dict-matched-char">{entry.matched_char}</span>
                    {entry.matched_char !== ch && (
                      <span className="dict-entry-note">（简繁或异体对应）</span>
                    )}
                  </div>
                )}
                {entry.heteronyms.map((h, hi) => (
                  <HeteronymBlock
                    key={hi}
                    h={h}
                    showAll={showAll}
                    forceAll={entry.heteronyms.length === 1 && (h.definitions?.length ?? 0) <= 5}
                  />
                ))}
              </div>
            ))}
            {detail.unihan && detail.entries.length === 0 && (
              <div className="unihan-box">
                <div className="unihan-title">Unihan 字形库</div>
                {detail.unihan.pinyin.length > 0 && (
                  <div className="unihan-line">读音：{detail.unihan.pinyin.join(" / ")}</div>
                )}
                {detail.unihan.definition && (
                  <div className="unihan-line">英文释义：{detail.unihan.definition}</div>
                )}
              </div>
            )}
            {totalDefs > 4 && (
              <button
                type="button"
                className="text-btn show-all-btn"
                onClick={() => setShowAll((v) => !v)}
              >
                {showAll ? "收起多余义项与书证" : `展开全部 ${totalDefs} 个义项与书证`}
                <Icon
                  name="chevronDown"
                  size={14}
                  style={{ transform: showAll ? "rotate(180deg)" : undefined }}
                />
              </button>
            )}
            <p className="dict-footnote">
              词典原文为繁体，释义、书证均照录；点击上方其他字可继续查词。
            </p>
          </>
        )}
      </div>
    </section>
  );
}

export function LookupView({
  text,
  context = "",
  local,
  analysis,
  aiLoading = false,
  aiError = null,
  captureNote = null,
  contextTip = null,
  onRetryAI,
  onOpenSettings,
}: LookupViewProps) {
  const ruby = useMemo(() => resolveReadings(text, local, analysis), [text, local, analysis]);
  const [active, setActive] = useState<{ index: number; char: string } | null>(null);
  const [detail, setDetail] = useState<CharDetail | null>(null);
  const [detailLoading, setDetailLoading] = useState(false);
  const [detailError, setDetailError] = useState<string | null>(null);

  useEffect(() => {
    setActive(null);
  }, [text]);

  useEffect(() => {
    if (!active) {
      setDetail(null);
      setDetailError(null);
      setDetailLoading(false);
      return;
    }
    let cancelled = false;
    setDetail(null);
    setDetailError(null);
    setDetailLoading(true);
    api
      .lookupChar(active.char)
      .then((d) => {
        if (!cancelled) setDetail(d);
      })
      .catch((e) => {
        if (!cancelled) setDetailError(errorMessage(e));
      })
      .finally(() => {
        if (!cancelled) setDetailLoading(false);
      });
    return () => {
      cancelled = true;
    };
  }, [active]);

  const handleCharClick = (hanIndex: number, ch: string) => {
    if (active?.index === hanIndex) {
      setActive(null);
    } else {
      setActive({ index: hanIndex, char: ch });
    }
  };

  const aiReading = useMemo(() => {
    if (!active || !analysis?.annotation_ok) return null;
    return analysis.char_readings[active.index]?.pinyin ?? null;
  }, [active, analysis]);

  const hanTotal = countHan(text);
  const noKey = !!aiError && aiError.includes("尚未配置 AI 接口");
  const localTerms = local?.terms ?? [];
  const showLocalTerms = localTerms.length > 0 && (!analysis || analysis.terms.length === 0);
  const contextText = context?.trim() ?? "";
  const showContext = contextText.length > 0 && contextText !== text.trim();

  return (
    <div className="lookup-view">
      {captureNote && (
        <div className="banner info">
          <Icon name="info" size={16} />
          <span>{captureNote}</span>
        </div>
      )}
      {analysis?.warning && (
        <div className="banner warn">
          <Icon name="alert" size={16} />
          <span>{analysis.warning}</span>
        </div>
      )}

      <section className="ruby-card">
        <div className="ruby-head">
          <div className="ruby-head-left">
            <span className="eyebrow">原文注音</span>
            <span className={`mode-pill mode-${ruby.mode}`}>
              {ruby.mode === "ai"
                ? "AI 语境校音"
                : ruby.mode === "local"
                  ? "本地词典读音"
                  : "等待注音"}
            </span>
          </div>
          <span className="ruby-count">{hanTotal} 字</span>
        </div>
        <RubyText
          text={text}
          readings={ruby.readings}
          candidates={ruby.candidates}
          ambiguous={ruby.ambiguous}
          activeIndex={active?.index ?? null}
          onCharClick={handleCharClick}
          size="md"
        />
        <div className="ruby-foot">
          {ruby.mode === "ai" ? (
            <span className="ruby-foot-ai">
              <Icon name="sparkles" size={13} />
              已按句意定音{analysis?.cached ? " · 来自本地缓存" : ""}
            </span>
          ) : aiLoading ? (
            <span className="ruby-foot-loading">
              <span className="mini-spinner" />
              本地词典先给出候选读音，AI 正在按句意校音…
            </span>
          ) : (
            <span>
              {ruby.mode === "local"
                ? "多音字下方虚线表示有多个候选读音，可点击单字查看词典。"
                : "本地词典未收这些字，配置 AI 接口后可按语境推测读音。"}
            </span>
          )}
          {ruby.mode !== "ai" && aiLoading && (
            <span className="ruby-foot-sub">点击任意汉字可先查本地词典</span>
          )}
        </div>
      </section>

      {showContext && !active && (
        <details className="context-box">
          <summary>原文所在上下文（已用于语境判断，点击展开）</summary>
          <p>{contextText}</p>
        </details>
      )}

      {!showContext && contextTip && !active && <p className="context-tip">{contextTip}</p>}

      {active && (
        <CharFocusPanel
          ch={active.char}
          hanIndex={active.index}
          rubyReading={ruby.readings[active.index] ?? ""}
          rubyCandidates={ruby.candidates[active.index] ?? []}
          aiReading={aiReading}
          analysis={analysis}
          aiLoading={aiLoading}
          detail={detail}
          detailLoading={detailLoading}
          detailError={detailError}
          onClose={() => setActive(null)}
        />
      )}

      {aiLoading && !analysis && (
        <div className="ai-banner loading">
          <span className="spinner" />
          <div>
            <strong>AI 正在按句意定音、释义…</strong>
            <span>先参考上方本地读音，通常需要几秒钟。</span>
          </div>
        </div>
      )}

      {aiError && (
        <div className="ai-banner error">
          <Icon name="alert" size={18} />
          <div className="ai-banner-body">
            <strong>{noKey ? "尚未配置 AI 接口" : "AI 解读暂不可用"}</strong>
            <span>{aiError}</span>
            <div className="ai-banner-actions">
              {onOpenSettings && (
                <button type="button" className="text-btn" onClick={onOpenSettings}>
                  {noKey ? "去设置 API Key" : "打开设置"} <Icon name="arrowRight" size={14} />
                </button>
              )}
              {onRetryAI && !noKey && (
                <button type="button" className="text-btn" onClick={onRetryAI}>
                  <Icon name="refresh" size={14} /> 重试
                </button>
              )}
            </div>
          </div>
        </div>
      )}

      {analysis && analysis.terms.length > 0 && (
        <section className="content-section">
          <div className="section-head">
            <h3>
              <span className="section-mark" />
              语境解读
            </h3>
            <span className="section-note">AI 按本句语境生成</span>
          </div>
          <TermCards terms={analysis.terms} activeChar={active?.char} />
        </section>
      )}

      {showLocalTerms && (
        <section className="content-section">
          <div className="section-head">
            <h3>
              <span className="section-mark local" />
              词典参考
            </h3>
            <span className="section-note">本地词典 · 原文繁体</span>
          </div>
          <div className="local-term-list">
            {localTerms.map((t, i) => (
              <article key={`${t.term}-${i}`} className="local-term">
                <div className="term-head">
                  <span className="term-word">{t.term}</span>
                  {t.pinyin && <span className="term-py">{t.pinyin}</span>}
                </div>
                <p className="term-meaning">{t.meaning || "（词典释义见单字详解）"}</p>
              </article>
            ))}
          </div>
        </section>
      )}

      {analysis && analysis.terms.length === 0 && analysis.translation && (
        <div className="banner info">
          <Icon name="info" size={16} />
          <span>AI 这次没有给出词语解读，可点击上方单字查看本地词典。</span>
        </div>
      )}

      {analysis?.translation && (
        <section className="content-section translation-card">
          <div className="section-head">
            <h3>
              <span className="section-mark blue" />
              整句串讲
            </h3>
            <span className="section-note">白话意译</span>
          </div>
          <p className="translation-text">{analysis.translation}</p>
        </section>
      )}

      {analysis && analysis.uncertain.length > 0 && (
        <div className="uncertain-note">
          <Icon name="info" size={15} />
          <span>
            <strong>存疑：</strong>
            {analysis.uncertain.join("、")}。古文异读与释义常有分歧，AI 判断仅供参考。
          </span>
        </div>
      )}
    </div>
  );
}
