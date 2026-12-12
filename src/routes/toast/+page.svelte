<script lang="ts">
  import { invoke } from "@tauri-apps/api/core";
  import { listen } from "@tauri-apps/api/event";
  import { onMount } from "svelte";
  import { t } from "$lib/i18n.svelte";
  import { TOPIC_NAMES } from "$lib/topics";

  type ToastInfo = {
    kind: "saved" | "skipped" | "notice" | "private";
    id: number | null;
    pinned: boolean;
    label: string;
    color: string;
    project: string;
    related: number;
    vault: boolean;
    topic_ask: string[];
  };
  type ProjectInfo = { id: number; name: string; color: string; active: boolean };

  const ROW = 40; // Bildirim satırının yüksekliği.
  const ITEM = 30; // Proje listesindeki bir satır.

  let info = $state<ToastInfo | null>(null);
  // Her bildirimde artar; {#key} animasyonu baştan başlatır.
  let shown = $state(0);
  let saving = $state(false);
  let saveError = $state(false);
  // Proje listesi açık mı (OQ-71).
  let open = $state(false);
  let projects = $state<ProjectInfo[]>([]);
  // Konu soruldu ve seçildi mi.
  let chosenTopic = $state<string | null>(null);

  async function resize(height: number) {
    await invoke("toast_resize", { height }).catch(() => {});
  }

  async function toggleProjects() {
    if (open) {
      open = false;
      await resize(ROW);
      return;
    }
    try {
      projects = await invoke<ProjectInfo[]>("list_projects");
    } catch (e) {
      console.error("list projects failed", e);
      return;
    }
    // Pencereyi önce büyüt, sonra listeyi göster; liste kesik görünmesin.
    await resize(ROW + 6 + projects.length * ITEM + 8);
    open = true;
  }

  // Etkin projeyi değiştirir ve bu kopyayı yeni projeye taşır (OQ-70).
  async function chooseProject(p: ProjectInfo) {
    if (!info || info.id === null) return;
    try {
      const active = await invoke<ProjectInfo>("toast_switch_project", { itemId: info.id, projectId: p.id });
      info.project = active.name;
      info.color = active.color;
    } catch (e) {
      console.error("switch project failed", e);
    }
    open = false;
    await resize(ROW);
  }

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

  // Kasa açıksa: panodaki şifre geçmişe değil kasaya gider (OQ-90).
  async function saveToVault() {
    saving = true;
    try {
      await invoke("save_to_vault");
    } catch (e) {
      console.error("save to vault failed", e);
      saveError = true;
    } finally {
      saving = false;
    }
  }

  // Model emin değilken kullanıcının seçtiği konu; model bundan öğrenir.
  async function chooseTopic(topic: string) {
    if (!info || info.id === null) return;
    try {
      await invoke("set_item_topic", { id: info.id, topic });
      chosenTopic = topic;
    } catch (e) {
      console.error("set topic failed", e);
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
      open = false;
      chosenTopic = null;
      shown += 1;
    });
    return () => {
      unlisten.then((f) => f());
    };
  });
</script>

{#if info}
  {#key shown}
    {#if info.kind === "notice"}
      <!-- Kısa bilgi, ör. gizli mod açıldı/kapandı -->
      <div class="toast skipped notice" role="status" onmouseenter={() => hover(true)} onmouseleave={() => hover(false)}>
        <svg class="logo" viewBox="0 0 24 24" width="22" height="22" aria-hidden="true">
          <rect x="1" y="1" width="22" height="22" rx="6" fill="#5b5b66" />
          <circle cx="8.5" cy="13" r="2.6" fill="none" stroke="#fff" stroke-width="1.6" />
          <circle cx="15.5" cy="13" r="2.6" fill="none" stroke="#fff" stroke-width="1.6" />
          <path d="M11 13h2M5 9h14" stroke="#fff" stroke-width="1.6" />
        </svg>
        <span class="text">{t(info.label)}</span>
      </div>
    {:else if info.kind === "private"}
      <!-- Gizli sekmeden kopya: kaydedilmedi, istersen tek tıkla kaydedilir. -->
      <div class="toast skipped private" role="status" onmouseenter={() => hover(true)} onmouseleave={() => hover(false)}>
        <svg class="logo" viewBox="0 0 24 24" width="22" height="22" aria-hidden="true">
          <rect x="1" y="1" width="22" height="22" rx="6" fill="#5b5b66" />
          <circle cx="8.5" cy="13" r="2.6" fill="none" stroke="#fff" stroke-width="1.6" />
          <circle cx="15.5" cy="13" r="2.6" fill="none" stroke="#fff" stroke-width="1.6" />
          <path d="M11 13h2M5 9h14" stroke="#fff" stroke-width="1.6" />
        </svg>
        <span class="text">{saveError ? t("Could not save") : t(info.label)}</span>
        {#if info.vault}
          <button onclick={saveToVault} disabled={saving}>{t("Save to vault")}</button>
        {/if}
        <button onclick={saveAnyway} disabled={saving}>{t("Save anyway")}</button>
      </div>
    {:else if info.kind === "skipped"}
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
        <span class="text">{saveError ? t("Could not save") : t("{label} not saved", { label: t(info.label) })}</span>
        {#if info.vault}
          <button onclick={saveToVault} disabled={saving}>{t("Save to vault")}</button>
        {/if}
        <button onclick={saveAnyway} disabled={saving}>{t("Save anyway")}</button>
      </div>
    {:else}
    <div
      class="saved"
      role="group"
      style:--accent={info.color}
      onmouseenter={() => hover(true)}
      onmouseleave={() => hover(false)}
    >
    <div class="toast" class:open class:asking={info.topic_ask.length > 0} role="status">
      <!-- Tucklet logosu: kıvrık köşeli pano kâğıdı -->
      <svg class="logo" viewBox="0 0 24 24" width="22" height="22" aria-hidden="true">
        <rect x="1" y="1" width="22" height="22" rx="6" fill="var(--accent)" />
        <path d="M7 6.5h7.5L17 9v8.5H7z" fill="#fff" />
        <path d="M14.5 6.5V9H17" fill="none" stroke="var(--accent)" stroke-width="1.2" />
        <path d="M9.2 12h5.6M9.2 14.6h4" stroke="var(--accent)" stroke-width="1.2" stroke-linecap="round" />
      </svg>
      <span class="text">{t("Saved")} · <strong>{t(info.label)}</strong></span>
      {#if chosenTopic}
        <span class="topic-done">✓ {t(TOPIC_NAMES[chosenTopic] ?? chosenTopic)}</span>
      {:else}
        {#each info.topic_ask as topic (topic)}
          <button class="topic" onclick={() => chooseTopic(topic)} title={t("Label this copy")}>
            {t(TOPIC_NAMES[topic] ?? topic)}?
          </button>
        {/each}
      {/if}
      {#if info.related > 0}
        <span class="related" title={t("Linked with related copies: {count}", { count: info.related })}
          >🔗 {info.related}</span
        >
      {/if}
      <button class="pin" class:on={info.pinned} onclick={togglePin} aria-pressed={info.pinned}>
        {info.pinned ? t("Pinned") : t("Pin")}
      </button>
      {#if info.project}
        <button class="project" onclick={toggleProjects} aria-expanded={open} title={t("Change project")}>
          <span class="dot"></span><span class="name">{info.project}</span><span class="caret">▾</span>
        </button>
      {/if}
    </div>
    {#if open}
      <ul class="projects">
        {#each projects as p (p.id)}
          <li>
            <button onclick={() => chooseProject(p)} style:--dot={p.color}>
              <span class="dot"></span>
              <span class="name">{p.name}</span>
              {#if p.name === info.project}<span class="check">✓</span>{/if}
            </button>
          </li>
        {/each}
      </ul>
    {/if}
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
    .toast,
    .projects {
      --bg: rgba(32, 32, 36, 0.95);
      --fg: #f2f2f7;
      --line: rgba(255, 255, 255, 0.12);
    }
  }

  .related {
    font-size: 12px;
    white-space: nowrap;
    padding: 2px 6px;
    border-radius: 6px;
    border: 1px solid var(--line);
  }

  .toast.skipped {
    animation-duration: 5000ms;
  }

  /* Konu soruluyorsa seçmek için zaman kalsın (pencere de o kadar açık). */
  .toast.asking {
    animation-duration: 5000ms;
  }

  .topic-done {
    font-size: 12px;
    opacity: 0.8;
  }

  .toast.skipped.notice {
    animation-duration: 1500ms;
  }

  /* Fare üzerindeyken ya da liste açıkken solmasın; pencere de bu sürede gizlenmez. */
  .saved:hover .toast,
  .toast.open,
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

  .saved {
    display: inline-flex;
    flex-direction: column;
    gap: 6px;
  }

  button.project {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    max-width: 120px;
  }

  .dot {
    flex: none;
    width: 8px;
    height: 8px;
    border-radius: 50%;
    background: var(--dot, var(--accent));
  }

  .name {
    overflow: hidden;
    text-overflow: ellipsis;
  }

  .caret {
    font-size: 10px;
    opacity: 0.7;
  }

  .projects {
    list-style: none;
    margin: 0;
    padding: 4px;
    max-height: 340px;
    overflow-y: auto;
    border-radius: 12px;
    background: var(--bg, rgba(250, 250, 252, 0.95));
    border: 1px solid var(--line, rgba(0, 0, 0, 0.1));
    color: var(--fg, #1d1d1f);
    font-family: "Segoe UI Variable", "Segoe UI", system-ui, sans-serif;
    font-size: 13px;
  }

  .projects button {
    width: 100%;
    height: 30px;
    display: flex;
    align-items: center;
    gap: 8px;
    margin: 0;
    border: 0;
    text-align: left;
  }

  .check {
    margin-left: auto;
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

  /* Cam: bildirim 8 px aşağıdan kayarak gelir, aynı sürede açık kalır ve solar;
     şifre uyarısı geldikten sonra bir kez sallanır. Klasik yukarıdaki gibi kalır. */
  :global([data-motion="on"]) .toast {
    animation:
      hold 1500ms ease forwards,
      var(--kf-enter) var(--mo-enter) var(--mo-ease);
  }
  :global([data-motion="on"]) .toast.skipped {
    animation:
      hold 5000ms ease forwards,
      var(--kf-enter) var(--mo-enter) var(--mo-ease),
      shake 240ms ease-in-out var(--t-med);
  }
  :global([data-motion="on"]) .toast.skipped.notice {
    animation:
      hold 1500ms ease forwards,
      var(--kf-enter) var(--mo-enter) var(--mo-ease);
  }
  /* Gizli sekme: düğme için uyarı kadar açık kalır ama sallanmaz, bir uyarı değil. */
  :global([data-motion="on"]) .toast.skipped.private {
    animation:
      hold 5000ms ease forwards,
      var(--kf-enter) var(--mo-enter) var(--mo-ease);
  }
  :global([data-motion="on"]) .saved:hover .toast,
  :global([data-motion="on"]) .toast.open,
  :global([data-motion="on"]) .toast:hover,
  :global([data-motion="on"]) .toast.skipped:hover,
  :global([data-motion="on"]) .toast.skipped.notice:hover {
    animation: none;
    opacity: 1;
  }

  :global([data-look="glass"]) .toast {
    --fg: #eef3ff;
    color: #eef3ff;
    background: var(--glass-sheen), var(--glass-solid);
    border: var(--glass-border);
    border-radius: 999px;
    box-shadow: var(--glass-rim), var(--glass-float);
    backdrop-filter: blur(16px) saturate(1.8);
  }

  @keyframes hold {
    0%,
    85% {
      opacity: 1;
    }
    100% {
      opacity: 0;
    }
  }


  @keyframes shake {
    0%,
    100% {
      transform: none;
    }
    17%,
    50%,
    83% {
      transform: translateX(-3px);
    }
    33%,
    67% {
      transform: translateX(3px);
    }
  }

  @media (prefers-reduced-motion: reduce) {
    .toast,
    .logo,
    :global([data-motion="on"]) .toast,
    :global([data-motion="on"]) .toast.skipped,
    :global([data-motion="on"]) .toast.skipped.notice {
      animation: none;
    }
  }
</style>
