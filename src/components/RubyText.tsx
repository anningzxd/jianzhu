import { isHanChar } from "../utils";

interface RubyTextProps {
  text: string;
  readings: string[];
  candidates?: string[][];
  ambiguous?: boolean[];
  activeIndex?: number | null;
  onCharClick?: (hanIndex: number, ch: string) => void;
  size?: "popup" | "md" | "lg";
}

export function RubyText({
  text,
  readings,
  candidates,
  ambiguous,
  activeIndex = null,
  onCharClick,
  size = "md",
}: RubyTextProps) {
  let hanIndex = 0;
  const chars = Array.from(text);
  return (
    <div className={`ruby-text ruby-${size}`} lang="zh-Hans">
      {chars.map((ch, i) => {
        if (ch === "\n") return <span key={i} className="ruby-break" />;
        if (/\s/.test(ch)) return <span key={i} className="ruby-space" />;
        if (isHanChar(ch)) {
          const idx = hanIndex++;
          const reading = readings[idx] ?? "";
          const isActive = activeIndex === idx;
          const isAmbiguous = !!ambiguous?.[idx];
          const cands = candidates?.[idx] ?? [];
          const title =
            cands.length > 1
              ? `${ch}：候选读音 ${cands.join(" / ")}`
              : reading
                ? `${ch}：${reading}`
                : ch;
          return (
            <button
              key={i}
              type="button"
              className={`ruby-item${isActive ? " active" : ""}${isAmbiguous ? " ambiguous" : ""}`}
              title={title}
              aria-pressed={isActive}
              onClick={() => onCharClick?.(idx, ch)}
            >
              <span className="py">{reading || "…"}</span>
              <span className="hz">{ch}</span>
            </button>
          );
        }
        return (
          <span key={i} className="ruby-item plain" aria-hidden="true">
            <span className="py">&nbsp;</span>
            <span className="hz">{ch}</span>
          </span>
        );
      })}
    </div>
  );
}
