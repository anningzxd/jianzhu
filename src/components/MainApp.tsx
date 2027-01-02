import { useCallback, useEffect, useRef, useState } from "react";
import { listen } from "@tauri-apps/api/event";
import { api, errorMessage } from "../api";
import type { PublicSettings, TabKey } from "../types";
import { hotkeyParts } from "../utils";
import { Icon, type IconName } from "./Icon";
import { Notebook } from "./Notebook";
import { Settings } from "./Settings";
import { Study } from "./Study";

const NAV_ITEMS: { key: TabKey; label: string; hint: string; icon: IconName }[] = [
  { key: "notebook", label: "摘抄本", hint: "收藏与重读", icon: "book" },
  { key: "study", label: "精读", hint: "粘贴一段古文", icon: "pen" },
  { key: "settings", label: "设置", hint: "AI 接口与热键", icon: "settings" },
];

function isTabKey(v: unknown): v is TabKey {
  return v === "notebook" || v === "study" || v === "settings";
}

export function MainApp() {
  const [tab, setTab] = useState<TabKey>("notebook");
  const [settings, setSettings] = useState<PublicSettings | null>(null);
  const [settingsError, setSettingsError] = useState<string | null>(null);
  const [toast, setToast] = useState<string | null>(null);
  const toastTimer = useRef<number | null>(null);

  const notify = useCallback((msg: string) => {
    setToast(msg);
    if (toastTimer.current) window.clearTimeout(toastTimer.current);
    toastTimer.current = window.setTimeout(() => setToast(null), 3200);
  }, []);

  const loadSettings = useCallback(() => {
    setSettingsError(null);
    api
      .getSettings()
      .then((s) => {
        setSettings(s);
        setSettingsError(null);
      })
      .catch((e) => {
        const msg = errorMessage(e);
        setSettingsError(msg);
        notify(msg);
      });
  }, [notify]);

  useEffect(() => {
    loadSettings();
    return () => {
      if (toastTimer.current) window.clearTimeout(toastTimer.current);
    };
  }, [loadSettings]);

  useEffect(() => {
    let disposed = false;
    let unlisten: (() => void) | undefined;
    listen<string>("navigate", (event) => {
      if (!disposed && isTabKey(event.payload)) setTab(event.payload);
    }).then((u) => {
      if (disposed) u();
      else unlisten = u;
    });
    return () => {
      disposed = true;
      unlisten?.();
    };
  }, []);

  const hotkey = settings?.hotkey ?? "Alt+Q";

  return (
    <div className="app-shell">
      <aside className="app-sidebar">
        <div className="brand">
          <span className="seal-mark">笺</span>
          <div className="brand-text">
            <h1>笺注</h1>
            <p>古文精读助手</p>
          </div>
        </div>

        <div className="nav-group-label">书房</div>
        <nav className="app-nav" aria-label="主导航">
          {NAV_ITEMS.map((item) => (
            <button
              key={item.key}
              type="button"
              className={`nav-item${tab === item.key ? " active" : ""}`}
              onClick={() => setTab(item.key)}
              aria-current={tab === item.key ? "page" : undefined}
            >
              <span className="nav-icon">
                <Icon name={item.icon} size={18} />
              </span>
              <span className="nav-text">
                <strong>{item.label}</strong>
                <small>{item.hint}</small>
              </span>
            </button>
          ))}
        </nav>

        <div className="sidebar-spacer" />

        <div className="hotkey-card">
          <div className="hotkey-card-title">
            <Icon name="sparkles" size={15} />
            划词查词
          </div>
          <p>在阅读器或编辑器中选中古文，然后按：</p>
          <div className="key-combo large">
            {hotkeyParts(hotkey).map((k, i) => (
              <kbd key={i}>{k}</kbd>
            ))}
          </div>
          <span className="hotkey-card-sub">按 Esc 关闭浮窗 · 右键托盘可取词</span>
          {settings && !settings.has_api_key && (
            <button type="button" className="hotkey-setup-link" onClick={() => setTab("settings")}>
              配置 AI 接口以启用语境校音 <Icon name="arrowRight" size={13} />
            </button>
          )}
        </div>

        <div className="sidebar-foot">
          <span className="status-dot" />
          关闭窗口后仍在托盘运行
        </div>
      </aside>

      <main className="app-main">
        <div className="tab-stage" key={tab}>
          {tab === "notebook" && (
            <Notebook settings={settings} notify={notify} onGoStudy={() => setTab("study")} />
          )}
          {tab === "study" && (
            <Study settings={settings} notify={notify} onGoSettings={() => setTab("settings")} />
          )}
          {tab === "settings" && (
            <Settings
              settings={settings}
              settingsError={settingsError}
              onRetrySettings={loadSettings}
              onSaved={setSettings}
              notify={notify}
            />
          )}
        </div>
      </main>

      <div className={`toast${toast ? " show" : ""}`} role="status" aria-live="polite">
        {toast && (
          <>
            <Icon name="check" size={15} /> {toast}
          </>
        )}
      </div>
    </div>
  );
}
