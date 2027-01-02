import { useEffect, useState } from "react";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { api } from "./api";
import { MainApp } from "./components/MainApp";
import { PopupApp } from "./components/PopupApp";

export default function App() {
  const [label, setLabel] = useState<string | null>(null);
  const [backendReady, setBackendReady] = useState(false);

  useEffect(() => {
    let current = "";
    try {
      current = getCurrentWindow().label;
    } catch {
      current = new URLSearchParams(window.location.search).get("window") ?? "main";
    }
    setLabel(current);
    document.documentElement.dataset.window = current;
  }, []);

  useEffect(() => {
    let cancelled = false;
    let timer: number | undefined;
    const check = async () => {
      try {
        if (await api.backendReady()) {
          if (!cancelled) setBackendReady(true);
          return;
        }
      } catch {
        /* backend may still be starting up */
      }
      if (!cancelled) timer = window.setTimeout(check, 50);
    };
    void check();
    return () => {
      cancelled = true;
      if (timer) window.clearTimeout(timer);
    };
  }, []);

  if (!label || !backendReady) return null;
  return label === "popup" ? <PopupApp /> : <MainApp />;
}
