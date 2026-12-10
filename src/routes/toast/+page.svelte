<script lang="ts">
  import { invoke } from "@tauri-apps/api/core";
  import { listen } from "@tauri-apps/api/event";
  import { onMount } from "svelte";

  type ToastInfo = {
    kind: "saved" | "skipped";
    id: number | null;
    pinned: boolean;
    label: string;
    color: string;
  };

  let info = $state<ToastInfo | null>(null);
  // Her bildirimde artar; {#key} animasyonu baştan başlatır.
  let shown = $state(0);
  let saving = $state(false);
  let saveError = $state(false);

  async function saveAnyway() {
    saving = true;
    try {
      await invoke("save_anyway");
    } catch (e) {
      console.error("save anyway failed", e);
      saveError = true;
    } finally {
      saving = false;
    }
  }

  async function togglePin() {
    if (!info || info.id === null) return;
    const pinned = !info.pinned;
    try {
      await invoke("set_pinned", { id: info.id, pinned });
      info.pinned = pinned;
    } catch (e) {
      console.error("pin failed", e);
    }
  }

  // Fare üzerindeyken bildirim kaybolmaz; çıkınca kısa süre sonra gizlenir.
  function hover(hovering: boolean) {
    invoke("toast_hover", { hovering }).catch(() => {});
  }

  onMount(() => {
    const unlisten = listen<ToastInfo>("toast", (e) => {
      info = e.payload;
      saveError = false;
      shown += 1;
    });
    return () => {
      unlisten.then((f) => f());
    };
  });
</script>

{#if info}
  {#key shown}
    {#if info.kind === "skipped"}
      <div
        class="toast skipped"
        role="alert"
        onmouseenter={() => hover(true)}
        onmouseleave={() => hover(false)}
      >
        <!-- Kilit: şifre algılandı -->
        <svg class="logo" viewBox="0 0 24 24" width="22" height="22" aria-hidden="true">
          <rect x="1" y="1" width="22" height="22" rx="6" fill="#d8430a" />
          <rect x="7" y="11" width="10" height="7.5" rx="1.5" fill="#fff" />
          <path d="M9.2 11V9a2.8 2.8 0 0 1 5.6 0v2" fill="none" stroke="#fff" stroke-width="1.6" />
        </svg>
        <span class="text">{saveError ? "Could not save" : "Password not saved"}</span>
        <button onclick={saveAnyway} disabled={saving}>Save anyway</button>
      </div>
    {:else}
    <div
      class="toast"
      role="status"
      style:--accent={info.color}
      onmouseenter={() => hover(true)}
      onmouseleave={() => hover(false)}
    >
      <!-- Tucklet logosu: kıvrık köşeli pano kâğıdı -->
      <svg class="logo" viewBox="0 0 24 24" width="22" height="22" aria-hidden="true">
        <rect x="1" y="1" width="22" height="22" rx="6" fill="var(--accent)" />
        <path d="M7 6.5h7.5L17 9v8.5H7z" fill="#fff" />
        <path d="M14.5 6.5V9H17" fill="none" stroke="var(--accent)" stroke-width="1.2" />
        <path d="M9.2 12h5.6M9.2 14.6h4" stroke="var(--accent)" stroke-width="1.2" stroke-linecap="round" />
      </svg>
      <span class="text">Saved · <strong>{info.label}</strong></span>
      <button class="pin" class:on={info.pinned} onclick={togglePin} aria-pressed={info.pinned}>
        {info.pinned ? "Pinned" : "Pin"}
      </button>
    </div>
    {/if}
  {/key}
{/if}

<style>
  :global(html),
  :global(body) {
    margin: 0;
    background: transparent;
    overflow: hidden;
    user-select: none;
  }

  .toast {
    --bg: rgba(250, 250, 252, 0.95);
    --fg: #1d1d1f;
    --line: rgba(0, 0, 0, 0.1);
    box-sizing: border-box;
    height: 40px;
    display: inline-flex;
    align-items: center;
    gap: 8px;
    padding: 0 12px 0 8px;
    border-radius: 12px;
    background: var(--bg);
    border: 1px solid var(--line);
    color: var(--fg);
    font-family: "Segoe UI Variable", "Segoe UI", system-ui, sans-serif;
    font-size: 13px;
    white-space: nowrap;
    /* Pencere 1,5 sn açık kalır; sonunda yumuşakça kaybolur. */
    animation: fade 1500ms ease forwards;
  }

  @media (prefers-color-scheme: dark) {
    .toast {
      --bg: rgba(32, 32, 36, 0.95);
      --fg: #f2f2f7;
      --line: rgba(255, 255, 255, 0.12);
    }
  }

  .toast.skipped {
    animation-duration: 5000ms;
  }

  /* Fare üzerindeyken solmasın; pencere de bu sürede gizlenmez. */
  .toast:hover {
    animation: none;
    opacity: 1;
  }

  .toast.skipped .logo {
    animation: none;
  }

  button {
    margin-left: 4px;
    border: 1px solid var(--line);
    border-radius: 7px;
    background: none;
    color: inherit;
    font: inherit;
    font-size: 12px;
    padding: 3px 9px;
    cursor: pointer;
  }

  button:hover {
    background: rgba(127, 127, 127, 0.15);
  }

  button.pin.on {
    background: var(--accent, #0a64d8);
    border-color: transparent;
    color: #fff;
  }

  button:disabled {
    opacity: 0.5;
  }

  .logo {
    flex: none;
    animation: blink 600ms ease-in-out 2;
  }

  .text strong {
    font-weight: 600;
  }

  @keyframes blink {
    0%,
    100% {
      opacity: 1;
      transform: scale(1);
    }
    50% {
      opacity: 0.25;
      transform: scale(0.88);
    }
  }

  @keyframes fade {
    0% {
      opacity: 0;
      transform: translateY(4px);
    }
    6%,
    85% {
      opacity: 1;
      transform: none;
    }
    100% {
      opacity: 0;
    }
  }

  @media (prefers-reduced-motion: reduce) {
    .toast,
    .logo {
      animation: none;
    }
  }
</style>
