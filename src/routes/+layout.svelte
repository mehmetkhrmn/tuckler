<script lang="ts">
  import { onMount } from "svelte";
  import { initI18n } from "$lib/i18n.svelte";

  let { children } = $props();

  // Üç pencere de (ana pencere, menü, bildirim) dili buradan alır.
  onMount(() => {
    const stop = initI18n();
    return () => {
      stop.then((f) => f());
    };
  });
</script>

{@render children()}
