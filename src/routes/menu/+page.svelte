<script lang="ts">
  import { invoke } from "@tauri-apps/api/core";
  import { listen } from "@tauri-apps/api/event";
  import { getCurrentWindow } from "@tauri-apps/api/window";
  import { onMount, tick } from "svelte";

  type SliceInfo = { id: string; count: number };
  type ClipSummary = {
    id: number;
    kind: "text" | "files" | "image";
    preview: string;
    sizeBytes: number;
    sourceApp: string | null;
    lastUsedAtMs: number;
    pinned: boolean;
    category: string | null;
  };

  const LABELS: Record<string, string> = {
    recent: "Recent",
    pinned: "Pinned",
    text: "Text",
    link: "Links",
    image: "Images",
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
  };

  // Geometri: 420 px pencere, merkez 210.
  const C = 210;
  const OUTER = 200;
  const INNER = 68;

  let view = $state<"ring" | "list" | "search">("ring");
  let slices = $state<SliceInfo[]>([]);
  let selected = $state(0);
  let openSlice = $state<string | null>(null);
  let items = $state<ClipSummary[]>([]);
  let cursor = $state(0);
  let query = $state("");
  let error = $state<string | null>(null);
  let searchInput = $state<HTMLInputElement | null>(null);
  let searchTimer: ReturnType<typeof setTimeout> | undefined;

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

  function reset() {
    view = "ring";
    selected = 0;
    openSlice = null;
    items = [];
    cursor = 0;
    query = "";
    error = null;
  }

  async function loadSlices() {
    try {
      slices = await invoke<SliceInfo[]>("menu_slices");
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

  async function paste(item: ClipSummary | undefined) {
    if (!item) return;
    const slice = view === "list" && openSlice ? openSlice : "recent";
    reset();
    try {
      await invoke("paste_item", { id: item.id, slice });
    } catch (e) {
      console.error("paste failed", e);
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

  function runSearch() {
    clearTimeout(searchTimer);
    searchTimer = setTimeout(async () => {
      try {
        items = await invoke<ClipSummary[]>("search_items", { query });
        cursor = 0;
      } catch (e) {
        error = String(e);
      }
    }, 120);
  }

  function back() {
    if (view === "ring") {
      close();
    } else {
      view = "ring";
      items = [];
      query = "";
    }
  }

  function onKey(e: KeyboardEvent) {
    if (e.key === "Escape") {
      e.preventDefault();
      back();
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
      } else if (e.key.length === 1 && !e.ctrlKey && !e.altKey && !e.metaKey && e.key.trim()) {
        e.preventDefault();
        startSearch(e.key);
      }
      return;
    }

    // Liste ve arama görünümü.
    if (e.key === "ArrowDown") {
      e.preventDefault();
      cursor = Math.min(cursor + 1, items.length - 1);
    } else if (e.key === "ArrowUp") {
      e.preventDefault();
      cursor = Math.max(cursor - 1, 0);
    } else if (e.key === "Enter") {
      e.preventDefault();
      paste(items[cursor]);
    } else if (view === "list" && /^[1-9]$/.test(e.key)) {
      e.preventDefault();
      paste(items[Number(e.key) - 1]);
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

  function title(): string {
    if (view === "search") return "Search";
    return openSlice ? LABELS[openSlice] ?? openSlice : "";
  }

  onMount(() => {
    loadSlices();
    const unlisteners = [
      listen("menu-opened", () => {
        reset();
        loadSlices();
      }),
      // Menü dışına tıklanınca kapanır.
      win.onFocusChanged(({ payload: focused }) => {
        if (!focused) close();
      }),
    ];
    return () => unlisteners.forEach((u) => u.then((f) => f()));
  });
</script>

<svelte:window onkeydown={onKey} />

<main onwheel={onWheel}>
  {#if view === "ring"}
    <svg viewBox="0 0 420 420" width="420" height="420" role="menu" aria-label="Tucklet menu">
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
          <text x={pos.x} y={pos.y - 6} class="label">{LABELS[slice.id] ?? slice.id}</text>
          <text x={pos.x} y={pos.y + 12} class="meta">{i + 1} · {slice.count}</text>
        </g>
      {/each}
      <g class="center" role="button" tabindex="-1" aria-label="Close" onclick={close} onkeydown={() => {}}>
        <circle cx={C} cy={C} r={INNER - 8} />
        <text x={C} y={pageCount > 1 ? C - 2 : C + 5}>{error ? "Error" : "Esc"}</text>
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
  {:else}
    <section class="panel">
      <header>
        <button class="back" onclick={back} aria-label="Back">‹</button>
        {#if view === "search"}
          <input
            bind:this={searchInput}
            bind:value={query}
            oninput={runSearch}
            placeholder="Search history"
            spellcheck="false"
          />
        {:else}
          <h1>{title()}</h1>
        {/if}
      </header>
      <ul>
        {#each items as item, i (item.id)}
          <li>
            <button class:active={i === cursor} onclick={() => paste(item)} onmouseenter={() => (cursor = i)}>
              {#if view === "list" && i < 9}<span class="num">{i + 1}</span>{/if}
              <span class="preview">{item.preview}</span>
              {#if item.category && item.category !== openSlice}
                <span class="tag">{CATEGORY_LABELS[item.category] ?? item.category}</span>
              {/if}
              {#if item.pinned}<span class="pin" aria-label="Pinned">●</span>{/if}
            </button>
          </li>
        {:else}
          <li class="none">{view === "search" && query.trim() ? "No matches" : "Nothing here yet"}</li>
        {/each}
      </ul>
    </section>
  {/if}
</main>

<style>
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
  .pin {
    font-size: 8px;
    color: var(--muted);
  }
  .none {
    padding: 20px;
    text-align: center;
    color: var(--muted);
    font-size: 13px;
  }
</style>
