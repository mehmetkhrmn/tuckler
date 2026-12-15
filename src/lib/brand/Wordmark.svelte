<script lang="ts">
  // Tuckler yazısı (Documents\Tuckler\tuckler-yazi-zumrut.svg). Gövde yazı rengini izler, vurgu zümrüt.
  let { height = 18, body = "currentColor", accent = "#10B981" }: { height?: number; body?: string; accent?: string } =
    $props();
</script>

<svg viewBox="-10 140 542 130" height={height} width={(height * 542) / 130} aria-hidden="true" focusable="false">
  <g fill={body}>
    <rect x="29" y="150" width="18" height="110" />
    <rect x="0" y="150" width="58" height="18" />
    <rect x="260" y="150" width="18" height="110" />
    <polygon points="278,220 298,220 328,260 306,260" />
    <rect x="344" y="150" width="18" height="110" />
  </g>
  <g fill={accent}>
    <polygon points="58,150 76,168 58,168" />
    <polygon points="278,218 308,180 328,180 296,220 278,220" />
  </g>
  <g fill="none" stroke={body} stroke-width="18" stroke-linecap="butt">
    <path d="M 101 180 L 101 228 A 24 24 0 0 0 149 228 L 149 180 M 149 228 L 149 260" />
    <path d="M 239 199.3 A 31 31 0 1 0 239 240.7" />
    <path d="M 389 220 L 451 220 A 31 31 0 1 0 443 240.7" stroke-linejoin="miter" />
    <path d="M 487 260 L 487 180 M 487 212 A 23 23 0 0 1 510 189 L 522 189" />
  </g>
</svg>
