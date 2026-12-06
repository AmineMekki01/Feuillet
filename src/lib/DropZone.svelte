<script lang="ts">
  import { getCurrentWebview } from "@tauri-apps/api/webview";
  import { open } from "@tauri-apps/plugin-dialog";
  import { extension } from "./api";
  import { t } from "./i18n.svelte";

  let {
    accept,
    multiple = true,
    label,
    compact = false,
    onfiles,
  }: {
    /** Lowercase extensions without the dot. */
    accept: string[];
    multiple?: boolean;
    /** What to drop, already translated, e.g. "PDF files". */
    label: string;
    /** A slim strip instead of the big empty-state target. */
    compact?: boolean;
    onfiles: (paths: string[]) => void;
  } = $props();

  let over = $state(false);
  let notice = $state("");

  function take(paths: string[]) {
    const good = paths.filter((p) => accept.includes(extension(p)));
    notice = good.length ? "" : t("None of those files can be used here.");
    if (good.length) onfiles(multiple ? good : good.slice(0, 1));
  }

  // File drops come from Tauri (real paths); the HTML drop event has none.
  $effect(() => {
    const unlisten = getCurrentWebview().onDragDropEvent(({ payload }) => {
      over = payload.type === "enter" || payload.type === "over";
      if (payload.type === "drop") take(payload.paths);
    });
    return () => void unlisten.then((stop) => stop());
  });

  async function choose() {
    const picked = await open({ multiple, filters: [{ name: label, extensions: accept }] });
    if (picked) take(Array.isArray(picked) ? picked : [picked]);
  }
</script>

<div class="zone" class:over class:compact>
  <p>{compact ? t("Drop more files anywhere") : t("Drop {label} here", { label })}</p>
  <button onclick={choose}>{multiple ? t("Choose files") : t("Choose a file")}</button>
  {#if notice}<p class="error" role="status">{notice}</p>{/if}
</div>

<style>
  .zone {
    display: grid;
    place-items: center;
    align-content: center;
    gap: 12px;
    min-height: 260px;
    border: 2px dashed var(--line);
    border-radius: 8px;
    color: var(--ink-soft);
    text-align: center;
  }
  .zone p:first-child { font-size: 17px; }
  .zone.compact {
    display: flex;
    min-height: 0;
    padding: 8px 12px;
    border-width: 1px;
  }
  .zone.compact p:first-child { font-size: inherit; flex: 1; text-align: left; }
  .zone.over { border-color: var(--blue); background: color-mix(in srgb, var(--blue) 10%, transparent); color: var(--ink); }
</style>
