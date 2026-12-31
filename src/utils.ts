import type { Analysis, CharHint, LocalLookup } from "./types";

export function isHanChar(ch: string): boolean {
  return /^(?:\p{Script=Han}|〇)$/u.test(ch);
}

export function countHan(text: string): number {
  return Array.from(text).filter(isHanChar).length;
}

export interface RubyReadings {
  readings: string[];
  candidates: string[][];
  ambiguous: boolean[];
  mode: "ai" | "local" | "none";
}

export function resolveReadings(
  text: string,
  local: LocalLookup | null,
  analysis: Analysis | null,
): RubyReadings {
  const hanCount = countHan(text);
  if (analysis && analysis.annotation_ok && analysis.char_readings.length === hanCount) {
    return {
      readings: analysis.char_readings.map((c) => c.pinyin),
      candidates: analysis.char_readings.map((c) => [c.pinyin]),
      ambiguous: new Array(hanCount).fill(false),
      mode: "ai",
    };
  }
  const hints: CharHint[] = local?.char_hints ?? [];
  const readings: string[] = [];
  const candidates: string[][] = [];
  const ambiguous: boolean[] = [];
  for (let i = 0; i < hanCount; i++) {
    const h = hints[i];
    readings.push(h?.primary ?? "");
    candidates.push(h?.readings ?? []);
    ambiguous.push((h?.readings?.length ?? 0) > 1);
  }
  return {
    readings,
    candidates,
    ambiguous,
    mode: hints.length > 0 ? "local" : "none",
  };
}

/**
 * Build the text written back into the Markdown editor. `sourceText` is the raw selection
 * (whitespace and line breaks preserved); readings are aligned with its Han characters.
 */
export function buildAnnotatedText(
  sourceText: string,
  readings: string[],
  format: "paren" | "ruby",
): string {
  let idx = 0;
  let out = "";
  for (const ch of Array.from(sourceText)) {
    if (isHanChar(ch)) {
      const py = (readings[idx] ?? "").trim();
      idx += 1;
      if (!py) {
        out += ch;
      } else if (format === "ruby") {
        out += `<ruby>${ch}<rt>${py}</rt></ruby>`;
      } else {
        out += `${ch}（${py}）`;
      }
    } else {
      out += ch;
    }
  }
  return out;
}

export function toRubyPlain(text: string, readings: string[]): string {
  let idx = 0;
  let out = "";
  for (const ch of Array.from(text)) {
    if (isHanChar(ch)) {
      const py = readings[idx] ?? "";
      idx += 1;
      out += py ? `${ch}（${py}）` : ch;
    } else {
      out += ch;
    }
  }
  return out;
}

export function snippet(text: string, max = 54): string {
  const flat = text.replace(/\s+/g, " ").trim();
  const chars = Array.from(flat);
  return chars.length > max ? chars.slice(0, max).join("") + "…" : flat;
}

export interface MarkdownSource {
  text: string;
  context?: string;
  local?: LocalLookup | null;
  analysis?: Analysis | null;
  sourceApp?: string;
  windowTitle?: string;
  sourceTitle?: string;
  sourceLocator?: string;
  tags?: string;
  note?: string;
  createdAt?: string;
}

export function buildExcerptMarkdown(d: MarkdownSource): string {
  const lines: string[] = [];
  const title = d.sourceTitle?.trim() || "古文摘抄";
  lines.push(`### ${title}`, "");

  const ruby = resolveReadings(d.text, d.local ?? null, d.analysis ?? null);
  lines.push("**原文与注音**", "", toRubyPlain(d.text, ruby.readings), "");

  const terms = d.analysis?.terms ?? [];
  if (terms.length > 0) {
    lines.push("**语境解读**", "");
    for (const t of terms) {
      const py = t.pinyin ? `（${t.pinyin}）` : "";
      const tag = t.tag && t.tag !== "重点字词" ? `〔${t.tag}〕` : "";
      lines.push(`- **${t.term}**${py}${tag}：${t.meaning}${t.note ? ` ${t.note}` : ""}`);
    }
    lines.push("");
  }

  if (d.analysis?.translation) {
    lines.push("**整句串讲**", "", d.analysis.translation, "");
  }

  if (d.local?.terms?.length) {
    lines.push("**词典参考（本地）**", "");
    for (const t of d.local.terms) {
      const py = t.pinyin ? `（${t.pinyin}）` : "";
      lines.push(`- **${t.term}**${py}：${t.meaning}`);
    }
    lines.push("");
  }

  if (d.analysis?.uncertain?.length) {
    lines.push(`**存疑**：${d.analysis.uncertain.join("、")}`, "");
  }

  if (d.note?.trim()) {
    lines.push("**我的笔记**", "", d.note.trim(), "");
  }

  if (d.context?.trim() && d.context.trim() !== d.text.trim()) {
    lines.push("**上下文**", "", `> ${d.context.trim()}`, "");
  }

  const meta: string[] = [];
  if (d.sourceApp) meta.push(`来源软件：${d.sourceApp}`);
  if (d.windowTitle && d.windowTitle !== d.sourceTitle) meta.push(`窗口：${d.windowTitle}`);
  if (d.sourceLocator) meta.push(`位置：${d.sourceLocator}`);
  if (d.tags) meta.push(`标签：${d.tags}`);
  if (d.createdAt) meta.push(`摘抄时间：${d.createdAt}`);
  if (meta.length > 0) {
    lines.push("---", "", meta.join("  \n"), "");
  }
  lines.push(
    `> 词典释义引自${d.local?.terms?.[0]?.source || "教育部《重編國語辭典修訂本》"}（原文呈现）。AI 注音与解读由模型生成，仅供参考。`,
  );
  return lines.join("\n").trim() + "\n";
}

export function hotkeyParts(hotkey: string): string[] {
  return hotkey
    .split("+")
    .map((p) => p.trim())
    .filter(Boolean);
}
