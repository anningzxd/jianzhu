export interface Definition {
  def: string;
  type?: string;
  example?: string[];
  quote?: string[];
}

export interface Heteronym {
  pinyin: string;
  bopomofo: string;
  definitions: Definition[];
}

export interface CharHint {
  char: string;
  readings: string[];
  primary: string;
  source: string;
  traditional?: string;
}

export interface LocalTerm {
  term: string;
  pinyin: string;
  meaning: string;
  definitions: Definition[];
  source: string;
}

export interface LocalLookup {
  text: string;
  char_hints: CharHint[];
  terms: LocalTerm[];
}

export interface CharDetailEntry {
  matched_char: string;
  source: string;
  heteronyms: Heteronym[];
}

export interface CharDetail {
  char: string;
  entries: CharDetailEntry[];
  unihan?: { pinyin: string[]; definition: string };
}

export interface LookupRequest {
  text: string;
  context: string;
  source_app: string;
  window_title: string;
  method: string;
  warning: string | null;
  timestamp: number;
  raw_text: string | null;
  can_replace: boolean;
}

export type AnnotationFormat = "paren" | "ruby";

export interface AiTerm {
  term: string;
  pinyin: string;
  meaning: string;
  tag: string;
  note: string;
}

export interface AiChar {
  char: string;
  pinyin: string;
}

export interface Analysis {
  char_readings: AiChar[];
  annotation_ok: boolean;
  terms: AiTerm[];
  translation: string;
  uncertain: string[];
  warning: string | null;
  model: string;
  cached: boolean;
}

export interface PublicSettings {
  base_url: string;
  model: string;
  hotkey: string;
  has_api_key: boolean;
  data_dir: string;
  dict_source: string;
  annotation_format: AnnotationFormat | string;
}

export interface ExcerptSummary {
  id: number;
  text: string;
  context: string;
  source_app: string;
  window_title: string;
  source_title: string;
  source_locator: string;
  tags: string;
  note: string;
  created_at: string;
  updated_at: string;
  has_analysis: boolean;
  model: string | null;
}

export interface Excerpt {
  id: number;
  text: string;
  context: string;
  source_app: string;
  window_title: string;
  source_title: string;
  source_locator: string;
  tags: string;
  note: string;
  created_at: string;
  updated_at: string;
  analysis: Analysis | null;
}

export interface SaveExcerptInput {
  text: string;
  context: string;
  source_app: string;
  window_title: string;
  source_title: string;
  source_locator: string;
  tags: string;
  note: string;
  analysis: Analysis | null;
}

export interface UpdateExcerptInput {
  id: number;
  source_title: string;
  source_locator: string;
  tags: string;
  note: string;
}

export interface SettingsInput {
  base_url: string;
  model: string;
  hotkey: string;
  api_key: string | null;
  clear_api_key: boolean;
  annotation_format: AnnotationFormat;
}

export type TabKey = "notebook" | "study" | "settings";
