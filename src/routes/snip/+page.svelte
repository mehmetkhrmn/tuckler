<script lang="ts">
  // Ekran görüntüsü aracı (tasarım dokümanı, "Ekran görüntüsü aracı"): imlecin
  // monitörü donmuş olarak gösterilir, bölge seçilir, kaydedilince görüntü panoya ve
  // etkin projeye gider. Sansürsüz orijinal yalnızca bu sayfanın belleğinde durur.
  import { invoke } from "@tauri-apps/api/core";
  import { listen } from "@tauri-apps/api/event";
  import { getCurrentWindow } from "@tauri-apps/api/window";
  import { onMount, tick } from "svelte";
  import { t } from "$lib/i18n.svelte";

  type Rect = { x: number; y: number; w: number; h: number };
  type Style = "pixelate" | "black" | "blur";
  type Op =
    | { kind: "censor"; rect: Rect; style: Style }
    | { kind: "pen"; color: string; width: number; points: { x: number; y: number }[] }
    // Sansür kalemi: seçimin pikselleştirme ızgarasındaki kareler ("sütun,satır").
    | { kind: "brush"; cells: string[] }
    | { kind: "arrow"; color: string; width: number; from: Point; to: Point }
    | { kind: "rect"; color: string; width: number; from: Point; to: Point }
    // Yazı: `at` ilk satırın sol üstü; `size` görüntü pikseli.
    | { kind: "text"; color: string; size: number; at: Point; text: string };
  type Point = { x: number; y: number };
  type Tool = "select" | "censor" | "brush" | "pen" | "arrow" | "rect" | "text" | "eraser";
  // Kalem rengini ve kalınlığını paylaşan çizim araçları.
  const DRAWING: Tool[] = ["pen", "arrow", "rect", "text"];

  const PEN_COLORS = ["#ff3b30", "#ffcc00", "#34c759", "#0a84ff", "#ffffff"];
  const PEN_WIDTHS = [2, 4, 8];
  // Sansür kaleminin yarıçapı, ızgara karesi olarak (0: yalnızca değdiği kare).
  const BRUSH_SIZES = [0, 1, 2];

  let canvas = $state<HTMLCanvasElement>();
  // Yakalanan görüntü (orijinal) ve onun çizildiği görünmez tuval.
  let base: HTMLCanvasElement | null = null;
  let size = $state<{ width: number; height: number } | null>(null);
  let sel = $state<Rect | null>(null);
  let drag: { x: number; y: number } | null = null;
  let saving = false;
  // Seçimden sonra sürüklemenin ne yapacağı; "select" seçimi yeniden çizer.
  let tool = $state<Tool>("select");
  // Yazı aracında tıklanan yerde açılan giriş kutusu (ekran ve görüntü konumu).
  let typing = $state<{ at: Point; left: number; top: number; value: string } | null>(null);
  /// Yazının boyu (CSS pikseli); kalem kalınlığıyla büyür.
  const textCss = () => 14 + penWidth * 2;
  let brushSize = $state(BRUSH_SIZES[1]);
  // İmlecin görüntüdeki yeri: kalem ve sansür kaleminde boyanacak alanın önizlemesi için.
  let hover: { x: number; y: number } | null = null;
  const MAX_BRUSH = 6;
  const MAX_PEN = 40;
  // Seçili araç ve seçeneğin çerçevesi; satır içi, hiçbir görünüm stili ezemesin.
  const MARK = "3px solid #ffcc00";
  // Sürüklenen sansür kalemi çizgisinin kareleri (çizerken; bırakınca işleme eklenir).
  let brushCells = new Set<string>();
  // Seçimin ızgara başına tek piksele küçültülmüş hali: kare önizlemesi buradan çizilir.
  let mosaic: { key: string; canvas: HTMLCanvasElement } | null = null;

  /// Pikselleştirme karesi; Rust'taki snip::block_size ile aynı (kaydedilen boyuta göre).
  const blockOf = (r: Rect) => Math.max(12, Math.floor(Math.min(r.w, r.h) / 40));

  function mosaicFor(r: Rect) {
    const key = `${r.x},${r.y},${r.w},${r.h}`;
    if (mosaic?.key === key || !base) return mosaic?.canvas ?? null;
    const b = blockOf(r);
    const c = document.createElement("canvas");
    c.width = Math.ceil(r.w / b);
    c.height = Math.ceil(r.h / b);
    const cx = c.getContext("2d")!;
    cx.imageSmoothingQuality = "high";
    cx.drawImage(base, r.x, r.y, c.width * b, c.height * b, 0, 0, c.width, c.height);
    mosaic = { key, canvas: c };
    return c;
  }

  /// Noktanın çevresindeki kareleri ekler; hızlı sürüklemede aradaki boşluk doldurulur.
  function paintBrush(from: { x: number; y: number }, to: { x: number; y: number }) {
    if (!sel) return;
    const b = blockOf(sel);
    const steps = Math.max(1, Math.ceil(Math.hypot(to.x - from.x, to.y - from.y) / (b / 2)));
    for (let k = 0; k <= steps; k++) {
      const x = from.x + ((to.x - from.x) * k) / steps;
      const y = from.y + ((to.y - from.y) * k) / steps;
      const ci = Math.floor((x - sel.x) / b);
      const cj = Math.floor((y - sel.y) / b);
      for (let i = ci - brushSize; i <= ci + brushSize; i++) {
        for (let j = cj - brushSize; j <= cj + brushSize; j++) {
          if (i >= 0 && j >= 0 && i * b < sel.w && j * b < sel.h) brushCells.add(`${i},${j}`);
        }
      }
    }
  }

  function drawCells(ctx: CanvasRenderingContext2D, cells: Iterable<string>) {
    if (!sel) return;
    const m = mosaicFor(sel);
    if (!m) return;
    const b = blockOf(sel);
    ctx.imageSmoothingEnabled = false;
    for (const c of cells) {
      const [i, j] = c.split(",").map(Number);
      ctx.drawImage(m, i, j, 1, 1, sel.x + i * b, sel.y + j * b, b, b);
    }
    ctx.imageSmoothingEnabled = true;
  }

  /// İmlecin altında neresinin boyanacağı: sansür kaleminde kaplanacak kareler, kalemde
  /// rengi ve kalınlığıyla bir daire.
  function drawCursor(ctx: CanvasRenderingContext2D) {
    if (!hover || !sel || !inside(sel, hover)) return;
    ctx.save();
    if (tool === "brush") {
      const b = blockOf(sel);
      const ci = Math.floor((hover.x - sel.x) / b);
      const cj = Math.floor((hover.y - sel.y) / b);
      const x0 = sel.x + Math.max(0, ci - brushSize) * b;
      const y0 = sel.y + Math.max(0, cj - brushSize) * b;
      const x1 = Math.min(sel.x + sel.w, sel.x + (ci + brushSize + 1) * b);
      const y1 = Math.min(sel.y + sel.h, sel.y + (cj + brushSize + 1) * b);
      ctx.lineWidth = Math.max(1, Math.round(ratio()));
      ctx.strokeStyle = "#000";
      ctx.strokeRect(x0 + 0.5, y0 + 0.5, x1 - x0, y1 - y0);
      ctx.setLineDash([4, 4]);
      ctx.strokeStyle = "#fff";
      ctx.strokeRect(x0 + 0.5, y0 + 0.5, x1 - x0, y1 - y0);
    } else if (tool === "pen") {
      const r = Math.max(1, (penWidth * ratio()) / 2);
      ctx.beginPath();
      ctx.arc(hover.x, hover.y, r, 0, Math.PI * 2);
      ctx.fillStyle = penColor;
      ctx.globalAlpha = 0.6;
      ctx.fill();
      ctx.globalAlpha = 1;
      ctx.lineWidth = Math.max(1, Math.round(ratio()));
      ctx.strokeStyle = "#fff";
      ctx.stroke();
    }
    ctx.restore();
  }

  // Sayı tuşlarıyla araçlar; aynı tuş yeniden basılınca Select'e döner.
  const KEY_TOOLS: Record<string, Tool> = { "1": "censor", "2": "brush", "3": "pen", "4": "arrow", "5": "rect", "6": "text", x: "eraser" };

  /// Tekerlek: sansür kaleminin ya da kalemin boyunu değiştirir (yukarı büyütür);
  /// sansürde biçimi değiştirir.
  function wheel(e: WheelEvent) {
    if (!sel || e.deltaY === 0) return;
    const up = e.deltaY < 0 ? 1 : -1;
    if (tool === "brush") brushSize = Math.min(MAX_BRUSH, Math.max(0, brushSize + up));
    else if (DRAWING.includes(tool)) penWidth = Math.min(MAX_PEN, Math.max(1, penWidth + up * (penWidth >= 8 ? 2 : 1)));
    else if (tool === "censor") {
      // Sansürde tekerlek biçimler arasında döner.
      const styles: Style[] = ["pixelate", "black", "blur"];
      style = styles[(styles.indexOf(style) - up + styles.length) % styles.length];
    } else return;
    hover = toImage(e);
    draw();
  }

  /// Kareleri satır satır birleşik kutulara çevirir (seçime göre piksel); Rust her kareyi
  /// aynı ızgarayla pikselleştirir.
  function cellBoxes(cells: string[], r: Rect) {
    const b = blockOf(r);
    const rows = new Map<number, number[]>();
    for (const c of cells) {
      const [i, j] = c.split(",").map(Number);
      rows.set(j, [...(rows.get(j) ?? []), i]);
    }
    const out: { x: number; y: number; w: number; h: number; style: Style }[] = [];
    for (const [j, cols] of rows) {
      cols.sort((a, z) => a - z);
      let start = cols[0];
      for (let k = 1; k <= cols.length; k++) {
        if (k < cols.length && cols[k] === cols[k - 1] + 1) continue;
        out.push({ x: start * b, y: j * b, w: (cols[k - 1] - start + 1) * b, h: b, style: "pixelate" });
        start = cols[k];
      }
    }
    return out;
  }
  let style = $state<Style>("pixelate");
  let penColor = $state(PEN_COLORS[0]);
  let penWidth = $state(PEN_WIDTHS[1]);
  // Sansür kutuları ve kalem çizgileri, sırayla (Ctrl+Z sondan geri alır). Görüntü pikseli.
  let ops = $state<Op[]>([]);
  // Geri al / yinele: her değişiklikten önceki ve geri alınan işlem listeleri. Listeler
  // hiç yerinde değiştirilmez, yalnızca yenisiyle değiştirilir.
  let past = $state<Op[][]>([]);
  let future = $state<Op[][]>([]);
  // Silgi sürüklemesi başladığında işlemler (bırakınca tek adım olarak geri alınır).
  let erasing: Op[] | null = null;

  /// Yeni bir işlem listesi; öncekine geri alınabilir, yinelenecekler atılır.
  function setOps(next: Op[]) {
    past = [...past, ops];
    future = [];
    ops = next;
  }

  /// Yeni seçim ya da yeni görüntü: işlemler ve geçmişleri sıfırlanır.
  function resetOps() {
    ops = [];
    past = [];
    future = [];
    erasing = null;
  }

  function distToSegment(p: Point, a: Point, b: Point) {
    const dx = b.x - a.x;
    const dy = b.y - a.y;
    const len = dx * dx + dy * dy;
    const k = len === 0 ? 0 : Math.max(0, Math.min(1, ((p.x - a.x) * dx + (p.y - a.y) * dy) / len));
    return Math.hypot(p.x - (a.x + k * dx), p.y - (a.y + k * dy));
  }

  /// Silginin noktası bu çizime değiyor mu (birkaç ekran pikseli pay ile).
  function hits(op: Op, p: Point) {
    const tol = 6 * ratio();
    if (op.kind === "censor") return inside(op.rect, p);
    if (op.kind === "brush") {
      if (!sel) return false;
      const b = blockOf(sel);
      return op.cells.includes(`${Math.floor((p.x - sel.x) / b)},${Math.floor((p.y - sel.y) / b)}`);
    }
    if (op.kind === "text") {
      const ctx = canvas?.getContext("2d");
      if (!ctx) return false;
      ctx.save();
      ctx.font = `600 ${op.size}px "Segoe UI", sans-serif`;
      const lines = op.text.split("\n");
      const w = Math.max(...lines.map((l) => ctx.measureText(l).width));
      ctx.restore();
      return inside({ x: op.at.x - tol, y: op.at.y - tol, w: w + 2 * tol, h: lines.length * op.size * 1.2 + 2 * tol }, p);
    }
    const reach = op.width / 2 + tol;
    if (op.kind === "pen") {
      if (op.points.length === 1) return Math.hypot(p.x - op.points[0].x, p.y - op.points[0].y) <= reach;
      return op.points.some((q, i) => i > 0 && distToSegment(p, op.points[i - 1], q) <= reach);
    }
    if (op.kind === "arrow") return distToSegment(p, op.from, op.to) <= reach;
    const a = op.from;
    const c = op.to;
    const corners = [a, { x: c.x, y: a.y }, c, { x: a.x, y: c.y }];
    return corners.some((q, i) => distToSegment(p, q, corners[(i + 1) % 4]) <= reach);
  }

  /// Silgi: noktaya değen bütün çizimler (sansür dahil) kaldırılır.
  function eraseAt(p: Point) {
    const left = ops.filter((op) => !hits(op, p));
    if (left.length !== ops.length) {
      ops = left;
      draw();
    }
  }
  // Sürüklenmekte olan sansür kutusu ya da kalem çizgisi.
  let pending = $state<Op | null>(null);
  const inside = (r: Rect, p: { x: number; y: number }) =>
    p.x >= r.x && p.x <= r.x + r.w && p.y >= r.y && p.y <= r.y + r.h;

  /// Ekran pikseli başına görüntü pikseli (yüksek DPI'da 1'den büyük).
  const ratio = () => (size && canvas ? size.width / canvas.getBoundingClientRect().width : 1);

  function normal(a: { x: number; y: number }, b: { x: number; y: number }): Rect {
    return { x: Math.min(a.x, b.x), y: Math.min(a.y, b.y), w: Math.abs(a.x - b.x), h: Math.abs(a.y - b.y) };
  }

  /// Kalem, ok, dikdörtgen ve yazı; `dx, dy` kaydederken seçimin köşesine göre kaydırır.
  function drawShape(ctx: CanvasRenderingContext2D, op: Op, dx = 0, dy = 0) {
    if (op.kind === "pen") return strokePen(ctx, op, dx, dy);
    ctx.save();
    if (op.kind === "text") {
      ctx.fillStyle = op.color;
      ctx.font = `600 ${op.size}px "Segoe UI", sans-serif`;
      ctx.textBaseline = "top";
      // Açık zeminde de okunsun diye ince koyu kontur.
      ctx.lineWidth = Math.max(1, op.size / 12);
      ctx.strokeStyle = op.color === "#ffffff" || op.color === "#ffcc00" ? "rgb(0 0 0 / 70%)" : "rgb(255 255 255 / 70%)";
      ctx.lineJoin = "round";
      op.text.split("\n").forEach((line, i) => {
        const y = op.at.y - dy + i * op.size * 1.2;
        ctx.strokeText(line, op.at.x - dx, y);
        ctx.fillText(line, op.at.x - dx, y);
      });
    } else if (op.kind === "rect" || op.kind === "arrow") {
      ctx.strokeStyle = op.color;
      ctx.fillStyle = op.color;
      ctx.lineWidth = op.width;
      ctx.lineCap = "round";
      ctx.lineJoin = "round";
      const a = { x: op.from.x - dx, y: op.from.y - dy };
      const b = { x: op.to.x - dx, y: op.to.y - dy };
      if (op.kind === "rect") {
        ctx.strokeRect(Math.min(a.x, b.x), Math.min(a.y, b.y), Math.abs(a.x - b.x), Math.abs(a.y - b.y));
      } else {
        const angle = Math.atan2(b.y - a.y, b.x - a.x);
        const head = Math.max(12, op.width * 4);
        // Çizgi ok başının içinde biter; uç sivri kalır.
        const end = { x: b.x - Math.cos(angle) * head * 0.6, y: b.y - Math.sin(angle) * head * 0.6 };
        ctx.beginPath();
        ctx.moveTo(a.x, a.y);
        ctx.lineTo(end.x, end.y);
        ctx.stroke();
        ctx.beginPath();
        ctx.moveTo(b.x, b.y);
        ctx.lineTo(b.x - head * Math.cos(angle - 0.45), b.y - head * Math.sin(angle - 0.45));
        ctx.lineTo(b.x - head * Math.cos(angle + 0.45), b.y - head * Math.sin(angle + 0.45));
        ctx.closePath();
        ctx.fill();
      }
    }
    ctx.restore();
  }

  /// Giriş kutusundaki yazı işlemlere eklenir; boşsa atılır.
  function commitText() {
    const entry = typing;
    typing = null;
    if (!entry || !entry.value.trim()) return draw();
    setOps([...ops, { kind: "text", color: penColor, size: Math.round(textCss() * ratio()), at: entry.at, text: entry.value }]);
    draw();
  }

  function strokePen(ctx: CanvasRenderingContext2D, op: Extract<Op, { kind: "pen" }>, dx = 0, dy = 0) {
    if (op.points.length === 0) return;
    ctx.strokeStyle = op.color;
    ctx.lineWidth = op.width;
    ctx.lineCap = "round";
    ctx.lineJoin = "round";
    ctx.beginPath();
    ctx.moveTo(op.points[0].x - dx, op.points[0].y - dy);
    for (const p of op.points) ctx.lineTo(p.x - dx + 0.01, p.y - dy);
    ctx.stroke();
  }

  /// Sansürün önizlemesi: alan küçültülüp keskin (ya da yumuşak) büyütülür. Asıl sansür
  /// kaydederken Rust'ta işlenir (snip::apply_censor).
  function previewCensor(ctx: CanvasRenderingContext2D, r: Rect, how: Style) {
    if (!base || !size || r.w < 1 || r.h < 1) return;
    if (how === "black") {
      ctx.fillStyle = "#000";
      ctx.fillRect(r.x, r.y, r.w, r.h);
      return;
    }
    const block = blockOf(sel ?? { x: 0, y: 0, w: size.width, h: size.height });
    const small = document.createElement("canvas");
    small.width = Math.max(1, Math.ceil(r.w / block));
    small.height = Math.max(1, Math.ceil(r.h / block));
    small.getContext("2d")!.drawImage(base, r.x, r.y, r.w, r.h, 0, 0, small.width, small.height);
    ctx.save();
    ctx.imageSmoothingEnabled = how === "blur";
    if (how === "blur") ctx.filter = `blur(${block}px)`;
    ctx.beginPath();
    ctx.rect(r.x, r.y, r.w, r.h);
    ctx.clip();
    ctx.drawImage(small, 0, 0, small.width, small.height, r.x, r.y, r.w, r.h);
    ctx.restore();
  }

  /// Kalem çizgileri önce, sansür üstte: Rust da sansürü kalemin üstüne işler.
  function drawOps(ctx: CanvasRenderingContext2D) {
    const all = pending ? [...ops, pending] : ops;
    ctx.save();
    if (sel) {
      ctx.beginPath();
      ctx.rect(sel.x, sel.y, sel.w, sel.h);
      ctx.clip();
    }
    for (const op of all) drawShape(ctx, op);
    for (const op of ops) if (op.kind === "brush") drawCells(ctx, op.cells);
    if (pending?.kind === "brush") drawCells(ctx, brushCells);
    for (const op of all) {
      if (op.kind !== "censor") continue;
      previewCensor(ctx, op.rect, op.style);
      if (op === pending) {
        ctx.setLineDash([6, 4]);
        ctx.strokeStyle = "#fff";
        ctx.lineWidth = 1;
        ctx.strokeRect(op.rect.x + 0.5, op.rect.y + 0.5, op.rect.w, op.rect.h);
        ctx.setLineDash([]);
      }
    }
    ctx.restore();
  }

  function undo() {
    commitText();
    if (past.length === 0) return;
    future = [ops, ...future];
    ops = past[past.length - 1];
    past = past.slice(0, -1);
    draw();
  }

  function redo() {
    commitText();
    if (future.length === 0) return;
    past = [...past, ops];
    ops = future[0];
    future = future.slice(1);
    draw();
  }

  /// Ekrandaki (CSS) noktayı görüntü pikseline çevirir; pencere monitörü 1:1 kaplar.
  function toImage(e: MouseEvent) {
    const r = canvas!.getBoundingClientRect();
    return {
      x: Math.round(((e.clientX - r.left) * size!.width) / r.width),
      y: Math.round(((e.clientY - r.top) * size!.height) / r.height),
    };
  }

  function draw() {
    if (!canvas || !base || !size) return;
    const ctx = canvas.getContext("2d")!;
    ctx.drawImage(base, 0, 0);
    ctx.fillStyle = "rgb(0 0 0 / 40%)";
    ctx.fillRect(0, 0, size.width, size.height);
    if (sel && sel.w > 0 && sel.h > 0) {
      ctx.drawImage(base, sel.x, sel.y, sel.w, sel.h, sel.x, sel.y, sel.w, sel.h);
      drawOps(ctx);
      ctx.strokeStyle = getComputedStyle(document.documentElement).getPropertyValue("--accent") || "#4c9aff";
      ctx.lineWidth = Math.max(1, Math.round(size.width / 1200));
      ctx.strokeRect(sel.x + 0.5, sel.y + 0.5, sel.w - 1, sel.h - 1);
      if (!drag || pending) drawCursor(ctx);
    }
  }

  let loading = false;

  /// Yakalanan görüntüyü alır. Olay kaçsa da pencere odaklanınca sayfa kendisi ister;
  /// alınamazsa araç kapanır (siyah ekranda takılı kalınmasın).
  async function pull() {
    if (size || loading) return;
    loading = true;
    try {
      const info = await invoke<{ width: number; height: number } | null>("snip_size");
      if (info) await load(info.width, info.height);
    } catch (e) {
      console.error("screenshot load failed", e);
      await invoke("cancel_snip").catch(() => {});
    } finally {
      loading = false;
    }
  }

  async function load(w: number, h: number) {
    const bytes = new Uint8ClampedArray(await invoke<ArrayBuffer>("snip_image"));
    base = document.createElement("canvas");
    base.width = w;
    base.height = h;
    base.getContext("2d")!.putImageData(new ImageData(bytes, w, h), 0, 0);
    size = { width: w, height: h };
    sel = null;
    saving = false;
    resetOps();
    tool = "select";
    // Tuval `{#if size}` içinde; çizmeden önce sayfaya eklenmesi beklenir.
    await tick();
    draw();
  }

  /// Bellekteki görüntüyü bırakır; Rust tarafı orijinali zaten siler.
  function forget() {
    base = null;
    size = null;
    sel = null;
    drag = null;
    resetOps();
    pending = null;
    typing = null;
    mosaic = null;
    brushCells = new Set();
  }

  async function cancel() {
    forget();
    await invoke("cancel_snip");
  }

  /// Seçim (yoksa bütün ekran) kaydedilir. Yalnızca kullanıcının işaretleyip
  /// sansürlediği kutular ve elle çizilen sansürler uygulanır.
  async function finish() {
    commitText();
    if (!size || !base || saving) return;
    saving = true;
    const r = sel && sel.w > 1 && sel.h > 1 ? sel : { x: 0, y: 0, w: size.width, h: size.height };
    // Seçim + kalem, ok, dikdörtgen ve yazılar; sansür kutuları ayrıca gider ve Rust'ta işlenir.
    const out = document.createElement("canvas");
    out.width = r.w;
    out.height = r.h;
    const octx = out.getContext("2d")!;
    octx.drawImage(base, r.x, r.y, r.w, r.h, 0, 0, r.w, r.h);
    for (const op of ops) drawShape(octx, op, r.x, r.y);
    const boxes: { rect: Rect; style: Style }[] = [
      ...ops.flatMap((op) => (op.kind === "censor" ? [{ rect: op.rect, style: op.style }] : [])),
    ];
    const censor = [
      ...boxes.map((b) => ({ x: b.rect.x - r.x, y: b.rect.y - r.y, w: b.rect.w, h: b.rect.h, style: b.style })),
      // Sansür kalemi kareleri; seçim yoksa (tam ekran) kalem de yoktur.
      ...(r === sel ? cellBoxes(ops.flatMap((op) => (op.kind === "brush" ? op.cells : [])), r) : []),
    ];
    const pixels = octx.getImageData(0, 0, r.w, r.h).data;
    forget();
    await invoke("finish_snip", new Uint8Array(pixels.buffer), {
      headers: {
        "x-width": String(r.w),
        "x-height": String(r.h),
        // Seçimin yeri: Rust, ortasındaki pencerenin uygulamasıyla etiketler.
        "x-left": String(r.x),
        "x-top": String(r.y),
        "x-censor": JSON.stringify(censor),
      },
    }).catch((e) => console.error("screenshot save failed", e));
  }

  function down(e: MouseEvent) {
    if (!size || e.button !== 0 || saving) return;
    const p = toImage(e);
    if (sel && tool === "censor") {
      pending = { kind: "censor", rect: { ...p, w: 0, h: 0 }, style };
      drag = p;
      return;
    }
    if (sel && tool === "brush") {
      brushCells = new Set();
      paintBrush(p, p);
      pending = { kind: "brush", cells: [] };
      drag = p;
      draw();
      return;
    }
    if (sel && tool === "pen") {
      pending = { kind: "pen", color: penColor, width: Math.round(penWidth * ratio()), points: [p] };
      drag = p;
      return;
    }
    if (sel && (tool === "arrow" || tool === "rect")) {
      pending = { kind: tool, color: penColor, width: Math.round(penWidth * ratio()), from: p, to: p };
      drag = p;
      return;
    }
    if (sel && tool === "text") {
      // Açık yazı varsa önce o eklenir; tıklanan yerde yenisi açılır.
      e.preventDefault();
      commitText();
      if (!inside(sel, p)) return;
      typing = { at: p, left: e.clientX, top: e.clientY, value: "" };
      tick().then(() => document.querySelector<HTMLTextAreaElement>(".text-entry")?.focus());
      return;
    }
    if (sel && tool === "eraser") {
      erasing = ops;
      drag = p;
      eraseAt(p);
      return;
    }
    drag = p;
    sel = { ...drag, w: 0, h: 0 };
    resetOps();
  }

  function move(e: MouseEvent) {
    if (!size || !canvas) return;
    const p = toImage(e);
    hover = p;
    if (!drag) {
      if (tool === "brush" || tool === "pen") draw();
      return;
    }
    if (typing) return;
    if (erasing) {
      eraseAt(p);
      return;
    }
    if (pending?.kind === "censor") {
      pending = { ...pending, rect: normal(drag, p) };
      draw();
      return;
    }
    if (pending?.kind === "pen") {
      pending.points.push(p);
      draw();
      return;
    }
    if (pending?.kind === "arrow" || pending?.kind === "rect") {
      pending = { ...pending, to: p };
      draw();
      return;
    }
    if (pending?.kind === "brush") {
      paintBrush(drag, p);
      drag = p;
      draw();
      return;
    }
    const x = Math.max(0, Math.min(p.x, drag.x));
    const y = Math.max(0, Math.min(p.y, drag.y));
    sel = {
      x,
      y,
      w: Math.min(size.width, Math.max(p.x, drag.x)) - x,
      h: Math.min(size.height, Math.max(p.y, drag.y)) - y,
    };
    draw();
  }

  function up() {
    if (erasing) {
      // Sürükleme boyunca silinenler tek adımda geri alınır.
      if (erasing !== ops) {
        past = [...past, erasing];
        future = [];
      }
      erasing = null;
      drag = null;
      return;
    }
    if (pending) {
      if (pending.kind === "brush") pending = { kind: "brush", cells: [...brushCells] };
      const keep =
        pending.kind === "censor"
          ? pending.rect.w > 2 && pending.rect.h > 2
          : pending.kind === "arrow" || pending.kind === "rect"
            ? Math.hypot(pending.to.x - pending.from.x, pending.to.y - pending.from.y) > 4
            : true;
      if (keep) setOps([...ops, pending]);
      brushCells = new Set();
      pending = null;
      drag = null;
      draw();
      return;
    }
    drag = null;
    if (sel && (sel.w < 4 || sel.h < 4)) sel = null;
    draw();
  }

  function key(e: KeyboardEvent) {
    // Yazı girilirken tuşlar kutuya gider: Esc yazıyı bırakır, Enter ekler (Shift+Enter yeni satır).
    if (typing) {
      if (e.key === "Escape") {
        e.preventDefault();
        typing = null;
        draw();
      } else if (e.key === "Enter" && !e.shiftKey) {
        e.preventDefault();
        commitText();
      }
      return;
    }
    // Esc görüntü yüklenmemiş olsa da aracı kapatır.
    if (e.key === "Escape") {
      e.preventDefault();
      cancel();
      return;
    }
    if (!size) return;
    const k = e.key.toLowerCase();
    // Z geri alır, C yineler (Ctrl+Z, Ctrl+Y ve Ctrl+Shift+Z de çalışır).
    if (!e.altKey && ((!e.ctrlKey && k === "c") || (e.ctrlKey && (k === "y" || (e.shiftKey && k === "z"))))) {
      e.preventDefault();
      if (!drag) redo();
    } else if (!e.altKey && k === "z") {
      e.preventDefault();
      if (!drag) undo();
    } else if (!e.ctrlKey && !e.altKey && k in KEY_TOOLS) {
      e.preventDefault();
      const next = KEY_TOOLS[k];
      tool = tool === next ? "select" : next;
      draw();
    } else if (!e.ctrlKey && !e.altKey && e.key.toLowerCase() === "s") {
      // S: Select aracı (Ctrl+S ise kaydeder).
      e.preventDefault();
      tool = "select";
      draw();
    } else if (e.key === "Enter" || (e.ctrlKey && !e.altKey && e.key.toLowerCase() === "s")) {
      e.preventDefault();
      finish();
    }
  }

  onMount(() => {
    const stops = [
      listen("snip-ready", () => pull()),
      getCurrentWindow().onFocusChanged(({ payload: focused }) => {
        if (focused) pull();
        else cancel();
      }),
    ];
    return () => stops.forEach((s) => s.then((f) => f()));
  });
</script>

<svelte:window onkeydown={key} onmouseup={up} onmousemove={move} />

<main class:censor={tool === "censor" || tool === "brush"} class:pen={tool === "pen"} class:text={tool === "text"} class:eraser={tool === "eraser"}>
  {#if size}
    <canvas bind:this={canvas} width={size.width} height={size.height} onmousedown={down} onwheel={wheel}
      onmouseleave={() => {
        hover = null;
        draw();
      }}></canvas>
    {#if typing}
      <!-- svelte-ignore a11y_autofocus -->
      <textarea
        class="text-entry"
        rows="1"
        bind:value={typing.value}
        style:left="{typing.left}px"
        style:top="{typing.top}px"
        style:color={penColor}
        style:font-size="{textCss()}px"
        aria-label={t("Text")}
        onmousedown={(e) => e.stopPropagation()}
      ></textarea>
    {/if}
    <!-- Üstte: bütün araçlar sırayla (seçili olan beyaz), sağda Geri al / İptal / Bitti;
         altında seçili aracın seçenekleri (renk, boy, biçim). -->
    <div class="top">
      <div class="tools" role="toolbar">
        <button
          class:on={tool === "select"}
          aria-pressed={tool === "select"}
          style:outline={tool === "select" ? MARK : null}
          style:outline-offset="2px"
          title={t("Select: drag to pick a new area")}
          onclick={() => {
            tool = "select";
            draw();
          }}><kbd>S</kbd>{t("Select")}</button
        >
        <button
          class:on={tool === "censor"}
          aria-pressed={tool === "censor"}
          style:outline={tool === "censor" ? MARK : null}
          style:outline-offset="2px"
          title={t("Censor: drag to draw a box")}
          onclick={() => {
            tool = "censor";
            draw();
          }}><kbd>1</kbd>{t("Censor")}</button
        >
        <button
          class:on={tool === "brush"}
          aria-pressed={tool === "brush"}
          style:outline={tool === "brush" ? MARK : null}
          style:outline-offset="2px"
          title={t("Censor brush: drag to pixelate")}
          onclick={() => {
            tool = "brush";
            draw();
          }}><kbd>2</kbd>{t("Censor brush")}</button
        >
        <button
          class:on={tool === "pen"}
          aria-pressed={tool === "pen"}
          style:outline={tool === "pen" ? MARK : null}
          style:outline-offset="2px"
          title={t("Pen: drag to draw")}
          onclick={() => {
            tool = "pen";
            draw();
          }}><kbd>3</kbd><span class="dot" style:background={penColor}></span>{t("Pen")}</button
        >
        {#each [["arrow", "4", t("Arrow"), t("Arrow: drag from the tail to the tip")], ["rect", "5", t("Rectangle"), t("Rectangle: drag to draw a frame")], ["text", "6", t("Text"), t("Text: click where the text goes, Enter adds it")]] as [value, k, label, hint] (value)}
          <button
            class:on={tool === value}
            aria-pressed={tool === value}
            style:outline={tool === value ? MARK : null}
            style:outline-offset="2px"
            title={hint}
            onclick={() => {
              commitText();
              tool = value as Tool;
              draw();
            }}><kbd>{k}</kbd>{label}</button
          >
        {/each}
        <button
          class:on={tool === "eraser"}
          aria-pressed={tool === "eraser"}
          style:outline={tool === "eraser" ? MARK : null}
          style:outline-offset="2px"
          title={t("Eraser: click or drag over a drawing to remove it")}
          onclick={() => {
            commitText();
            tool = "eraser";
            draw();
          }}><kbd>X</kbd>{t("Eraser")}</button
        >
        <span class="sep"></span>
        <button onclick={undo} disabled={past.length === 0} title="Z, Ctrl+Z"><kbd>Z</kbd>{t("Undo")}</button>
        <button onclick={redo} disabled={future.length === 0} title="C, Ctrl+Y"><kbd>C</kbd>{t("Redo")}</button>
        <button onclick={cancel} title="Esc">{t("Cancel")}</button>
        <button class="primary" onclick={finish} title="Enter, Ctrl+S">{t("Done")}</button>
      </div>
      {#if !sel}
        <p class="hint">{t("Drag to select an area. Ctrl+S saves the whole screen, Esc cancels.")}</p>
      {:else if tool === "censor"}
        <div class="options">
          <!-- Açılır liste değil: WebView2'de liste ayrı pencere açar, araç odağı kaybedip kapanabilir. -->
          {#each [["pixelate", t("Pixelate")], ["black", t("Black bar")], ["blur", t("Blur")]] as [value, label] (value)}
            <button style:outline={style === value ? MARK : null} style:outline-offset="2px" class:on={style === value} onclick={() => (style = value as Style)}>{label}</button>
          {/each}
        </div>
      {:else if DRAWING.includes(tool)}
        <div class="options">
          {#each PEN_COLORS as c (c)}
            <button style:outline={penColor === c ? MARK : null} style:outline-offset="2px" class="swatch" class:on={penColor === c} style:background={c} aria-label={c} onclick={() => (penColor = c)}
            ></button>
          {/each}
          <span class="sep"></span>
          {#each PEN_WIDTHS as w (w)}
            <button style:outline={penWidth === w ? MARK : null} style:outline-offset="2px" class="width" class:on={penWidth === w} onclick={() => (penWidth = w)} aria-label="{w}px"
              ><span style:height="{w}px"></span></button
            >
          {/each}
          <span class="value" title={t("Scroll to change the size")}>{penWidth}px</span>
        </div>
      {:else if tool === "brush"}
        <div class="options">
          {#each BRUSH_SIZES as z (z)}
            <button style:outline={brushSize === z ? MARK : null} style:outline-offset="2px" class="width" class:on={brushSize === z} onclick={() => (brushSize = z)} aria-label={String(z + 1)}
              ><span class="square" style:width="{6 + z * 4}px" style:height="{6 + z * 4}px"></span></button
            >
          {/each}
          <span class="value" title={t("Scroll to change the size")}>{brushSize + 1}</span>
        </div>
      {/if}
    </div>
  {/if}
</main>

<style>
  :global(html, body) {
    margin: 0;
    overflow: hidden;
    background: #000;
  }
  main {
    position: fixed;
    inset: 0;
    cursor: crosshair;
    user-select: none;
  }
  canvas {
    display: block;
    width: 100vw;
    height: 100vh;
  }
  .top {
    position: fixed;
    top: 14px;
    left: 50%;
    transform: translateX(-50%);
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: 6px;
    cursor: default;
    white-space: nowrap;
    font: 13px "Segoe UI", sans-serif;
  }
  .tools,
  .options,
  .hint {
    display: flex;
    align-items: center;
    gap: 4px;
    margin: 0;
    padding: 5px;
    border-radius: 10px;
    background: var(--card, #222);
    border: 1px solid var(--line, #444);
    color: var(--fg, #fff);
  }
  .hint {
    padding: 8px 14px;
  }
  .top button {
    display: flex;
    align-items: center;
    gap: 6px;
    font: 600 13px "Segoe UI", sans-serif;
    padding: 6px 12px;
    border-radius: 7px;
    border: 1px solid transparent;
    background: transparent;
    color: var(--fg, #fff);
    cursor: pointer;
  }
  .top button:hover:not(:disabled) {
    border-color: var(--line, #666);
  }
  /* Seçili araç ve seçenek: her görünümde belli olsun diye beyaz zemin, altta renkli çizgi. */
  .top button.on {
    background: #fff;
    color: #111;
    box-shadow: inset 0 -3px 0 var(--accent, #4c9aff);
  }
  .top button:disabled {
    opacity: 0.4;
    cursor: default;
  }
  .top .primary {
    background: var(--accent, #4c9aff);
    color: #fff;
  }
  .sep {
    width: 1px;
    align-self: stretch;
    margin: 2px 4px;
    background: var(--line, #555);
  }
  kbd {
    font: 11px "Segoe UI", sans-serif;
    padding: 0 4px;
    border: 1px solid currentColor;
    border-radius: 3px;
    opacity: 0.8;
  }
  .dot {
    width: 10px;
    height: 10px;
    border-radius: 50%;
    border: 1px solid #fff;
  }
  .top .swatch {
    width: 26px;
    height: 26px;
    padding: 0;
    border-radius: 50%;
    border: 2px solid rgb(255 255 255 / 30%);
  }
  .top .swatch.on {
    border-color: #fff;
    box-shadow: 0 0 0 2px var(--accent, #4c9aff);
  }
  .top .width {
    width: 32px;
    height: 30px;
    padding: 0;
    justify-content: center;
  }
  .top .width span {
    display: block;
    width: 16px;
    border-radius: 4px;
    background: currentColor;
  }
  .top .width span.square {
    border-radius: 1px;
  }
  .value {
    min-width: 34px;
    padding: 0 6px;
    text-align: center;
    opacity: 0.8;
  }
  main.censor {
    cursor: cell;
  }
  main.text {
    cursor: text;
  }
  main.eraser canvas {
    cursor: not-allowed;
  }
  .text-entry {
    position: fixed;
    min-width: 120px;
    field-sizing: content;
    margin: 0;
    padding: 0 2px;
    border: 1px dashed #fff;
    outline: none;
    background: rgb(0 0 0 / 35%);
    font-family: "Segoe UI", sans-serif;
    font-weight: 600;
    line-height: 1.2;
    resize: none;
    overflow: hidden;
  }
</style>
