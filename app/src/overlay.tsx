// A janela transparente que fica por cima da janela escolhida: só o overlay, sem mais nada.
import "@fontsource-variable/figtree";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { useEffect, useState } from "react";
import { createRoot } from "react-dom/client";
import { useSize } from "./hooks";
import type { PanelConfig, PanelView } from "./panel";
import { Overlay } from "./PanelPreview";
import "./temas.css";
import "./style.css";

interface Room {
  width: number;
  height: number;
}
interface Floating {
  view: PanelView;
  config: PanelConfig;
  chart: number[];
  /** O que cabe na janela escolhida. */
  room: Room;
}

function FloatingOverlay() {
  const [now, setNow] = useState<Floating | null>(null);
  const [box, size] = useSize<HTMLDivElement>();
  useEffect(() => {
    const listeners = [
      listen<Floating>("floating", ({ payload }) => setNow(payload)),
      listen<Room>("room", ({ payload: room }) => setNow((old) => old && { ...old, room })),
    ];
    void invoke<Floating | null>("floating").then((first) => setNow((old) => old ?? first));
    return () => listeners.forEach((listener) => void listener.then((stop) => stop()));
  }, []);

  const wanted = (now?.config.scale_pct ?? 100) / 100;
  const scale = now
    ? Math.max(
        0,
        Math.min(wanted, now.room.width / (size.width || 1), now.room.height / (size.height || 1)),
      )
    : 0;
  const width = size.width * scale;
  const height = size.height * scale;
  useEffect(() => {
    if (width > 0 && height > 0) void invoke("set_floating_size", { width, height });
  }, [width, height]);

  return (
    <div
      className="overlay-place floating"
      ref={box}
      style={{ transformOrigin: "top left", transform: `scale(${scale})` }}
    >
      {now && <Overlay view={now.view} config={now.config} chart={now.chart} />}
    </div>
  );
}

createRoot(document.getElementById("root")!).render(<FloatingOverlay />);
