<script lang="ts">
  import { t } from "./i18n.svelte";

  let { onready }: { /** Called with the drawn signature as a PNG data URL, trimmed to the ink. */ onready: (png: string) => void } = $props();

  let canvas: HTMLCanvasElement;
  let drawing = false;
  let empty = $state(true);

  function point(e: PointerEvent): [number, number] {
    const box = canvas.getBoundingClientRect();
    return [((e.clientX - box.left) * canvas.width) / box.width, ((e.clientY - box.top) * canvas.height) / box.height];
  }

  function down(e: PointerEvent) {
    drawing = true;
    canvas.setPointerCapture(e.pointerId);
    const pen = canvas.getContext("2d")!;
    pen.lineWidth = 5;
    pen.lineCap = pen.lineJoin = "round";
    pen.strokeStyle = "#141c2b";
    pen.beginPath();
    pen.moveTo(...point(e));
  }
  function move(e: PointerEvent) {
    if (!drawing) return;
    const pen = canvas.getContext("2d")!;
    pen.lineTo(...point(e));
    pen.stroke();
    empty = false;
  }

  function erase() {
    canvas.getContext("2d")!.clearRect(0, 0, canvas.width, canvas.height);
    empty = true;
  }

  /** The drawing cut down to the area that has ink in it. */
  function use() {
    const { data, width, height } = canvas.getContext("2d")!.getImageData(0, 0, canvas.width, canvas.height);
    let [left, top, right, bottom] = [width, height, -1, -1];
    for (let y = 0; y < height; y++) {
      for (let x = 0; x < width; x++) {
        if (data[(y * width + x) * 4 + 3] === 0) continue;
        left = Math.min(left, x);
        right = Math.max(right, x);
        top = Math.min(top, y);
        bottom = Math.max(bottom, y);
      }
    }
    if (right < 0) return;
    const trimmed = document.createElement("canvas");
    trimmed.width = right - left + 1;
    trimmed.height = bottom - top + 1;
    trimmed.getContext("2d")!.drawImage(canvas, left, top, trimmed.width, trimmed.height, 0, 0, trimmed.width, trimmed.height);
    onready(trimmed.toDataURL("image/png"));
  }
</script>

<canvas
  bind:this={canvas}
  width="900"
  height="330"
  aria-label={t("Draw your signature here")}
  onpointerdown={down}
  onpointermove={move}
  onpointerup={() => (drawing = false)}
  onpointercancel={() => (drawing = false)}
></canvas>
{#if empty}<p class="soft hint">{t("Draw your signature here")}</p>{/if}
<div class="row">
  <button onclick={erase} disabled={empty}>{t("Erase")}</button>
  <span class="grow"></span>
  <button class="primary" onclick={use} disabled={empty}>{t("Use this signature")}</button>
</div>

<style>
  canvas {
    width: 100%;
    aspect-ratio: 900 / 330;
    background: #fff;
    border: 1px dashed var(--line);
    border-radius: 6px;
    touch-action: none;
    cursor: crosshair;
  }
  .hint { margin-top: -6px; font-size: 13px; }
</style>
