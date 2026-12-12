<script lang="ts">
  import { onMount } from "svelte";
  import { initI18n } from "$lib/i18n.svelte";
  import { initLook } from "$lib/look.svelte";
  import "$lib/look.css";
  import "$lib/motion.css";
  import "$lib/looks.css";

  let { children } = $props();

  // Üç pencere de (ana pencere, menü, bildirim) dili buradan alır.
  onMount(() => {
    const stops = [initI18n(), initLook()];
    return () => {
      stops.forEach((s) => s.then((f) => f()));
    };
  });
</script>

{@render children()}
