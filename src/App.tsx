import { useEffect, useState } from "react";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { MainApp } from "./components/MainApp";
import { PopupApp } from "./components/PopupApp";

export default function App() {
  const [label, setLabel] = useState<string | null>(null);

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

  if (!label) return null;
  return label === "popup" ? <PopupApp /> : <MainApp />;
}
