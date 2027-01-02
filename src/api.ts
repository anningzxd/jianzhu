import { invoke } from "@tauri-apps/api/core";
import type {
  Analysis,
  CharDetail,
  Excerpt,
  ExcerptSummary,
  LocalLookup,
  LookupRequest,
  PublicSettings,
  SaveExcerptInput,
  SettingsInput,
  UpdateExcerptInput,
} from "./types";

export const api = {
  backendReady: () => invoke<boolean>("backend_ready"),
  triggerLookup: () => invoke<void>("trigger_lookup"),
  lookupClipboard: () => invoke<void>("lookup_clipboard_cmd"),
  hidePopup: () => invoke<void>("hide_popup"),
  openMain: (tab?: string) => invoke<void>("open_main", { tab: tab ?? null }),
  getPendingLookup: () => invoke<LookupRequest | null>("get_pending_lookup"),
  localLookup: (text: string) => invoke<LocalLookup>("local_lookup_cmd", { text }),
  lookupChar: (ch: string) => invoke<CharDetail>("lookup_char_cmd", { ch }),
  analyzeText: (text: string, context: string, force = false) =>
    invoke<Analysis>("analyze_text_cmd", { text, context, force }),
  saveExcerpt: (input: SaveExcerptInput) => invoke<number>("save_excerpt_cmd", { input }),
  listExcerpts: (query = "") => invoke<ExcerptSummary[]>("list_excerpts_cmd", { query }),
  getExcerpt: (id: number) => invoke<Excerpt>("get_excerpt_cmd", { id }),
  updateExcerpt: (input: UpdateExcerptInput) => invoke<void>("update_excerpt_cmd", { input }),
  deleteExcerpt: (id: number) => invoke<void>("delete_excerpt_cmd", { id }),
  copyText: (text: string) => invoke<void>("copy_text_cmd", { text }),
  annotateSelection: (annotated: string, timestamp: number) =>
    invoke<void>("annotate_selection", { annotated, timestamp }),
  getSettings: () => invoke<PublicSettings>("get_settings_cmd"),
  saveSettings: (input: SettingsInput) => invoke<PublicSettings>("save_settings_cmd", { input }),
  testAi: (baseUrl: string | null, model: string | null, apiKey: string | null) =>
    invoke<string>("test_ai_cmd", { baseUrl, model, apiKey }),
};

export function errorMessage(err: unknown): string {
  if (typeof err === "string") return err;
  if (err && typeof err === "object" && "message" in err) {
    return String((err as { message?: unknown }).message ?? err);
  }
  return String(err);
}
