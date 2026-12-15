<script lang="ts">
  import { LOOK_MOTIONS } from "$lib/motion";
  import Thumb from "$lib/Thumb.svelte";
  import Emblem from "$lib/brand/Emblem.svelte";
  import Wordmark from "$lib/brand/Wordmark.svelte";
  import { LANGUAGES, locale, t } from "$lib/i18n.svelte";
  import { TOPICS, TOPIC_NAMES } from "$lib/topics";
  import { invoke } from "@tauri-apps/api/core";
  import { listen, type UnlistenFn } from "@tauri-apps/api/event";
  import { open, save } from "@tauri-apps/plugin-dialog";
  import { onDestroy, onMount, tick } from "svelte";

  type ClipSummary = {
    id: number;
    kind: "text" | "files" | "image";
    preview: string;
    sizeBytes: number;
    sourceApp: string | null;
    lastUsedAtMs: number;
    pinned: boolean;
    sensitive: boolean;
    vault: boolean;
    category: string | null;
    /// Kullanıcının notu (aranır).
    note: string | null;
  };

  // Bağın türü (relate.rs): elle, hassas, aynı sekme, yapıştır → kopyala, ortak değer, benzer, görselden.
  type LinkKind = "manual" | "sensitive" | "tab" | "paste" | "shared" | "similar" | "image";
  type RelatedSummary = ClipSummary & { link: LinkKind; shared: string | null };

  // Ayarlarda açılıp kapatılabilen kendiliğinden bağ türleri: işaret, ad, açıklama.
  const LINK_KINDS: [Exclude<LinkKind, "manual">, string, string, string][] = [
    ["tab", "▭", "Same tab", "Copies made one after another in the same tab, until you copy in another one. At most 30 minutes apart."],
    ["paste", "↩", "Pasted, then copied", "What you copy in a window right after pasting into it, like an answer to a pasted question."],
    ["shared", "#", "Same number or address", "Copies that share an email address, IBAN, phone number or an order or tracking number. Only the kind is shown; values that appear in many copies are skipped."],
    ["similar", "≈", "Almost the same text", "A reworded or edited version of an earlier copy. Copies on the same subject are not enough."],
    ["image", "▣", "Text from an image", "Text you copy that also appears in a picture copied in the last day."],
    ["sensitive", "🔒", "Next to a sensitive copy", "Copies from the same app within two minutes of a sensitive copy you saved anyway."],
  ];
  const SHARED_NAMES: Record<string, string> = { email: "email address", iban: "IBAN", phone: "phone number", number: "number" };

  // Satır başına ilk gösterilen ilişkili kopya sayısı; fazlası "N more" ile açılır.
  const RELATED_SHOWN = 3;
  let relatedOpen = $state<Record<number, boolean>>({});

  /// Önizlemenin tek satırı (satır sonları ve fazla boşluk tek boşluk olur).
  function oneLine(text: string): string {
    return text.replace(/\s+/g, " ").trim();
  }

  function linkMark(r: RelatedSummary): string {
    if (r.link === "manual") return "🔗";
    return LINK_KINDS.find(([k]) => k === r.link)?.[1] ?? "";
  }

  function linkTitle(r: RelatedSummary): string {
    let why: string;
    if (r.link === "manual") why = t("Linked by you");
    else if (r.link === "shared" && r.shared) why = t("Same {kind}", { kind: t(SHARED_NAMES[r.shared] ?? r.shared) });
    else why = t(LINK_KINDS.find(([k]) => k === r.link)?.[2] ?? "Related");
    return `${why}\n${r.preview}`;
  }

  function setLinkKind(kind: string, on: boolean) {
    if (!info) return;
    const off = info.relatedOff.filter((k) => k !== kind);
    change("relatedOff", on ? off : [...off, kind]);
  }

  type VaultEntry = { id: number; name: string; sourceApp: string | null; createdAtMs: number };
  type VaultStatus = { hello: boolean; pinSet: boolean; entries: VaultEntry[] };

  type SliceInfo = { id: string; count: number; name?: string };
  type ProjectInfo = {
    id: number;
    name: string;
    color: string;
    active: boolean;
    isDefault: boolean;
    items: number;
    icon: string;
    apps: string[];
  };

  /// Projeler bölümündeki bir satırın düzenlenen hâli; uygulamalar `.exe` adları (küçük harf, uzantısız).
  type ProjectForm = { id: number; name: string; color: string; icon: string; apps: string[] };

  /// Uygulama içi emoji seçicisi: projelere uygun hazır simgeler (Win+. gerekmez).
  const PROJECT_EMOJIS = [
    "📁", "📂", "🗂️", "📌", "📎", "📝", "📚", "📖", "🎓", "🧪", "🔬", "💡",
    "💼", "🏢", "📊", "📈", "💰", "🧾", "🛒", "📦", "🚀", "🎯", "🏆", "⭐",
    "💻", "🖥️", "⌨️", "🐞", "🔧", "⚙️", "🧩", "🔒", "🌐", "☁️", "📱", "🤖",
    "🎨", "🎵", "🎬", "📷", "✈️", "🏠", "❤️", "🔥", "🌱", "☕", "🍀", "🐱",
  ];

  /// Projelerin hazır renkleri (storage/projects.rs PALETTE ile aynı).
  const PROJECT_COLORS = ["#0a64d8", "#d8430a", "#0a8f5c", "#8e44d8", "#c9177e", "#b88a00", "#0a8fa8", "#5b6b7f"];

  type UserCategory = { id: number; name: string; keywords: string[]; apps: string[]; pattern: string | null };

  /// Kategori formu: virgülle ayrılmış listeler metin olarak tutulur.
  type CategoryForm = { id: number; name: string; keywords: string; apps: string[]; pattern: string };

  type Shortcut = {
    name: string;
    title: string;
    builtin: string | null;
    enabled: boolean;
    target: string | null;
  };

  type HotkeyInfo = { code: string; label: string };
  type HotkeyKey = "menuHotkey" | "incognitoHotkey";

  type SettingsInfo = {
    savedToast: boolean;
    skippedToast: boolean;
    menuView: "ring" | "list";
    menuPosition: "cursor" | "center";
    secretSensitivity: "off" | "low" | "normal" | "high";
    personalSecrets: boolean;
    excludedApps: string[];
    sensitiveLifetime: "hour" | "day" | "twoDays" | "week" | "never";
    autoPaste: boolean;
    plainPaste: boolean;
    fuzzySearch: boolean;
    cleanLinks: boolean;
    plainApps: string[];
    pasteNth: boolean;
    relatedOff: string[];
    look: string;
    motion: string;
    diskQuotaMb: number;
    vaultEnabled: boolean;
    vaultForm: "encrypted" | "token";
    vaultUnlock: "everyTime" | "oneMinute" | "fiveMinutes" | "fifteenMinutes";
    hideFromCapture: boolean;
    tutorialSeen: boolean;
    ringDecor: boolean;
    lookColors: Record<string, string>;
    screenshotTool: "tuckler" | "windows";
    language: string;
    menuHotkey: HotkeyInfo;
    incognitoHotkey: HotkeyInfo;
    usedBytes: number;
    autostart: boolean;
    shortcuts: Shortcut[];
    removedShortcuts: string[];
  };

  // Görünüm seçenekleri (Rust'taki `Look`); Klasik ilk sürümün görünümü.
  const LOOKS: [string, string][] = [
    ["glass", "Glass"],
    ["black", "Black"],
    ["brutal", "Neo-brutalism"],
    ["clay", "Clay"],
    ["terminal", "Terminal"],
    ["aurora", "Aurora"],
    ["paper", "Paper"],
    ["anime", "Anime"],
    ["pixel", "Arcade"],
    ["blocks", "Blocks"],
    ["classic", "Classic"],
  ];

  /// Rengi seçilebilen görünümlerin hazır renkleri; ilki görünümün kendi rengi.
  /// Cam ve Klasik Windows'un vurgu rengini izler, Blocks'un renkleri dokusunun parçası.
  const LOOK_TINTS: Record<string, string[]> = {
    black: ["#4c9aff", "#ff5c5c", "#3ddc84", "#ffb020", "#b388ff"],
    brutal: ["#ffd23f", "#ff6b6b", "#4dd4ff", "#7cff6b", "#ff9ff3"],
    clay: ["#7c6cf2", "#ff8a7a", "#4fc3a1", "#f2a93b", "#5aa9e6"],
    terminal: ["#33ff66", "#ffb000", "#33e0ff", "#e6e6e6", "#ff5f87"],
    aurora: ["#6b4dff", "#ff4d9d", "#00b8a9", "#ff8a00", "#2f80ed"],
    paper: ["#c8102e", "#1f4e9c", "#2e7d32", "#b8860b", "#6a1b9a"],
    anime: ["#ff6fae", "#6fb7ff", "#b48cff", "#ff9f6f", "#5fd3a6"],
    pixel: ["#ff3df0", "#29d8ff", "#3dff7a", "#ffe14d", "#ff6b3d"],
  };

  /// Seçilen rengi kaydeder; görünümün kendi rengi seçilince kayıt silinir.
  function setLookColor(look: string, color: string | null) {
    change("lookColor", { look, color: color === LOOK_TINTS[look]?.[0] ? null : color });
  }

  let tab = $state<"settings" | "history" | "snippets" | "projects">("history");

  // Cam: seçili sekmenin altındaki gösterge sekmeler arasında kayar. Dil değişince
  // düğme genişlikleri de değişir; nav'ın boyutu izlenir.
  let navEl = $state<HTMLElement>();
  let tabInd = $state<{ x: number; w: number } | null>(null);
  function measureTab() {
    const b = navEl?.querySelector<HTMLElement>("button.current");
    tabInd = b ? { x: b.offsetLeft, w: b.offsetWidth } : null;
  }
  $effect(() => {
    void tab;
    void locale();
    tick().then(measureTab);
  });
  $effect(() => {
    if (!navEl) return;
    const ro = new ResizeObserver(measureTab);
    ro.observe(navEl);
    return () => ro.disconnect();
  });

  // --- Snippetler (OQ-99 – OQ-102) ---
  type Snippet = { id: number; name: string; body: string; lastUsedAtMs: number };
  let snippets = $state<Snippet[]>([]);
  let snippetsError = $state<string | null>(null);
  // Açık düzenleyici: `id` yoksa yeni snippet.
  let snipEdit = $state<{ id: number | null; name: string; body: string; error: string | null } | null>(null);
  let snipNameInput = $state<HTMLInputElement | null>(null);
  let snipBodyInput = $state<HTMLTextAreaElement | null>(null);

  // Snippet değişkenleri (snippet.rs): tıklanınca imlecin olduğu yere eklenir.
  const SNIPPET_VARS: { token: string; help: string }[] = [
    { token: "{date}", help: "Today's date" },
    { token: "{time}", help: "The time now" },
    { token: "{weekday}", help: "Day of the week" },
    { token: "{month}", help: "Month name" },
    { token: "{year}", help: "Year" },
    { token: "{iso}", help: "Date as 2026-12-31" },
    { token: "{date+7}", help: "Date 7 days from today; use any number, or - for days ago" },
    { token: "{user}", help: "Your Windows user name" },
    { token: "{computer}", help: "This computer's name" },
    { token: "{clipboard}", help: "Text on the clipboard" },
    { token: "{clipboard:upper}", help: "Clipboard text in capitals; also :lower and :trim" },
    { token: "{uuid}", help: "A random unique ID" },
    { token: "{random}", help: "A random number from 0 to 9999" },
    { token: "{cursor}", help: "Where the caret goes after pasting" },
    { token: "{counter}", help: "How many times this snippet has been pasted, this time included" },
    { token: "{input:Name}", help: "Asked in the menu before pasting; change Name to what you want asked" },
  ];

  function insertVariable(token: string) {
    const area = snipBodyInput;
    if (!snipEdit || !area) return;
    const start = area.selectionStart ?? snipEdit.body.length;
    const end = area.selectionEnd ?? start;
    snipEdit.body = snipEdit.body.slice(0, start) + token + snipEdit.body.slice(end);
    tick().then(() => {
      area.focus();
      area.setSelectionRange(start + token.length, start + token.length);
    });
  }

  async function loadSnippets() {
    try {
      snippets = await invoke<Snippet[]>("list_snippets");
      snippetsError = null;
    } catch (e) {
      snippetsError = String(e);
    }
  }

  function openSnippetEditor(s: { id: number | null; name: string; body: string }) {
    snipEdit = { ...s, error: null };
    tick().then(() => snipNameInput?.focus());
  }

  async function saveSnippet() {
    if (!snipEdit) return;
    try {
      await invoke("save_snippet", { id: snipEdit.id, name: snipEdit.name, body: snipEdit.body });
      if (snipEdit.id === null) tourEvent("snippet");
      snipEdit = null;
      await loadSnippets();
    } catch (e) {
      if (snipEdit) snipEdit.error = String(e);
    }
  }

  async function deleteSnippet(id: number) {
    const name = snippets.find((x) => x.id === id)?.name ?? "";
    const ok = await confirmFirst(
      t("Delete the snippet “{name}”?", { name }),
      t("The snippet and its text are deleted. This cannot be undone."),
      t("Delete"),
    );
    if (!ok) return;
    try {
      await invoke("delete_snippet", { id });
      if (snipEdit?.id === id) snipEdit = null;
      await loadSnippets();
    } catch (e) {
      snippetsError = String(e);
    }
  }

  function showSnippets() {
    tab = "snippets";
    loadSnippets();
  }

  /// Kopyalar sekmesinde sağ tık › "Save as snippet…": tam metinle düzenleyici açılır.
  async function saveAsSnippet(item: number) {
    picker = null;
    try {
      const text = await invoke<string | null>("item_text", { id: item });
      if (text === null) return;
      showSnippets();
      openSnippetEditor({ id: null, name: "", body: text });
    } catch (e) {
      error = String(e);
    }
  }
  let info = $state<SettingsInfo | null>(null);
  /// Seçili görünümün animasyon stilleri (ilki görünümün kendi stili).
  const motions = $derived(LOOK_MOTIONS[info?.look ?? "glass"] ?? LOOK_MOTIONS.glass);
  /// Seçim bu görünümde yoksa "auto" görünür: o zaman görünümün kendi stili oynar.
  const shownMotion = $derived.by(() => {
    const m = info?.motion ?? "auto";
    return m === "off" || motions.some(([v]) => v === m) ? m : "auto";
  });
  let settingsError = $state<string | null>(null);
  let shortcutError = $state<string | null>(null);
  // Ad kutuları: yazarken burada durur, kutudan çıkınca (ya da Enter) kaydedilir.
  let names = $state<string[]>([]);
  let newName = $state("");
  let newTarget = $state("");

  // Kopyalar sekmesi: solda kategoriler, sağda seçili kategorinin kopyaları.
  let slices = $state<SliceInfo[]>([]);
  let slice = $state("recent");
  let query = $state("");
  let items = $state<ClipSummary[]>([]);
  let skipped = $state(0);
  let error = $state<string | null>(null);
  let copiedId = $state<number | null>(null);
  // Projeler ayrı durur: dilimler etkin projenin kopyalarını gösterir, arama hepsine bakar.
  let projects = $state<ProjectInfo[]>([]);

  // Kullanıcı kategorileri (OQ-82 – OQ-87).
  let categories = $state<UserCategory[]>([]);
  let form = $state<CategoryForm | null>(null);
  let formError = $state<string | null>(null);
  let suggestions = $state<ClipSummary[]>([]);
  // Sağ tık menüsü: hangi kopya, nerede, hangi kategorilerde.
  let picker = $state<{ item: number; x: number; y: number; inside: number[] } | null>(null);
  // "Related" bağları (OQ-88/89): öğe kimliği → bağlı öğeler.
  let related = $state<Record<number, RelatedSummary[]>>({});
  // Satırların konuları (konu modeli); sağ tıkla değiştirilebilir.
  let topics = $state<Record<number, string[]>>({});
  // Elle bağlama: ilk seçilen öğe; sonra tıklanan öğe onunla bağlanır.
  let linkFrom = $state<ClipSummary | null>(null);
  // Birleştirme: ilk seçilen kopya; sonra tıklanan kopya altına eklenir, yeni kopya olur.
  let combineFrom = $state<ClipSummary | null>(null);
  // Sağ tık eylemlerinin kısa sonucu ("Copied", hata); birkaç saniye görünür.
  let notice = $state<string | null>(null);
  let noticeTimer: ReturnType<typeof setTimeout> | undefined;
  // Sağ tık › Copy as: dönüşümler (transform.rs ile aynı adlar).
  const TRANSFORMS = [
    ["upper", "UPPERCASE"],
    ["lower", "lowercase"],
    ["title", "Title Case"],
    ["trim", "Clean up spaces"],
    ["oneLine", "One line"],
    ["sortLines", "Sort lines"],
    ["uniqueLines", "Remove duplicate lines"],
    ["jsonPretty", "Formatted JSON"],
    ["jsonCompact", "Compact JSON"],
  ] as const;
  // Kategoriye göre ek çeviriler (convert.rs); etiketler örnek biçimdir.
  const CATEGORY_TRANSFORMS: Record<string, readonly (readonly [string, string])[]> = {
    color: [
      ["colorHex", "HEX"],
      ["colorRgb", "RGB"],
      ["colorHsl", "HSL"],
    ],
    date: [
      ["dateIso", "2026-12-14"],
      ["dateDots", "14.12.2026"],
    ],
    number: [
      ["numberPlain", "1234.5"],
      ["numberDots", "1.234,5"],
      ["numberCommas", "1,234.5"],
    ],
    link: [["cleanLink", "Link without tracking"]],
  };
  // Sağ tık › Developer: geliştirici dönüşümleri (transform.rs, devtext.rs).
  const DEV_TRANSFORMS = [
    ["base64Encode", "Base64 encode"],
    ["base64Decode", "Base64 decode"],
    ["urlEncode", "URL encode"],
    ["urlDecode", "URL decode"],
    ["camelCase", "camelCase"],
    ["snakeCase", "snake_case"],
    ["kebabCase", "kebab-case"],
    ["markdown", "HTML → Markdown"],
    ["sha256", "SHA-256 hash"],
    ["calculate", "Result of the calculation"],
  ] as const;
  // Sağ tık menüsünde açık grup; menü kapanınca da hatırlanır (sık kullanılan grup açık kalır).
  let pickerGroup = $state<"copyAs" | "dev" | "organize" | "tags" | null>(null);
  // Klavyeyle üzerinde durulan kopya (↑↓); tıklanan satır da buraya geçer.
  let cursor = $state<number | null>(null);
  // Büyük önizleme (Space): metnin tamamı ya da görselin kendisi.
  let preview = $state<{
    id: number;
    text: string | null;
    image: string | null;
    size: [number, number] | null;
    percent: number;
    /// Gösteriliyorsa metnin QR kodu (SVG; yalnızca kareler, metin yok).
    qr: string | null;
  } | null>(null);
  // Sürükleme: basılan satır ve başlangıç noktası; birkaç piksel kayınca sürükleme başlar.
  let dragFrom: { id: number; x: number; y: number } | null = null;
  // Düzenlenen kopya (sağ tık › Edit…).
  let editing = $state<{ id: number; text: string; error: string | null } | null>(null);
  // Ctrl+tık ile seçilen kopyalar, seçilme sırasıyla.
  let selected = $state<number[]>([]);
  // Sırayla yapıştırma: panodaki kopyanın sırası ve toplam; sıra yoksa null.
  let queue = $state<[number, number] | null>(null);
  // Kritik işlerin onayı: pencerenin ortasında, ne olacağını anlatan kutu.
  let confirmBox = $state<{ title: string; body: string; action: string; done: (ok: boolean) => void } | null>(null);
  let backupNote = $state<string | null>(null);
  // Şifre kasası (OQ-90 – OQ-93).
  let vault = $state<VaultStatus | null>(null);
  let vaultError = $state<string | null>(null);
  // Küçük soru penceresi: PIN ya da ad. `done` girilen değerle (vazgeçilirse null) çağrılır.
  let ask = $state<{ title: string; pin: boolean; value: string; error: string | null; done: (v: string | null) => void } | null>(null);
  let pinNew = $state("");
  let pinCurrent = $state("");
  /// PIN alanlarını göster/gizle (göz düğmesi); kaydedilince yeniden gizlenir.
  let showPin = $state(false);
  let pinMsg = $state<string | null>(null);
  let searchTimer: ReturnType<typeof setTimeout> | undefined;
  let unlisten: UnlistenFn[] = [];

  function take(next: SettingsInfo) {
    info = next;
    names = next.shortcuts.map((s) => s.name);
  }

  // Projeler bölümü (OQ-103–106): ekle, adlandır, renk, simge, uygulama kuralları, sil.
  let projectForms = $state<ProjectForm[]>([]);
  let newProject = $state("");
  let projectError = $state<string | null>(null);
  let emojiFor = $state<number | null>(null);

  function setProjects(list: ProjectInfo[]) {
    projects = list;
    // Projelerin uygulama adları için listeyi yükle (yalnızca bir proje uygulama kullanıyorsa).
    if (list.some((p) => p.apps.length)) loadApps();
    projectForms = list.map((p) => ({ id: p.id, name: p.name, color: p.color, icon: p.icon, apps: [...p.apps] }));
  }

  async function projectCall(cmd: string, args: Record<string, unknown>) {
    try {
      setProjects(await invoke<ProjectInfo[]>(cmd, args));
      projectError = null;
    } catch (e) {
      projectError = String(e);
      // Hatalı giriş geri alınır: formlar kayıtlı hâle döner.
      setProjects(projects);
    }
  }

  async function renameProject(f: ProjectForm) {
    const before = projects.find((p) => p.id === f.id);
    if (!before || before.name === f.name.trim()) return;
    await projectCall("rename_project", { id: f.id, name: f.name });
  }

  async function styleProject(f: ProjectForm) {
    await projectCall("style_project", { id: f.id, color: f.color, icon: f.icon, apps: f.apps });
  }

  /// Projeye uygulama ekler; ad ya da `.exe` yolu verilebilir, sunucu `app_key` biçimine getirir.
  async function addProjectApp(f: ProjectForm, app: string) {
    if (!app.trim()) return;
    f.apps = [...f.apps, app.trim()];
    newApp = "";
    await styleProject(f);
  }

  async function removeProjectApp(f: ProjectForm, key: string) {
    f.apps = f.apps.filter((a) => a !== key);
    await styleProject(f);
  }

  async function addProject() {
    if (!newProject.trim()) return;
    await projectCall("create_project", { name: newProject });
    if (!projectError) {
      newProject = "";
      tourEvent("project");
    }
  }

  async function removeProject(id: number) {
    const name = projects.find((x) => x.id === id)?.name ?? "";
    const general = projects.find((x) => x.isDefault)?.name ?? t("General");
    const ok = await confirmFirst(
      t("Delete the project “{name}”?", { name }),
      t("The project is removed. Its copies are not deleted: they move to {name}.", { name: general }),
      t("Delete project"),
    );
    if (!ok) return;
    await projectCall("delete_project", { id });
  }

  async function showProjects() {
    tab = "projects";
    try {
      setProjects(await invoke<ProjectInfo[]>("list_projects"));
      projectError = null;
    } catch (e) {
      projectError = String(e);
    }
  }

  async function loadSettings() {
    try {
      setProjects(await invoke<ProjectInfo[]>("list_projects"));
      take(await invoke<SettingsInfo>("get_settings"));
      settingsError = null;
      if (info?.vaultEnabled) await loadVault();
    } catch (e) {
      settingsError = String(e);
    }
  }

  // Kısayollar (OQ-98): menü için hazır seçenekler + "Özel…" kaydı; gizli mod için kayıt.
  // Kodlar hotkey.rs Binding::encode ile aynı (Ctrl=1, Alt=2, Shift=4).
  const MENU_HOTKEYS = [
    ["mods:3", "Ctrl+Alt"],
    ["mods:5", "Ctrl+Shift"],
    ["mods:6", "Alt+Shift"],
    ["double:1", "Ctrl ×2"],
  ] as const;
  // Windows bunları klavye düzenini değiştirmek için de kullanabilir.
  const LAYOUT_SWITCH = ["mods:5", "mods:6"];
  // Kopyalar sekmesinde açılmış satırların tam metni (önizleme 200 karakterde kesilir).
  let fullText = $state<Record<number, string>>({});

  /// Satıra sığmayan önizlemeler (yazı "…" ile kesiliyor). Pencere daralınca güncellenir.
  let overflowing = $state<Record<number, boolean>>({});
  function measure(node: HTMLElement, id: number) {
    const check = () => {
      const over = node.scrollWidth > node.clientWidth + 1;
      if (overflowing[id] !== over) overflowing[id] = over;
    };
    const ro = new ResizeObserver(check);
    ro.observe(node);
    check();
    return {
      // Kayıt silinmez: düğme ile yazı yer değiştirirken değer gidip gelmesin.
      destroy() {
        ro.disconnect();
      },
    };
  }

  /// Genişletmek yalnızca gösterilmeyen bir şey varsa anlamlı: önizleme kısaltılmış
  /// (200 karakter), birden çok satır var, satıra sığmıyor ya da dosyaların tam yolları.
  function expandable(item: ClipSummary): boolean {
    if (item.kind === "image" || item.vault) return false;
    if (item.kind === "files") return true;
    return item.preview.endsWith("…") || /\n/.test(item.preview) || !!overflowing[item.id];
  }

  async function toggleFull(item: ClipSummary) {
    if (item.kind === "image" || item.vault) return;
    if (item.id in fullText) {
      delete fullText[item.id];
      return;
    }
    try {
      const text = await invoke<string | null>("item_text", { id: item.id });
      if (text !== null) fullText[item.id] = text;
    } catch {
      // Silinmiş olabilir; liste yenilenince düzelir.
    }
  }

  // Kurtarma anahtarı: ilk açılışta gösterilir, Ayarlar'dan yeniden açılır. Geçmiş
  // açılamıyorsa (anahtar kayıp) pencere yalnızca kurtarma ekranını gösterir.
  let locked = $state(false);
  let recoveryKey = $state<string | null>(null);
  let recoveryNote = $state<string | null>(null);
  let unlockText = $state("");
  let unlockError = $state<string | null>(null);
  let unlocking = $state(false);

  async function showRecoveryKey() {
    recoveryNote = null;
    try {
      recoveryKey = await invoke<string>("recovery_key");
    } catch (e) {
      settingsError = String(e);
    }
  }

  async function copyRecoveryKey() {
    try {
      await invoke("copy_recovery_key");
      recoveryNote = t("Copied. It is not saved in your history.");
    } catch (e) {
      recoveryNote = String(e);
    }
  }

  async function saveRecoveryKey() {
    const path = await save({
      title: t("Save recovery key"),
      defaultPath: "Tuckler recovery key.txt",
      filters: [{ name: t("Text file"), extensions: ["txt"] }],
    });
    if (!path) return;
    try {
      await invoke("save_recovery_key", { path });
      recoveryNote = t("Saved. Keep the file away from this computer, e.g. on a USB stick.");
    } catch (e) {
      recoveryNote = String(e);
    }
  }

  // İlk açılıştaki uygulamalı tanıtım: kullanıcı örnek metni gerçekten kopyalar, hızlı
  // menüyle kutuya yapıştırır, önizler ve sabitler; her adım yapılınca kendiliğinden geçer.
  // Kart köşede durur, listeyi kapatmaz. Kurtarma anahtarı penceresinden sonra görünür;
  // bitince ya da kapatılınca bir daha açılmaz (Ayarlar'dan yeniden açılır).
  type TourStep = "welcome" | "copy" | "paste" | "search" | "preview" | "copyAs" | "pin" | "snippet" | "project" | "privacy" | "done";
  const TOUR: { step: TourStep; title: string; body: string }[] = [
    { step: "welcome", title: "Let's try Tuckler", body: "A few minutes, hands-on: you will copy, paste, search, keep a snippet and make a project. Each step moves on by itself once you have done it. Everything stays on this computer, encrypted." },
    { step: "copy", title: "Copy something", body: "Tuckler keeps everything you copy, in any app. Select the text below and press Ctrl+C." },
    { step: "paste", title: "Paste it with the quick menu", body: "The quick menu brings your copies to any app. Click in the box below, then press and release {hotkey} and pick the copy you just made. If it is not pasted on its own, press Ctrl+V." },
    { step: "search", title: "Find it again", body: "Type a few letters of your copy into the search box at the top. Small typos are fine. Filters help too: app:chrome, type:image, today, last 7 days." },
    { step: "preview", title: "Take a closer look", body: "Click a copy in the list and press Space to see it whole. In the preview, A and D move to the previous and next copy." },
    { step: "copyAs", title: "Copy it differently", body: "Right-click a copy and open Copy as: upper case, one line, Base64, camelCase and more. Your history keeps the original. Pick any one." },
    { step: "pin", title: "Keep it", body: "Press ● next to a copy to pin it. Pinned copies stay at the top and are kept when you clear your history." },
    { step: "snippet", title: "Snippets: text you use again and again", body: "An address, a reply, a signature. Right-click your copy, open Organize › Save as snippet…, give it a short name and save. Later, type that name in the quick menu to paste it. Snippets can also fill in today's date or the clipboard for you." },
    { step: "project", title: "Projects: keep work apart", body: "While a project is active, everything you copy goes into it, and you can make apps send their copies to a project on their own. Open the Projects tab above, type a name such as Work and press Add. Switch projects from the menu at the top left of Copies." },
    { step: "privacy", title: "Private by default", body: "Passwords and keys are not saved unless you choose to. Press {incognito} to pause recording before something private. Ctrl+S in the quick menu takes a screenshot, and you can hide parts of it before it is copied." },
    { step: "done", title: "You're all set", body: "Every setting is in the Settings tab: looks, languages, shortcuts and more. You can take this tour again from there." },
  ];
  let tour = $state<number | null>(null);
  // Adım yapıldı: kısa bir "Nice!" gösterilir, sonra sıradaki adıma geçilir.
  let tourOk = $state(false);
  const tourSample = $derived(t("Hello from Tuckler! This text came back from your history."));

  function tourText(text: string): string {
    return t(text, { hotkey: info?.menuHotkey.label ?? "Ctrl+Alt", incognito: info?.incognitoHotkey.label ?? "Ctrl+Alt+Z" });
  }

  function startTour() {
    tab = "history";
    loadHistory();
    tourOk = false;
    tour = 0;
  }

  function nextTour() {
    tourOk = false;
    if (tour === null) return;
    if (tour < TOUR.length - 1) tour++;
    else endTour();
  }

  function endTour() {
    tour = null;
    tourOk = false;
    if (info && !info.tutorialSeen) change("tutorialSeen", true);
  }

  /// Kullanıcı tanıtımın beklediği şeyi yaptı.
  function tourEvent(step: TourStep) {
    if (tour === null || tourOk || TOUR[tour].step !== step) return;
    tourOk = true;
    setTimeout(nextTour, 900);
  }

  async function tourCopyForMe() {
    try {
      await navigator.clipboard.writeText(tourSample);
    } catch (e) {
      say(String(e));
    }
  }

  async function confirmRecoverySaved() {
    await invoke("recovery_key_saved").catch(() => {});
    recoveryKey = null;
  }

  async function unlockHistory() {
    unlockError = null;
    unlocking = true;
    try {
      // Doğruysa uygulama yeniden başlar.
      await invoke("unlock_with_recovery_key", { key: unlockText });
    } catch (e) {
      unlockError = t(String(e));
    } finally {
      unlocking = false;
    }
  }

  async function startOver() {
    try {
      await invoke("start_over_without_history");
    } catch (e) {
      unlockError = String(e);
    }
  }

  let recordingFor = $state<HotkeyKey | null>(null);
  let hotkeyError = $state<{ key: HotkeyKey; text: string } | null>(null);
  const menuHotkeyCustom = $derived(info !== null && !MENU_HOTKEYS.some(([c]) => c === info!.menuHotkey.code));

  async function setHotkey(key: HotkeyKey, code: string) {
    hotkeyError = null;
    try {
      take(await invoke<SettingsInfo>("change_setting", { change: { key, value: code } }));
    } catch (e) {
      hotkeyError = { key, text: String(e) };
    }
  }

  async function startRecording(key: HotkeyKey) {
    hotkeyError = null;
    resetRecKeys();
    recordingFor = key;
    try {
      await invoke("record_hotkey", { on: true });
    } catch (e) {
      recordingFor = null;
      hotkeyError = { key, text: String(e) };
    }
  }

  function stopRecording() {
    if (recordingFor === null) return;
    recordingFor = null;
    invoke("record_hotkey", { on: false }).catch(() => {});
  }

  type RecordedHotkey = { cancelled: boolean; hotkey: HotkeyInfo | null; error: string | null };

  // Pencere öndeyken tuşlar klavye kancasına ulaşmıyor; kayıt burada, pencerenin
  // kendi tuş olaylarıyla yapılır. Kodlar hotkey.rs ile aynı: Ctrl=1, Alt=2, Shift=4.
  const MOD_BITS: Record<string, number> = {
    ControlLeft: 1,
    ControlRight: 1,
    AltLeft: 2,
    ShiftLeft: 4,
    ShiftRight: 4,
  };
  let recHeld = 0;
  let recPeak = 0;
  let recSpoiled = false;

  function resetRecKeys() {
    recHeld = 0;
    recPeak = 0;
    recSpoiled = false;
  }

  function finishRecording(code: string) {
    const key = recordingFor;
    if (key === null) return;
    recordingFor = null;
    invoke("record_hotkey", { on: false }).catch(() => {});
    setHotkey(key, code);
  }

  // Pencere öndeyken menü ve gizli mod kısayolları da buradan Rust'a iletilir
  // (kanca bu tuşları görmez). Değiştiriciler sol/sağ ayrı sanal tuş kodlarıyla gider.
  const MOD_VK: Record<string, number> = {
    ShiftLeft: 0xa0,
    ShiftRight: 0xa1,
    ControlLeft: 0xa2,
    ControlRight: 0xa3,
    AltLeft: 0xa4,
    AltRight: 0xa5,
    MetaLeft: 0x5b,
    MetaRight: 0x5c,
  };

  function forwardKey(e: KeyboardEvent, down: boolean) {
    if (e.repeat && down && MOD_VK[e.code] === undefined) return;
    const vk = MOD_VK[e.code] ?? e.keyCode;
    if (!vk) return;
    invoke("window_key", { vk, down, time: Math.floor(e.timeStamp) >>> 0 }).catch(() => {});
  }

  function resetWindowKeys() {
    invoke("window_keys_reset").catch(() => {});
  }

  function onRecordKeyDown(e: KeyboardEvent) {
    if (recordingFor === null) {
      forwardKey(e, true);
      return;
    }
    e.preventDefault();
    e.stopPropagation();
    if (e.repeat) return;
    if (e.code === "Escape") {
      stopRecording();
      return;
    }
    const bit = MOD_BITS[e.code];
    if (bit !== undefined) {
      recHeld |= bit;
      recPeak |= recHeld;
      return;
    }
    // AltGr ve Win kısayol olamaz.
    if (e.code === "AltRight" || e.code.startsWith("Meta")) {
      recSpoiled = true;
      return;
    }
    // Ctrl+Alt birlikte basılınca WebView bunu AltGr sayar ve ctrlKey/altKey'i false
    // verir; bu yüzden basılı değiştiriciler kendi tuttuğumuz listeden de alınır.
    const mods = recHeld | (e.ctrlKey ? 1 : 0) | (e.altKey ? 2 : 0) | (e.shiftKey ? 4 : 0);
    recSpoiled = true;
    finishRecording(`combo:${mods}:${e.keyCode}`);
  }

  function onRecordKeyUp(e: KeyboardEvent) {
    if (recordingFor === null) {
      forwardKey(e, false);
      return;
    }
    e.preventDefault();
    e.stopPropagation();
    const bit = MOD_BITS[e.code];
    if (bit !== undefined) recHeld &= ~bit;
    if (recHeld !== 0 && (e.ctrlKey || e.altKey || e.shiftKey || e.getModifierState("AltGraph"))) return;
    recHeld = 0;
    const peak = recPeak;
    const spoiled = recSpoiled;
    resetRecKeys();
    // Yalnız değiştiriciler: en az ikisi birlikte basılıp bırakıldıysa kaydedilir.
    if (!spoiled && (peak & (peak - 1)) !== 0) finishRecording(`mods:${peak}`);
  }

  function onRecorded(r: RecordedHotkey) {
    const key = recordingFor;
    recordingFor = null;
    if (key === null || r.cancelled || !r.hotkey) return;
    if (r.error) hotkeyError = { key, text: r.error };
    else setHotkey(key, r.hotkey.code);
  }

  // Değişiklik hemen uygulanır; Kaydet düğmesi yok (OQ-81).
  async function change(key: string, value: unknown) {
    try {
      take(await invoke<SettingsInfo>("change_setting", { change: { key, value } }));
      settingsError = null;
    } catch (e) {
      settingsError = String(e);
    }
  }

  async function setAutostart(enabled: boolean) {
    try {
      take(await invoke<SettingsInfo>("set_autostart", { enabled }));
      settingsError = null;
    } catch (e) {
      settingsError = String(e);
      await loadSettings();
    }
  }

  /// Kısayol listesini bütün olarak kaydeder; hata olursa hiçbir şey değişmez.
  async function saveShortcuts(
    list: { name: string; enabled: boolean; builtin: string | null; target: string | null }[],
    removed: string[] = info?.removedShortcuts ?? [],
  ) {
    try {
      const config = {
        removed,
        builtins: list.filter((s) => s.builtin).map((s) => ({ id: s.builtin, name: s.name, enabled: s.enabled })),
        custom: list.filter((s) => !s.builtin).map((s) => ({ name: s.name, target: s.target })),
      };
      take(await invoke<SettingsInfo>("save_shortcuts", { config }));
      shortcutError = null;
      return true;
    } catch (e) {
      shortcutError = String(e);
      // Kutulardaki geçersiz adlar kayıtlı adlara döner.
      if (info) names = info.shortcuts.map((s) => s.name);
      return false;
    }
  }

  function current() {
    return info?.shortcuts.map((s, i) => ({ ...s, name: names[i] ?? s.name })) ?? [];
  }

  function rename(i: number) {
    if (!info || names[i] === info.shortcuts[i].name) return;
    saveShortcuts(current());
  }

  function toggleShortcut(i: number) {
    saveShortcuts(current().map((s, j) => (j === i ? { ...s, enabled: !s.enabled } : s)));
  }

  /// Kendi eklenen kısayol hemen silinir; varsayılan silinirse "Varsayılanları geri getir" ile döner.
  function removeShortcut(i: number) {
    const gone = current()[i];
    const removed = gone?.builtin ? [...(info?.removedShortcuts ?? []), gone.builtin] : undefined;
    saveShortcuts(
      current().filter((_, j) => j !== i),
      removed,
    );
  }

  function restoreDefaultShortcuts() {
    saveShortcuts(current(), []);
  }

  async function addShortcut() {
    if (!newName.trim() || !newTarget.trim()) return;
    const ok = await saveShortcuts([
      ...current(),
      { name: newName, target: newTarget, builtin: null, enabled: true },
    ]);
    if (ok) {
      newName = "";
      newTarget = "";
    }
  }

  // Kota seçenekleri (MB); 0 = sınırsız. settings.rs QUOTA_CHOICES_MB ile aynı.
  const QUOTAS = [
    [0, "Unlimited"],
    [100, "100 MB"],
    [500, "500 MB"],
    [1024, "1 GB"],
    [5120, "5 GB"],
  ] as const;

  // Özel kota: listedeki değerlerden biri değilse "Özel" seçili görünür.
  // Sınırlar settings.rs QUOTA_MIN_MB / QUOTA_MAX_MB ile aynı.
  const QUOTA_MIN_MB = 10;
  const QUOTA_MAX_MB = 1024 * 1024;
  let customQuotaOpen = $state(false);
  // type="number" kutusu bağlanınca değer sayı (boşsa null) gelir.
  let customQuotaValue = $state<number | null>(null);
  let customQuotaUnit = $state<"MB" | "GB">("GB");
  const quotaIsCustom = $derived(info !== null && !QUOTAS.some(([v]) => v === info!.diskQuotaMb));

  function openCustomQuota() {
    const mb = info?.diskQuotaMb ?? 0;
    if (mb > 0 && mb % 1024 === 0) {
      customQuotaValue = mb / 1024;
      customQuotaUnit = "GB";
    } else if (mb > 0) {
      customQuotaValue = mb;
      customQuotaUnit = "MB";
    } else {
      customQuotaValue = null;
      customQuotaUnit = "GB";
    }
    customQuotaOpen = true;
  }

  function customQuotaMb(): number | null {
    const n = Number(customQuotaValue);
    if (customQuotaValue === null || !Number.isFinite(n) || n <= 0) return null;
    const mb = Math.round(customQuotaUnit === "GB" ? n * 1024 : n);
    return Math.min(QUOTA_MAX_MB, Math.max(QUOTA_MIN_MB, mb));
  }

  async function saveCustomQuota() {
    const mb = customQuotaMb();
    if (mb === null) return;
    await change("diskQuotaMb", mb);
    customQuotaOpen = false;
  }

  function sizeText(bytes: number) {
    if (bytes < 1024 * 1024) return `${Math.max(1, Math.round(bytes / 1024))} KB`;
    if (bytes < 1024 * 1024 * 1024) return `${(bytes / 1024 / 1024).toFixed(1)} MB`;
    return `${(bytes / 1024 / 1024 / 1024).toFixed(2)} GB`;
  }

  const UNLOCKS = [
    ["everyTime", "Every time"],
    ["oneMinute", "1 min"],
    ["fiveMinutes", "5 min"],
    ["fifteenMinutes", "15 min"],
  ] as const;

  const LIFETIMES = [
    ["hour", "1 hour"],
    ["day", "1 day"],
    ["twoDays", "2 days"],
    ["week", "7 days"],
    ["never", "Never"],
  ] as const;

  let newApp = $state("");
  type AppEntry = { name: string; key: string; exe: string };
  let apps = $state<AppEntry[] | null>(null);
  /// Hangi uygulama seçicisinin listesi açık ("excluded" ya da "project-<id>"); aynı anda bir tane.
  let appsOpen = $state<string | null>(null);

  // Liste, odak kutudan ve listeden çıkınca ya da kutu kaydırılıp görünmez olunca kapanır.
  function closeAppsOnFocusOut(e: FocusEvent) {
    const box = e.currentTarget as HTMLElement;
    if (!box.contains(e.relatedTarget as Node | null)) appsOpen = null;
  }

  function closeAppsWhenHidden(node: HTMLElement) {
    const io = new IntersectionObserver(([entry]) => {
      if (entry.isIntersecting || !appsOpen || !node.contains(document.activeElement)) return;
      appsOpen = null;
      if (node.contains(document.activeElement)) (document.activeElement as HTMLElement).blur();
    });
    io.observe(node.querySelector("input") ?? node);
    return { destroy: () => io.disconnect() };
  }

  async function loadApps() {
    if (apps) return;
    try {
      apps = await invoke<AppEntry[]>("app_list");
    } catch {
      apps = [];
    }
  }

  // Aramaya uyan, o listede henüz olmayan uygulamalar.
  function appMatches(taken: string[]) {
    const q = newApp.trim().toLowerCase();
    const have = new Set(taken);
    return (apps ?? [])
      .filter((a) => !have.has(a.key))
      .filter((a) => !q || a.name.toLowerCase().includes(q) || a.exe.toLowerCase().includes(q));
  }

  const appName = (key: string) => apps?.find((a) => a.key === key)?.name;

  /// Sunucudaki `user_category::app_key` ile aynı: dosya adı, küçük harf, .exe'siz.
  const appKey = (app: string) =>
    (app.trim().split(/[\\/]/).pop() ?? "").toLowerCase().replace(/\.exe$/, "");

  async function addExcluded(name: string) {
    if (!info || !name.trim()) return;
    await change("excludedApps", [...info.excludedApps, name.trim()]);
    newApp = "";
  }

  /// Listede olmayan bir programı dosyadan seçtirir (.exe).
  async function chooseExe(add: (exe: string) => void) {
    const picked = await open({
      multiple: false,
      title: t("Choose an app"),
      filters: [{ name: t("Programs"), extensions: ["exe"] }],
    });
    if (typeof picked === "string") add(picked);
  }

  async function browse(directory: boolean) {
    const picked = await open({ directory, multiple: false, title: directory ? t("Choose a folder") : t("Choose a program or file") });
    if (typeof picked === "string") newTarget = picked;
  }

  async function loadVault() {
    try {
      vault = await invoke<VaultStatus>("vault_status");
      vaultError = null;
    } catch (e) {
      vaultError = String(e);
    }
  }

  /// Geri alınamayan işlerden önce sorar; Vazgeç öntanımlıdır (Enter yanlışlıkla silmesin).
  function confirmFirst(title: string, body: string, action: string): Promise<boolean> {
    return new Promise((resolve) => {
      confirmBox = {
        title,
        body,
        action,
        done: (ok) => {
          confirmBox = null;
          resolve(ok);
        },
      };
    });
  }

  function askFor(title: string, pin: boolean, value = "", error: string | null = null): Promise<string | null> {
    return new Promise((resolve) => {
      ask = {
        title,
        pin,
        value,
        error,
        done: (v) => {
          ask = null;
          resolve(v);
        },
      };
    });
  }

  const VAULT_ERRORS: Record<string, string> = {
    "wrong-pin": "Wrong PIN. Try again.",
    "pin-locked": "Too many wrong PINs. Wait 30 seconds.",
    "no-verifier": "Windows Hello is not set up. Set a Tuckler PIN in Settings → Password vault.",
    "vault-disabled": "Turn on the password vault in Settings first.",
    cancelled: "",
  };

  /// Kasa değeri isteyen bir komutu çalıştırır; Hello yoksa PIN sorar, yanlışsa yeniden sorar.
  async function withUnlock(run: (pin: string | null) => Promise<void>): Promise<boolean> {
    let pin: string | null = null;
    for (;;) {
      try {
        await run(pin);
        return true;
      } catch (e) {
        const code = String(e);
        if (code === "pin-required" || code === "wrong-pin") {
          pin = await askFor(t("Enter your Tuckler PIN"), true, "", code === "wrong-pin" ? t(VAULT_ERRORS[code]) : null);
          if (pin === null) return false;
          continue;
        }
        if (code in VAULT_ERRORS) {
          if (VAULT_ERRORS[code]) error = t(VAULT_ERRORS[code]);
          return false;
        }
        error = code;
        return false;
      }
    }
  }

  async function moveToVault(item: number) {
    picker = null;
    const name = await askFor(t("Name for this password (optional)"), false);
    if (name === null) return;
    try {
      await invoke("move_to_vault", { id: item, name });
      await loadHistory();
    } catch (e) {
      error = VAULT_ERRORS[String(e)] ? t(VAULT_ERRORS[String(e)]) : String(e);
    }
  }

  async function vaultCopy(id: number) {
    const ok = await withUnlock((pin) => invoke("vault_copy", { id, pin }));
    if (ok) flashCopied(-id);
  }

  async function vaultRename(entry: VaultEntry) {
    const name = await askFor(t("Rename"), false, entry.name);
    if (name === null) return;
    await invoke("vault_rename", { id: entry.id, name }).catch((e) => (vaultError = String(e)));
    await loadVault();
  }

  async function vaultDelete(entry: VaultEntry) {
    await invoke("vault_delete", { id: entry.id }).catch((e) => (vaultError = String(e)));
    await loadVault();
  }

  async function setPin() {
    pinMsg = null;
    try {
      await invoke("vault_set_pin", { pin: pinNew, current: pinCurrent || null });
      pinNew = "";
      showPin = false;
      pinCurrent = "";
      pinMsg = t("PIN saved.");
      await loadVault();
    } catch (e) {
      pinMsg = VAULT_ERRORS[String(e)] ? t(VAULT_ERRORS[String(e)]) : String(e);
    }
  }

  async function loadHistory() {
    if (slice === "vault") {
      await loadVault();
      return;
    }
    try {
      setProjects(await invoke<ProjectInfo[]>("list_projects"));
      const info = await invoke<{ slices: SliceInfo[] }>("menu_slices");
      // Kenar çubuğu sabit sırada: önce Recent ve Pinned, sonra dolu kategoriler.
      const order = Object.keys(LABELS);
      // Kullanıcı kategorileri boş olsa da görünür ve en sonda durur.
      // Konular kategorilerden sonra, kullanıcı kategorilerinden önce; yalnızca dolu olanlar.
      const rank = (id: string) =>
        id.startsWith("user-") ? 1000 : id.startsWith("topic-") ? 500 + TOPICS.indexOf(id.slice(6) as never) : order.indexOf(id);
      const topicSlices = await invoke<SliceInfo[]>("topic_slices");
      slices = [...info.slices, ...topicSlices]
        // Kasa kenar çubuğunda ayrı düğmeyle durur; konular tek tek listelenir.
        .filter((x) => x.id !== "vault" && x.id !== "topics")
        .filter((x) => x.id === "recent" || x.id === "pinned" || x.id.startsWith("user-") || x.count > 0)
        .sort((a, b) => rank(a.id) - rank(b.id) || a.id.localeCompare(b.id, undefined, { numeric: true }));
      categories = await invoke<UserCategory[]>("user_categories");
      if (!slices.some((x) => x.id === slice)) slice = "recent";
      suggestions = userId(slice)
        ? await invoke<ClipSummary[]>("user_category_suggestions", { category: userId(slice) })
        : [];
      const q = query.trim();
      items = q
        ? await invoke<ClipSummary[]>("search_items", { query: q, slice, dayStartMs: new Date().setHours(0, 0, 0, 0) })
        : await invoke<ClipSummary[]>("slice_items", { slice });
      related = await invoke<Record<number, RelatedSummary[]>>("related_map", { ids: items.map((x) => x.id) });
      topics = await invoke<Record<number, string[]>>("topic_map", { ids: items.map((x) => x.id) });
      error = null;
    } catch (e) {
      error = String(e);
    }
  }

  async function switchProject(id: number) {
    try {
      setProjects(await invoke<ProjectInfo[]>("set_active_project", { id }));
    } catch (e) {
      error = String(e);
    }
    await loadHistory();
  }

  function chooseSlice(id: string) {
    slice = id;
    form = null;
    loadHistory();
  }

  function userId(id: string): number | null {
    return id.startsWith("user-") ? Number(id.slice(5)) : null;
  }

  function sliceName(id: string): string {
    const name = slices.find((x) => x.id === id)?.name;
    if (!name && id.startsWith("topic-")) return t(TOPIC_NAMES[id.slice(6)] ?? id.slice(6));
    return name ?? (LABELS[id] ? t(LABELS[id]) : id);
  }

  /// Kopyanın konusunu elle seçer (ya da kaldırır); model bu seçimden öğrenir.
  async function setTopic(item: number, topic: string | null) {
    picker = null;
    await act("set_item_topic", { id: item, topic });
  }

  const splitList = (s: string) =>
    s
      .split(",")
      .map((x) => x.trim())
      .filter(Boolean);

  function newCategory() {
    form = { id: 0, name: "", keywords: "", apps: [], pattern: "" };
    formError = null;
  }

  function editCategory() {
    const c = categories.find((c) => c.id === userId(slice));
    if (!c) return;
    if (c.apps.length) loadApps();
    form = { id: c.id, name: c.name, keywords: c.keywords.join(", "), apps: c.apps.map(appKey), pattern: c.pattern ?? "" };
    formError = null;
  }

  async function saveCategory() {
    if (!form) return;
    try {
      const saved = await invoke<UserCategory>("save_user_category", {
        category: {
          id: form.id,
          name: form.name,
          keywords: splitList(form.keywords),
          apps: form.apps,
          pattern: form.pattern.trim() || null,
        },
      });
      form = null;
      slice = `user-${saved.id}`;
      await loadHistory();
    } catch (e) {
      formError = String(e);
    }
  }

  async function deleteCategory() {
    const id = userId(slice);
    if (id === null) return;
    const ok = await confirmFirst(
      t("Delete the category “{name}”?", { name: sliceName(slice) }),
      t("The category is removed. The copies in it are not deleted."),
      t("Delete category"),
    );
    if (!ok) return;
    slice = "recent";
    await act("delete_user_category", { id });
  }

  async function openPicker(e: MouseEvent, item: number) {
    e.preventDefault();
    try {
      const inside = await invoke<number[]>("item_user_categories", { item });
      // Gruplar açılınca menü uzar: kenara yakın tıklamada içeri alınır.
      const x = Math.max(8, Math.min(e.clientX, window.innerWidth - 250));
      const y = Math.max(8, Math.min(e.clientY, window.innerHeight - 380));
      cursor = item;
      picker = { item, x, y, inside };
    } catch (err) {
      error = String(err);
    }
  }

  function say(text: string) {
    notice = text;
    clearTimeout(noticeTimer);
    noticeTimer = setTimeout(() => (notice = null), 3000);
  }

  /// Arka uçtan gelen bilinen hataların okunur karşılığı.
  function reason(e: unknown): string {
    const m = String(e);
    if (m.includes("not valid JSON")) return t("This copy is not valid JSON.");
    if (m.includes("not a color")) return t("This copy is not a color.");
    if (m.includes("not a date")) return t("This copy is not a date.");
    if (m.includes("not a number")) return t("This copy is not a number.");
    if (m.includes("not a link")) return t("This copy is not a link.");
    if (m.includes("no text found")) return t("No text was found in this image yet.");
    if (m.includes("not Base64 text")) return t("This copy is not Base64 text.");
    if (m.includes("nothing to decode")) return t("There is nothing to decode in this copy.");
    if (m.includes("not a calculation")) return t("This copy is not a calculation.");
    if (m.includes("has no formatting")) return t("This copy has no formatting to turn into Markdown.");
    if (m.includes("Choose a .png or .jpg")) return t("Choose a .png or .jpg file name.");
    if (m.includes("no QR code found")) return t("No QR code was found in this image.");
    if (m.includes("too long for a QR code")) return t("This copy is too long for a QR code.");
    return m;
  }

  // label: menüdeki adı (çevrilmemiş); bildirimde hangi biçimde kopyalandığı yazar.
  async function copyAs(item: number, transform: string, label: string) {
    picker = null;
    try {
      await invoke("copy_transformed", { id: item, transform });
      tourEvent("copyAs");
      flashCopied(item);
      say(t("Copied as {kind}", { kind: t(label) }));
    } catch (e) {
      say(reason(e));
    }
  }

  async function copyImageText(item: number) {
    picker = null;
    try {
      await invoke("copy_image_text", { id: item });
      flashCopied(item);
      say(t("Text in the image copied"));
    } catch (e) {
      say(reason(e));
    }
  }

  /// Renk kopyasının satırdaki örneği; yalnızca bilinen biçimler (CSS'e başka bir şey gitmez).
  function swatch(item: ClipSummary): string | null {
    if (item.category !== "color") return null;
    const v = item.preview.trim();
    if (/^#[0-9a-f]{3,8}$/i.test(v)) return v;
    if (/^(rgba?|hsla?)\([0-9.,%\s/deg]+\)$/i.test(v)) return v;
    return null;
  }

  async function startEdit(item: number) {
    picker = null;
    try {
      const text = await invoke<string | null>("item_text", { id: item });
      if (text != null) editing = { id: item, text, error: null };
    } catch (e) {
      say(reason(e));
    }
  }

  async function saveEdit() {
    if (!editing) return;
    try {
      await invoke("edit_item", { id: editing.id, text: editing.text });
      editing = null;
      say(t("Saved"));
      await loadHistory();
    } catch (e) {
      if (editing) editing.error = t(String(e));
    }
  }

  async function reveal(item: number) {
    picker = null;
    try {
      await invoke("reveal_item", { id: item });
    } catch (e) {
      say(t(String(e)));
    }
  }

  async function pinToScreen(item: number) {
    picker = null;
    try {
      await invoke("pin_to_screen", { id: item });
    } catch (e) {
      say(t(String(e)));
    }
  }

  /// Menü düğmesi: tık pencereye geçip menüyü kapatmasın, sonra eylem.
  function menu(fn: () => void) {
    return (e: MouseEvent) => {
      e.stopPropagation();
      fn();
    };
  }

  async function editNote(item: number) {
    picker = null;
    const current = items.find((x) => x.id === item)?.note ?? "";
    const note = await askFor(t("Note for this copy (search finds it)"), false, current);
    if (note === null) return;
    try {
      await invoke("set_note", { id: item, note });
      await loadHistory();
    } catch (e) {
      say(reason(e));
    }
  }

  // --- Büyük önizleme ---
  function closePreview() {
    if (preview?.image) URL.revokeObjectURL(preview.image);
    preview = null;
  }

  async function toggleQr() {
    if (!preview) return;
    if (preview.qr) {
      preview.qr = null;
      return;
    }
    const id = preview.id;
    try {
      const svg = await invoke<string>("item_qr", { id });
      if (preview?.id === id) preview.qr = svg;
    } catch (e) {
      say(reason(e));
    }
  }

  async function saveQr() {
    if (!preview) return;
    const id = preview.id;
    const path = await save({
      title: t("Save QR code"),
      defaultPath: "QR code.png",
      filters: [
        { name: "PNG", extensions: ["png"] },
        { name: "JPG", extensions: ["jpg", "jpeg"] },
      ],
    });
    if (!path) return;
    try {
      await invoke("save_qr", { id, path });
      say(t("QR code saved"));
    } catch (e) {
      say(reason(e));
    }
  }

  async function copyQr() {
    if (!preview) return;
    try {
      await invoke("copy_qr", { id: preview.id });
      say(t("QR code copied as an image"));
    } catch (e) {
      say(reason(e));
    }
  }

  async function showQr(id: number) {
    await openPreview(id);
    await toggleQr();
  }

  async function readQr(item: number) {
    picker = null;
    try {
      const text = await invoke<string>("read_qr", { id: item });
      flashCopied(item);
      say(t("QR code read and copied: {text}", { text: text.length > 60 ? text.slice(0, 60) + "…" : text }));
    } catch (e) {
      say(reason(e));
    }
  }

  async function openPreview(id: number) {
    picker = null;
    tourEvent("preview");
    const item = items.find((x) => x.id === id);
    if (!item) return;
    closePreview();
    cursor = id;
    preview = { id, text: null, image: null, size: null, percent: 100, qr: null };
    try {
      if (item.kind === "image") {
        const buf = await invoke<ArrayBuffer>("pin_image", { id });
        const url = URL.createObjectURL(new Blob([buf], { type: "image/bmp" }));
        if (preview?.id === id) preview.image = url;
        else URL.revokeObjectURL(url);
      } else if (!item.vault) {
        const text = await invoke<string | null>("item_text", { id });
        if (preview?.id === id) preview.text = text;
      }
    } catch (e) {
      say(reason(e));
    }
  }

  /// Önizlemede önceki/sonraki kopya (←/→).
  function previewStep(by: number) {
    if (!preview) return;
    const i = items.findIndex((x) => x.id === preview!.id);
    const next = items[i + by];
    if (next) openPreview(next.id);
  }

  function scaled(size: [number, number], percent: number): string {
    const k = percent / 100;
    return `${Math.max(1, Math.round(size[0] * k))} × ${Math.max(1, Math.round(size[1] * k))}`;
  }

  async function saveImage() {
    if (!preview) return;
    const { id, percent } = preview;
    const path = await save({
      title: t("Save image"),
      defaultPath: "Tuckler image.png",
      filters: [
        { name: "PNG", extensions: ["png"] },
        { name: "JPG", extensions: ["jpg", "jpeg"] },
      ],
    });
    if (!path) return;
    try {
      await invoke("save_image", { id, path, percent });
      say(t("Image saved"));
    } catch (e) {
      say(reason(e));
    }
  }

  async function copySmaller() {
    if (!preview) return;
    try {
      await invoke("copy_image_resized", { id: preview.id, percent: preview.percent });
      flashCopied(preview.id);
      say(t("Smaller image copied"));
    } catch (e) {
      say(reason(e));
    }
  }

  // --- Klavye ile liste ---
  function moveCursor(index: number) {
    const item = items[Math.max(0, Math.min(items.length - 1, index))];
    if (!item) return;
    cursor = item.id;
    tick().then(() => document.querySelector(`.history li[data-id="${item.id}"]`)?.scrollIntoView({ block: "nearest" }));
  }

  /// Geçmiş listesinde: ↑↓ gezinir, Enter ya da C kopyalar, Space önizler, Delete siler.
  /// Arama kutusunda yazarken de ↓ ile listeye inilir, Enter ilk sonucu kopyalar.
  function onListKey(e: KeyboardEvent) {
    if (tab !== "history" || slice === "vault" || locked || recordingFor || confirmBox) return;
    if (preview) {
      const onControl = e.target instanceof HTMLButtonElement || e.target instanceof HTMLSelectElement;
      // A önceki, D sonraki (oklar gibi); Ctrl/Alt ile basılınca ya da bir alana yazarken değil.
      const key = e.key.toLowerCase();
      const plain = !e.ctrlKey && !e.altKey && !e.metaKey && !(e.target instanceof HTMLInputElement || e.target instanceof HTMLTextAreaElement);
      if (e.key === "Escape" || (e.key === " " && !onControl)) {
        e.preventDefault();
        closePreview();
      } else if (e.key === "ArrowRight" || e.key === "ArrowDown" || (key === "d" && plain)) {
        e.preventDefault();
        previewStep(1);
      } else if (e.key === "ArrowLeft" || e.key === "ArrowUp" || (key === "a" && plain)) {
        e.preventDefault();
        previewStep(-1);
      } else if ((e.key === "Enter" && !onControl) || (key === "c" && plain && !e.shiftKey)) {
        e.preventDefault();
        copy(preview.id);
      }
      return;
    }
    if (picker || ask || editing || recoveryKey || snipEdit || confirmBox || !items.length) return;
    const el = e.target as HTMLElement;
    const inSearch = el instanceof HTMLInputElement && el.classList.contains("search");
    const typing = !inSearch && (el instanceof HTMLInputElement || el instanceof HTMLTextAreaElement || el instanceof HTMLSelectElement || el.isContentEditable);
    if (typing || e.altKey || e.metaKey) return;
    // Odaktaki düğmede Enter/Space o düğmeye aittir.
    const onButton = el instanceof HTMLButtonElement;
    const i = cursor === null ? -1 : items.findIndex((x) => x.id === cursor);
    switch (e.key) {
      case "ArrowDown":
        e.preventDefault();
        if (inSearch) el.blur();
        moveCursor(i + 1);
        break;
      case "ArrowUp":
        e.preventDefault();
        if (i <= 0) {
          cursor = null;
          document.querySelector<HTMLInputElement>("input.search")?.focus();
        } else moveCursor(i - 1);
        break;
      case "Home":
      case "End":
        if (inSearch) return;
        e.preventDefault();
        moveCursor(e.key === "Home" ? 0 : items.length - 1);
        break;
      case "Enter":
        // Arama kutusunda Enter ilk sonucu kopyalar; başka yerde yalnızca imleçteki kopyayı.
        if (onButton || (cursor === null && !inSearch)) return;
        e.preventDefault();
        copy(cursor ?? items[0].id);
        if (cursor === null) cursor = items[0].id;
        break;
      case " ":
        if (inSearch || onButton || cursor === null) return;
        e.preventDefault();
        openPreview(cursor);
        break;
      // C: imleçteki kopyayı doğrudan kopyalar (Enter gibi); arama kutusunda yazarken harf olarak kalır.
      case "c":
      case "C":
        if (inSearch || e.ctrlKey || e.shiftKey || cursor === null) return;
        e.preventDefault();
        copy(cursor);
        break;
      case "Delete":
        if (inSearch) return;
        e.preventDefault();
        if (selected.length) deleteSelected();
        else if (cursor !== null) {
          const gone = cursor;
          const after = items[i + 1] ?? items[i - 1];
          cursor = after?.id ?? null;
          act("delete_item", { id: gone });
        }
        break;
      case "Escape":
        selected = [];
        break;
    }
  }

  /// Shift+tık: imleçten tıklanan satıra kadar hepsi seçilir.
  function selectRange(to: number) {
    const a = items.findIndex((x) => x.id === cursor);
    const b = items.findIndex((x) => x.id === to);
    if (a < 0 || b < 0) return toggleSelect(to);
    const range = items.slice(Math.min(a, b), Math.max(a, b) + 1).map((x) => x.id);
    selected = [...selected, ...range.filter((id) => !selected.includes(id))];
  }

  // --- Başka uygulamaya sürükleme ---
  function dragStart(e: PointerEvent, item: ClipSummary) {
    dragFrom = null;
    if (e.button !== 0 || e.ctrlKey || e.shiftKey || linkFrom || combineFrom || item.vault) return;
    // Düğmeler, bağlantılı kopyalar ve açılmış metin (seçilebilir) sürüklemez.
    if ((e.target as HTMLElement).closest(".actions, .related, .meta button, pre.full")) return;
    dragFrom = { id: item.id, x: e.clientX, y: e.clientY };
  }

  function dragMove(e: PointerEvent) {
    if (!dragFrom) return;
    if (!(e.buttons & 1)) {
      dragFrom = null;
      return;
    }
    if (Math.hypot(e.clientX - dragFrom.x, e.clientY - dragFrom.y) < 8) return;
    const id = dragFrom.id;
    dragFrom = null;
    window.getSelection()?.removeAllRanges();
    // Bırakılana kadar Windows sürüklemeyi yürütür; sonra sonuç döner.
    invoke<boolean>("drag_item", { id })
      .then((dropped) => {
        if (dropped) say(t("Dropped"));
      })
      .catch((err) => say(reason(err)));
  }

  function toggleSelect(id: number) {
    selected = selected.includes(id) ? selected.filter((x) => x !== id) : [...selected, id];
  }

  async function deleteSelected() {
    if (
      selected.length > 1 &&
      !(await confirmFirst(
        t("Delete {count} copies?", { count: selected.length }),
        t("The selected copies are deleted from history. This cannot be undone."),
        t("Delete"),
      ))
    )
      return;
    try {
      const count = await invoke<number>("delete_items", { ids: selected });
      selected = [];
      say(t("{count} deleted", { count }));
      await loadHistory();
    } catch (e) {
      say(reason(e));
    }
  }

  async function pasteInOrder() {
    try {
      const count = await invoke<number>("start_paste_queue", { ids: selected });
      selected = [];
      if (count === 0) say(t("Nothing to paste in order (vault items are left out)."));
    } catch (e) {
      say(reason(e));
    }
  }

  async function clearUnpinned() {
    const ok = await confirmFirst(
      t("Delete all unpinned copies?"),
      t("Every copy that is not pinned is deleted, in all projects. This cannot be undone. Pinned copies, snippets and passwords in the vault stay."),
      t("Delete all"),
    );
    if (!ok) return;
    try {
      const count = await invoke<number>("clear_unpinned");
      backupNote = t("{count} deleted", { count });
    } catch (e) {
      backupNote = String(e);
    }
  }

  async function backupHistory() {
    backupNote = null;
    const path = await save({
      title: t("Back up history"),
      defaultPath: "Tuckler backup.tuckler",
      filters: [{ name: t("Tuckler backup"), extensions: ["tuckler"] }],
    });
    if (!path) return;
    try {
      await invoke("backup_history", { path });
      backupNote = t("Backup saved. It is encrypted; opening it on another computer needs your recovery key.");
    } catch (e) {
      backupNote = t(String(e));
    }
  }

  async function restoreHistory() {
    backupNote = null;
    const path = await open({
      title: t("Restore history"),
      multiple: false,
      directory: false,
      filters: [{ name: t("Tuckler backup"), extensions: ["tuckler"] }],
    });
    if (typeof path !== "string") return;
    const sure = await confirmFirst(
      t("Restore this backup?"),
      t("Your history is replaced with the backup and Tuckler restarts. The current history is kept as a file next to it."),
      t("Restore"),
    );
    if (!sure) return;
    const key = await askFor(t("Recovery key of that history (leave empty if the backup is from this computer)"), false);
    if (key === null) return;
    try {
      // Doğruysa uygulama yeniden başlar; şimdiki geçmiş silinmez, yanına konur.
      await invoke("restore_history", { path, key });
    } catch (e) {
      backupNote = t(String(e));
    }
  }

  function startCombine(item: number) {
    picker = null;
    linkFrom = null;
    combineFrom = items.find((x) => x.id === item) ?? null;
  }

  /// Birleştirme kipinde bir satıra tıklanınca ikisi alt alta yeni kopya olur.
  async function finishCombine(item: ClipSummary) {
    const from = combineFrom;
    combineFrom = null;
    if (!from || from.id === item.id) return;
    if (item.kind === "image" || item.vault) {
      say(t("Only text copies can be combined."));
      return;
    }
    try {
      await invoke("combine_items", { first: from.id, second: item.id });
      say(t("Combined and copied"));
      await loadHistory();
    } catch (e) {
      say(reason(e));
    }
  }

  function startLink(item: number) {
    picker = null;
    linkFrom = items.find((x) => x.id === item) ?? null;
  }

  /// Bağlama kipinde bir satıra tıklanınca iki öğe bağlanır.
  async function finishLink(item: ClipSummary) {
    const from = linkFrom;
    linkFrom = null;
    if (!from || from.id === item.id) return;
    await act("set_related", { a: from.id, b: item.id, linked: true });
  }

  async function toggleIn(category: number) {
    if (!picker) return;
    const on = !picker.inside.includes(category);
    const item = picker.item;
    picker = null;
    await act("set_in_user_category", { item, category, on });
  }

  function onQuery() {
    clearTimeout(searchTimer);
    searchTimer = setTimeout(loadHistory, 120);
  }

  async function act(cmd: string, args: Record<string, unknown>) {
    try {
      await invoke(cmd, args);
      await loadHistory();
    } catch (e) {
      error = String(e);
    }
  }

  function flashCopied(id: number) {
    copiedId = id;
    setTimeout(() => {
      if (copiedId === id) copiedId = null;
    }, 1200);
  }

  async function copy(id: number) {
    // Kasa token'ı ise doğrulama (Hello ya da PIN) istenir.
    if (await withUnlock((pin) => invoke("copy_item", { id, pin }))) flashCopied(id);
  }

  onMount(async () => {
    unlisten.push(
      await listen<ClipSummary>("clip-recorded", () => {
        if (tab === "history") loadHistory();
        tourEvent("copy");
      }),
      await listen("items-changed", () => {
        if (tab === "history") loadHistory();
      }),
      await listen<[number, number] | null>("paste-queue", ({ payload }) => (queue = payload)),
      await listen<string>("clip-skipped", () => {
        skipped += 1;
      }),
      await listen<RecordedHotkey>("hotkey-recorded", ({ payload }) => onRecorded(payload)),
      await listen<"history" | "settings" | "projects" | "snippets">("show-tab", ({ payload }) => {
        if (payload === "projects") showProjects();
        else if (payload === "snippets") showSnippets();
        else {
          tab = payload;
          if (payload === "settings") loadSettings();
          else loadHistory();
        }
      }),
    );
    // Pencere odağı kaybedince kayıt bırakılır; yoksa kısayollar kapalı kalırdı.
    window.addEventListener("blur", stopRecording);
    window.addEventListener("blur", resetWindowKeys);
    window.addEventListener("keydown", onRecordKeyDown, true);
    window.addEventListener("keyup", onRecordKeyUp, true);
    const status = await invoke<{ locked: boolean; showKey: boolean }>("recovery_status").catch(() => null);
    if (status?.locked) {
      locked = true;
      return;
    }
    loadHistory();
    if (status?.showKey) showRecoveryKey();
    await loadSettings();
    if (info && !info.tutorialSeen) startTour();
  });

  onDestroy(() => {
    unlisten.forEach((u) => u());
    window.removeEventListener("blur", stopRecording);
    window.removeEventListener("blur", resetWindowKeys);
    window.removeEventListener("keydown", onRecordKeyDown, true);
    window.removeEventListener("keyup", onRecordKeyUp, true);
    stopRecording();
  });

  const kindLabel = { text: "Text", files: "Files", image: "Image" } as const;

  const LABELS: Record<string, string> = {
    recent: "Recent",
    pinned: "Pinned",
    text: "Text",
    link: "Links",
    image: "Images",
    screenshot: "Screenshots",
    photo: "Photos",
    files: "Files",
    email: "Email",
    phone: "Phones",
    iban: "IBAN",
    color: "Colors",
    json: "JSON",
    path: "Paths",
    number: "Numbers",
    date: "Dates",
    ip: "IP addresses",
  };

  function timeOf(ms: number) {
    const d = new Date(ms);
    const sameDay = d.toDateString() === new Date().toDateString();
    return sameDay
      ? d.toLocaleTimeString(locale(), { hour: "2-digit", minute: "2-digit" })
      : d.toLocaleDateString(locale(), { day: "numeric", month: "short" });
  }

  // Henüz olmayan özelliklerin ayarları gri ve "Coming soon" yazılı görünür (OQ-77).
  type Soon = { label: string; value: string };
  const SOON: Record<string, Soon[]> = {
    General: [],
    Shortcuts: [],
    Menu: [
    ],
    Privacy: [
    ],
    Storage: [],
  };
</script>

{#snippet soon(group: string)}
  {#each SOON[group] ?? [] as s (s.label)}
    <div class="setting disabled" title={t("Coming soon")}>
      <span class="label">{t(s.label)}</span>
      <span class="value">{t(s.value)}</span>
      <span class="badge">{t("Coming soon")}</span>
    </div>
  {/each}
{/snippet}

<!-- Uygulama seçici: yüklü uygulamalarda arama, listede yoksa .exe dosyası seçme. -->
{#snippet pickerHead(key: "copyAs" | "dev" | "organize" | "tags", label: string)}
  <button
    class="head"
    aria-expanded={pickerGroup === key}
    onclick={(e) => {
      e.stopPropagation();
      pickerGroup = pickerGroup === key ? null : key;
    }}><span>{label}</span><span class="chev" aria-hidden="true">{pickerGroup === key ? "▾" : "▸"}</span></button
  >
{/snippet}

{#snippet appPicker(id: string, taken: string[], add: (app: string) => void, label: string)}
  <div class="app-picker" onfocusout={closeAppsOnFocusOut} use:closeAppsWhenHidden>
    <div class="add">
      <input
        value={appsOpen === id ? newApp : ""}
        oninput={(e) => (newApp = e.currentTarget.value)}
        placeholder={t("Search your apps")}
        spellcheck="false"
        aria-label={label}
        onfocus={() => {
          if (appsOpen !== id) newApp = "";
          appsOpen = id;
          loadApps();
        }}
        onkeydown={(e) => {
          if (e.key === "Enter") {
            e.preventDefault();
            add(appMatches(taken)[0]?.exe ?? newApp);
          }
          if (e.key === "Escape") appsOpen = null;
        }}
      />
      <button type="button" onclick={() => chooseExe(add)} title={t("Pick a program file that is not in the list")}>{t("Choose file…")}</button>
    </div>
    {#if appsOpen === id}
      <ul class="apps" aria-label={t("Apps")}>
        {#if apps === null}
          <li class="muted">{t("Loading apps…")}</li>
        {:else}
          {#each appMatches(taken).slice(0, 50) as a (a.key)}
            <li>
              <button type="button" onclick={() => add(a.exe)}>
                <span>{a.name}</span>
                <span class="muted">{a.exe}</span>
              </button>
            </li>
          {:else}
            <li class="muted">
              {#if newApp.trim()}{t('No app found. Press Enter to add "{name}" by name.', { name: newApp.trim() })}{:else}{t("No apps found.")}{/if}
            </li>
          {/each}
        {/if}
      </ul>
    {/if}
  </div>
{/snippet}

{#snippet toggle(checked: boolean, onchange: (v: boolean) => void, label: string)}
  <label class="switch">
    <input type="checkbox" {checked} onchange={(e) => onchange(e.currentTarget.checked)} aria-label={label} />
    <span class="track"></span>
  </label>
{/snippet}

<svelte:window
  onclick={() => (picker = null)}
  onkeydown={(e) => {
    if (e.key === "Escape" && (picker || linkFrom)) {
      picker = null;
      linkFrom = null;
      return;
    }
    onListKey(e);
  }}
  onpointermove={dragMove}
  onpointerup={() => (dragFrom = null)}
/>

{#if locked}
  <main class="locked">
    <h1 class="brand" aria-label="Tuckler"><Emblem size={28} /><Wordmark height={19} /></h1>
    <h2>{t("Your history is locked")}</h2>
    <p>
      {t("Tuckler cannot find the key that opens your history. This happens after Windows is reinstalled or the Windows account changes. Enter the recovery key you saved when you started using Tuckler.")}
    </p>
    <form
      onsubmit={(e) => {
        e.preventDefault();
        unlockHistory();
      }}
    >
      <!-- svelte-ignore a11y_autofocus -->
      <input
        class="recovery-input"
        bind:value={unlockText}
        placeholder="XXXX-XXXX-XXXX-…"
        spellcheck="false"
        autocomplete="off"
        autofocus
        aria-label={t("Recovery key")}
      />
      {#if unlockError}<p class="error">{unlockError}</p>{/if}
      <div class="row">
        <button type="submit" class="primary" disabled={unlocking || !unlockText.trim()}>{t("Unlock")}</button>
      </div>
    </form>
    <p class="note">
      {t("Lost the recovery key? You can start over with an empty history. The locked history is not deleted.")}
      <button
        class="link"
        onclick={async () => {
          if (
            await confirmFirst(
              t("Start over"),
              t("Start over with an empty history? The locked history is kept as a file next to the new one, but Tuckler cannot open it without the recovery key."),
              t("Start over"),
            )
          )
            startOver();
        }}>{t("Start over")}</button
      >
    </p>
  </main>
{:else}
<!-- Cam görünümünün mercek filtresi: yüzeyin ortası berrak, kenarlara doğru arkadaki
     içerik bükülür (kırmızı kanal yatay, yeşil kanal dikey kaydırma; ortada 128 = 0). -->
<svg class="lens-defs" aria-hidden="true" width="0" height="0">
  <filter id="glass-lens" x="0" y="0" width="100%" height="100%" color-interpolation-filters="sRGB">
    <feImage href="data:image/svg+xml,%3Csvg xmlns='http://www.w3.org/2000/svg' viewBox='0 0 100 100' preserveAspectRatio='none'%3E%3ClinearGradient id='r'%3E%3Cstop offset='0' stop-color='rgb(0,0,0)'/%3E%3Cstop offset='.22' stop-color='rgb(128,0,0)'/%3E%3Cstop offset='.78' stop-color='rgb(128,0,0)'/%3E%3Cstop offset='1' stop-color='rgb(255,0,0)'/%3E%3C/linearGradient%3E%3ClinearGradient id='g' x2='0' y2='1'%3E%3Cstop offset='0' stop-color='rgb(0,0,0)'/%3E%3Cstop offset='.3' stop-color='rgb(0,128,0)'/%3E%3Cstop offset='.7' stop-color='rgb(0,128,0)'/%3E%3Cstop offset='1' stop-color='rgb(0,255,0)'/%3E%3C/linearGradient%3E%3Crect width='100' height='100' fill='url(%23r)'/%3E%3Crect width='100' height='100' fill='url(%23g)' style='mix-blend-mode:screen'/%3E%3C/svg%3E" preserveAspectRatio="none" result="map" />
    <!-- Kenarlarda güçlü kırılma; kırmızı, yeşil ve mavi biraz farklı bükülür, böylece
         camın kenarında hafif bir renk sapması (gökkuşağı saçağı) oluşur. -->
    <feDisplacementMap in="SourceGraphic" in2="map" scale="30" xChannelSelector="R" yChannelSelector="G" result="dr" />
    <feColorMatrix in="dr" type="matrix" values="1 0 0 0 0  0 0 0 0 0  0 0 0 0 0  0 0 0 1 0" result="r" />
    <feDisplacementMap in="SourceGraphic" in2="map" scale="34" xChannelSelector="R" yChannelSelector="G" result="dg" />
    <feColorMatrix in="dg" type="matrix" values="0 0 0 0 0  0 1 0 0 0  0 0 0 0 0  0 0 0 1 0" result="g" />
    <feDisplacementMap in="SourceGraphic" in2="map" scale="38" xChannelSelector="R" yChannelSelector="G" result="db" />
    <feColorMatrix in="db" type="matrix" values="0 0 0 0 0  0 0 0 0 0  0 0 1 0 0  0 0 0 1 0" result="b" />
    <feBlend in="r" in2="g" mode="screen" result="rg" />
    <feBlend in="rg" in2="b" mode="screen" />
  </filter>
</svg>
<main class:wide={tab === "history"}>
  <header>
    <h1 class="brand" aria-label="Tuckler"><Emblem size={28} /><Wordmark height={19} /></h1>
    <nav bind:this={navEl}>
      {#if tabInd}
        <span
          class="tab-ind"
          aria-hidden="true"
          style:transform="translateX({tabInd.x}px)"
          style:width="{tabInd.w}px"
        ></span>
      {/if}
      <button
        class:current={tab === "history"}
        onclick={() => {
          tab = "history";
          loadHistory();
        }}>{t("Copies")}</button
      >
      <button class:current={tab === "snippets"} onclick={showSnippets}>{t("Snippets")}</button>
      <button class:current={tab === "projects"} onclick={showProjects}>{t("Projects")}</button>
      <button
        class:current={tab === "settings"}
        onclick={() => {
          tab = "settings";
          loadSettings();
        }}>{t("Settings")}</button
      >
    </nav>
  </header>

  {#key tab}
  <div class="tab-body">
  {#if tab === "settings"}
    {#if settingsError}<p class="error">{settingsError}</p>{/if}
    {#if info}
      <section>
        <h2>{t("General")}</h2>
        {@render soon("General")}
        <div class="setting">
          <span class="label">{t("Look")}</span>
          <select value={info.look} onchange={(e) => change("look", e.currentTarget.value)} aria-label={t("Look")}>
            {#each LOOKS as [value, name] (value)}
              <option {value}>{t(name)}</option>
            {/each}
          </select>
        </div>
        {#if LOOK_TINTS[info.look]}
          {@const tints = LOOK_TINTS[info.look]}
          {@const current = info.lookColors[info.look] ?? tints[0]}
          <div class="setting">
            <span class="label">{t("Look colour")}</span>
            <div class="tints" role="radiogroup" aria-label={t("Look colour")}>
              {#each tints as c, i (c)}
                <button
                  class="swatch"
                  role="radio"
                  aria-checked={current === c}
                  aria-label={i === 0 ? t("Look's own colour") : c}
                  title={i === 0 ? t("Look's own colour") : c}
                  style:background={c}
                  onclick={() => info && setLookColor(info.look, c)}
                ></button>
              {/each}
              <input
                type="color"
                class="free"
                value={current}
                title={t("Any colour")}
                aria-label={t("Any colour")}
                onchange={(e) => info && setLookColor(info.look, e.currentTarget.value)}
              />
            </div>
          </div>
        {/if}
        <div class="setting">
          <span class="label">{t("Animation")}</span>
          <select
            value={shownMotion}
            onchange={(e) => change("motion", e.currentTarget.value)}
            aria-label={t("Animation")}
          >
            <option value="auto">{t("{name} (look's own)", { name: t(motions[0][1]) })}</option>
            {#each motions.slice(1) as [value, name] (value)}
              <option {value}>{t(name)}</option>
            {/each}
            <option value="off">{t("Off")}</option>
          </select>
        </div>
        <div class="setting">
          <span class="label">{t("Screenshot tool")}</span>
          <select
            value={info.screenshotTool}
            onchange={(e) => change("screenshotTool", e.currentTarget.value)}
            aria-label={t("Screenshot tool")}
          >
            <option value="tuckler">Tuckler</option>
            <option value="windows">{t("Windows Snipping Tool")}</option>
          </select>
        </div>
        <div class="setting">
          <span class="label">{t("Patterns inside the ring menu")}</span>
          {@render toggle(info.ringDecor, (v) => change("ringDecor", v), t("Patterns inside the ring menu"))}
        </div>
        <div class="setting">
          <span class="label">{t("Interface language")}</span>
          <select value={info.language} onchange={(e) => change("language", e.currentTarget.value)} aria-label={t("Interface language")}>
            <option value="auto">{t("Same as Windows")}</option>
            {#each LANGUAGES as [code, name] (code)}
              <option value={code}>{name}</option>
            {/each}
          </select>
        </div>
        <div class="setting">
          <span class="label">{t(`Start with Windows`)}</span>
          {@render toggle(info.autostart, setAutostart, t("Start with Windows"))}
        </div>
        <div class="setting">
          <span class="label">{t("Tutorial")}</span>
          <button onclick={startTour}>{t("Show the tutorial again")}</button>
        </div>
      </section>

      <section>
        <h2>{t("Shortcuts")}</h2>
        <div class="setting">
          <span class="label">{t("Menu shortcut")}</span>
          <div class="segmented" role="radiogroup" aria-label={t("Menu shortcut")}>
            {#each MENU_HOTKEYS as [code, label] (code)}
              <button
                role="radio"
                aria-checked={info.menuHotkey.code === code}
                class:current={recordingFor !== "menuHotkey" && info.menuHotkey.code === code}
                onclick={() => {
                  stopRecording();
                  setHotkey("menuHotkey", code);
                }}>{label}</button
              >
            {/each}
            <button
              role="radio"
              aria-checked={menuHotkeyCustom}
              class:current={recordingFor === "menuHotkey" || (recordingFor === null && menuHotkeyCustom)}
              onclick={() => startRecording("menuHotkey")}
              >{recordingFor === "menuHotkey" ? t("Press the keys…") : menuHotkeyCustom ? info.menuHotkey.label : t("Custom…")}</button
            >
          </div>
        </div>
        {#if recordingFor === "menuHotkey"}
          <p class="note">{t("Press the new shortcut. Esc cancels.")}</p>
        {:else if hotkeyError?.key === "menuHotkey"}
          <p class="error">{t(hotkeyError.text)}</p>
        {:else if LAYOUT_SWITCH.includes(info.menuHotkey.code)}
          <p class="note">{t("Windows may also use this to switch the keyboard layout.")}</p>
        {/if}
        <div class="setting">
          <span class="label">{t(`Incognito mode on / off`)}</span>
          <div class="hotkey-pick">
            <span class="value">{info.incognitoHotkey.label}</span>
            <button
              class:current={recordingFor === "incognitoHotkey"}
              onclick={() => (recordingFor === "incognitoHotkey" ? stopRecording() : startRecording("incognitoHotkey"))}
              >{recordingFor === "incognitoHotkey" ? t("Press the keys…") : t("Change…")}</button
            >
          </div>
        </div>
        {#if recordingFor === "incognitoHotkey"}
          <p class="note">{t("Press the new shortcut. Esc cancels.")}</p>
        {:else if hotkeyError?.key === "incognitoHotkey"}
          <p class="error">{t(hotkeyError.text)}</p>
        {/if}
        <p class="note">{t("While incognito mode is on nothing is saved. It can also be turned on from the Tuckler icon in the system tray.")}</p>
        <div class="setting">
          <span class="label">{t("Ctrl+Alt+1…9 pastes your 1st to 9th latest copy")}</span>
          {@render toggle(info.pasteNth, (v) => change("pasteNth", v), t("Paste by number"))}
        </div>
        <p class="note">
          {t("No menu opens: the copy goes straight into the app in front. Only the left Alt key works, so AltGr characters like # and @ are not affected. Turn it off if you type characters with Ctrl+Alt.")}
        </p>
      </section>

      <section>
        <h2>{t("Menu")}</h2>
        <div class="setting">
          <span class="label">{t(`View`)}</span>
          <div class="segmented" role="radiogroup" aria-label={t("Menu view")}>
            <button
              role="radio"
              aria-checked={info.menuView === "ring"}
              class:current={info.menuView === "ring"}
              onclick={() => change("menuView", "ring")}>{t("Ring")}</button
            >
            <button
              role="radio"
              aria-checked={info.menuView === "list"}
              class:current={info.menuView === "list"}
              onclick={() => change("menuView", "list")}>{t("List")}</button
            >
          </div>
        </div>
        <div class="setting">
          <span class="label">{t(`Position`)}</span>
          <div class="segmented" role="radiogroup" aria-label={t("Menu position")}>
            <button
              role="radio"
              aria-checked={info.menuPosition === "cursor"}
              class:current={info.menuPosition === "cursor"}
              onclick={() => change("menuPosition", "cursor")}>{t("Next to the cursor")}</button
            >
            <button
              role="radio"
              aria-checked={info.menuPosition === "center"}
              class:current={info.menuPosition === "center"}
              onclick={() => change("menuPosition", "center")}>{t("Center of the screen")}</button
            >
          </div>
        </div>
        <div class="setting">
          <span class="label">{t(`Paste into the app when a copy is chosen`)}</span>
          {@render toggle(info.autoPaste, (v) => change("autoPaste", v), t("Paste automatically"))}
        </div>
        <div class="setting">
          <span class="label">{t(`Default paste format`)}</span>
          <div class="segmented" role="radiogroup" aria-label={t("Default paste format")}>
            <button
              role="radio"
              aria-checked={!info.plainPaste}
              class:current={!info.plainPaste}
              onclick={() => change("plainPaste", false)}>{t("Formatted")}</button
            >
            <button
              role="radio"
              aria-checked={info.plainPaste}
              class:current={info.plainPaste}
              onclick={() => change("plainPaste", true)}>{t("Plain text")}</button
            >
          </div>
        </div>
        <p class="note">
          {#if info.autoPaste}{t("Hold Shift while choosing to paste without formatting.")}{:else}{t("The chosen copy is put on the clipboard; paste it yourself with Ctrl+V. Hold Shift while choosing to put it there without formatting.")}{/if}
        </p>
        <h3>{t("Always paste plain text into")}</h3>
        <p class="note">{t("Formatting is dropped when you paste into these apps, like a chat or a terminal, whatever the default is.")}</p>
        {#if info.plainApps.length}
          <ul class="shortcuts">
            {#each info.plainApps as app (app)}
              <li>
                <span class="what">{appName(app) ?? app}</span>
                <button
                  class="icon"
                  onclick={() => change("plainApps", info!.plainApps.filter((a) => a !== app))}
                  aria-label={t("Remove {name}", { name: app })}>×</button
                >
              </li>
            {/each}
          </ul>
        {/if}
        {@render appPicker("plain", info.plainApps, (app) => change("plainApps", [...info!.plainApps, app]), t("Search apps that get plain text"))}
        <div class="setting">
          <span class="label">{t(`Search forgives typos`)}</span>
          {@render toggle(info.fuzzySearch, (v) => change("fuzzySearch", v), t("Fuzzy search"))}
        </div>
        <p class="note">
          {t("Also finds copies with a typo or a missing letter, after the exact matches. Turn it off to see only exact matches.")}
          {t("Filters: app:chrome, type:image, today, yesterday, last 7 days.")}
        </p>
        <div class="setting">
          <span class="label">{t("Remove tracking from links")}</span>
          {@render toggle(info.cleanLinks, (v) => change("cleanLinks", v), t("Remove tracking from links"))}
        </div>
        <p class="note">{t("Copying or pasting a link drops parts like utm_source and fbclid that only track you. The saved copy is not changed.")}</p>
        {@render soon("Menu")}
      </section>

      <section>
        <h2>{t("Notifications")}</h2>
        <div class="setting">
          <span class="label">{t(`"Saved" toast next to the cursor`)}</span>
          {@render toggle(info.savedToast, (v) => change("savedToast", v), t("Saved toast"))}
        </div>
        <div class="setting">
          <span class="label">{t(`"Not saved" warning for passwords, keys and ID numbers`)}</span>
          {@render toggle(info.skippedToast, (v) => change("skippedToast", v), t("Not saved warning"))}
        </div>
      </section>

      <section>
        <h2>{t("App shortcuts")}</h2>
        <p class="note">{t('Type a name in the menu search and press Enter to open it. Start with ">" to list them all.')}</p>
        <ul class="shortcuts">
          {#each info.shortcuts as s, i (s.builtin ?? `custom:${s.name}`)}
            <li class:off={!s.enabled}>
              <input
                class="name"
                bind:value={names[i]}
                maxlength="20"
                spellcheck="false"
                aria-label={t("Name for {name}", { name: t(s.title) })}
                onblur={() => rename(i)}
                onkeydown={(e) => {
                  if (e.key === "Enter") e.currentTarget.blur();
                }}
              />
              <span class="what" title={s.target ?? t(s.title)}>{t(s.title)}</span>
              {#if s.builtin}
                {@render toggle(s.enabled, () => toggleShortcut(i), t("Turn {name} on or off", { name: t(s.title) }))}
              {/if}
              <button class="icon" onclick={() => removeShortcut(i)} aria-label={t("Remove {name}", { name: s.name })}>×</button>
            </li>
          {/each}
        </ul>
        <div class="add">
          <input bind:value={newName} maxlength="20" placeholder={t("Name")} spellcheck="false" aria-label={t("New shortcut name")} />
          <input
            bind:value={newTarget}
            placeholder={t("Program, folder, file or https:// address")}
            spellcheck="false"
            aria-label={t("New shortcut target")}
            onkeydown={(e) => {
              if (e.key === "Enter") addShortcut();
            }}
          />
          <button onclick={() => browse(false)}>{t("File…")}</button>
          <button onclick={() => browse(true)}>{t("Folder…")}</button>
          <button class="primary" onclick={addShortcut} disabled={!newName.trim() || !newTarget.trim()}>{t("Add")}</button>
        </div>
        {#if info.removedShortcuts.length}
          <p class="note">
            {t("{count} default shortcuts removed.", { count: info.removedShortcuts.length })}
            <button class="link" onclick={restoreDefaultShortcuts}>{t("Bring back the default shortcuts")}</button>
          </p>
        {/if}
        {#if shortcutError}<p class="error">{shortcutError}</p>{/if}
      </section>

      <section>
        <h2>{t("Related copies")}</h2>
        <p class="note">{t("Tuckler links copies that belong together and shows them under each copy. Links you add yourself always stay.")}</p>
        {#each LINK_KINDS as [kind, mark, name, about] (kind)}
          <div class="setting">
            <span class="label"><span aria-hidden="true">{mark}</span> {t(name)}</span>
            {@render toggle(!info.relatedOff.includes(kind), (v) => setLinkKind(kind, v), t(name))}
          </div>
          <p class="note">{t(about)}</p>
        {/each}
      </section>

      <section>
        <h2>{t("Privacy")}</h2>
        <div class="setting">
          <span class="label">{t(`Secret detector sensitivity`)}</span>
          <div class="segmented" role="radiogroup" aria-label={t("Secret detector sensitivity")}>
            {#each ["off", "low", "normal", "high"] as const as level (level)}
              <button
                role="radio"
                aria-checked={info.secretSensitivity === level}
                class:current={info.secretSensitivity === level}
                onclick={() => change("secretSensitivity", level)}>{t(level[0].toUpperCase() + level.slice(1))}</button
              >
            {/each}
          </div>
        </div>
        <p class="note">
          {t('Copies that look like passwords or API keys are not saved. Known key formats (sk-…, ghp_…, AKIA…, JWT, private keys) are always caught unless this is Off. Higher means more look-alike passwords are caught, and more ordinary text by mistake. "Save anyway" on the warning keeps a copy.')}
        </p>
        <div class="setting">
          <span class="label">{t(`Count card numbers and national ID numbers (TC kimlik, SSN, UK NINO) as secret`)}</span>
          {@render toggle(info.personalSecrets, (v) => change("personalSecrets", v), t("Card and ID numbers"))}
        </div>
        <div class="setting">
          <span class="label">{t(`Keep items saved with "Save anyway" for`)}</span>
          <div class="segmented" role="radiogroup" aria-label={t("Lifetime of sensitive items")}>
            {#each LIFETIMES as [value, text] (value)}
              <button
                role="radio"
                aria-checked={info.sensitiveLifetime === value}
                class:current={info.sensitiveLifetime === value}
                onclick={() => change("sensitiveLifetime", value)}>{t(text)}</button
              >
            {/each}
          </div>
        </div>
        <div class="setting">
          <span class="label">{t("Recovery key")}</span>
          <button onclick={showRecoveryKey}>{t("Show…")}</button>
        </div>
        <p class="note">{t("Needed to open your history after Windows is reinstalled.")}</p>
        <div class="setting">
          <span class="label">{t("Encrypted backup")}</span>
          <span class="row">
            <button onclick={backupHistory}>{t("Back up…")}</button>
            <button onclick={restoreHistory}>{t("Restore…")}</button>
          </span>
        </div>
        <p class="note">{t("Restoring replaces your history and restarts Tuckler; the current history is kept as a file. Passwords in the vault only open on the computer they were saved on.")}</p>
        <div class="setting">
          <span class="label">{t("Delete all unpinned copies")}</span>
          <button onclick={clearUnpinned}>{t("Delete…")}</button>
        </div>
        {#if backupNote}<p class="note" role="status">{backupNote}</p>{/if}
        <h3>{t("Excluded apps")}</h3>
        <p class="note">{t("Nothing copied in these apps is saved, and no warning is shown.")}</p>
        {#if info.excludedApps.length}
          <ul class="shortcuts">
            {#each info.excludedApps as app (app)}
              <li>
                <span class="what">{appName(app) ?? app}</span>
                <button
                  class="icon"
                  onclick={() => change("excludedApps", info!.excludedApps.filter((a) => a !== app))}
                  aria-label={t("Remove {name}", { name: app })}>×</button
                >
              </li>
            {/each}
          </ul>
        {/if}
        {@render appPicker("excluded", info.excludedApps, addExcluded, t("Search apps to exclude"))}
        <div class="setting">
          <span class="label">{t(`Hide Tuckler from screenshots, recordings and screen sharing`)}</span>
          {@render toggle(info.hideFromCapture, (v) => change("hideFromCapture", v), t("Hide from screen capture"))}
        </div>
        <p class="note">
          {t("Teams, Zoom, Discord, OBS and screenshots see an empty area where Tuckler's windows are. Turn it off to take a screenshot of Tuckler itself.")}
        </p>
        {@render soon("Privacy")}
      </section>

      <section>
        <h2>{t("Password vault")}</h2>
        <div class="setting">
          <span class="label">{t(`Keep passwords in a vault`)}</span>
          {@render toggle(info.vaultEnabled, (v) => {
            change("vaultEnabled", v);
            if (v) loadVault();
          }, t("Password vault"))}
        </div>
        {#if info.vaultEnabled}
          <div class="setting">
            <span class="label">{t(`In the copy history`)}</span>
            <div class="segmented" role="radiogroup" aria-label={t("Vault form")}>
              <button
                role="radio"
                aria-checked={info.vaultForm === "encrypted"}
                class:current={info.vaultForm === "encrypted"}
                onclick={() => change("vaultForm", "encrypted")}>{t("Only in the vault")}</button
              >
              <button
                role="radio"
                aria-checked={info.vaultForm === "token"}
                class:current={info.vaultForm === "token"}
                onclick={() => change("vaultForm", "token")}>{t("Masked copy")}</button
              >
            </div>
          </div>
          <div class="setting">
            <span class="label">{t(`Ask again after`)}</span>
            <div class="segmented" role="radiogroup" aria-label={t("Unlock duration")}>
              {#each UNLOCKS as [value, text] (value)}
                <button
                  role="radio"
                  aria-checked={info.vaultUnlock === value}
                  class:current={info.vaultUnlock === value}
                  onclick={() => change("vaultUnlock", value)}>{t(text)}</button
                >
              {/each}
            </div>
          </div>
          <div class="setting">
            <span class="label">{t("Tuckler PIN")}{#if vault && !vault.hello} {t("(Windows Hello is not set up)")}{/if}</span>
            <form
              class="row"
              onsubmit={(e) => {
                e.preventDefault();
                setPin();
              }}
            >
              {#if vault?.pinSet}
                <input class="pin" type={showPin ? "text" : "password"} inputmode="numeric" autocomplete="off" bind:value={pinCurrent} placeholder={t("Current PIN")} aria-label={t("Current PIN")} />
              {/if}
              <input class="pin" type={showPin ? "text" : "password"} inputmode="numeric" autocomplete="off" bind:value={pinNew} placeholder={vault?.pinSet ? t("New PIN") : t("4–12 digits")} aria-label={t("New PIN")} />
              <button
                type="button"
                class="reveal"
                aria-pressed={showPin}
                title={showPin ? t("Hide PIN") : t("Show PIN")}
                aria-label={showPin ? t("Hide PIN") : t("Show PIN")}
                onclick={() => (showPin = !showPin)}
              >
                <svg viewBox="0 0 24 24" width="16" height="16" aria-hidden="true" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round">
                  <path d="M2 12s3.6-6.5 10-6.5S22 12 22 12s-3.6 6.5-10 6.5S2 12 2 12z" />
                  <circle cx="12" cy="12" r="2.8" />
                  {#if !showPin}<path d="M4 20 20 4" />{/if}
                </svg>
              </button>
              <button type="submit" disabled={pinNew.length < 4}>{vault?.pinSet ? t("Change") : t("Set PIN")}</button>
            </form>
          </div>
          {#if pinMsg}<p class="note">{pinMsg}</p>{/if}
          <p class="note">
            {#if vault && !vault.hello}{t("Passwords are encrypted for your Windows account and opened only after your Tuckler PIN confirms it is you (Windows Hello is not available here).")}{:else}{t("Passwords are encrypted for your Windows account and opened only after Windows Hello confirms it is you.")}{/if}
            {t('Right click a copy and choose Move to vault, or press Save to vault when Tuckler warns about a password. "Masked copy" keeps a row like "GitHub ••••••" in the history and pastes the real password after the check.')}
          </p>
        {/if}
      </section>

      <section>
        <h2>{t("Storage")}</h2>
        <div class="setting">
          <span class="label">{t(`Total disk quota`)}</span>
          <div class="segmented" role="radiogroup" aria-label={t("Total disk quota")}>
            {#each QUOTAS as [value, text] (value)}
              <button
                role="radio"
                aria-checked={info.diskQuotaMb === value}
                class:current={!customQuotaOpen && info.diskQuotaMb === value}
                onclick={() => {
                  customQuotaOpen = false;
                  change("diskQuotaMb", value);
                }}>{t(text)}</button
              >
            {/each}
            <button
              role="radio"
              aria-checked={quotaIsCustom}
              class:current={customQuotaOpen || quotaIsCustom}
              onclick={openCustomQuota}
              >{quotaIsCustom && !customQuotaOpen ? sizeText(info.diskQuotaMb * 1024 * 1024) : t("Custom")}</button
            >
          </div>
        </div>
        {#if customQuotaOpen}
          <form
            class="setting custom-quota"
            onsubmit={(e) => {
              e.preventDefault();
              saveCustomQuota();
            }}
          >
            <span class="label">{t("Custom quota")}</span>
            <div class="custom-quota-fields">
              <!-- svelte-ignore a11y_autofocus -->
              <input
                type="number"
                min="1"
                step="any"
                inputmode="decimal"
                autofocus
                aria-label={t("Custom quota")}
                bind:value={customQuotaValue}
                onkeydown={(e) => {
                  if (e.key === "Escape") customQuotaOpen = false;
                }}
              />
              <select aria-label={t("Unit")} bind:value={customQuotaUnit}>
                <option value="MB">MB</option>
                <option value="GB">GB</option>
              </select>
              <button type="submit" class="primary" disabled={customQuotaMb() === null}>{t("Save")}</button>
            </div>
          </form>
          <p class="note">{t("Between 10 MB and 1024 GB.")}</p>
        {/if}
        <p class="note">
          {t("Copies use {size} now. Over the limit, the oldest copies that are not pinned are deleted first; pinned copies and the newest copy stay.", { size: sizeText(info.usedBytes) })}
        </p>
      </section>
    {/if}
  {:else if tab === "projects"}
    <section>
      <h2>{t("Projects")}</h2>
      <p class="note">
        {t("A copy always goes to the active project. Copies from the apps listed under a project go to that project as well.")}
      </p>
      <ul class="projects">
        {#each projectForms as f (f.id)}
          {@const p = projects.find((x) => x.id === f.id)}
          <li>
            <div class="head">
              <button
                class="emoji"
                class:empty={!f.icon}
                aria-haspopup="true"
                aria-expanded={emojiFor === f.id}
                aria-label={t("Icon for {name}", { name: f.name })}
                onclick={() => (emojiFor = emojiFor === f.id ? null : f.id)}>{f.icon || "☺"}</button
              >
              <input
                class="name"
                bind:value={f.name}
                maxlength="40"
                aria-label={t("Name")}
                onchange={() => renameProject(f)}
              />
              <span class="count">{t("{count} copies", { count: p?.items ?? 0 })}</span>
              {#if p?.isDefault}
                <span class="tag">{t("Default")}</span>
              {:else}
                <button onclick={() => removeProject(f.id)}
                  >{t("Delete")}</button
                >
              {/if}
            </div>
            {#if emojiFor === f.id}
              <div class="emoji-grid" role="listbox" aria-label={t("Icon for {name}", { name: f.name })}>
                {#each PROJECT_EMOJIS as e (e)}
                  <button
                    role="option"
                    aria-selected={f.icon === e}
                    onclick={() => {
                      f.icon = e;
                      emojiFor = null;
                      styleProject(f);
                    }}>{e}</button
                  >
                {/each}
                <button
                  class="none"
                  role="option"
                  aria-selected={!f.icon}
                  onclick={() => {
                    f.icon = "";
                    emojiFor = null;
                    styleProject(f);
                  }}>{t("No icon")}</button
                >
              </div>
            {/if}
            <div class="colors" role="radiogroup" aria-label={t("Colour for {name}", { name: f.name })}>
              {#each PROJECT_COLORS as c (c)}
                <button
                  class="swatch"
                  role="radio"
                  aria-checked={f.color === c}
                  aria-label={c}
                  style:background={c}
                  onclick={() => {
                    f.color = c;
                    styleProject(f);
                  }}
                ></button>
              {/each}
              <input
                type="color"
                class="free"
                bind:value={f.color}
                title={t("Any colour")}
                aria-label={t("Any colour")}
                onchange={() => styleProject(f)}
              />
            </div>
            <p class="note">{t("Apps whose copies also go here")}</p>
            {#if f.apps.length}
              <ul class="shortcuts">
                {#each f.apps as app (app)}
                  <li>
                    <span class="what">{appName(app) ?? app}</span>
                    <button class="icon" onclick={() => removeProjectApp(f, app)} aria-label={t("Remove {name}", { name: app })}
                      >×</button
                    >
                  </li>
                {/each}
              </ul>
            {/if}
            {@render appPicker(`project-${f.id}`, f.apps, (app) => addProjectApp(f, app), t("Apps for {name}", { name: f.name }))}
          </li>
        {/each}
      </ul>
      <div class="add">
        <input
          bind:value={newProject}
          maxlength="40"
          placeholder={t("New project name")}
          aria-label={t("New project name")}
          onkeydown={(e) => {
            if (e.key === "Enter") addProject();
          }}
        />
        <button class="primary" onclick={addProject} disabled={!newProject.trim()}>{t("Add")}</button>
      </div>
      {#if projectError}<p class="error">{projectError}</p>{/if}
    </section>
  {:else if tab === "snippets"}
    <section>
      <h2>{t("Snippets")}</h2>
      <p class="note">
        {t("Type a snippet's name in the menu search and press Enter to paste it, or open the Snippets slice. Variables in the text are filled in when it is pasted.")}
      </p>
      {#if snippetsError}<p class="error">{snippetsError}</p>{/if}
      {#if snipEdit}
        <form
          class="snippet-edit"
          onsubmit={(e) => {
            e.preventDefault();
            saveSnippet();
          }}
        >
          <label>
            <span class="label">{t("Name")}</span>
            <input
              type="text"
              bind:this={snipNameInput}
              bind:value={snipEdit.name}
              maxlength="20"
              placeholder={t("e.g. sign")}
              onkeydown={(e) => e.key === "Escape" && (snipEdit = null)}
            />
          </label>
          <label>
            <span class="label">{t("Text")}</span>
            <textarea
              bind:this={snipBodyInput}
              bind:value={snipEdit.body}
              rows="8"
              onkeydown={(e) => {
                if (e.key === "Escape") snipEdit = null;
                else if (e.key === "Enter" && e.ctrlKey) saveSnippet();
              }}
            ></textarea>
          </label>
          <div class="vars" role="group" aria-label={t("Variables")}>
            <span class="label">{t("Variables")}</span>
            {#each SNIPPET_VARS as v (v.token)}
              <button type="button" class="var" title={t(v.help)} onclick={() => insertVariable(v.token)}>{v.token}</button>
            {/each}
          </div>
          {#if snipEdit.error}<p class="error">{t(snipEdit.error)}</p>{/if}
          <div class="row">
            <button type="submit" class="primary">{t("Save")}</button>
            <button type="button" onclick={() => (snipEdit = null)}>{t("Cancel")}</button>
          </div>
        </form>
      {:else}
        <button class="primary" onclick={() => openSnippetEditor({ id: null, name: "", body: "" })}>{t("New snippet")}</button>
      {/if}
      {#if snippets.length === 0}
        <p class="note">{t("No snippets yet. You can also right-click a copy and choose Save as snippet.")}</p>
      {:else}
        <ul class="snippets">
          {#each snippets as s (s.id)}
            <li>
              <span class="snip-name">{s.name}</span>
              <span class="snip-body" title={s.body}>{s.body}</span>
              <span class="actions">
                <button onclick={() => openSnippetEditor(s)}>{t("Edit")}</button>
                <button onclick={() => deleteSnippet(s.id)} aria-label={t("Delete")} title={t("Delete")}>×</button>
              </span>
            </li>
          {/each}
        </ul>
      {/if}
    </section>
  {:else}
    <div class="copies">
      <aside aria-label={t("Categories")}>
        {#if projects.length > 1}
          <label class="project-pick" style="--dot: {projects.find((p) => p.active)?.color ?? '#0a64d8'}">
            <span class="group">{t("Project")}</span>
            <select
              value={projects.find((p) => p.active)?.id}
              onchange={(e) => switchProject(Number(e.currentTarget.value))}
              aria-label={t("Project")}
            >
              {#each projects as p (p.id)}
                <option value={p.id}>{p.icon ? p.icon + " " : ""}{p.name}</option>
              {/each}
            </select>
          </label>
        {/if}
        {#each slices as x, i (x.id)}
          {#if x.id.startsWith("user-") && !slices[i - 1]?.id.startsWith("user-")}
            <span class="group">{t("Your categories")}</span>
          {/if}
          <button class="cat" class:current={slice === x.id} onclick={() => chooseSlice(x.id)}>
            <span>{sliceName(x.id)}</span>
            <span class="count">{x.count}</span>
          </button>
        {/each}
        <button class="cat new" onclick={newCategory}>{t("+ New category")}</button>
        {#if info?.vaultEnabled}
          <button class="cat" class:current={slice === "vault"} onclick={() => chooseSlice("vault")}>
            <span>🔐 {t("Vault")}</span>
            <span class="count">{vault?.entries.length ?? ""}</span>
          </button>
        {/if}
      </aside>
      <div class="pane">
        {#if form}
          <form
            class="catform"
            onsubmit={(e) => {
              e.preventDefault();
              saveCategory();
            }}
          >
            <h2>{form.id ? t("Edit category") : t("New category")}</h2>
            <label>{t("Name")} <input bind:value={form.name} maxlength="40" required /></label>
            <label
              >{t("Keywords")} <input bind:value={form.keywords} placeholder={t("invoice, receipt")} spellcheck="false" /></label
            >
            <div class="from-apps">
              <span>{t("From apps")}</span>
              {#if form.apps.length}
                <ul class="shortcuts">
                  {#each form.apps as app (app)}
                    <li>
                      <span class="what">{appName(app) ?? app}</span>
                      <button
                        type="button"
                        class="icon"
                        onclick={() => form && (form.apps = form.apps.filter((a) => a !== app))}
                        aria-label={t("Remove {name}", { name: app })}>×</button
                      >
                    </li>
                  {/each}
                </ul>
              {/if}
              {@render appPicker(
                "category",
                form.apps,
                (app) => {
                  if (!form || !app.trim()) return;
                  const key = appKey(app);
                  if (key && !form.apps.includes(key)) form.apps = [...form.apps, key];
                  newApp = "";
                },
                t("From apps"),
              )}
            </div>
            <label
              >{t("Pattern (regex)")} <input
                bind:value={form.pattern}
                placeholder="^JIRA-\d+$"
                spellcheck="false"
                class="mono"
              /></label
            >
            <p class="note">
              {t("A copy goes in when it contains one of the keywords or matches the pattern. If apps are given, it must also come from one of them. Saved copies are checked again when you save. Right click a copy to add or remove it by hand.")}
            </p>
            {#if formError}<p class="error">{formError}</p>{/if}
            <div class="row">
              <button type="submit" class="primary">{t("Save")}</button>
              <button type="button" onclick={() => (form = null)}>{t("Cancel")}</button>
            </div>
          </form>
        {/if}
        {#if userId(slice) !== null && !form}
          <div class="row cathead">
            <h2>{sliceName(slice)}</h2>
            <button onclick={editCategory}>{t("Edit")}</button>
            <button onclick={deleteCategory}>{t("Delete…")}</button>
          </div>
          {#if suggestions.length}
            <section class="suggest">
              <h2>{t("Suggested ({count})", { count: suggestions.length })}</h2>
              <p class="note">{t("These look like the copies you added by hand.")}</p>
              <ul>
                {#each suggestions as s (s.id)}
                  <li>
                    <span class="preview" title={s.preview}>{s.preview}</span>
                    <button onclick={() => act("set_in_user_category", { item: s.id, category: userId(slice), on: true })}
                      >{t("Add")}</button
                    >
                    <button onclick={() => act("set_in_user_category", { item: s.id, category: userId(slice), on: false })}
                      >{t("Not this")}</button
                    >
                  </li>
                {/each}
              </ul>
            </section>
          {/if}
        {/if}
        {#if slice === "vault"}
          <h2>{t("Password vault")}</h2>
          {#if vaultError}<p class="error">{vaultError}</p>{/if}
          {#if error}<p class="error">{error}</p>{/if}
          {#if !vault || vault.entries.length === 0}
            <p class="empty">
              {t("The vault is empty. Right click a copied password and choose Move to vault, or press Save to vault when Tuckler warns about a password.")}
            </p>
          {:else}
            <ul class="history">
              {#each vault.entries as v (v.id)}
                <li>
                  <span class="kind text">🔐</span>
                  <span class="preview">{v.name || v.sourceApp || t("Password")} ••••••</span>
                  <span class="actions">
                    <button onclick={() => vaultCopy(v.id)}>{copiedId === -v.id ? t("Copied") : t("Copy")}</button>
                    <button onclick={() => vaultRename(v)} title={t("Rename")}>{t("Rename")}</button>
                    <button onclick={() => vaultDelete(v)} aria-label={t("Delete")} title={t("Delete")}>×</button>
                  </span>
                  <span class="meta">{v.sourceApp ?? t("added by hand")} · {timeOf(v.createdAtMs)}</span>
                </li>
              {/each}
            </ul>
          {/if}
        {:else}
        <input
          class="search"
          type="search"
          bind:value={query}
          oninput={() => {
            onQuery();
            if (query.trim().length >= 2) tourEvent("search");
          }}
          placeholder={t("Search in {name}", { name: sliceName(slice) })}
          title={t("Filters: app:chrome, type:image, today, yesterday, last 7 days.")}
          spellcheck="false"
          aria-label={t("Search copies")}
        />
        {#if query.trim() && projects.length > 1}<p class="meta">{t("Searching every project")}</p>{/if}
        {#if skipped}<p class="meta">{t("{count} not saved this session (password)", { count: skipped })}</p>{/if}
        {#if error}
          <p class="empty">{t("Could not open history: {error}", { error })}</p>
        {:else if items.length === 0}
          <p class="empty">{query.trim() ? t("Nothing found.") : t("Copy something and it will show up here.")}</p>
        {:else}
          {#if linkFrom}
            <p class="linking">
              {t("Click a copy to link it with “{name}”.", { name: linkFrom.preview.slice(0, 40) })}
              <button onclick={() => (linkFrom = null)}>{t("Cancel")}</button>
            </p>
          {/if}
          {#if combineFrom}
            <p class="linking">
              {t("Click a copy to add it under “{name}”.", { name: combineFrom.preview.slice(0, 40) })}
              <button onclick={() => (combineFrom = null)}>{t("Cancel")}</button>
            </p>
          {/if}
          {#if notice}<p class="linking" role="status">{notice}</p>{/if}
          {#if queue}
            <p class="linking" role="status">
              {t("Paste in order: copy {n} of {total} is on the clipboard. Press Ctrl+V in your app for each.", { n: queue[0], total: queue[1] })}
              <button onclick={() => invoke("stop_paste_queue")}>{t("Stop")}</button>
            </p>
          {/if}
          {#if selected.length}
            <p class="linking selection">
              <span>{t("{count} selected", { count: selected.length })}</span>
              <span class="row">
                <button onclick={pasteInOrder} title={t("Each Ctrl+V pastes the next one, in the order you selected them")}>{t("Paste in order")}</button>
                <button onclick={deleteSelected}>{t("Delete")}</button>
                <button onclick={() => (selected = [])}>{t("Cancel")}</button>
              </span>
            </p>
          {/if}
          <p class="keys" aria-hidden="true">
            <span><kbd>↑</kbd><kbd>↓</kbd> {t("move")}</span>
            <span><kbd>Enter</kbd> / <kbd>C</kbd> {t("copy")}</span>
            <span><kbd>Space</kbd> {t("preview")}</span>
            <span><kbd>Del</kbd> {t("delete")}</span>
            <span><kbd>Ctrl</kbd>/<kbd>Shift</kbd>+{t("click to select several")}</span>
            <span>{t("drag a copy into any app")}</span>
          </p>
          <ul class="history" class:linking-mode={linkFrom || combineFrom}>
            {#each items as item (item.id)}
              <li
                data-id={item.id}
                class:selected={selected.includes(item.id)}
                class:cursor={cursor === item.id}
                oncontextmenu={(e) => openPicker(e, item.id)}
                onpointerdown={(e) => dragStart(e, item)}
                ondragstart={(e) => e.preventDefault()}
                ondblclick={(e) => {
                  if (!(e.target as HTMLElement).closest("button, pre.full")) openPreview(item.id);
                }}
                onclickcapture={(e) => {
                  // Shift+tık: aralık seçimi; Ctrl+tık: tek tek seçim (sırayla yapıştırma, toplu silme).
                  if (e.shiftKey && !linkFrom && !combineFrom && cursor !== null) {
                    e.stopPropagation();
                    e.preventDefault();
                    selectRange(item.id);
                    return;
                  }
                  if (e.ctrlKey && !linkFrom && !combineFrom) {
                    e.stopPropagation();
                    e.preventDefault();
                    toggleSelect(item.id);
                    cursor = item.id;
                    return;
                  }
                  if (!linkFrom && !combineFrom) {
                    cursor = item.id;
                    return;
                  }
                  if (!linkFrom && !combineFrom) return;
                  e.stopPropagation();
                  e.preventDefault();
                  if (combineFrom) finishCombine(item);
                  else finishLink(item);
                }}
              >
                <span class="kind {item.kind}"
                  >{t(kindLabel[item.kind])}{#if swatch(item)}<span class="swatch" style:background={swatch(item)} aria-hidden="true"></span>{/if}{#if item.vault}<span class="lock" title={t("Password in the vault; copying asks Windows Hello or your PIN")}>🔐</span>{/if}{#if item.sensitive}<span
                      class="lock"
                      title={t("Saved with Save anyway; deleted after the time set in Privacy")}>🔒</span
                    >{/if}</span
                >
                {#if item.kind === "image"}
                  <span class="preview"><Thumb id={item.id} height={48} /></span>
                {:else if item.id in fullText}
                  <pre class="preview full">{fullText[item.id]}</pre>
                {:else if expandable(item)}
                  <button class="preview expand" use:measure={item.id} title={t("Click to show all")} onclick={() => toggleFull(item)}
                    >{item.preview}</button
                  >
                {:else}
                  <!-- Tamamı zaten görünüyor: genişletilecek bir şey yok. -->
                  <span class="preview" use:measure={item.id}>{item.preview}</span>
                {/if}
                <span class="actions">
                  <button onclick={() => copy(item.id)}>{copiedId === item.id ? t("Copied") : t("Copy")}</button>
                  <button
                    class:current={item.pinned}
                    onclick={() => {
                      if (!item.pinned) tourEvent("pin");
                      act("set_pinned", { id: item.id, pinned: !item.pinned });
                    }}
                    aria-label={item.pinned ? t("Unpin") : t("Pin")}
                    title={item.pinned ? t("Unpin") : t("Pin")}>●</button
                  >
                  <button
                    onclick={(e) => {
                      e.stopPropagation();
                      openPicker(e, item.id);
                    }}
                    aria-label={t("More actions")}
                    title={t("More actions (or right click)")}>⋯</button
                  >
                  <button onclick={() => act("delete_item", { id: item.id })} aria-label={t("Delete")} title={t("Delete")}
                    >×</button
                  >
                </span>
                <span class="meta"
                  >{#if item.note}<button class="note-tag" onclick={() => editNote(item.id)} title={t("Edit note…")}>✎ {item.note}</button> · {/if}{item.sourceApp ?? t("unknown")} · {timeOf(item.lastUsedAtMs)}{#each topics[item.id] ?? [] as tp (tp)}
                    · <span class="topic-tag">◇ {t(TOPIC_NAMES[tp] ?? tp)}</span>{/each}{#if item.id in fullText}
                    · <button class="link" onclick={() => toggleFull(item)}>{t("Show less")}</button>{/if}</span
                >
                {#if related[item.id]?.length}
                  {@const rel = related[item.id]}
                  <!-- Alt alta sade satırlar: işaret, tek satır önizleme (tıklayınca kopyalar), × üzerine gelince. -->
                  <div class="related" role="group" aria-label={t("Related")}>
                    {#each relatedOpen[item.id] ? rel : rel.slice(0, RELATED_SHOWN) as r (r.id)}
                      <div class="rel" title={linkTitle(r)}>
                        <span class="mark" aria-hidden="true">{linkMark(r)}</span>
                        <button class="what" onclick={() => copy(r.id)} aria-label={t("Copy")}
                          >{#if r.sensitive && r.link !== "sensitive"}🔒 {/if}{oneLine(r.preview)}</button
                        >
                        {#if copiedId === r.id}<span class="done">{t("Copied")}</span>{/if}
                        <button
                          class="unlink"
                          onclick={() => act("set_related", { a: item.id, b: r.id, linked: false })}
                          aria-label={t("Unlink")}
                          title={t("Unlink")}>×</button
                        >
                      </div>
                    {/each}
                    {#if rel.length > RELATED_SHOWN}
                      <button class="link more" onclick={() => (relatedOpen[item.id] = !relatedOpen[item.id])}
                        >{relatedOpen[item.id] ? t("Show less") : t("{count} more related", { count: rel.length - RELATED_SHOWN })}</button
                      >
                    {/if}
                  </div>
                {/if}
              </li>
            {/each}
          </ul>
        {/if}
        {/if}
      </div>
    </div>
    {#if picker}
      {@const pi = items.find((x) => x.id === picker?.item)}
      <!-- Sık işler üstte; geri kalanı açılır gruplarda (Copy as, Developer, Organize, Topic & categories). -->
      <div class="picker" style="left: {picker.x}px; top: {picker.y}px; max-height: calc(100vh - {picker.y}px - 8px)" role="menu">
        {#if pi}
          {@const text = pi.kind === "text" && !pi.vault}
          <button role="menuitem" onclick={menu(() => ((picker = null), copy(pi.id)))}>{t("Copy")}<kbd>Enter</kbd></button>
          <button role="menuitem" onclick={menu(() => openPreview(pi.id))}>{t("Preview")}<kbd>Space</kbd></button>
          {#if text}
            <button role="menuitem" onclick={menu(() => startEdit(pi.id))}>{t("Edit…")}</button>
          {/if}
          {#if !pi.vault}
            <button role="menuitem" onclick={menu(() => editNote(pi.id))}>{pi.note ? t("Edit note…") : t("Add note…")}</button>
          {/if}
          {#if pi.kind === "files" || pi.category === "path"}
            <button role="menuitem" onclick={menu(() => reveal(pi.id))}>{t("Show in folder")}</button>
          {/if}
          {#if pi.kind !== "image" && !pi.vault}
            <button role="menuitem" onclick={menu(() => showQr(pi.id))}>{t("Show as QR code")}</button>
          {/if}
          {#if pi.kind === "image"}
            <button role="menuitem" onclick={menu(() => openPreview(pi.id))}>{t("Save or resize…")}</button>
            <button role="menuitem" onclick={menu(() => copyImageText(pi.id))}>{t("Copy text in image")}</button>
            <button role="menuitem" onclick={menu(() => readQr(pi.id))}>{t("Read QR code")}</button>
            <button role="menuitem" onclick={menu(() => pinToScreen(pi.id))}>{t("Pin to screen")}</button>
          {/if}
          {#if pi.kind !== "image" && !pi.vault}
            {@render pickerHead("copyAs", t("Copy as"))}
            {#if pickerGroup === "copyAs"}
              {#each [...(CATEGORY_TRANSFORMS[pi.category ?? ""] ?? []), ...TRANSFORMS] as [value, label] (value)}
                <button role="menuitem" class="sub" onclick={menu(() => copyAs(pi.id, value, label))}>{t(label)}</button>
              {/each}
            {/if}
            {@render pickerHead("dev", t("Developer"))}
            {#if pickerGroup === "dev"}
              {#each DEV_TRANSFORMS as [value, label] (value)}
                <button role="menuitem" class="sub" onclick={menu(() => copyAs(pi.id, value, label))}>{t(label)}</button>
              {/each}
            {/if}
          {/if}
          {@render pickerHead("organize", t("Organize"))}
          {#if pickerGroup === "organize"}
            <button role="menuitem" class="sub" onclick={menu(() => startLink(pi.id))}>{t("Link with another copy…")}</button>
            {#if pi.kind !== "image" && !pi.vault}
              <button role="menuitem" class="sub" onclick={menu(() => startCombine(pi.id))}>{t("Combine with another copy…")}</button>
              <button role="menuitem" class="sub" onclick={menu(() => saveAsSnippet(pi.id))}>{t("Save as snippet…")}</button>
            {/if}
            {#if info?.vaultEnabled && text}
              <button role="menuitem" class="sub" onclick={menu(() => moveToVault(pi.id))}>{t("Move to vault…")}</button>
            {/if}
          {/if}
          {#if (text && !pi.category) || categories.length}
            {@render pickerHead("tags", t("Topic & categories"))}
            {#if pickerGroup === "tags"}
              {#if text && !pi.category}
                {#each TOPICS as tp (tp)}
                  <button
                    role="menuitemradio"
                    class="sub"
                    aria-checked={(topics[pi.id] ?? []).includes(tp)}
                    onclick={menu(() => setTopic(pi.id, tp))}>{(topics[pi.id] ?? []).includes(tp) ? "✓" : ""} ◇ {t(TOPIC_NAMES[tp])}</button
                  >
                {/each}
                {#if topics[pi.id]?.length}
                  <button role="menuitem" class="sub" onclick={menu(() => setTopic(pi.id, null))}>{t("No topic")}</button>
                {/if}
              {/if}
              {#each categories as c (c.id)}
                <button
                  role="menuitemcheckbox"
                  class="sub"
                  aria-checked={picker.inside.includes(c.id)}
                  onclick={menu(() => toggleIn(c.id))}>{picker.inside.includes(c.id) ? "✓" : ""} {c.name}</button
                >
              {/each}
            {/if}
          {/if}
        {/if}
      </div>
    {/if}
  {/if}
  </div>
  {/key}
  {#if preview}
    {@const pv = items.find((x) => x.id === preview?.id)}
    {@const at = items.findIndex((x) => x.id === preview?.id)}
    <div
      class="ask-backdrop"
      role="presentation"
      onclick={(e) => {
        e.stopPropagation();
        closePreview();
      }}
    >
      <!-- svelte-ignore a11y_click_events_have_key_events -->
      <div class="ask big-preview" role="dialog" aria-modal="true" aria-label={t("Preview")} tabindex="-1" onclick={(e) => e.stopPropagation()}>
        <div class="pv-head">
          <span class="meta"
            >{#if pv}{t(kindLabel[pv.kind])} · {pv.sourceApp ?? t("unknown")} · {timeOf(pv.lastUsedAtMs)}{/if}{#if at >= 0}
              · {at + 1} / {items.length}{/if}</span
          >
          <button class="icon" onclick={closePreview} aria-label={t("Close")} title={t("Close")}>×</button>
        </div>
        {#if pv?.note}<p class="pv-note">✎ {pv.note}</p>{/if}
        {#if pv?.kind === "image"}
          {#if preview.image}
            <img
              class="pv-image"
              src={preview.image}
              alt=""
              onload={(e) => {
                const img = e.currentTarget as HTMLImageElement;
                if (preview) preview.size = [img.naturalWidth, img.naturalHeight];
              }}
            />
          {:else}
            <p class="meta">{t("Loading…")}</p>
          {/if}
        {:else if pv?.vault}
          <p class="meta">{t("Password in the vault; copying asks Windows Hello or your PIN")}</p>
        {:else if preview.qr}
          <!-- Arka uçta üretilen SVG: yalnızca kareler, kopyanın metni içinde yok. -->
          <div class="pv-qr" role="img" aria-label={t("QR code")}>{@html preview.qr}</div>
          <p class="meta pv-qr-note">{t("Scan it with a phone camera. Nothing leaves this computer.")}</p>
        {:else}
          <pre class="pv-text">{preview.text ?? pv?.preview ?? ""}</pre>
          {#if preview.text !== null}
            <p class="meta">
              {t("{count} characters", { count: [...preview.text].length })} · {t("{count} lines", { count: preview.text.split("\n").length })}
            </p>
          {/if}
        {/if}
        <div class="row pv-actions">
          <button class="primary" onclick={() => copy(preview!.id)}>{copiedId === preview.id ? t("Copied") : t("Copy")}</button>
          {#if pv?.kind === "image"}
            <label class="pv-size"
              >{t("Size")}
              <select bind:value={preview.percent}>
                {#each [100, 75, 50, 25] as p (p)}
                  <option value={p}>{p}%{#if preview.size} ({scaled(preview.size, p)}){/if}</option>
                {/each}
              </select>
            </label>
            <button onclick={saveImage}>{t("Save as PNG / JPG…")}</button>
            {#if preview.percent < 100}<button onclick={copySmaller}>{t("Copy smaller")}</button>{/if}
          {/if}
          {#if pv && pv.kind !== "image" && !pv.vault}
            <button class:current={!!preview.qr} onclick={toggleQr}>{preview.qr ? t("Show text") : t("QR code")}</button>
            {#if preview.qr}
              <button onclick={saveQr}>{t("Save QR as PNG / JPG…")}</button>
              <button onclick={copyQr}>{t("Copy QR as image")}</button>
            {/if}
          {/if}
          {#if pv && !pv.vault}<button onclick={() => editNote(pv.id)}>{pv.note ? t("Edit note…") : t("Add note…")}</button>{/if}
        </div>
        {#if notice}<p class="meta" role="status">{notice}</p>{/if}
        <p class="keys" aria-hidden="true">
          <span><kbd>A</kbd><kbd>D</kbd> / <kbd>←</kbd><kbd>→</kbd> {t("previous / next")}</span>
          <span><kbd>Enter</kbd> / <kbd>C</kbd> {t("copy")}</span>
          <span><kbd>Esc</kbd> {t("close")}</span>
        </p>
      </div>
    </div>
  {/if}
  {#if editing}
    <div class="ask-backdrop" role="presentation" onclick={(e) => e.stopPropagation()}>
      <form
        class="ask edit"
        onsubmit={(e) => {
          e.preventDefault();
          saveEdit();
        }}
      >
        <h2>{t("Edit copy")}</h2>
        <!-- svelte-ignore a11y_autofocus -->
        <textarea
          bind:value={editing.text}
          autofocus
          spellcheck="false"
          aria-label={t("Edit copy")}
          onkeydown={(e) => {
            if (e.key === "Escape") editing = null;
            if (e.key === "Enter" && e.ctrlKey) {
              e.preventDefault();
              saveEdit();
            }
          }}
        ></textarea>
        {#if editing.error}<p class="error">{editing.error}</p>{/if}
        <div class="row">
          <button type="submit" class="primary">{t("Save")}</button>
          <button type="button" onclick={() => (editing = null)}>{t("Cancel")}</button>
        </div>
      </form>
    </div>
  {/if}

  {#if ask}
    <div class="ask-backdrop" role="presentation" onclick={(e) => e.stopPropagation()}>
      <form
        class="ask"
        onsubmit={(e) => {
          e.preventDefault();
          ask?.done(ask.value);
        }}
      >
        <h2>{ask.title}</h2>
        <!-- svelte-ignore a11y_autofocus -->
        <input
          type={ask.pin ? "password" : "text"}
          inputmode={ask.pin ? "numeric" : "text"}
          bind:value={ask.value}
          maxlength={ask.pin ? 12 : 200}
          autofocus
          aria-label={ask.title}
          onkeydown={(e) => {
            if (e.key === "Escape") ask?.done(null);
          }}
        />
        {#if ask.error}<p class="error">{ask.error}</p>{/if}
        <div class="row">
          <button type="submit" class="primary">{t("OK")}</button>
          <button type="button" onclick={() => ask?.done(null)}>{t("Cancel")}</button>
        </div>
      </form>
    </div>
  {/if}

  {#if recoveryKey}
    <div class="ask-backdrop" role="presentation">
      <div class="ask recovery" role="dialog" aria-modal="true" aria-label={t("Your recovery key")}>
        <h2>{t("Your recovery key")}</h2>
        <p class="note">
          {t("Your history is encrypted with a key that only this Windows account holds. If Windows is reinstalled, Tuckler needs this recovery key to open your history. Keep it somewhere safe, away from this computer.")}
        </p>
        <code class="recovery-key">{recoveryKey}</code>
        <div class="row">
          <button onclick={copyRecoveryKey}>{t("Copy")}</button>
          <button onclick={saveRecoveryKey}>{t("Save to file…")}</button>
        </div>
        {#if recoveryNote}<p class="note">{recoveryNote}</p>{/if}
        <div class="row">
          <button class="primary" onclick={confirmRecoverySaved}>{t("I have saved it")}</button>
          <button onclick={() => (recoveryKey = null)}>{t("Later")}</button>
        </div>
      </div>
    </div>
  {/if}
</main>
{/if}

{#if tour !== null && !recoveryKey && !locked}
  {@const card = TOUR[tour]}
  <!-- Köşede duran kart: liste, önizleme ve hızlı menü kullanılabilir kalır. -->
  <!-- Sağ tık menüsü, snippet düzenleyicisi ya da onay penceresi açıkken kart onların arkasına geçer. -->
  <div class="tour" class:under={picker !== null || snipEdit !== null || confirmBox !== null} role="dialog" aria-label={t("Tutorial")}>
    <div class="tour-head">
      <h2>{t(card.title)}</h2>
      <button class="tour-close" onclick={endTour} aria-label={t("Close")} title={t("Close")}>×</button>
    </div>
    <p class="note">{tourText(card.body)}</p>
    {#if card.step === "copy"}
      <p class="tour-sample">{tourSample}</p>
      <button class="link" onclick={tourCopyForMe}>{t("Copy it for me")}</button>
    {:else if card.step === "paste"}
      <textarea class="tour-paste" rows="2" placeholder={t("Paste here")} onpaste={() => tourEvent("paste")}></textarea>
    {/if}
    <div class="tour-dots" aria-hidden="true">
      {#each TOUR as _, i (i)}<span class:on={i === tour}></span>{/each}
    </div>
    <div class="row">
      {#if tourOk}
        <span class="tour-ok" role="status">✓ {t("Nice!")}</span>
      {:else if card.step === "welcome"}
        <button onclick={endTour}>{t("Skip")}</button>
        <span class="tour-gap"></span>
        <button class="primary" onclick={nextTour}>{t("Start")}</button>
      {:else if card.step === "privacy"}
        <span class="tour-gap"></span>
        <button class="primary" onclick={nextTour}>{t("Next")}</button>
      {:else if card.step === "done"}
        <span class="tour-gap"></span>
        <button class="primary" onclick={endTour}>{t("Finish")}</button>
      {:else}
        <span class="tour-gap"></span>
        <button onclick={nextTour}>{t("Skip this step")}</button>
      {/if}
    </div>
  </div>
{/if}

{#if confirmBox}
  <!-- Kritik onay: ortada, ne olacağını anlatır; Vazgeç odakta başlar. -->
  <div
    class="ask-backdrop confirm-backdrop"
    role="presentation"
    onclick={(e) => {
      e.stopPropagation();
      confirmBox?.done(false);
    }}
  >
    <!-- svelte-ignore a11y_click_events_have_key_events -->
    <div
      class="ask confirm"
      role="alertdialog"
      aria-modal="true"
      aria-labelledby="confirm-title"
      aria-describedby="confirm-body"
      tabindex="-1"
      onclick={(e) => e.stopPropagation()}
      onkeydown={(e) => {
        if (e.key === "Escape") {
          e.stopPropagation();
          confirmBox?.done(false);
        }
      }}
    >
      <span class="confirm-icon" aria-hidden="true">!</span>
      <h2 id="confirm-title">{confirmBox.title}</h2>
      <p id="confirm-body" class="confirm-body">{confirmBox.body}</p>
      <div class="row confirm-actions">
        <!-- svelte-ignore a11y_autofocus -->
        <button autofocus onclick={() => confirmBox?.done(false)}>{t("Cancel")}</button>
        <button class="danger" onclick={() => confirmBox?.done(true)}>{confirmBox.action}</button>
      </div>
    </div>
  </div>
{/if}

<style>
  :root {
    font-family: "Segoe UI Variable", "Segoe UI", system-ui, sans-serif;
    font-size: 14px;
    color: #1b1b1b;
    background: #f7f7f7;
    /* Yerli kontroller (açılır liste, kaydırma çubuğu, sayı okları) temaya uysun. */
    color-scheme: light dark;
    --card: #fff;
    --line: #e5e5e5;
    --muted: #6b6b6b;
    --accent: var(--accent-os, #0a64d8);
  }

  main {
    padding: 16px 20px 32px;
    max-width: 680px;
    margin: 0 auto;
  }
  main.wide {
    max-width: none;
  }

  .project-pick {
    display: flex;
    flex-direction: column;
    gap: 4px;
    margin-bottom: 10px;
  }
  .project-pick select {
    border-inline-start: 4px solid var(--dot);
  }

  .copies {
    display: flex;
    gap: 16px;
    align-items: flex-start;
  }
  aside {
    display: flex;
    flex-direction: column;
    gap: 2px;
    width: 160px;
    flex: none;
    position: sticky;
    top: 16px;
  }
  .cat {
    display: flex;
    justify-content: space-between;
    border: none;
    background: transparent;
    text-align: left;
    padding: 6px 10px;
  }
  .cat.current {
    background: var(--card);
    color: inherit;
    font-weight: 600;
    box-shadow: inset 3px 0 0 var(--accent);
  }
  .group {
    font-size: 11px;
    color: var(--muted);
    padding: 10px 10px 2px;
  }
  .cat.new {
    color: var(--accent);
    margin-top: 6px;
  }
  .row {
    display: flex;
    gap: 6px;
    align-items: center;
  }
  .cathead {
    margin-bottom: 8px;
  }
  .cathead h2 {
    flex: 1;
    margin: 0;
    font-size: 15px;
  }
  button.danger {
    border-color: #c42b1c;
    color: #c42b1c;
  }
  .catform {
    background: var(--card);
    border: 1px solid var(--line);
    border-radius: 10px;
    padding: 4px 14px 12px;
    margin-bottom: 12px;
    display: flex;
    flex-direction: column;
    gap: 8px;
  }
  .catform label {
    display: flex;
    flex-direction: column;
    gap: 2px;
    font-size: 12px;
    color: var(--muted);
  }
  .from-apps {
    display: flex;
    flex-direction: column;
    gap: 4px;
    font-size: 12px;
    color: var(--muted);
  }
  .from-apps :is(ul, .app-picker) {
    color: var(--fg, inherit);
    font-size: 14px;
  }
  .catform input {
    font: inherit;
    font-size: 14px;
    color: var(--fg, inherit);
    background: transparent;
    border: 1px solid var(--line);
    border-radius: 6px;
    padding: 4px 8px;
  }
  .mono {
    font-family: ui-monospace, "Cascadia Mono", Consolas, monospace;
  }
  .suggest {
    padding: 4px 14px 10px;
  }
  .suggest li {
    display: flex;
    gap: 6px;
    align-items: center;
    padding: 4px 0;
    border-top: 1px solid var(--line);
  }
  .suggest .preview {
    flex: 1;
    min-width: 0;
  }
  .topic-tag {
    opacity: 0.85;
  }
  .related {
    grid-column: 1 / -1;
    display: flex;
    flex-direction: column;
    gap: 1px;
    margin: 4px 0 0 2px;
    padding-left: 10px;
    border-left: 2px solid var(--line);
    font-size: 12px;
    min-width: 0;
  }
  .related .rel {
    display: flex;
    align-items: center;
    gap: 6px;
    min-width: 0;
    border-radius: 5px;
  }
  .related .rel:hover {
    background: color-mix(in srgb, var(--line) 35%, transparent);
  }
  .related .mark {
    flex: none;
    width: 1.2em;
    text-align: center;
    color: var(--muted);
  }
  .related .what {
    flex: 1;
    min-width: 0;
    overflow: hidden;
    white-space: nowrap;
    text-overflow: ellipsis;
    text-align: left;
    padding: 2px 0;
    border: none;
    background: none;
    color: var(--muted);
    font-size: 12px;
  }
  .related .what:hover {
    color: inherit;
  }
  .related .done {
    flex: none;
    font-size: 11px;
    color: var(--accent, #4c9aff);
  }
  .related .unlink {
    flex: none;
    padding: 0 6px;
    border: none;
    background: none;
    color: var(--muted);
    visibility: hidden;
  }
  .related .rel:hover .unlink,
  .related .unlink:focus-visible {
    visibility: visible;
  }
  .related .more {
    align-self: flex-start;
    font-size: 11px;
    padding: 2px 0 0 1.7em;
  }
  .linking {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
    padding: 6px 10px;
    border-radius: 8px;
    /* Sabit açık mavi koyu görünümlerde açık yazıyla okunmuyordu; temanın kart rengine göre karıştır. */
    background: color-mix(in srgb, var(--accent) 16%, var(--card));
    border: 1px solid color-mix(in srgb, var(--accent) 35%, var(--card));
    font-size: 13px;
  }
  .linking-mode li {
    cursor: copy;
  }
  .linking .row {
    display: flex;
    gap: 6px;
  }
  .history li.selected {
    outline: 2px solid var(--accent, #4c9aff);
    outline-offset: -2px;
  }
  .swatch {
    display: inline-block;
    width: 14px;
    height: 14px;
    border-radius: 4px;
    border: 1px solid rgb(0 0 0 / 25%);
    vertical-align: middle;
    margin-left: 6px;
  }
  .ask.edit {
    width: min(560px, 90vw);
  }
  .ask.edit textarea {
    width: 100%;
    min-height: 180px;
    box-sizing: border-box;
    font: inherit;
    font-family: ui-monospace, Consolas, monospace;
    font-size: 13px;
    resize: vertical;
  }

  .ask-backdrop {
    position: fixed;
    inset: 0;
    z-index: 20;
    display: grid;
    place-items: center;
    background: rgb(0 0 0 / 25%);
  }
  .ask {
    display: flex;
    flex-direction: column;
    gap: 8px;
    min-width: 280px;
    padding: 16px;
    background: var(--card);
    border-radius: 10px;
    box-shadow: 0 10px 30px rgb(0 0 0 / 25%);
  }
  .ask h2 {
    margin: 0;
    font-size: 15px;
  }
  .tour {
    position: fixed;
    right: 20px;
    bottom: 20px;
    z-index: 60;
    display: flex;
    flex-direction: column;
    gap: 8px;
    width: min(360px, calc(100vw - 40px));
    padding: 16px;
    background: var(--card);
    border: 1px solid var(--line, rgb(128 128 128 / 30%));
    border-radius: 12px;
    box-shadow: 0 12px 36px rgb(0 0 0 / 30%);
  }
  .tour.under {
    z-index: 5;
  }
  .tour h2 {
    margin: 0;
    font-size: 15px;
  }
  .tour .note {
    margin: 0;
  }
  .tour-head {
    display: flex;
    align-items: center;
    gap: 8px;
  }
  .tour-head h2 {
    flex: 1;
  }
  .tour-close {
    padding: 0 8px;
  }
  .tour-sample {
    margin: 0;
    padding: 8px 10px;
    border: 1px dashed var(--line, rgb(128 128 128 / 45%));
    border-radius: 8px;
    user-select: text;
    cursor: text;
  }
  .tour .link {
    align-self: flex-start;
  }
  .tour-paste {
    resize: none;
    font: inherit;
  }
  .tour .row {
    display: flex;
    align-items: center;
    gap: 8px;
  }
  .tour-ok {
    font-weight: 600;
    color: var(--accent, #10b981);
  }
  .tour-dots {
    display: flex;
    gap: 6px;
    margin: 4px 0;
  }
  .tour-dots span {
    width: 6px;
    height: 6px;
    border-radius: 50%;
    background: currentColor;
    opacity: 0.25;
  }
  .tour-dots span.on {
    opacity: 0.9;
  }
  .tour-gap {
    flex: 1;
  }
  .ask.recovery {
    max-width: 440px;
  }
  .recovery-key {
    display: block;
    padding: 10px;
    border-radius: 8px;
    border: 1px solid var(--line, rgb(128 128 128 / 30%));
    font-family: "Cascadia Mono", Consolas, monospace;
    font-size: 14px;
    line-height: 1.6;
    word-spacing: 4px;
    user-select: all;
    overflow-wrap: anywhere;
  }
  main.locked {
    max-width: 520px;
    margin: 40px auto;
  }
  main.locked form {
    display: flex;
    flex-direction: column;
    gap: 8px;
  }
  .recovery-input {
    font-family: "Cascadia Mono", Consolas, monospace;
  }

  input.pin {
    width: 110px;
  }
  /* Edge'in kendi göz simgesi bizimkiyle çift görünmesin. */
  input.pin::-ms-reveal {
    display: none;
  }
  .picker {
    position: fixed;
    z-index: 10;
    display: flex;
    flex-direction: column;
    min-width: 180px;
    background: var(--card);
    border: 1px solid var(--line);
    border-radius: 8px;
    padding: 4px;
    box-shadow: 0 6px 20px rgb(0 0 0 / 18%);
    /* Menü uzun: ekranın altına taşarsa kaydırılır. */
    overflow-y: auto;
  }
  .picker button {
    border: none;
    text-align: left;
    background: transparent;
  }
  .picker button:hover {
    background: var(--line);
  }
  .picker button {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 16px;
  }
  .picker kbd,
  .keys kbd {
    font: 11px ui-monospace, Consolas, monospace;
    color: var(--muted);
    border: 1px solid var(--line);
    border-radius: 4px;
    padding: 0 4px;
  }
  .picker button.head {
    margin-top: 4px;
    border-top: 1px solid var(--line);
    border-radius: 0;
    color: var(--muted);
    font-size: 12px;
  }
  .picker button.head[aria-expanded="true"] {
    color: inherit;
    font-weight: 600;
  }
  .picker button.sub {
    padding-left: 18px;
  }
  .chev {
    font-size: 10px;
  }
  .keys {
    display: flex;
    flex-wrap: wrap;
    gap: 4px 14px;
    margin: 0 0 8px;
    font-size: 11px;
    color: var(--muted);
  }
  .keys kbd + kbd {
    margin-left: 2px;
  }
  .history li.cursor {
    border-color: var(--accent, #4c9aff);
    box-shadow: 0 0 0 1px var(--accent, #4c9aff);
  }
  .history li {
    user-select: none;
  }
  button.note-tag {
    all: unset;
    cursor: pointer;
    color: var(--text, inherit);
    font-style: italic;
  }
  button.note-tag:hover {
    text-decoration: underline;
  }
  .confirm-backdrop {
    z-index: 40;
  }
  .ask.confirm {
    width: min(420px, 90vw);
    align-items: center;
    text-align: center;
    gap: 10px;
    padding: 22px 22px 18px;
    outline: none;
  }
  .confirm-icon {
    display: grid;
    place-items: center;
    width: 36px;
    height: 36px;
    border-radius: 50%;
    background: #fdecea;
    color: #c0392b;
    font-weight: 700;
    font-size: 18px;
  }
  .confirm-body {
    margin: 0;
    color: var(--muted);
    font-size: 13px;
    line-height: 1.5;
  }
  .confirm-actions {
    justify-content: center;
    margin-top: 6px;
  }
  .ask.big-preview {
    width: min(820px, 92vw);
    max-height: 88vh;
    outline: none;
  }
  .pv-head {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
  }
  .pv-note {
    margin: 0;
    font-style: italic;
  }
  .pv-text {
    margin: 0;
    padding: 10px;
    border: 1px solid var(--line);
    border-radius: 8px;
    font: 13px ui-monospace, Consolas, monospace;
    white-space: pre-wrap;
    overflow-wrap: anywhere;
    overflow: auto;
    max-height: 60vh;
    user-select: text;
  }
  .pv-qr {
    align-self: center;
    background: #fff;
    padding: 8px;
    border-radius: 8px;
  }
  .pv-qr :global(svg) {
    display: block;
    width: min(320px, 60vh);
    height: auto;
  }
  .pv-qr-note {
    text-align: center;
  }
  .pv-image {
    max-width: 100%;
    max-height: 60vh;
    object-fit: contain;
    align-self: center;
    border-radius: 6px;
  }
  .pv-actions {
    flex-wrap: wrap;
    align-items: center;
  }
  .pv-size {
    display: flex;
    align-items: center;
    gap: 6px;
  }
  .count {
    color: var(--muted);
    font-size: 12px;
  }
  .pane {
    flex: 1;
    min-width: 0;
  }
  .search {
    font: inherit;
    color: inherit;
    width: 100%;
    box-sizing: border-box;
    background: var(--card);
    border: 1px solid var(--line);
    border-radius: 6px;
    padding: 6px 10px;
    margin-bottom: 10px;
  }

  header {
    display: flex;
    align-items: center;
    justify-content: space-between;
    margin-bottom: 16px;
  }

  h1 {
    margin: 0;
    font-size: 20px;
    font-weight: 600;
  }
  /* Amblem + yazı; gövde yazı rengini izler (koyu görünümde beyaz, açıkta siyah). */
  h1.brand {
    display: flex;
    align-items: center;
    gap: 8px;
    line-height: 0;
  }
  main.locked h1.brand {
    margin-bottom: 12px;
  }

  nav {
    position: relative;
    display: flex;
    gap: 4px;
  }
  .tab-ind {
    display: none;
  }

  /* Cam görünüm: hap şeklinde sekme çubuğu ve kayan gösterge, sekme değişince
     içerik yumuşakça gelir, ayar grupları gölgeli kartlar, pencereler (sor/kurtarma)
     hafifçe büyüyerek açılır. Süreler look.css'ten. */
  :global([data-motion="on"]) nav {
    position: relative;
    gap: 2px;
    padding: 3px;
    border-radius: 999px;
    background: var(--line);
  }
  :global([data-motion="on"]) nav button {
    position: relative;
    z-index: 1;
    border: 0;
    border-radius: 999px;
    background: transparent;
    padding: 4px 14px;
    transition: color var(--t-med) var(--ease-out);
  }
  :global([data-motion="on"]) nav button.current {
    background: transparent;
    color: #fff;
  }
  :global([data-motion="on"]) .tab-ind {
    display: block;
    position: absolute;
    top: 3px;
    bottom: 3px;
    left: 0;
    border-radius: 999px;
    background: var(--accent);
    transition:
      transform var(--t-med) var(--ease-out),
      width var(--t-med) var(--ease-out);
  }
  :global([data-motion="on"]) .tab-body {
    animation: var(--kf-item) var(--mo-enter) var(--mo-ease) backwards;
  }
  :global([data-motion="on"]) section {
    border-color: transparent;
    border-radius: var(--radius);
    box-shadow: 0 1px 3px rgb(0 0 0 / 8%), 0 4px 14px rgb(0 0 0 / 5%);
    padding: 6px 16px 10px;
  }
  :global([data-motion="on"]) button {
    border-radius: var(--radius-sm);
    transition:
      background-color var(--t-fast) var(--ease-out),
      border-color var(--t-fast) var(--ease-out);
  }
  :global([data-motion="on"]) .ask {
    border-radius: 12px;
    box-shadow: var(--shadow), 0 2px 6px rgb(0 0 0 / 12%);
    animation: var(--kf-enter) var(--mo-enter) var(--mo-ease) backwards;
  }
  :global([data-motion="on"]) .ask-backdrop {
    animation: backdrop-in var(--t-med) var(--ease-out) backwards;
  }
  /* Cam: arka planda Windows Acrylic (bulanık masaüstü); ayar kartları, sekme çubuğu
     ve pencereler cam. */
  :global(:root[data-look="glass"][data-transparency="on"]) {
    background: transparent;
  }
  .lens-defs {
    position: absolute;
    width: 0;
    height: 0;
  }
  /* Liquid Glass: ince katman + parlak kenar + mercek açıklığı; kontroller kapsül. */
  /* Bütün cam yüzeyler sekme çubuğuyla aynı: ince katman, parlak geçiş, açık kenar,
     parlak üst kenar, yumuşak gölge ve mercek. */
  :global([data-look="glass"]) section,
  :global([data-look="glass"]) nav {
    background: var(--glass-sheen), var(--glass-tint);
    border: var(--glass-border);
    box-shadow: var(--glass-rim), var(--glass-float);
    /* Mercek: url() desteklenmezse ilk satır kalır. */
    backdrop-filter: blur(3px) saturate(1.6);
    backdrop-filter: url(#glass-lens) blur(3px) saturate(1.6);
  }
  /* Bölümler buzlu: arkadaki ışık lekeleri yumuşakça geçer. Kaydırılan bölümlerde
     mercek (üç katlı kırılma) her karede yeniden hesaplandığı için kullanılmaz;
     mercek ve renk sapması sabit duran sekme çubuğunda ve onay penceresinde kalır. */
  :global([data-look="glass"]) section {
    border-radius: 22px;
    backdrop-filter: blur(14px) saturate(1.5);
  }
  :global([data-look="glass"]) nav {
    border-radius: 999px;
  }
  /* Başlık yapışkan: liste kaydırılınca içerik sekme çubuğunun altından geçer ve
     mercekte bükülür. Arkasında yukarıda güçlü, aşağı doğru sönen bulanıklık. */
  :global([data-look="glass"]) header {
    position: sticky;
    top: 0;
    z-index: 5;
    padding: 10px 0;
    margin-top: -10px;
  }
  :global([data-look="glass"]) header::before {
    content: "";
    position: absolute;
    inset: -16px -20px -24px;
    z-index: -1;
    pointer-events: none;
    background: linear-gradient(to bottom, rgb(6 12 30 / 60%), rgb(6 12 30 / 0%));
    backdrop-filter: blur(10px) saturate(1.5);
    mask-image: linear-gradient(to bottom, #000 50%, transparent);
  }
  :global([data-look="glass"]) nav button,
  :global([data-look="glass"]) .tab-ind {
    border-radius: 999px;
  }
  :global([data-look="glass"]) .tab-ind {
    background: var(--glass-drop);
    box-shadow: var(--glass-rim);
  }
  :global([data-look="glass"]) section button:not(.cat):not(.picker button):not(ul.apps button),
  :global([data-look="glass"]) select,
  :global([data-look="glass"]) input:not([type="checkbox"]):not([type="radio"]) {
    border-radius: 999px;
    border-color: transparent;
    background: var(--glass-sheen), rgb(255 255 255 / 16%);
    box-shadow: var(--glass-rim);
  }
  /* Cam katmanı seçimin aşağı okunu silmesin: ok en üstte, açık renkte yeniden çizilir. */
  :global([data-look="glass"]) select {
    padding-inline-end: 30px;
    background:
      linear-gradient(45deg, transparent 50%, #dce6ff 50%) calc(100% - 16px) 55% / 6px 6px no-repeat,
      linear-gradient(135deg, #dce6ff 50%, transparent 50%) calc(100% - 10px) 55% / 6px 6px no-repeat,
      var(--glass-sheen),
      rgb(255 255 255 / 16%);
  }
  :global([dir="rtl"][data-look="glass"]) select {
    background:
      linear-gradient(45deg, transparent 50%, #dce6ff 50%) 10px 55% / 6px 6px no-repeat,
      linear-gradient(135deg, #dce6ff 50%, transparent 50%) 16px 55% / 6px 6px no-repeat,
      var(--glass-sheen),
      rgb(255 255 255 / 16%);
  }
  :global([data-look="glass"]) section button.primary,
  :global([data-look="glass"]) section button.current {
    background: var(--glass-sheen), var(--glass-drop);
  }
  :global([data-look="glass"]) .ask {
    background: var(--glass-sheen), var(--glass-solid);
    border: var(--glass-border);
    border-radius: 26px;
    box-shadow: var(--glass-rim), var(--shadow);
    backdrop-filter: blur(24px) saturate(1.8);
    backdrop-filter: url(#glass-lens) blur(24px) saturate(1.8);
  }

  @keyframes backdrop-in {
    from {
      opacity: 0;
    }
  }

  button {
    font: inherit;
    color: inherit;
    background: var(--card);
    border: 1px solid var(--line);
    border-radius: 6px;
    padding: 4px 10px;
    cursor: pointer;
  }
  button:disabled {
    opacity: 0.5;
    cursor: default;
  }
  button.current,
  button.primary {
    background: var(--accent);
    border-color: var(--accent);
    color: #fff;
  }

  section {
    background: var(--card);
    border: 1px solid var(--line);
    border-radius: 10px;
    padding: 4px 14px 8px;
    margin-bottom: 12px;
  }

  h2 {
    font-size: 13px;
    font-weight: 600;
    margin: 10px 0 4px;
  }

  .setting {
    display: flex;
    align-items: center;
    gap: 10px;
    min-height: 36px;
    border-top: 1px solid var(--line);
  }
  h2 + .setting {
    border-top: none;
  }
  .setting .label {
    flex: 1;
  }
  .setting.disabled {
    color: var(--muted);
  }
  .value {
    font-size: 13px;
  }
  .badge {
    font-size: 11px;
    padding: 1px 6px;
    border-radius: 4px;
    background: var(--line);
  }

  .snippet-edit {
    display: grid;
    gap: 8px;
    margin: 8px 0 12px;
  }
  .snippet-edit label {
    display: grid;
    gap: 4px;
  }
  .snippet-edit input {
    max-width: 240px;
  }
  .snippet-edit .vars {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 4px;
  }
  .snippet-edit .vars .label {
    margin-right: 4px;
  }
  button.var {
    padding: 1px 6px;
    font: 12px ui-monospace, "Cascadia Mono", Consolas, monospace;
  }
  .snippet-edit .row {
    display: flex;
    gap: 8px;
  }
  textarea {
    font: inherit;
    color: inherit;
    background: var(--card);
    border: 1px solid var(--line);
    border-radius: 6px;
    padding: 6px 8px;
    resize: vertical;
    outline: none;
  }
  textarea:focus {
    border-color: var(--accent);
  }
  ul.snippets {
    list-style: none;
    margin: 12px 0 0;
    padding: 0;
  }
  ul.snippets li {
    display: grid;
    grid-template-columns: auto 1fr auto;
    gap: 12px;
    align-items: center;
    padding: 8px 0;
    border-top: 1px solid var(--line);
  }
  .snip-name {
    font-weight: 600;
  }
  .snip-body {
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
    min-width: 0;
    color: var(--muted);
  }
  button.danger {
    color: #c42b1c;
  }

  .note {
    margin: 4px 0 8px;
    font-size: 12px;
    color: var(--muted);
  }

  .segmented {
    display: flex;
  }
  .segmented button {
    border-radius: 0;
  }
  .segmented button:first-child {
    border-radius: 6px 0 0 6px;
  }
  .segmented button:last-child {
    border-radius: 0 6px 6px 0;
    border-left: none;
  }

  .hotkey-pick {
    display: flex;
    gap: 8px;
    align-items: center;
  }

  .custom-quota-fields {
    display: flex;
    gap: 6px;
    align-items: center;
  }
  .custom-quota-fields input {
    width: 90px;
  }

  .switch {
    position: relative;
    width: 36px;
    height: 20px;
    flex: none;
  }
  .switch input {
    position: absolute;
    inset: 0;
    opacity: 0;
    margin: 0;
    cursor: pointer;
  }
  .track {
    position: absolute;
    inset: 0;
    border-radius: 10px;
    background: #b9b9b9;
    pointer-events: none;
    transition: background 120ms;
  }
  .track::after {
    content: "";
    position: absolute;
    top: 3px;
    left: 3px;
    width: 14px;
    height: 14px;
    border-radius: 50%;
    background: #fff;
    transition: transform 120ms;
  }
  .switch input:checked + .track {
    background: var(--accent);
  }
  .switch input:checked + .track::after {
    transform: translateX(16px);
  }
  .switch input:focus-visible + .track {
    outline: 2px solid var(--accent);
    outline-offset: 2px;
  }

  input:not([type]),
  input[type="text"],
  input[type="search"],
  input[type="number"],
  input[type="password"],
  select {
    font: inherit;
    color: inherit;
    background: var(--card);
    border: 1px solid var(--line);
    border-radius: 6px;
    padding: 4px 8px;
    min-width: 0;
    outline: none;
  }
  input:not([type]):focus,
  input[type="text"]:focus,
  input[type="search"]:focus,
  input[type="number"]:focus,
  input[type="password"]:focus,
  select:focus {
    border-color: var(--accent);
  }
  /* PIN göz düğmesi: kare, yazı yerine simge. */
  button.reveal {
    display: inline-grid;
    place-items: center;
    padding: 4px 6px;
    color: var(--muted);
  }
  button.reveal[aria-pressed="true"] {
    color: var(--accent);
  }
  input::placeholder {
    color: var(--muted);
  }
  select {
    cursor: pointer;
    padding-inline-end: 26px;
    appearance: none;
    background-image: linear-gradient(45deg, transparent 50%, var(--muted) 50%),
      linear-gradient(135deg, var(--muted) 50%, transparent 50%);
    background-position:
      calc(100% - 14px) 55%,
      calc(100% - 9px) 55%;
    background-size: 5px 5px;
    background-repeat: no-repeat;
  }
  :global([dir="rtl"]) select {
    background-position:
      9px 55%,
      14px 55%;
  }
  select option {
    background: var(--card);
    color: inherit;
  }

  ul {
    list-style: none;
    margin: 0;
    padding: 0;
  }

  .projects {
    list-style: none;
    margin: 0;
    padding: 0;
  }
  .projects li {
    display: grid;
    gap: 6px;
    padding: 8px 0;
    border-top: 1px solid var(--line);
  }
  .projects .head {
    display: flex;
    align-items: center;
    gap: 8px;
  }
  .projects .emoji {
    width: 38px;
    height: 32px;
    padding: 0;
    text-align: center;
    font-size: 18px;
    line-height: 1;
  }
  .projects .emoji.empty {
    opacity: 0.45;
  }
  .projects .emoji-grid {
    display: grid;
    grid-template-columns: repeat(12, 1fr);
    gap: 2px;
    padding: 6px;
    border: 1px solid var(--line);
    border-radius: var(--radius);
    background: var(--card);
  }
  .projects .emoji-grid button {
    border: none;
    background: transparent;
    font-size: 18px;
    line-height: 1;
    padding: 5px 0;
    border-radius: 6px;
    cursor: pointer;
  }
  .projects .emoji-grid button:hover,
  .projects .emoji-grid button[aria-selected="true"] {
    background: color-mix(in srgb, var(--accent) 22%, transparent);
  }
  .projects .emoji-grid .none {
    grid-column: span 12;
    font-size: 12px;
    color: var(--muted);
  }
  .projects .name {
    flex: 1;
    min-width: 0;
  }
  .projects .count,
  .projects .tag {
    color: var(--muted);
    font-size: 12px;
    white-space: nowrap;
  }
  .projects .colors,
  .tints {
    display: flex;
    align-items: center;
    gap: 6px;
  }
  :is(.projects, .tints) .swatch {
    width: 18px;
    height: 18px;
    padding: 0;
    border-radius: 50%;
    border: 2px solid transparent;
    cursor: pointer;
  }
  :is(.projects, .tints) .swatch[aria-checked="true"] {
    border-color: var(--fg, currentColor);
    box-shadow: 0 0 0 2px var(--card);
  }
  :is(.projects, .tints) .free {
    width: 26px;
    height: 22px;
    padding: 0;
    border: none;
    background: none;
    cursor: pointer;
  }
  .shortcuts li {
    display: flex;
    align-items: center;
    gap: 10px;
    padding: 4px 0;
    border-top: 1px solid var(--line);
  }
  .shortcuts li.off .name,
  .shortcuts li.off .what {
    opacity: 0.5;
  }
  .shortcuts .name {
    width: 110px;
    font-family: ui-monospace, "Cascadia Mono", Consolas, monospace;
  }
  .shortcuts .what {
    flex: 1;
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .icon {
    border: none;
    background: transparent;
    font-size: 16px;
    padding: 0 6px;
  }

  .add {
    display: flex;
    gap: 6px;
    padding: 8px 0 4px;
    border-top: 1px solid var(--line);
  }
  .add input:first-child {
    width: 90px;
  }
  .add input:nth-child(2) {
    flex: 1;
  }

  .error {
    color: #c42b1c;
    font-size: 13px;
    margin: 6px 0;
  }

  .history {
    display: flex;
    flex-direction: column;
    gap: 6px;
  }

  .history li {
    display: grid;
    grid-template-columns: auto 1fr auto;
    gap: 2px 10px;
    padding: 8px 12px;
    border-radius: 8px;
    background: var(--card);
    border: 1px solid var(--line);
  }

  .kind {
    grid-row: span 2;
    align-self: center;
    font-size: 11px;
    font-weight: 600;
    padding: 2px 6px;
    border-radius: 4px;
    background: #e8eefb;
    color: #2a4fa8;
  }
  .kind.files { background: #e9f5ec; color: #2c7a44; }
  .kind.image { background: #f6ecf8; color: #7d3a8c; }

  .actions {
    display: flex;
    gap: 4px;
    grid-row: span 2;
    align-self: center;
  }
  .actions button {
    padding: 2px 8px;
    font-size: 12px;
  }
  .history .meta {
    grid-column: 2;
  }

  .preview {
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
    min-width: 0;
  }
  button.preview.expand {
    all: unset;
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
    min-width: 0;
    cursor: pointer;
  }
  button.preview.expand:disabled {
    cursor: default;
  }
  button.preview.expand:focus-visible {
    outline: 2px solid var(--accent);
    outline-offset: 2px;
  }
  pre.preview.full {
    margin: 0;
    font: inherit;
    white-space: pre-wrap;
    overflow-wrap: anywhere;
    max-height: 360px;
    overflow: auto;
    user-select: text;
    cursor: text;
  }
  button.link {
    all: unset;
    color: var(--accent);
    cursor: pointer;
  }
  button.link:hover {
    text-decoration: underline;
  }

  .meta {
    font-size: 12px;
    color: var(--muted);
  }

  .empty {
    color: var(--muted);
    margin-top: 40px;
    text-align: center;
  }

  @media (prefers-color-scheme: dark) {
    :root {
      color: #f0f0f0;
      background: #202020;
      --card: #2b2b2b;
      --line: #3a3a3a;
      --muted: #a0a0a0;
      --accent: var(--accent-os, #4c9aff);
    }
    .track { background: #5a5a5a; }
    .error { color: #ff99a4; }
    .kind { background: #24324f; color: #a9c1ff; }
    .kind.files { background: #233b2b; color: #9fdcb1; }
    .kind.image { background: #3b2741; color: #e3b5ee; }
  }
  h3 {
    font-size: 13px;
    margin: 14px 0 2px;
  }
  .lock {
    margin-left: 4px;
    font-size: 11px;
  }
  ul.apps {
    list-style: none;
    margin: 6px 0 0;
    padding: 4px;
    max-height: 260px;
    overflow-y: auto;
    border: 1px solid var(--line);
    border-radius: 8px;
  }
  ul.apps button {
    width: 100%;
    display: flex;
    justify-content: space-between;
    gap: 12px;
    border: none;
    background: transparent;
    text-align: left;
    padding: 5px 8px;
  }
  ul.apps button:hover {
    background: var(--line);
  }
  .muted {
    color: var(--muted);
    font-size: 12px;
    padding: 5px 8px;
  }
</style>
