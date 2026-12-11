<script lang="ts" module>
  // Önizlemeler pencere açık kaldıkça bir kez yüklenir.
  const cache = new Map<number, Promise<string | null>>();
</script>

<script lang="ts">
  import { invoke } from "@tauri-apps/api/core";

  let { id, height = 40 }: { id: number; height?: number } = $props();

  function load(id: number): Promise<string | null> {
    let p = cache.get(id);
    if (!p) {
      p = invoke<ArrayBuffer>("item_thumbnail", { id })
        .then((buf) => (buf.byteLength ? URL.createObjectURL(new Blob([buf], { type: "image/jpeg" })) : null))
        .catch(() => null);
      cache.set(id, p);
    }
    return p;
  }

  let url = $state<string | null>(null);
  $effect(() => {
    let live = true;
    load(id).then((u) => {
      if (live) url = u;
    });
    return () => {
      live = false;
    };
  });
</script>

{#if url}
  <img src={url} alt="" style:height="{height}px" />
{/if}

<style>
  img {
    display: block;
    max-width: 96px;
    object-fit: cover;
    border-radius: 4px;
    border: 1px solid rgb(128 128 128 / 25%);
    flex: none;
  }
</style>
