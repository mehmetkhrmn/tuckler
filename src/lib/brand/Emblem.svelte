<script lang="ts">
  // Tuckler amblemi (Documents\Tuckler\tuckler-amblem-zumrut.svg). Gövde yazı rengini
  // izler (koyu görünümde beyaz, açıkta siyah); vurgu zümrüt.
  let {
    size = 24,
    body = "currentColor",
    accent = "#10B981",
    accentOpacity = 1,
  }: { size?: number; body?: string; accent?: string; accentOpacity?: number } = $props();
</script>

<svg viewBox="35 48 170 170" width={size} height={size} aria-hidden="true" focusable="false">
  <g transform="translate(108, 148) scale(0.95)">
    <g transform="rotate(45)">
      <path
        d="M -50 -18 L -50 22 L -22 50 L 22 50 L 50 22 L 50 -18 L 22 -18 L 22 10 L 10 22 L -10 22 L -22 10 L -22 -18 Z"
        fill={body}
      />
      <g fill={accent} fill-opacity={accentOpacity}>
        <rect x="-50" y="-44" width="28" height="26" />
        <rect x="22" y="-44" width="28" height="26" />
        <rect x="-38.5" y="-58" width="5" height="8" />
        <rect x="-38.5" y="-72" width="5" height="8" />
        <rect x="33.5" y="-58" width="5" height="8" />
        <rect x="33.5" y="-72" width="5" height="8" />
      </g>
    </g>
    <g transform="translate(62, -62) rotate(-15)">
      <path d="M -27 -34 L 7 -34 L 27 -14 L 27 34 L -27 34 Z" fill={body} />
      <path d="M 7 -34 L 27 -14 L 7 -14 Z" fill={accent} fill-opacity={accentOpacity} />
    </g>
  </g>
</svg>
