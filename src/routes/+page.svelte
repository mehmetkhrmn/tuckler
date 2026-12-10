<script lang="ts">
  import { invoke } from "@tauri-apps/api/core";
  import { listen, type UnlistenFn } from "@tauri-apps/api/event";
  import { onDestroy, onMount } from "svelte";

  type ClipSummary = {
    id: number;
    kind: "text" | "files" | "image";
    preview: string;
    sizeBytes: number;
    sourceApp: string | null;
    lastUsedAtMs: number;
    pinned: boolean;
  };

  const MAX_ITEMS = 200;

  let items = $state<ClipSummary[]>([]);
  let skipped = $state(0);
  let error = $state<string | null>(null);
  let unlisten: UnlistenFn[] = [];

  onMount(async () => {
    unlisten.push(
      await listen<ClipSummary>("clip-recorded", ({ payload }) => {
        // Same content moves to the top instead of being duplicated.
        items = [payload, ...items.filter((i) => i.id !== payload.id)].slice(0, MAX_ITEMS);
      }),
      await listen<string>("clip-skipped", () => {
        skipped += 1;
      }),
    );
    try {
      const stored = await invoke<ClipSummary[]>("recent_items");
      // Keep anything that arrived live while the history was loading.
      const live = new Set(items.map((i) => i.id));
      items = [...items, ...stored.filter((i) => !live.has(i.id))].slice(0, MAX_ITEMS);
    } catch (e) {
      error = String(e);
    }
  });

  onDestroy(() => unlisten.forEach((u) => u()));

  const kindLabel = { text: "Text", files: "Files", image: "Image" } as const;

  function timeOf(ms: number) {
    const d = new Date(ms);
    const sameDay = d.toDateString() === new Date().toDateString();
    return sameDay
      ? d.toLocaleTimeString([], { hour: "2-digit", minute: "2-digit" })
      : d.toLocaleDateString([], { day: "numeric", month: "short" });
  }
</script>

<main>
  <header>
    <h1>Tucklet</h1>
    <span class="meta">{items.length} items{skipped ? ` · ${skipped} skipped` : ""}</span>
  </header>

  {#if error}
    <p class="empty">Could not open history: {error}</p>
  {:else if items.length === 0}
    <p class="empty">Copy something and it will show up here.</p>
  {:else}
    <ul>
      {#each items as item (item.id)}
        <li>
          <span class="kind {item.kind}">{kindLabel[item.kind]}</span>
          <span class="preview">{item.preview}</span>
          <span class="meta">{item.sourceApp ?? "unknown"} · {timeOf(item.lastUsedAtMs)}</span>
        </li>
      {/each}
    </ul>
  {/if}
</main>

<style>
  :root {
    font-family: "Segoe UI Variable", "Segoe UI", system-ui, sans-serif;
    font-size: 14px;
    color: #1b1b1b;
    background: #f7f7f7;
  }

  main {
    padding: 16px 20px;
  }

  header {
    display: flex;
    align-items: baseline;
    justify-content: space-between;
    margin-bottom: 12px;
  }

  h1 {
    margin: 0;
    font-size: 20px;
    font-weight: 600;
  }

  ul {
    list-style: none;
    margin: 0;
    padding: 0;
    display: flex;
    flex-direction: column;
    gap: 6px;
  }

  li {
    display: grid;
    grid-template-columns: auto 1fr;
    gap: 2px 10px;
    padding: 8px 12px;
    border-radius: 8px;
    background: #fff;
    border: 1px solid #e5e5e5;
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

  .preview {
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }

  .meta {
    font-size: 12px;
    color: #6b6b6b;
  }

  .empty {
    color: #6b6b6b;
    margin-top: 40px;
    text-align: center;
  }

  @media (prefers-color-scheme: dark) {
    :root { color: #f0f0f0; background: #202020; }
    li { background: #2b2b2b; border-color: #3a3a3a; }
    .meta, .empty { color: #a0a0a0; }
    .kind { background: #24324f; color: #a9c1ff; }
    .kind.files { background: #233b2b; color: #9fdcb1; }
    .kind.image { background: #3b2741; color: #e3b5ee; }
  }
</style>
