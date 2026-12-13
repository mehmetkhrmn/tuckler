import { effectiveMotion } from "./motion";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { getCurrentWindow } from "@tauri-apps/api/window";

let chosenMotion = "auto";

type LookInfo = {
  look?: string;
  motion?: string;
  accent?: string | null;
  transparency?: boolean;
  ringDecor?: boolean;
  lookColors?: Record<string, string>;
};

let lookColors: Record<string, string> = {};

/// Görünüm (Cam / Klasik) ve Windows vurgu rengi <html>'e yazılır; bileşenlerin
/// stilleri `[data-look="glass"]` ve `--accent-os` ile bunlara bakar.
function apply(info: LookInfo) {
  const root = document.documentElement;
  if (info.look) root.dataset.look = info.look;
  if (info.motion) chosenMotion = info.motion;
  // Her görünümün kendi animasyon stilleri var (motion.ts); seçilen stil o görünümde
  // yoksa görünümün ilk stili oynar.
  const anim = effectiveMotion(root.dataset.look ?? "glass", chosenMotion);
  root.dataset.anim = anim;
  root.dataset.motion = anim === "off" ? "off" : "on";
  if (info.transparency !== undefined) root.dataset.transparency = info.transparency ? "on" : "off";
  if (info.accent) root.style.setProperty("--accent-os", info.accent);
  // Halka menü desenleri Ayarlar'dan kapatılabilir (looks.css).
  if (info.ringDecor !== undefined) root.dataset.deco = info.ringDecor ? "on" : "off";
  // Görünüm başına seçilen renk `--tint` olur; looks.css'teki `--look-accent` onu izler.
  if (info.lookColors) lookColors = info.lookColors;
  const tint = lookColors[root.dataset.look ?? ""];
  if (tint) root.style.setProperty("--tint", tint);
  else root.style.removeProperty("--tint");
}

async function refresh() {
  try {
    apply(await invoke<LookInfo>("get_look"));
  } catch {
    // Ayarlar okunamazsa varsayılan görünüm kalır.
  }
}

/// Pencere açılırken görünümü alır; ayar değişince ve pencere öne gelince günceller
/// (vurgu rengi Windows'ta değişmiş olabilir).
export async function initLook(): Promise<() => void> {
  // Hangi pencere (main, menu, toast): zemin rengi yalnızca ana pencereye verilir.
  document.documentElement.dataset.window = getCurrentWindow().label;
  document.documentElement.dataset.look ??= "glass";
  document.documentElement.dataset.motion ??= "on";
  document.documentElement.dataset.deco ??= "on";
  await refresh();
  window.addEventListener("focus", refresh);
  const stop = await listen<LookInfo>("settings-changed", ({ payload }) => apply(payload));
  return () => {
    window.removeEventListener("focus", refresh);
    stop();
  };
}
