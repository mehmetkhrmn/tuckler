<script lang="ts">
  import Thumb from "$lib/Thumb.svelte";
  import { t } from "$lib/i18n.svelte";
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
  let accent = $derived(project?.color ?? "#0a64d8");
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
      slices = info.slices;
      project = info.project;
      listMode = info.view === "list";
    } catch (e) {
      error = String(e);
    }
  }

  async function close() {
    reset();
    await invoke("close_menu");
  }

  async function openAt(index: number) {
    const slice = slices[index];
    if (!slice || slice.count === 0) return;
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

  // Shift basılı mı: seçerken basılıysa ayardaki biçimin tersiyle yapıştırılır.
  let shiftHeld = false;

  // Kasa token'ı yapıştırılırken Windows Hello yoksa PIN burada sorulur.
  let pinAsk = $state<{ id: number; slice: string; alternate: boolean } | null>(null);
  let pinValue = $state("");
  let pinError = $state<string | null>(null);

  async function pasteWith(id: number, slice: string, alternate: boolean, pin: string | null) {
    try {
      await invoke("paste_item", { id, slice, alternate, pin });
      pinAsk = null;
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
          items = await invoke<ClipSummary[]>("search_items", { query, slice: openSlice });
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
    stepBack();
  }

  function back() {
    if (listMode) {
      // Liste görünümünde geri: proje ekranından listeye, listeden kapat.
      if (view === "projects") startList();
      else close();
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
    shiftHeld = e.shiftKey;
    if (pinAsk) {
      // PIN kutusu kendi tuşlarını işler; Esc vazgeçer ve menüyü kapatır.
      if (e.key === "Escape") {
        e.preventDefault();
        pinAsk = null;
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
      } else if (e.key === "PageDown") {
        e.preventDefault();
        goToPage(page + 1);
      } else if (e.key === "PageUp") {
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
    const gap = n > 1 ? 0.025 : 0;
    const a0 = (i / n) * 2 * Math.PI - Math.PI / 2 - Math.PI / n + gap;
    const a1 = ((i + 1) / n) * 2 * Math.PI - Math.PI / 2 - Math.PI / n - gap;
    const p = (r: number, a: number) => `${C + r * Math.cos(a)} ${C + r * Math.sin(a)}`;
    const large = a1 - a0 > Math.PI ? 1 : 0;
    return [
      `M ${p(OUTER, a0)}`,
      `A ${OUTER} ${OUTER} 0 ${large} 1 ${p(OUTER, a1)}`,
      `L ${p(INNER, a1)}`,
      `A ${INNER} ${INNER} 0 ${large} 0 ${p(INNER, a0)}`,
      "Z",
    ].join(" ");
  }

  function labelPos(i: number, n: number) {
    const a = (i / n) * 2 * Math.PI - Math.PI / 2;
    const r = (OUTER + INNER) / 2;
    return { x: C + r * Math.cos(a), y: C + r * Math.sin(a) };
  }

  function label(id: string): string {
    if (id === "project") return project?.name ?? t("Project");
    if (id === "vault") return "🔐 " + t("Vault");
    if (id === "snippets") return "✎ " + t("Snippets");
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

<main onwheel={onWheel} style:--hover={accent}>
  {#if pinAsk}
    <form
      class="pin-ask"
      onsubmit={(e) => {
        e.preventDefault();
        if (pinAsk) pasteWith(pinAsk.id, pinAsk.slice, pinAsk.alternate, pinValue);
      }}
    >
      <span>🔐 {t("Tucklet PIN")}</span>
      <!-- svelte-ignore a11y_autofocus -->
      <input type="password" inputmode="numeric" maxlength="12" bind:value={pinValue} autofocus aria-label={t("Tucklet PIN")} />
      {#if pinError}<span class="pin-error">{pinError}</span>{/if}
      <button type="submit" disabled={pinValue.length < 4}>{t("Paste")}</button>
    </form>
  {/if}
  {#if view === "ring"}
    <svg viewBox="0 0 420 420" width="420" height="420" role="menu" aria-label={t("Tucklet menu")}>
      {#each visible as slice, i (slice.id)}
        {@const pos = labelPos(i, visible.length)}
        {@const index = page * PAGE + i}
        <g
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
        <circle cx={C} cy={C} r={INNER - 8} />
        {#if project}
          <!-- Hangi projede olunduğu, Esc'in üstünde ve projenin renginde. -->
          <text class="project-name" x={C} y={pageCount > 1 ? C - 20 : C - 13}
            >{project.name.length > 12 ? project.name.slice(0, 11) + "…" : project.name}<title>{project.name}</title></text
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
                  <span class="preview">{p.name}</span>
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
      <ul>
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
          <li class="row" data-index={i}>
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
  .pin-ask {
    position: fixed;
    left: 50%;
    top: 50%;
    transform: translate(-50%, -50%);
    z-index: 30;
    display: flex;
    flex-direction: column;
    gap: 6px;
    width: 200px;
    padding: 12px;
    border-radius: 10px;
    background: #fff;
    color: #1b1b1b;
    box-shadow: 0 8px 24px rgb(0 0 0 / 30%);
    font: 13px "Segoe UI Variable", "Segoe UI", sans-serif;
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
  .slice.empty path {
    cursor: default;
  }

  .center circle {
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
