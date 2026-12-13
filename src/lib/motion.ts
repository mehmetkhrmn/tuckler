/// Her görünümün kendine özgü animasyon stilleri. İlki o görünümün varsayılanı
/// ("auto" seçiliyken kullanılır); listede olmayan bir seçim de ilkine düşer.
/// Adlar Rust'taki `settings::Motion` ile aynı; hareketlerin kendisi motion.css'te.
export const LOOK_MOTIONS: Record<string, [string, string][]> = {
  glass: [
    ["blur", "Mist"],
    ["slide", "Slide"],
    ["pop", "Droplet"],
  ],
  black: [
    ["slide", "Slide"],
    ["spin", "Spin"],
    ["blur", "Mist"],
  ],
  brutal: [
    ["slam", "Slam"],
    ["drop", "Drop"],
    ["slide", "Slide"],
  ],
  clay: [
    ["squish", "Squish"],
    ["pop", "Pop"],
    ["drop", "Drop"],
  ],
  terminal: [
    ["type", "Typewriter"],
    ["glitch", "Glitch"],
    ["slide", "Slide"],
  ],
  aurora: [
    ["glow", "Glow"],
    ["blur", "Mist"],
    ["spin", "Spin"],
  ],
  paper: [
    ["flip", "Page flip"],
    ["slide", "Slide"],
    ["drop", "Drop"],
  ],
  anime: [
    ["sparkle", "Sparkle"],
    ["pop", "Pop"],
    ["drop", "Drop"],
  ],
  pixel: [
    ["bit", "8-bit"],
    ["glitch", "Glitch"],
    ["drop", "Drop"],
  ],
  blocks: [
    ["bit", "8-bit"],
    ["drop", "Drop"],
    ["slam", "Slam"],
  ],
  classic: [["slide", "Slide"]],
};

/// O görünümde gerçekten oynayacak stil.
export function effectiveMotion(look: string, motion: string): string {
  if (motion === "off") return "off";
  const list = LOOK_MOTIONS[look] ?? LOOK_MOTIONS.glass;
  return list.some(([v]) => v === motion) ? motion : list[0][0];
}
