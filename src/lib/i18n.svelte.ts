// Arayüz dili (OQ-94, OQ-95). Metinler İngilizce yazılır ve anahtar olarak
// kullanılır; çevirisi olmayan metin İngilizce görünür. Dil Rust'ta çözülür
// ("auto" ise Windows görüntü dili) ve her pencere kendi başına dinler.
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import ar from "./locales/ar";
import de from "./locales/de";
import es from "./locales/es";
import fr from "./locales/fr";
import ja from "./locales/ja";
import pt from "./locales/pt";
import ru from "./locales/ru";
import tr from "./locales/tr";
import zh from "./locales/zh";

const DICTS: Record<string, Record<string, string>> = { ar, de, es, fr, ja, pt, ru, tr, zh };

/// Ayarlar listesi: kod ve dilin kendi adı.
export const LANGUAGES = [
  ["en", "English"],
  ["tr", "Türkçe"],
  ["de", "Deutsch"],
  ["es", "Español"],
  ["fr", "Français"],
  ["pt", "Português"],
  ["ru", "Русский"],
  ["zh", "中文"],
  ["ja", "日本語"],
  ["ar", "العربية"],
] as const;

let lang = $state("en");

/// Şu anki dil kodu; tarih ve sayı biçimleri için de kullanılır.
export function locale(): string {
  return lang;
}

/// Metni şu anki dile çevirir. `{ad}` yer tutucuları `vars` ile doldurulur.
export function t(text: string, vars?: Record<string, string | number>): string {
  let out = DICTS[lang]?.[text] ?? text;
  if (vars) out = out.replace(/\{(\w+)\}/g, (m, k: string) => (k in vars ? String(vars[k]) : m));
  return out;
}

function apply(code: string) {
  lang = code;
  document.documentElement.lang = code;
  // Arapça sağdan sola yazılır; sayfa düzeni aynalanır.
  document.documentElement.dir = code === "ar" ? "rtl" : "ltr";
}

/// Pencere açılırken dili alır ve ayar değişikliklerini dinler.
export async function initI18n(): Promise<() => void> {
  try {
    apply((await invoke<{ uiLanguage: string }>("get_settings")).uiLanguage);
  } catch {
    // Ayarlar okunamazsa İngilizce kalır.
  }
  return listen<{ uiLanguage?: string }>("settings-changed", ({ payload }) => {
    if (payload.uiLanguage) apply(payload.uiLanguage);
  });
}
