<script lang="ts">
  import Thumb from "$lib/Thumb.svelte";
  import { t } from "$lib/i18n.svelte";
  import { TOPIC_NAMES } from "$lib/topics";
  import { invoke } from "@tauri-apps/api/core";
  import { listen } from "@tauri-apps/api/event";
  import { getCurrentWindow } from "@tauri-apps/api/window";
  import { onMount, tick } from "svelte";

  type SliceInfo = { id: string; count: number; name?: string };
  type ProjectInfo = {
    id: number;
    name: string;
    color: string;
    isDefault: boolean;
    items: number;
    active: boolean;
    icon: string;
  };
  type MenuInfo = { slices: SliceInfo[]; project: ProjectInfo; view: "ring" | "list" };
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
  };

  const LABELS: Record<string, string> = {
    vault: "Vault",
    snippets: "Snippets",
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

  const CATEGORY_LABELS: Record<string, string> = {
    link: "Link",
    email: "Email",
    phone: "Phone",
    iban: "IBAN",
    color: "Color",
    json: "JSON",
    path: "Path",
    number: "Number",
    date: "Date",
    ip: "IP address",
    screenshot: "Screenshot",
    photo: "Photo",
  };

  // Geometri: 420 px pencere, merkez 210.
  const C = 210;
  const OUTER = 200;
  const INNER = 68;

  let view = $state<"ring" | "list" | "search" | "projects">("ring");
  let project = $state<ProjectInfo | null>(null);
  let projects = $state<ProjectInfo[]>([]);
  let newName = $state("");
  let editingId = $state<number | null>(null);
  let editName = $state("");
  let confirmDeleteId = $state<number | null>(null);
  let projectError = $state<string | null>(null);
  // Genel projede Windows vurgu rengi, diğer projelerde projenin kendi rengi.
  let accent = $derived(project && !project.isDefault ? project.color : "var(--accent-os, #0a64d8)");
  let slices = $state<SliceInfo[]>([]);
  let selected = $state(0);
  let openSlice = $state<string | null>(null);
  let items = $state<ClipSummary[]>([]);
  let cursor = $state(0);
  let query = $state("");
  let error = $state<string | null>(null);
  let searchInput = $state<HTMLInputElement | null>(null);
  let searchTimer: ReturnType<typeof setTimeout> | undefined;
  // Ayarlarda "List" seçiliyse kısayol çember yerine son kopyaları açar (OQ-78).
  let listMode = $state(false);

  // Çember bir seferde en fazla 8 dilim gösterir; tekerlek sayfayı değiştirir.
  // Boş dilimler sırada en sondadır, ilk sayfaya ancak yer kalırsa girer.
  const PAGE = 8;
  let pageCount = $derived(Math.max(1, Math.ceil(slices.length / PAGE)));
  let page = $derived(Math.floor(selected / PAGE));
  let visible = $derived(slices.slice(page * PAGE, page * PAGE + PAGE));
  let wheelDelta = 0;
  let wheelLockedUntil = 0;

  function goToPage(next: number) {
    if (pageCount < 2) return;
    const p = (next + pageCount) % pageCount;
    selected = p * PAGE;
  }

  function onWheel(e: WheelEvent) {
    // Svelte'de wheel dinleyicisi pasiftir; sayfa zaten kaymadığı için preventDefault gerekmez.
    if (view !== "ring") return;
    // Dokunmatik yüzeyler çok sayıda küçük olay gönderir; biriktir ve kısa süre kilitle.
    const now = performance.now();
    if (now < wheelLockedUntil) return;
    wheelDelta += e.deltaY;
    if (Math.abs(wheelDelta) >= 40) {
      goToPage(page + Math.sign(wheelDelta));
      wheelDelta = 0;
      wheelLockedUntil = now + 180;
    }
  }

  const win = getCurrentWindow();

  /// Menü kapanırken de çağrılır: gizli pencerenin son görüntüsü bir sonraki
  /// açılışta bir an görünür, o yüzden liste görünümündeyse listeye döner.
  function reset() {
    view = listMode ? "search" : "ring";
    selected = 0;
    if (topicRing) {
      topicRing = false;
      slices = topSlices;
    }
    openSlice = null;
    items = [];
    shortcuts = [];
    cursor = 0;
    query = "";
    error = null;
    newName = "";
    editingId = null;
    confirmDeleteId = null;
    projectError = null;
  }

  async function loadSlices() {
    try {
      const info = await invoke<MenuInfo>("menu_slices");
      topSlices = info.slices;
      slices = topicRing ? await invoke<SliceInfo[]>("topic_slices") : info.slices;
      project = info.project;
      listMode = info.view === "list";
    } catch (e) {
      error = String(e);
    }
  }

  // "Topics" dilimi konuların alt halkasını açar; geri (Esc, sağ tık) üst halkaya döner.
  let topicRing = $state(false);
  let topSlices: SliceInfo[] = [];

  async function openTopicRing() {
    try {
      slices = await invoke<SliceInfo[]>("topic_slices");
      topicRing = true;
      selected = 0;
    } catch (e) {
      error = String(e);
    }
  }

  function closeTopicRing() {
    topicRing = false;
    slices = topSlices;
    selected = Math.max(0, slices.findIndex((s) => s.id === "topics"));
  }

  // Cam görünümde açılışta halka yeniden çizilir (animasyon her açılışta oynar),
  // kullanıcı kapatınca kısa bir solma olur. Yapıştırma Rust'ta pencereyi hemen gizler.
  let opening = $state(0);
  let closing = $state(false);

  /// `--t-fast` milisaniye olarak; Klasik görünümde ve animasyonlar kapalıyken 0.
  function fastMs(): number {
    return parseFloat(getComputedStyle(document.documentElement).getPropertyValue("--t-fast")) || 0;
  }

  async function close() {
    if (closing) return;
    const ms = fastMs();
    if (ms > 0) {
      const opened = opening;
      closing = true;
      invoke("menu_fading").catch(() => {});
      await new Promise((r) => setTimeout(r, ms));
      // Solma sürerken menü yeniden açıldıysa yeni açılışı kapatma.
      if (opening !== opened) return;
    }
    reset();
    await invoke("close_menu");
    closing = false;
  }

  /// Seçili dilimin dışarı kayması: dilimin orta açısı yönünde `px` piksel.
  function outward(i: number, n: number, px: number): { x: number; y: number } {
    const a = (i / n) * 2 * Math.PI - Math.PI / 2;
    return { x: Math.cos(a) * px, y: Math.sin(a) * px };
  }

  async function openAt(index: number) {
    const slice = slices[index];
    if (!slice || slice.count === 0) return;
    if (slice.id === "topics") {
      await openTopicRing();
      return;
    }
    selected = index;
    try {
      items = await invoke<ClipSummary[]>("slice_items", { slice: slice.id });
      openSlice = slice.id;
      cursor = 0;
      view = "list";
    } catch (e) {
      error = String(e);
    }
  }

  /// Öğeyi geçmişten kalıcı olarak siler; imleç aynı sırada kalır.
  async function removeItem(item: ClipSummary | undefined) {
    // Vault ve Snippets dilimlerindeki kimlikler geçmiş kopyası değildir; ana pencereden yönetilir.
    if (!item || notHistory) return;
    try {
      await invoke("delete_item", { id: item.id });
      items = items.filter((x) => x.id !== item.id);
      cursor = Math.min(cursor, Math.max(rowCount() - 1, 0));
      // Çemberdeki sayılar ve boş dilimlerin sırası güncellensin.
      loadSlices();
    } catch (e) {
      error = String(e);
    }
  }

  /// Sabitlemeyi açıp kapatır. Sabitlenmiş dilimindeyken kaldırılan öğe listeden çıkar.
  async function togglePin(item: ClipSummary | undefined) {
    // Vault ve Snippets dilimlerindeki kimlikler geçmiş kopyası değildir; ana pencereden yönetilir.
    if (!item || notHistory) return;
    const pinned = !item.pinned;
    try {
      await invoke("set_pinned", { id: item.id, pinned });
      if (!pinned && openSlice === "pinned") {
        items = items.filter((x) => x.id !== item.id);
        cursor = Math.min(cursor, Math.max(rowCount() - 1, 0));
      } else {
        items = items.map((x) => (x.id === item.id ? { ...x, pinned } : x));
      }
      loadSlices();
    } catch (e) {
      error = String(e);
    }
  }

  // Shift basılı mı: seçerken basılıysa biçimsiz (düz metin) yapıştırılır.
  let shiftHeld = false;

  // Kasa token'ı yapıştırılırken Windows Hello yoksa PIN burada sorulur.
  let pinAsk = $state<{ id: number; slice: string; alternate: boolean } | null>(null);
  let pinValue = $state("");
  let pinError = $state<string | null>(null);

  // Snippetteki `{input:Ad}` alanları: yapıştırmadan önce burada sorulur.
  let inputAsk = $state<{ id: number; slice: string; alternate: boolean; names: string[]; values: string[] } | null>(
    null,
  );

  function submitInputs() {
    if (!inputAsk) return;
    const ask = inputAsk;
    const values = Object.fromEntries(ask.names.map((n, i) => [n, ask.values[i]]));
    pasteWith(ask.id, ask.slice, ask.alternate, null, values);
  }

  async function pasteWith(
    id: number,
    slice: string,
    alternate: boolean,
    pin: string | null,
    inputs: Record<string, string> | null = null,
  ) {
    if (slice === "snippets" && inputs === null) {
      try {
        const names = await invoke<string[]>("snippet_inputs", { id });
        if (names.length > 0) {
          inputAsk = { id, slice, alternate, names, values: names.map(() => "") };
          return;
        }
      } catch (e) {
        console.error("snippet inputs failed", e);
      }
    }
    try {
      await invoke("paste_item", { id, slice, alternate, pin, inputs });
      pinAsk = null;
      inputAsk = null;
    } catch (e) {
      const code = String(e);
      if (code === "pin-required" || code === "wrong-pin" || code === "pin-locked") {
        pinAsk = { id, slice, alternate };
        pinValue = "";
        pinError =
          code === "wrong-pin" ? t("Wrong PIN") : code === "pin-locked" ? t("Too many tries; wait 30 s") : null;
        return;
      }
      pinAsk = null;
      console.error("paste failed", e);
    }
  }

  async function paste(item: ClipSummary | undefined) {
    if (!item) return;
    const slice = openSlice ?? "recent";
    const alternate = shiftHeld;
    reset();
    await pasteWith(item.id, slice, alternate, null);
  }

  // Vault ve Snippets dilimlerinde satırlar geçmiş kopyası değildir: sabitlenemez, silinemez.
  let notHistory = $derived(openSlice === "vault" || openSlice === "snippets");

  // Links dilimindeki öğeye tıklamak bağlantıyı tarayıcıda açar; Enter ve 1–9 yine yapıştırır.
  let clickOpensLinks = $derived(openSlice === "link");

  async function openLink(item: ClipSummary) {
    reset();
    try {
      await invoke("open_link", { id: item.id });
    } catch (e) {
      console.error("open link failed", e);
    }
  }

  /// Liste görünümünün başlangıcı: son kopyalar, üstte arama kutusu, kategoriler çip olarak.
  function startList() {
    view = "search";
    openSlice = null;
    query = "";
    items = [];
    shortcuts = [];
    cursor = 0;
    runSearch();
    tick().then(() => searchInput?.focus());
  }

  /// Liste görünümünde bir kategori çipi; `null` hepsini gösterir.
  function chooseChip(id: string | null) {
    openSlice = id;
    cursor = 0;
    runSearch();
    searchInput?.focus();
  }

  /// Ana ekran: ayara göre çember ya da liste.
  function home() {
    if (listMode) {
      startList();
    } else {
      view = "ring";
      selected = 0;
    }
  }

  // Kısa bilgi satırı, ör. "Moved to the vault".
  let notice = $state<string | null>(null);
  let noticeTimer: ReturnType<typeof setTimeout> | undefined;
  function say(text: string) {
    notice = text;
    clearTimeout(noticeTimer);
    noticeTimer = setTimeout(() => (notice = null), 2500);
  }

  /// Ctrl+W: seçili metni kasaya taşır (ad yok; etiket kaynak uygulamadan gelir).
  async function sendToVault(item: ClipSummary | undefined) {
    if (!item || notHistory || item.vault) return;
    if (item.kind !== "text") {
      say(t("Only text can go in the vault"));
      return;
    }
    try {
      await invoke("move_to_vault", { id: item.id, name: "" });
      items = openSlice
        ? await invoke<ClipSummary[]>("slice_items", { slice: openSlice })
        : items.filter((x) => x.id !== item.id);
      cursor = Math.min(cursor, Math.max(rowCount() - 1, 0));
      loadSlices();
      say(t("Moved to the vault") + " 🔐");
    } catch (e) {
      say(String(e) === "vault-disabled" ? t("Turn on the password vault in Settings first") : String(e));
    }
  }

  /// Tab: uygulama penceresi (kopyalar); Ctrl+W: ayarlar (çemberde).
  async function openMain(tab: "history" | "settings") {
    reset();
    try {
      await invoke("open_main", { tab });
    } catch (e) {
      console.error("open main window failed", e);
    }
  }

  function startSearch(first: string) {
    view = "search";
    query = first;
    items = [];
    cursor = 0;
    runSearch();
    tick().then(() => searchInput?.focus());
  }

  // --- Uygulama kısayolları (OQ-72) ---
  // Genel aramada listenin en üstünde durur; imleç önce bunların üzerinden geçer.
  // Snippetler de (OQ-100) adı yazılınca burada çıkar; `snippet` onların kimliğidir.
  type ShortcutInfo = { name: string; title: string; snippet?: number };
  type SnippetInfo = { id: number; name: string; body: string };
  let shortcuts = $state<ShortcutInfo[]>([]);

  function rowCount() {
    return shortcuts.length + items.length;
  }

  /// İmlecin üzerindeki kopya; imleç bir kısayoldaysa yok.
  function currentItem(): ClipSummary | undefined {
    return items[cursor - shortcuts.length];
  }

  // İmleç hassas bir öğedeyken onunla "related" bağlı öğeler altında açılır (OQ-89).
  let related = $state<{ id: number; rows: ClipSummary[] }>({ id: -1, rows: [] });
  $effect(() => {
    const item = currentItem();
    if (!item?.sensitive) {
      if (related.id !== -1) related = { id: -1, rows: [] };
      return;
    }
    if (related.id === item.id) return;
    const id = item.id;
    invoke<ClipSummary[]>("related_items", { id })
      .then((rows) => {
        if (currentItem()?.id === id) related = { id, rows };
      })
      .catch(() => {});
  });

  // Cam: liste açılınca (menü açılışı, dilim/kategori değişimi) satırlar kısa bir
  // kaymayla gelir; arama yazarken gelen satırlar oynamaz. Seçim vurgusu tek bir
  // öğedir, satırlar arasında kayar.
  let listEl = $state<HTMLUListElement>();
  let entering = $state(false);
  let glide = $state<{ y: number; h: number } | null>(null);
  $effect(() => {
    void opening;
    void openSlice;
    if (view === "ring") return;
    entering = true;
    const timer = setTimeout(() => (entering = false), 250);
    return () => clearTimeout(timer);
  });
  $effect(() => {
    void cursor;
    void items;
    void shortcuts;
    void related;
    const ul = listEl;
    if (!ul) {
      glide = null;
      return;
    }
    tick().then(() => {
      const b = ul.querySelector<HTMLElement>("li > button.active");
      if (!b) {
        glide = null;
        return;
      }
      // Yerleşim değerleriyle ölçülür: liste açılırken satırlar ve panel animasyonla
      // kaydığı/ölçeklendiği için ekrandaki konum (getBoundingClientRect) o an yanlış
      // olur ve vurgu yazının üstünde kalırdı. offsetTop dönüşümlerden etkilenmez.
      const li = b.closest("li");
      if (!li) {
        glide = null;
        return;
      }
      glide = { y: li.offsetTop + b.offsetTop, h: b.offsetHeight };
    });
  });

  // Cam: pencere halkada daireye, listede panelin şekline kırpılır (Rust karar verir).
  $effect(() => {
    invoke("menu_round", { round: view === "ring" }).catch(() => {});
  });

  /// Enter: imleç kısayoldaysa onu açar, kopyadaysa yapıştırır.
  function activate() {
    if (cursor < shortcuts.length) runShortcut(shortcuts[cursor]);
    else paste(currentItem());
  }

  async function runShortcut(sc: ShortcutInfo) {
    reset();
    if (sc.snippet !== undefined) {
      await pasteWith(sc.snippet, "snippets", false, null);
      return;
    }
    try {
      await invoke("run_shortcut", { name: sc.name });
    } catch (e) {
      console.error("shortcut failed", e);
    }
  }

  function runSearch() {
    clearTimeout(searchTimer);
    searchTimer = setTimeout(async () => {
      try {
        // Bir dilimin içindeysek arama o dilimle sınırlıdır; kutu boşalınca dilim geri gelir.
        if ((openSlice || listMode) && !query.trim()) {
          items = await invoke<ClipSummary[]>("slice_items", { slice: openSlice ?? "recent" });
        } else {
          items = await invoke<ClipSummary[]>("search_items", { query, slice: openSlice, dayStartMs: new Date().setHours(0, 0, 0, 0) });
        }
        // Dilim içi aramada kısayol çıkmaz.
        if (openSlice) {
          shortcuts = [];
        } else {
          const [apps, snips] = await Promise.all([
            invoke<ShortcutInfo[]>("find_shortcuts", { query }),
            invoke<SnippetInfo[]>("find_snippets", { query }),
          ]);
          const flat = (s: string) => s.split(/\s+/).join(" ").trim();
          shortcuts = [...snips.map((s) => ({ name: s.name, title: flat(s.body), snippet: s.id })), ...apps];
        }
        cursor = 0;
      } catch (e) {
        error = String(e);
      }
    }, 120);
  }

  // --- Projeler ---

  async function openProjects() {
    try {
      projects = await invoke<ProjectInfo[]>("list_projects");
      cursor = Math.max(0, projects.findIndex((p) => p.active));
      projectError = null;
      editingId = null;
      confirmDeleteId = null;
      view = "projects";
    } catch (e) {
      error = String(e);
    }
  }

  // Orta tık (tekerleğe basma) menü açıkken proje ekranını açar.
  function onMouseDown(e: MouseEvent) {
    if (closing) return e.preventDefault();
    shiftHeld = e.shiftKey;
    if (e.button !== 1) return;
    // Tarayıcının otomatik kaydırmasını engelle.
    e.preventDefault();
    // Listede bir kopyanın üzerine orta tık: sabitle / kaldır, menü açık kalır.
    if (view === "list" || view === "search") {
      const row = (e.target as Element | null)?.closest<HTMLElement>("li.row");
      if (row?.dataset.index !== undefined) {
        const i = Number(row.dataset.index);
        cursor = i + shortcuts.length;
        togglePin(items[i]);
        return;
      }
      // Kısayol satırı sabitlenemez; orta tık orada bir şey yapmaz.
      if (row) return;
    }
    // Çemberde ya da boş bir yerde: proje ekranı.
    if (view === "projects") back();
    else openProjects();
  }

  async function projectCall(cmd: string, args: Record<string, unknown>): Promise<boolean> {
    try {
      projects = await invoke<ProjectInfo[]>(cmd, args);
      project = projects.find((p) => p.active) ?? project;
      projectError = null;
      return true;
    } catch (e) {
      projectError = String(e);
      return false;
    }
  }

  async function chooseProject(p: ProjectInfo | undefined) {
    if (!p) return;
    if (await projectCall("set_active_project", { id: p.id })) {
      await loadSlices();
      home();
    }
  }

  async function createProject() {
    if (!newName.trim()) return;
    if (await projectCall("create_project", { name: newName })) {
      newName = "";
      await loadSlices();
      home();
    }
  }

  function startRename(p: ProjectInfo) {
    editingId = p.id;
    editName = p.name;
    confirmDeleteId = null;
  }

  async function saveRename() {
    if (editingId === null) return;
    if (await projectCall("rename_project", { id: editingId, name: editName })) editingId = null;
  }

  async function deleteProject(p: ProjectInfo) {
    if (confirmDeleteId !== p.id) {
      confirmDeleteId = p.id;
      return;
    }
    confirmDeleteId = null;
    await projectCall("delete_project", { id: p.id });
    await loadSlices();
  }

  function focusOnMount(node: HTMLInputElement) {
    node.focus();
    node.select();
  }

  function isTyping(e: KeyboardEvent): boolean {
    return e.key.length === 1 && !e.ctrlKey && !e.altKey && !e.metaKey && e.key.trim() !== "";
  }

  /// Esc ve sağ tık: önce açık düzenlemeyi iptal eder, yoksa bir adım geri gider.
  function stepBack() {
    if (view === "projects" && (editingId !== null || confirmDeleteId !== null)) {
      editingId = null;
      confirmDeleteId = null;
    } else {
      back();
    }
  }

  function onContextMenu(e: MouseEvent) {
    // Tarayıcının sağ tık menüsü yerine bir adım geri.
    e.preventDefault();
    if (closing) return;
    stepBack();
  }

  function back() {
    if (listMode) {
      // Liste görünümünde geri: proje ekranından listeye, listeden kapat.
      if (view === "projects") startList();
      else close();
    } else if (view === "ring" && topicRing) {
      closeTopicRing();
    } else if (view === "ring") {
      close();
    } else if (view === "search" && openSlice) {
      // Dilim içi aramadan dilimin listesine dön.
      query = "";
      view = "list";
      runSearch();
    } else {
      openSlice = null;
      view = "ring";
      items = [];
      shortcuts = [];
      query = "";
    }
  }

  function onKey(e: KeyboardEvent) {
    // Kapanırken (solma) tuşlar artık görünmeyen menüye gitmesin.
    if (closing) {
      e.preventDefault();
      return;
    }
    shiftHeld = e.shiftKey;
    if (pinAsk || inputAsk) {
      // PIN ve snippet alanları kendi tuşlarını işler; Esc vazgeçer ve menüyü kapatır.
      if (e.key === "Escape") {
        e.preventDefault();
        pinAsk = null;
        inputAsk = null;
        close();
      }
      return;
    }
    if (e.key === "Escape") {
      e.preventDefault();
      stepBack();
      return;
    }

    // Tab: uygulama penceresi; proje ekranında Tab kutular arasında gezer.
    if (e.key === "Tab" && view !== "projects") {
      e.preventDefault();
      openMain("history");
      return;
    }
    // Ctrl+S: ekran görüntüsü aracı (Tuckler'ın ya da ayara göre Windows'un).
    if (e.ctrlKey && !e.altKey && e.key.toLowerCase() === "s") {
      e.preventDefault();
      reset();
      invoke("start_snip").catch((err) => say(String(err)));
      return;
    }
    // Ctrl+W: listede seçili kopyayı kasaya gönderir; çemberde doğrudan ayarlar.
    if (e.ctrlKey && !e.altKey && e.key.toLowerCase() === "w") {
      e.preventDefault();
      if ((view === "list" || view === "search") && currentItem()) sendToVault(currentItem());
      else openMain("settings");
      return;
    }

    if (view === "projects") {
      // Ad yazılırken tuşlar kutunun kendisine aittir.
      if (e.target instanceof HTMLInputElement) return;
      if (e.key === "ArrowDown") {
        e.preventDefault();
        cursor = Math.min(cursor + 1, projects.length - 1);
      } else if (e.key === "ArrowUp") {
        e.preventDefault();
        cursor = Math.max(cursor - 1, 0);
      } else if (e.key === "Enter") {
        e.preventDefault();
        chooseProject(projects[cursor]);
      }
      return;
    }

    if (view === "ring") {
      const n = slices.length;
      if (e.key === "ArrowRight" || e.key === "ArrowDown") {
        e.preventDefault();
        selected = (selected + 1) % n;
      } else if (e.key === "ArrowLeft" || e.key === "ArrowUp") {
        e.preventDefault();
        selected = (selected - 1 + n) % n;
      } else if (e.key === "PageDown" || (e.ctrlKey && !e.altKey && e.key.toLowerCase() === "d")) {
        // Ctrl+D sonraki, Ctrl+A önceki sayfa (tekerlek gibi).
        e.preventDefault();
        goToPage(page + 1);
      } else if (e.key === "PageUp" || (e.ctrlKey && !e.altKey && e.key.toLowerCase() === "a")) {
        e.preventDefault();
        goToPage(page - 1);
      } else if (e.key === "Enter") {
        e.preventDefault();
        openAt(selected);
      } else if (/^[1-8]$/.test(e.key)) {
        e.preventDefault();
        openAt(page * PAGE + Number(e.key) - 1);
      } else if (isTyping(e)) {
        e.preventDefault();
        startSearch(e.key);
      }
      return;
    }

    // Liste ve arama görünümü.
    if (e.key === "ArrowDown") {
      e.preventDefault();
      cursor = Math.min(cursor + 1, rowCount() - 1);
    } else if (e.key === "ArrowUp") {
      e.preventDefault();
      cursor = Math.max(cursor - 1, 0);
    } else if (e.key === "Enter") {
      e.preventDefault();
      activate();
    } else if (e.key === "Delete" && (view === "list" || e.shiftKey)) {
      // Aramada düz Delete kutudaki metni siler; orada Shift+Delete.
      e.preventDefault();
      removeItem(currentItem());
    } else if (
      e.key.toLowerCase() === "p" &&
      ((view === "list" && !e.ctrlKey && !e.altKey) || (e.ctrlKey && !e.altKey))
    ) {
      // Listede P; aramada P yazıya gider, orada Ctrl+P.
      e.preventDefault();
      togglePin(currentItem());
    } else if (view === "list" && /^[1-9]$/.test(e.key)) {
      e.preventDefault();
      paste(items[Number(e.key) - 1]);
    } else if (view === "list" && isTyping(e)) {
      // Dilimin içinde yazmaya başlamak o dilimde arar.
      e.preventDefault();
      startSearch(e.key);
    }
  }

  // Halka diliminin SVG yolu; ilk dilim tepeden başlar.
  function sector(i: number, n: number): string {
    // Cam ve Anime görünümünde dilimler daha geniş aralıklı ve köşeleri yuvarlak.
    const round = n > 1 && ["glass", "anime"].includes(document.documentElement.dataset.look ?? "");
    const gap = n > 1 ? (round ? 0.04 : 0.025) : 0;
    const a0 = (i / n) * 2 * Math.PI - Math.PI / 2 - Math.PI / n + gap;
    const a1 = ((i + 1) / n) * 2 * Math.PI - Math.PI / 2 - Math.PI / n - gap;
    const p = (r: number, a: number) => `${C + r * Math.cos(a)} ${C + r * Math.sin(a)}`;
    const large = a1 - a0 > Math.PI ? 1 : 0;
    if (round) return roundedSector(a0, a1, p);
    return [
      `M ${p(OUTER, a0)}`,
      `A ${OUTER} ${OUTER} 0 ${large} 1 ${p(OUTER, a1)}`,
      `L ${p(INNER, a1)}`,
      `A ${INNER} ${INNER} 0 ${large} 0 ${p(INNER, a0)}`,
      "Z",
    ].join(" ");
  }

  /** Dört köşesi `rc` yarıçapla yuvarlatılmış halka dilimi. Her köşe yayı hem kenar
   *  çizgisine hem dış/iç yaya teğet: dışta merkezi R−rc, içte r+rc uzaklıkta. */
  function roundedSector(a0: number, a1: number, p: (r: number, a: number) => string): string {
    // Dar dilimlerde iç köşeler birbirine taşmasın: iki iç köşe dilimin en çok %70'i.
    const s = Math.sin(0.35 * (a1 - a0));
    const rc = Math.min(14, (OUTER - INNER) / 2 - 1, (INNER * s) / (1 - s));
    const dOut = Math.asin(rc / (OUTER - rc));
    const dIn = Math.asin(rc / (INNER + rc));
    const sideOut = Math.sqrt((OUTER - rc) ** 2 - rc ** 2);
    const sideIn = Math.sqrt((INNER + rc) ** 2 - rc ** 2);
    const largeOut = a1 - a0 - 2 * dOut > Math.PI ? 1 : 0;
    const largeIn = a1 - a0 - 2 * dIn > Math.PI ? 1 : 0;
    const corner = `A ${rc} ${rc} 0 0 1`;
    return [
      `M ${p(sideOut, a0)}`,
      `${corner} ${p(OUTER, a0 + dOut)}`,
      `A ${OUTER} ${OUTER} 0 ${largeOut} 1 ${p(OUTER, a1 - dOut)}`,
      `${corner} ${p(sideOut, a1)}`,
      `L ${p(sideIn, a1)}`,
      `${corner} ${p(INNER, a1 - dIn)}`,
      `A ${INNER} ${INNER} 0 ${largeIn} 0 ${p(INNER, a0 + dIn)}`,
      `${corner} ${p(sideIn, a0)}`,
      "Z",
    ].join(" ");
  }

  function labelPos(i: number, n: number) {
    const a = (i / n) * 2 * Math.PI - Math.PI / 2;
    const r = (OUTER + INNER) / 2;
    return { x: C + r * Math.cos(a), y: C + r * Math.sin(a) };
  }

  function label(id: string): string {
    if (id === "project") return project ? `${project.icon ? project.icon + " " : ""}${project.name}` : t("Project");
    if (id === "vault") return "🔐 " + t("Vault");
    if (id === "snippets") return "✎ " + t("Snippets");
    if (id === "topics") return "◇ " + t("Topics");
    if (id.startsWith("topic-")) return t(TOPIC_NAMES[id.slice(6)] ?? id.slice(6));
    const name = slices.find((s) => s.id === id)?.name;
    return name ?? (LABELS[id] ? t(LABELS[id]) : id);
  }

  function title(): string {
    if (view === "search") return t("Search");
    return openSlice ? label(openSlice) : "";
  }

  onMount(() => {
    loadSlices();
    const unlisteners = [
      listen("menu-opened", async () => {
        closing = false;
        opening++;
        reset();
        // Bilinen görünümle hemen başla; ayar sonra değişmişse ona geç.
        if (listMode) startList();
        const wasList = listMode;
        await loadSlices();
        if (listMode !== wasList) home();
      }),
      // Ayarlarda görünüm değişince menü gizliyken hazırlanır; açılışta çember görünmez.
      listen<{ menuView: "ring" | "list" }>("settings-changed", ({ payload }) => {
        listMode = payload.menuView === "list";
        reset();
      }),
      // Menü dışına tıklanınca kapanır.
      win.onFocusChanged(({ payload: focused }) => {
        if (!focused) close();
      }),
    ];
    return () => unlisteners.forEach((u) => u.then((f) => f()));
  });
</script>

<svelte:window onkeydown={onKey} onkeyup={(e) => (shiftHeld = e.shiftKey)} onmousedown={onMouseDown} oncontextmenu={onContextMenu} />

<main onwheel={onWheel} style:--hover={accent} class:closing>
  {#if pinAsk}
    <form
      class="panel pin-ask"
      onsubmit={(e) => {
        e.preventDefault();
        if (pinAsk) pasteWith(pinAsk.id, pinAsk.slice, pinAsk.alternate, pinValue);
      }}
    >
      <span>🔐 {t("Tuckler PIN")}</span>
      <!-- svelte-ignore a11y_autofocus -->
      <input type="password" inputmode="numeric" maxlength="12" bind:value={pinValue} autofocus aria-label={t("Tuckler PIN")} />
      {#if pinError}<span class="pin-error">{pinError}</span>{/if}
      <button type="submit" class="paste" disabled={pinValue.length < 4}>{t("Paste")}</button>
    </form>
  {/if}
  {#if inputAsk}
    <form
      class="panel pin-ask input-ask"
      onsubmit={(e) => {
        e.preventDefault();
        submitInputs();
      }}
    >
      <span>📝 {t("Fill in the snippet")}</span>
      {#each inputAsk.names as name, i (name)}
        <label>
          <span class="input-name">{name}</span>
          <!-- svelte-ignore a11y_autofocus -->
          <input type="text" bind:value={inputAsk.values[i]} autofocus={i === 0} />
        </label>
      {/each}
      <button
        type="submit"
        class="paste"
        onkeydown={(e) => {
          // Yapıştır düğmesindeyken bir Tab daha: yapıştırır (Shift+Tab geri gider).
          if (e.key === "Tab" && !e.shiftKey) {
            e.preventDefault();
            submitInputs();
          }
        }}>{t("Paste")}</button
      >
    </form>
  {/if}
  {#if view === "ring"}
    {#key opening}
    <svg class="ring" viewBox="0 0 420 420" width="420" height="420" role="menu" aria-label={t("Tuckler menu")}>
      <defs>
        <!-- Cam dilim: her dilimde aynı yumuşak, tek renkli (mavi) geçiş; içte biraz
             açık, dışa doğru koyulaşır. Halka merkezli olduğu için bütün dilimler eş görünür. -->
        <radialGradient id="glass-slice" gradientUnits="userSpaceOnUse" cx="210" cy="210" r="200">
          <stop offset="0.34" stop-color="rgb(70 120 230)" stop-opacity="0.42" />
          <stop offset="1" stop-color="rgb(20 45 120)" stop-opacity="0.5" />
        </radialGradient>
        <!-- Cam seçili dilimin arka ışığı: dilimin kenarlarından içe doğru parlar. Dışa
             saçılan bir gölge, pencerenin daireye kırpılmasında (glass.rs) kesilirdi. -->
        <filter id="glass-backlight" x="-5%" y="-5%" width="110%" height="110%">
          <feGaussianBlur in="SourceAlpha" stdDeviation="7" result="soft" />
          <feComposite in="SourceAlpha" in2="soft" operator="out" result="edge" />
          <feFlood flood-color="rgb(170 205 255)" flood-opacity="0.85" />
          <feComposite in2="edge" operator="in" result="glow" />
          <feMerge>
            <feMergeNode in="SourceGraphic" />
            <feMergeNode in="glow" />
          </feMerge>
        </filter>
        <!-- Görünüm desenleri: dilimlerin ve ortadaki dairenin içi (looks.css seçer).
             userSpaceOnUse: desen halka boyunca kesintisiz akar. -->
        <pattern id="deco-black" patternUnits="userSpaceOnUse" width="12" height="12">
          <rect width="12" height="12" fill="#000" />
          <circle cx="6" cy="6" r="1" fill="#fff" fill-opacity="0.24" />
        </pattern>
        <pattern id="deco-brutal" patternUnits="userSpaceOnUse" width="10" height="10" patternTransform="rotate(45)">
          <rect width="10" height="10" fill="#fff" />
          <rect width="2" height="10" fill="#111" fill-opacity="0.13" />
        </pattern>
        <pattern id="hub-brutal" patternUnits="userSpaceOnUse" width="8" height="8">
          <rect width="8" height="8" fill="#ff6b6b" />
          <circle cx="4" cy="4" r="1.5" fill="#111" fill-opacity="0.28" />
        </pattern>
        <radialGradient id="deco-clay" gradientUnits="userSpaceOnUse" cx="210" cy="210" r="205">
          <stop offset="0.3" stop-color="#fff" />
          <stop offset="1" stop-color="#e6e3fa" />
        </radialGradient>
        <radialGradient id="hub-clay" cx="0.38" cy="0.32" r="0.75">
          <stop offset="0" stop-color="#fff" />
          <stop offset="1" stop-color="#e2ddff" />
        </radialGradient>
        <pattern id="deco-terminal" patternUnits="userSpaceOnUse" width="24" height="4">
          <rect width="24" height="4" fill="#050a05" />
          <rect y="3" width="24" height="1" style="fill: var(--look-accent)" fill-opacity="0.1" />
          <rect width="1" height="4" style="fill: var(--look-accent)" fill-opacity="0.05" />
        </pattern>
        <linearGradient id="deco-aurora" gradientUnits="userSpaceOnUse" x1="0" y1="0" x2="420" y2="420">
          <stop offset="0" stop-color="#ffe2f1" />
          <stop offset="0.5" stop-color="#e6e8ff" />
          <stop offset="1" stop-color="#dcf8f0" />
        </linearGradient>
        <radialGradient id="hub-aurora" cx="0.4" cy="0.35" r="0.8">
          <stop offset="0" stop-color="#fff" />
          <stop offset="0.6" stop-color="#ffe3f1" />
          <stop offset="1" stop-color="#dcd6ff" />
        </radialGradient>
        <pattern id="deco-paper" patternUnits="userSpaceOnUse" width="16" height="16">
          <rect width="16" height="16" fill="#fbf9f4" />
          <rect y="15" width="16" height="1" fill="#8fa9d6" fill-opacity="0.35" />
        </pattern>
        <pattern id="hub-paper" patternUnits="userSpaceOnUse" width="8" height="8">
          <rect width="8" height="8" fill="#f1ede4" />
          <circle cx="4" cy="4" r="0.8" fill="#b5ab98" fill-opacity="0.6" />
        </pattern>
        <pattern id="deco-anime" patternUnits="userSpaceOnUse" width="46" height="46">
          <rect width="46" height="46" fill="#fff" fill-opacity="0.94" />
          <circle cx="9" cy="11" r="2.2" style="fill: color-mix(in srgb, var(--look-accent) 50%, white)" fill-opacity="0.7" />
          <circle cx="31" cy="33" r="1.6" style="fill: color-mix(in srgb, var(--look-accent) 50%, white)" fill-opacity="0.6" />
          <path d="M36 6 l1.2 3.3 3.3 1.2 -3.3 1.2 -1.2 3.3 -1.2 -3.3 -3.3 -1.2 3.3 -1.2z" fill="#ffd1e6" />
          <path d="M14 34 l0.8 2.2 2.2 0.8 -2.2 0.8 -0.8 2.2 -0.8 -2.2 -2.2 -0.8 2.2 -0.8z" fill="#c9d8ff" />
        </pattern>
        <pattern id="hub-anime" patternUnits="userSpaceOnUse" width="14" height="14">
          <rect width="14" height="14" fill="#fff0f7" />
          <circle cx="7" cy="7" r="1.2" style="fill: color-mix(in srgb, var(--look-accent) 65%, white)" fill-opacity="0.45" />
        </pattern>
        <pattern id="deco-pixel" patternUnits="userSpaceOnUse" width="8" height="8" shape-rendering="crispEdges">
          <rect width="8" height="8" fill="#241548" />
          <rect width="8" height="1" fill="#33206a" />
          <rect width="1" height="8" fill="#33206a" />
          <rect x="4" y="4" width="1" height="1" style="fill: var(--look-accent)" fill-opacity="0.35" />
        </pattern>
        <pattern id="hub-pixel" patternUnits="userSpaceOnUse" width="12" height="12" shape-rendering="crispEdges">
          <rect width="12" height="12" fill="#0b0618" />
          <rect width="6" height="6" fill="#170d30" />
          <rect x="6" y="6" width="6" height="6" fill="#170d30" />
        </pattern>
        <!-- Blocks: tahta kalas (dilim) ve taş (orta); piksel piksel, keskin kenar. -->
        <pattern id="deco-blocks" patternUnits="userSpaceOnUse" width="48" height="32" shape-rendering="crispEdges">
          <rect width="48" height="32" fill="#9c6f3c" />
          <rect y="0" width="48" height="2" fill="#6f4c27" />
          <rect y="2" width="48" height="1" fill="#b98b52" />
          <rect y="16" width="48" height="2" fill="#6f4c27" />
          <rect y="18" width="48" height="1" fill="#b98b52" />
          <rect x="0" y="2" width="2" height="14" fill="#6f4c27" />
          <rect x="24" y="18" width="2" height="14" fill="#6f4c27" />
          <rect x="8" y="8" width="6" height="2" fill="#8a6134" />
          <rect x="32" y="10" width="4" height="2" fill="#8a6134" />
          <rect x="12" y="24" width="4" height="2" fill="#8a6134" />
          <rect x="36" y="26" width="6" height="2" fill="#8a6134" />
        </pattern>
        <pattern id="hub-blocks" patternUnits="userSpaceOnUse" width="16" height="16" shape-rendering="crispEdges">
          <rect width="16" height="16" fill="#7d7d7d" />
          <rect width="4" height="4" fill="#6a6a6a" />
          <rect x="8" y="4" width="4" height="4" fill="#8f8f8f" />
          <rect x="4" y="8" width="4" height="4" fill="#666" />
          <rect x="12" y="12" width="4" height="4" fill="#8f8f8f" />
          <rect x="12" y="0" width="4" height="4" fill="#747474" />
          <rect x="0" y="12" width="4" height="4" fill="#8a8a8a" />
        </pattern>
      </defs>
      {#each visible as slice, i (slice.id)}
        {@const pos = labelPos(i, visible.length)}
        {@const index = page * PAGE + i}
        {@const out = outward(i, visible.length, 6)}
        <g
          style:--i={i}
          style:--dx="{out.x}px"
          style:--dy="{out.y}px"
          class="slice"
          class:selected={index === selected}
          class:empty={slice.count === 0}
          role="menuitem"
          tabindex="-1"
          aria-disabled={slice.count === 0}
          onclick={() => openAt(index)}
          onkeydown={() => {}}
          onmouseenter={() => (selected = index)}
        >
          <path d={sector(i, visible.length)} />
          <text x={pos.x} y={pos.y - 6} class="label">{label(slice.id)}</text>
          <text x={pos.x} y={pos.y + 12} class="meta">{i + 1} · {slice.count}</text>
        </g>
      {/each}
      <g class="center" role="button" tabindex="-1" aria-label={t("Close")} onclick={close} onkeydown={() => {}}>
        <circle class="hub" cx={C} cy={C} r={INNER - 8} />
        {#if project}
          <!-- Hangi projede olunduğu, Esc'in üstünde ve projenin renginde. -->
          <text class="project-name" x={C} y={pageCount > 1 ? C - 20 : C - 13}
            >{project.icon ? project.icon + " " : ""}{project.name.length > 12 ? project.name.slice(0, 11) + "…" : project.name}<title>{project.name}</title></text
          >
        {/if}
        <text x={C} y={pageCount > 1 ? C - 2 : C + 9}>{error ? t("Error") : "Esc"}</text>
        {#if pageCount > 1}
          {#each Array(pageCount) as _, p}
            <circle
              class="dot"
              class:current={p === page}
              cx={C + (p - (pageCount - 1) / 2) * 10}
              cy={C + 16}
              r="3"
            />
          {/each}
        {/if}
      </g>
    </svg>
    {/key}
  {:else if view === "projects"}
    <section class="panel">
      <header>
        <button class="back" onclick={back} aria-label={t("Back")}>‹</button>
        <h1>{t("Projects")}</h1>
        <span class="hint">{t("Middle click to close")}</span>
      </header>
      <ul>
        {#each projects as p, i (p.id)}
          <li class="project">
            {#if editingId === p.id}
              <div class="row editing">
                <span class="dot" style:background={p.color}></span>
                <input
                  use:focusOnMount
                  bind:value={editName}
                  maxlength="40"
                  spellcheck="false"
                  onkeydown={(e) => {
                    if (e.key === "Enter") saveRename();
                  }}
                />
                <button class="small" onclick={saveRename}>{t("Save")}</button>
              </div>
            {:else}
              <div class="row" class:active={i === cursor}>
                <button class="choose" onclick={() => chooseProject(p)} onmouseenter={() => (cursor = i)}>
                  <span class="dot" style:background={p.color}></span>
                  <span class="preview">{p.icon ? p.icon + " " : ""}{p.name}</span>
                  <span class="count">{p.items}</span>
                  {#if p.active}<span class="check" aria-label={t("Active")}>✓</span>{/if}
                </button>
                <button class="icon" onclick={() => startRename(p)} aria-label={t("Rename {name}", { name: p.name })}>✎</button>
                {#if !p.isDefault}
                  <button
                    class="icon"
                    class:danger={confirmDeleteId === p.id}
                    onclick={() => deleteProject(p)}
                    aria-label={t("Delete {name}", { name: p.name })}
                  >
                    {confirmDeleteId === p.id ? t("Delete?") : "×"}
                  </button>
                {/if}
              </div>
            {/if}
          </li>
        {/each}
      </ul>
      {#if projectError}<p class="error">{projectError}</p>{/if}
      <footer>
        <input
          bind:value={newName}
          maxlength="40"
          placeholder={t("New project")}
          spellcheck="false"
          onkeydown={(e) => {
            if (e.key === "Enter") createProject();
          }}
        />
        <button class="small" onclick={createProject} disabled={!newName.trim()}>{t("Create")}</button>
      </footer>
    </section>
  {:else}
    <section class="panel">
      <header>
        <button class="back" onclick={back} aria-label={t("Back")}>‹</button>
        {#if view === "search"}
          <input
            bind:this={searchInput}
            bind:value={query}
            oninput={runSearch}
            placeholder={openSlice ? t("Search in {name}", { name: label(openSlice) }) : t("Search history")}
            spellcheck="false"
          />
        {:else}
          <h1>{title()}</h1>
        {/if}
      </header>
      {#if notice}<p class="notice" role="status">{notice}</p>{/if}
      {#if listMode && view === "search"}
        <div class="chips" role="toolbar" aria-label={t("Categories")}>
          <button class="chip" class:current={openSlice === null} onclick={() => chooseChip(null)}>{t("All")}</button>
          {#each slices.filter((s) => s.count > 0 && s.id !== "recent") as s (s.id)}
            <button class="chip" class:current={openSlice === s.id} onclick={() => chooseChip(s.id)}
              >{label(s.id)}</button
            >
          {/each}
        </div>
      {/if}
      <ul bind:this={listEl} class="items" class:entering>
        {#if glide}
          <li
            class="glide"
            aria-hidden="true"
            style:transform="translateY({glide.y}px)"
            style:height="{glide.h}px"
          ></li>
        {/if}
        {#each shortcuts as sc, i ((sc.snippet === undefined ? "app:" : "snippet:") + sc.name)}
          <li class="row">
            <button
              class="shortcut"
              class:active={i === cursor}
              onclick={() => runShortcut(sc)}
              onmouseenter={() => (cursor = i)}
            >
              {#if sc.snippet !== undefined}
                <span class="run" aria-hidden="true">✎</span>
                <span class="preview">{sc.title}</span>
              {:else}
                <span class="run" aria-hidden="true">▶</span>
                <span class="preview">{t("Open {name}", { name: t(sc.title) })}</span>
              {/if}
              <span class="tag">{sc.name}</span>
            </button>
          </li>
        {/each}
        {#each items as item, i (item.id)}
          <li class="row" data-index={i} style:--i={i}>
            <button
              class:active={i + shortcuts.length === cursor}
              onclick={() => (clickOpensLinks ? openLink(item) : paste(item))}
              onmouseenter={() => (cursor = i + shortcuts.length)}
              title={clickOpensLinks ? t("Click to open · Enter to paste") : undefined}
            >
              {#if view === "list" && i < 9}<span class="num">{i + 1}</span>{/if}
              {#if item.kind === "image"}<Thumb id={item.id} height={28} />{/if}
              <span class="preview">{item.preview}</span>
              {#if item.category && item.category !== openSlice}
                <span class="tag">{CATEGORY_LABELS[item.category] ? t(CATEGORY_LABELS[item.category]) : item.category}</span>
              {/if}
              {#if item.sensitive}<span class="lock" title={t("Sensitive; deleted after a while")}>🔒</span>{/if}
              {#if item.pinned}<span class="pin" aria-label={t("Pinned")}>●</span>{/if}
              {#if clickOpensLinks}<span class="open" aria-label={t("Opens in browser")}>↗</span>{/if}
            </button>
            {#if !notHistory}
            <button
              class="pin-toggle"
              class:shown={i + shortcuts.length === cursor}
              class:on={item.pinned}
              onclick={() => togglePin(item)}
              tabindex="-1"
              title={item.pinned ? t("Unpin (P or middle click)") : t("Pin (P or middle click)")}
              aria-label={item.pinned ? t("Unpin") : t("Pin")}
              aria-pressed={item.pinned}>●</button
            >
            <button
              class="remove"
              class:shown={i + shortcuts.length === cursor}
              onclick={() => removeItem(item)}
              tabindex="-1"
              title={t("Delete from history (Delete)")}
              aria-label={t("Delete from history")}>×</button
            >
            {/if}
          </li>
          {#if related.id === item.id}
            {#each related.rows as r (r.id)}
              <li class="related-row">
                <button onclick={() => paste(r)} title={t("Related · click to paste")}>
                  <span class="link" aria-hidden="true">↳</span>
                  <span class="preview">{r.preview}</span>
                  {#if r.sensitive}<span class="lock">🔒</span>{/if}
                </button>
              </li>
            {/each}
          {/if}
        {:else}
          {#if shortcuts.length === 0}
            <li class="none">
              {view === "search" && query.trim().startsWith(">")
                ? t("No shortcut with that name")
                : view === "search" && query.trim()
                  ? t("No matches")
                  : t("Nothing here yet")}
            </li>
          {/if}
        {/each}
      </ul>
    </section>
  {/if}
</main>

<style>
  /* PIN ve snippet alanları: menü paneli gibi görünür (görünümlerin .panel kuralları da uygulanır). */
  .panel.pin-ask {
    position: fixed;
    left: 50%;
    top: 50%;
    transform: translate(-50%, -50%);
    z-index: 30;
    width: 220px;
    height: auto;
    max-height: 380px;
    overflow-y: auto;
    gap: 8px;
    padding: 14px;
    color: var(--fg);
    box-shadow: 0 12px 32px rgb(0 0 0 / 28%);
    font-size: 13px;
  }
  .panel.pin-ask > span:first-child {
    font-weight: 600;
  }
  .panel.pin-ask input {
    flex: none;
    padding: 6px 9px;
    border: 1px solid var(--line);
    border-radius: 8px;
    background: transparent;
    color: var(--fg);
    font-size: 14px;
    transition: border-color var(--t-fast);
  }
  .panel.pin-ask input:focus {
    border-color: var(--hover);
  }
  .panel.pin-ask button.paste {
    margin-top: 2px;
    padding: 7px 10px;
    border: 0;
    border-radius: 8px;
    background: var(--hover);
    color: #fff;
    font: inherit;
    font-weight: 600;
    cursor: pointer;
  }
  .panel.pin-ask button.paste:disabled {
    opacity: 0.45;
    cursor: default;
  }
  .panel.pin-ask button.paste:focus-visible {
    outline: 2px solid var(--fg);
    outline-offset: 2px;
  }
  .panel.input-ask {
    width: 260px;
  }
  .input-ask label {
    display: grid;
    gap: 3px;
  }
  .input-ask .input-name {
    font-size: 12px;
    color: var(--muted);
  }
  .notice {
    margin: 0 10px 4px;
    padding: 4px 8px;
    border-radius: 6px;
    background: #e8f1fd;
    font-size: 12px;
  }
  .pin-error {
    color: #c42b1c;
  }
  :global(html),
  :global(body) {
    margin: 0;
    background: transparent;
    overflow: hidden;
    user-select: none;
  }
  /* Anime görünümünde pencere halkadan geniş (karakterler iki yanda); halka ortada. */
  :global(body) {
    display: grid;
    place-items: center;
    height: 100vh;
  }

  main {
    --bg: rgba(250, 250, 252, 0.94);
    --fg: #1d1d1f;
    --muted: #6e6e73;
    --slice: rgba(255, 255, 255, 0.92);
    --hover: #0a64d8;
    --line: rgba(0, 0, 0, 0.08);
    width: 420px;
    height: 420px;
    display: grid;
    place-items: center;
    font-family: "Segoe UI Variable", "Segoe UI", system-ui, sans-serif;
    color: var(--fg);
  }

  @media (prefers-color-scheme: dark) {
    main {
      --bg: rgba(32, 32, 36, 0.94);
      --fg: #f2f2f7;
      --muted: #a1a1a6;
      --slice: rgba(44, 44, 48, 0.94);
      --line: rgba(255, 255, 255, 0.1);
    }
  }

  /* Tıklanan dilimde tarayıcının odak çerçevesi çıkmasın; seçim rengi yeterli. */
  .slice,
  .center,
  li button {
    outline: none;
  }

  .slice path {
    fill: var(--slice);
    stroke: var(--line);
    cursor: pointer;
    transition: fill 80ms;
  }
  .slice text {
    text-anchor: middle;
    pointer-events: none;
  }
  .label {
    font-size: 14px;
    font-weight: 600;
    fill: var(--fg);
  }
  .meta {
    font-size: 11px;
    fill: var(--muted);
  }
  .slice.selected path {
    fill: var(--hover);
  }
  .slice.selected text {
    fill: #fff;
  }
  .slice.empty {
    opacity: 0.45;
  }

  /* Cam: halka merkezden büyüyerek açılır, dilimler sırayla belirir, seçili dilim
     dışarı kayar, kapanırken solar. Süreler look.css'ten; Klasik'te ve animasyonlar
     kapalıyken 0, yani hiçbir şey hareket etmez. */
  :global([data-motion="on"]) .ring {
    transform-origin: 210px 210px;
    animation: var(--kf-enter) var(--mo-enter) var(--mo-ease) both;
  }
  :global([data-motion="on"]) .ring .slice {
    animation: var(--kf-item) var(--mo-item) var(--mo-ease) both;
    animation-delay: min(calc(var(--i) * var(--stagger)), 160ms);
  }
  :global([data-motion="on"]) .ring .slice.empty {
    animation-name: slice-in-empty;
  }
  :global([data-motion="on"]) .slice path,
  :global([data-motion="on"]) .slice text {
    transition: transform var(--t-fast) var(--ease-out), fill 80ms;
  }
  :global([data-motion="on"]) .slice.selected path,
  :global([data-motion="on"]) .slice.selected text {
    transform: translate(var(--dx), var(--dy));
  }
  :global([data-motion="on"]) main.closing {
    pointer-events: none;
    opacity: 0;
    transition: opacity var(--t-fast) var(--ease-in);
  }
  /* Cam yüzeyler: dilimler ve orta daire yarı saydam cam, seçili dilim vurgu renginde
     parlar; liste paneli cam bir kart. Arkadaki masaüstünü Windows bulanıklaştırır. */
  /* Cam: koyu lacivert buzlu cam (bulanıklık Windows'tan). Dilimler yarı saydam
     lacivert, seçili dilim parlak mavi ve hafif ışımalı; seçim rengi Windows vurgusu
     değil, görünümün kendi mavisi. */
  :global([data-look="glass"]) main {
    --fg: #eef3ff;
    --muted: #9fb3d9;
    --line: rgb(130 170 255 / 20%);
  }
  :global([data-look="glass"]) .slice path {
    fill: url(#glass-slice);
    stroke: rgb(150 180 255 / 30%);
    stroke-width: 1.5;
  }
  :global([data-look="glass"]) .slice:hover path {
    fill: rgb(28 56 130 / 62%);
  }
  :global([data-look="glass"]) .slice.selected path {
    fill: #2f6bff;
    stroke: rgb(190 215 255 / 80%);
    filter: url(#glass-backlight);
  }
  /* Camda pencere halkanın dış çemberine kırpılır (glass.rs): dışarı kayan dilimin
     ucu kesilirdi, o yüzden seçili dilim yerinde kalır; seçimi arka ışık gösterir. */
  :global([data-motion="on"][data-look="glass"]) .slice.selected path,
  :global([data-motion="on"][data-look="glass"]) .slice.selected text {
    transform: none;
  }
  :global([data-look="glass"]) .center circle.hub {
    fill: var(--glass-tint);
    stroke: rgb(150 180 255 / 30%);
    stroke-width: 1.5;
  }
  :global([data-look="glass"]) .center text.project-name {
    fill: #8fb4ff;
  }
  :global([data-look="glass"]) .panel {
    background: var(--glass-sheen), var(--glass-tint);
    border: var(--glass-border);
    box-shadow: var(--glass-rim), var(--glass-float);
  }
  :global([data-look="glass"]) .glide {
    background: var(--glass-drop);
    border-radius: 10px;
    box-shadow: var(--glass-glow);
  }
  :global([data-look="glass"]) .chip {
    border-radius: 999px;
    border: var(--glass-border);
    background: var(--glass-sheen), var(--glass-tint);
    box-shadow: var(--glass-rim);
  }
  :global([data-look="glass"]) .chip.current {
    background: var(--glass-drop);
    color: #fff;
    box-shadow: var(--glass-glow);
  }

  @keyframes slice-in-empty {
    from {
      opacity: 0;
    }
    to {
      opacity: 0.45;
    }
  }
  .slice.empty path {
    cursor: default;
  }

  .center circle.hub {
    fill: var(--bg);
    stroke: var(--line);
    cursor: pointer;
  }
  .center .dot {
    fill: var(--line);
    stroke: none;
    pointer-events: none;
  }
  .center .dot.current {
    fill: var(--muted);
  }
  .center text {
    text-anchor: middle;
    font-size: 13px;
    fill: var(--muted);
    pointer-events: none;
  }
  .center text.project-name {
    font-weight: 600;
    fill: var(--hover);
  }

  .panel {
    width: 380px;
    height: 380px;
    border-radius: 18px;
    background: var(--bg);
    border: 1px solid var(--line);
    display: flex;
    flex-direction: column;
    overflow: hidden;
  }
  header {
    display: flex;
    align-items: center;
    gap: 6px;
    padding: 10px 12px;
    border-bottom: 1px solid var(--line);
  }
  h1 {
    margin: 0;
    font-size: 15px;
  }
  .chips {
    display: flex;
    flex-wrap: wrap;
    gap: 4px;
    padding: 6px 12px;
    border-bottom: 1px solid var(--line);
  }
  .chip {
    font: inherit;
    font-size: 12px;
    color: inherit;
    background: transparent;
    border: 1px solid var(--line);
    border-radius: 10px;
    padding: 1px 8px;
    cursor: pointer;
  }
  .chip.current {
    background: var(--line);
    font-weight: 600;
  }
  .back {
    border: 0;
    background: none;
    color: var(--muted);
    font-size: 22px;
    line-height: 1;
    cursor: pointer;
    padding: 0 6px;
  }
  input {
    flex: 1;
    border: 0;
    outline: none;
    background: transparent;
    color: var(--fg);
    font: inherit;
    font-size: 15px;
  }
  ul {
    list-style: none;
    margin: 0;
    padding: 6px;
    overflow-y: auto;
    flex: 1;
  }
  li button {
    width: 100%;
    display: flex;
    align-items: center;
    gap: 8px;
    border: 0;
    border-radius: 8px;
    background: none;
    color: inherit;
    font: inherit;
    font-size: 13px;
    text-align: left;
    padding: 7px 8px;
    cursor: pointer;
  }
  li.row {
    position: relative;
  }
  ul.items {
    position: relative;
  }
  .glide {
    display: none;
  }

  /* Cam: kayan seçim vurgusu ve liste açılışında satır girişi. */
  :global([data-motion="on"]) .glide {
    display: block;
    position: absolute;
    top: 0;
    left: 6px;
    right: 6px;
    border-radius: 8px;
    background: var(--hover);
    pointer-events: none;
    transition:
      transform var(--t-fast) var(--ease-out),
      height var(--t-fast) var(--ease-out);
  }
  :global([data-motion="on"]) li button.active:not(.pin-toggle):not(.remove) {
    background: transparent;
  }
  :global([data-motion="on"]) ul.entering li.row {
    animation: var(--kf-item) var(--mo-item) var(--mo-ease) both;
    animation-delay: min(calc(var(--i, 0) * var(--stagger)), 160ms);
  }
  li.related-row button {
    padding-left: 22px;
    font-size: 12px;
    opacity: 0.85;
  }
  li.related-row .link {
    opacity: 0.6;
  }
  li button.pin-toggle,
  li button.remove {
    position: absolute;
    right: 4px;
    top: 50%;
    transform: translateY(-50%);
    width: 22px;
    height: 22px;
    padding: 0;
    justify-content: center;
    border-radius: 6px;
    font-size: 15px;
    line-height: 1;
    color: #fff;
    opacity: 0;
    pointer-events: none;
  }
  /* × görünürken satırın sağındaki işaretler altında kalmasın. */
  li.row button.active:not(.remove) {
    padding-right: 56px;
  }
  li button.pin-toggle {
    right: 28px;
    font-size: 10px;
  }
  li button.pin-toggle:not(.on) {
    color: transparent;
    -webkit-text-stroke: 1px #fff;
  }
  li button.pin-toggle.shown,
  li button.remove.shown {
    opacity: 0.75;
    pointer-events: auto;
  }
  li button.pin-toggle:hover,
  li button.remove:hover {
    opacity: 1;
    background: rgba(0, 0, 0, 0.25);
  }
  li button.active {
    background: var(--hover);
    color: #fff;
  }
  .num {
    width: 14px;
    color: var(--muted);
    font-size: 11px;
  }
  li button.active .num {
    color: inherit;
  }
  .preview {
    flex: 1;
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .tag {
    font-size: 10px;
    padding: 1px 6px;
    border-radius: 999px;
    border: 1px solid var(--line);
    color: var(--muted);
  }
  li button.active .tag {
    color: inherit;
    border-color: rgba(255, 255, 255, 0.5);
  }
  .run {
    width: 14px;
    font-size: 10px;
    color: var(--muted);
  }
  li button.active .run {
    color: inherit;
  }
  .open {
    font-size: 12px;
    opacity: 0.6;
  }
  .pin {
    font-size: 8px;
    color: var(--muted);
  }
  .hint {
    margin-left: auto;
    font-size: 11px;
    color: var(--muted);
  }
  .project .row {
    display: flex;
    align-items: center;
    gap: 2px;
    border-radius: 8px;
  }
  .project .row.active {
    background: var(--hover);
    color: #fff;
  }
  .project .row.editing {
    padding: 4px 8px;
    gap: 8px;
  }
  .project .choose {
    flex: 1;
    min-width: 0;
  }
  li .icon {
    width: auto;
    flex: none;
    padding: 6px 8px;
    color: inherit;
    opacity: 0.7;
  }
  li .icon:hover {
    opacity: 1;
  }
  li .icon.danger {
    opacity: 1;
    font-size: 11px;
    font-weight: 600;
  }
  .dot {
    width: 10px;
    height: 10px;
    border-radius: 50%;
    flex: none;
  }
  .count {
    font-size: 11px;
    opacity: 0.7;
  }
  .check {
    font-size: 12px;
  }
  .small {
    border: 1px solid var(--line);
    border-radius: 6px;
    background: none;
    color: var(--fg);
    font: inherit;
    font-size: 12px;
    padding: 4px 10px;
    cursor: pointer;
  }
  .small:disabled {
    opacity: 0.4;
    cursor: default;
  }
  footer {
    display: flex;
    gap: 8px;
    padding: 10px 12px;
    border-top: 1px solid var(--line);
  }
  footer input,
  .editing input {
    flex: 1;
    min-width: 0;
    font-size: 13px;
  }
  .error {
    margin: 0;
    padding: 0 14px 6px;
    font-size: 12px;
    color: #d8430a;
  }
  .none {
    padding: 20px;
    text-align: center;
    color: var(--muted);
    font-size: 13px;
  }
  .lock {
    font-size: 11px;
    flex: none;
  }
</style>
