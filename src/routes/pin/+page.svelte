<script lang="ts">
  import { invoke } from "@tauri-apps/api/core";
  import { getCurrentWindow } from "@tauri-apps/api/window";
  import { onMount } from "svelte";
  import { t } from "$lib/i18n.svelte";

  // Ekrana sabitlenmiş görüntü: sürükleyerek taşınır, çift tık ya da Esc ile kapanır.
  let url = $state<string | null>(null);

  function close() {
    getCurrentWindow().close();
  }

  onMount(() => {
    const id = Number(new URLSearchParams(location.search).get("id"));
    invoke<ArrayBuffer>("pin_image", { id })
      .then((buf) => (url = URL.createObjectURL(new Blob([buf], { type: "image/bmp" }))))
      .catch(close);
    const key = (e: KeyboardEvent) => {
      if (e.key === "Escape") close();
    };
    window.addEventListener("keydown", key);
    return () => {
      window.removeEventListener("keydown", key);
      if (url) URL.revokeObjectURL(url);
    };
  });
</script>

<svelte:head><title>Tuckler pin</title></svelte:head>

<!-- svelte-ignore a11y_no_static_element_interactions -->
<main data-tauri-drag-region ondblclick={close} title={t("Drag to move, double-click to close")}>
  {#if url}
    <img src={url} alt="" draggable="false" data-tauri-drag-region />
  {/if}
</main>

<style>
  :global(html, body) {
    margin: 0;
    height: 100%;
    background: #000;
    overflow: hidden;
  }
  main {
    width: 100vw;
    height: 100vh;
    display: grid;
    place-items: center;
    cursor: move;
    user-select: none;
  }
  img {
    max-width: 100%;
    max-height: 100%;
    object-fit: contain;
    pointer-events: auto;
  }
</style>
