<script lang="ts">
  import type { Snippet } from "svelte";
  import { t } from "./i18n.svelte";
  import { moveSelected, rotateSelected, selectRange } from "./grid";

  type Item = { id: number; selected: boolean; rotate: number; source: number };

  let {
    items = $bindable(),
    rotatable = true,
    tile,
  }: {
    items: Item[];
    /** Whether R turns the selected tiles. */
    rotatable?: boolean;
    /** Draws the inside of one tile. */
    tile: Snippet<[item: any, index: number]>;
  } = $props();

  const EDGES = ["#2247d6", "#c2410c", "#15803d", "#a21caf", "#b45309", "#0e7490"];

  let grid: HTMLUListElement;
  let anchor = 0; // where a shift-click range starts
  let press: { index: number; x: number; y: number; dragging: boolean } | null = null;
  let dropAt = $state<number | null>(null);

  function click(index: number, e: { shiftKey: boolean; metaKey: boolean; ctrlKey: boolean }) {
    if (e.shiftKey) {
      items = selectRange(items, anchor, index);
      return;
    }
    anchor = index;
    if (e.metaKey || e.ctrlKey) items[index].selected = !items[index].selected;
    else items = items.map((p, i) => ({ ...p, selected: i === index }));
  }

  /** Position the pointer would insert at: before the tile under it, or after if on its right half. */
  function insertionAt(x: number, y: number): number | null {
    const el = document.elementFromPoint(x, y)?.closest<HTMLElement>("[data-index]");
    if (!el || !grid.contains(el)) return null;
    const box = el.getBoundingClientRect();
    return Number(el.dataset.index) + (x > box.left + box.width / 2 ? 1 : 0);
  }

  // Pointer events, not HTML5 drag and drop: with Tauri's native file drop on,
  // HTML5 drag and drop does not work inside the webview on Windows.
  function down(index: number, e: PointerEvent) {
    if (e.button !== 0) return;
    press = { index, x: e.clientX, y: e.clientY, dragging: false };
    (e.currentTarget as HTMLElement).setPointerCapture(e.pointerId);
  }
  function move(e: PointerEvent) {
    if (!press) return;
    if (!press.dragging && Math.hypot(e.clientX - press.x, e.clientY - press.y) > 6) {
      press.dragging = true;
      // Dragging a page that is not selected drags just that page.
      if (!items[press.index].selected) click(press.index, { shiftKey: false, metaKey: false, ctrlKey: false });
    }
    if (press.dragging) dropAt = insertionAt(e.clientX, e.clientY);
  }
  function up(e: PointerEvent) {
    if (!press) return;
    if (!press.dragging) click(press.index, e);
    else if (dropAt !== null) items = moveSelected(items, dropAt);
    press = null;
    dropAt = null;
  }

  function columns(): number {
    const tiles = [...grid.children] as HTMLElement[];
    return tiles.filter((t) => t.offsetTop === tiles[0]?.offsetTop).length || 1;
  }
  function focusTile(index: number) {
    (grid.children[Math.max(0, Math.min(items.length - 1, index))] as HTMLElement | undefined)?.focus();
  }

  function key(index: number, e: KeyboardEvent) {
    const step = { ArrowLeft: -1, ArrowRight: 1, ArrowUp: -columns(), ArrowDown: columns() }[e.key];
    if (step !== undefined) {
      e.preventDefault();
      if (e.altKey && Math.abs(step) === 1) {
        // Move the selection one place; skip past the neighbour on that side.
        const first = items.findIndex((p) => p.selected);
        const last = items.findLastIndex((p) => p.selected);
        if (first >= 0) items = moveSelected(items, step < 0 ? Math.max(0, first - 1) : Math.min(items.length, last + 2));
      } else focusTile(index + step);
    } else if (e.key === " " || e.key === "Enter") {
      e.preventDefault();
      click(index, e);
    } else if (rotatable && (e.key === "r" || e.key === "R")) {
      items = rotateSelected(items, e.shiftKey ? -90 : 90);
    } else if (e.key === "Delete" || e.key === "Backspace") {
      e.preventDefault();
      items = items.filter((p) => !p.selected);
      focusTile(index);
    } else if (e.key === "a" && (e.metaKey || e.ctrlKey)) {
      e.preventDefault();
      items = items.map((p) => ({ ...p, selected: true }));
    }
  }
</script>

<ul class="grid" bind:this={grid} role="listbox" aria-multiselectable="true" aria-label={t("Pages")}>
  {#each items as item, index (item.id)}
    <li
      role="option"
      aria-selected={item.selected}
      tabindex="0"
      data-index={index}
      class:selected={item.selected}
      class:before={dropAt === index}
      class:after={dropAt === index + 1 && index === items.length - 1}
      style:--edge={EDGES[item.source % EDGES.length]}
      onpointerdown={(e) => down(index, e)}
      onpointermove={move}
      onpointerup={up}
      onpointercancel={() => ((press = null), (dropAt = null))}
      onkeydown={(e) => key(index, e)}
    >
      {@render tile(item, index)}
      <span class="number">{index + 1}</span>
    </li>
  {/each}
</ul>

<style>
  .grid {
    list-style: none;
    margin: 0;
    padding: 0;
    display: flex;
    flex-wrap: wrap;
    gap: 14px 10px;
  }
  li {
    position: relative;
    display: grid;
    justify-items: center;
    gap: 4px;
    padding: 8px 8px 4px;
    border-radius: 6px;
    border-bottom: 3px solid var(--edge);
    touch-action: none;
  }
  li.selected { background: var(--marker); color: #17212a; }
  .number { font-size: 13px; font-variant-numeric: tabular-nums; }
  /* Where the dragged pages will land. */
  li.before::before, li.after::after {
    content: "";
    position: absolute;
    top: 4px;
    bottom: 4px;
    width: 3px;
    border-radius: 2px;
    background: var(--blue);
  }
  li.before::before { left: -7px; }
  li.after::after { right: -7px; }
</style>
