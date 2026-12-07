<script lang="ts">
  import { getCurrentWebview } from "@tauri-apps/api/webview";
  import { open } from "@tauri-apps/plugin-dialog";
  import { untrack } from "svelte";
  import { extension } from "./api";
  import { handoff } from "./handoff";
  import { t } from "./i18n.svelte";

  let {
    accept,
    multiple = true,
    label,
    compact = false,
    hint = "",
    onfiles,
  }: {
    /** Lowercase extensions without the dot. */
    accept: string[];
    multiple?: boolean;
    /** What to drop, already translated, e.g. "PDF files". */
    label: string;
    /** A slim strip instead of the big empty-state target. */
    compact?: boolean;
    /** A line under the invitation, already translated. */
    hint?: string;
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

  // Files dropped on the home screen before this tool was opened.
  $effect(() => {
    if (compact || !handoff.paths.length) return;
    const waiting = handoff.paths;
    handoff.paths = [];
    untrack(() => take(waiting));
  });

  async function choose() {
    const picked = await open({ multiple, filters: [{ name: label, extensions: accept }] });
    if (picked) take(Array.isArray(picked) ? picked : [picked]);
  }
</script>

<div class="zone" class:over class:compact>
  <div class="paper">
    <p class="invite">{compact ? t("Drop more files anywhere") : t("Drop {label} here", { label })}</p>
    {#if hint && !compact}<p>{hint}</p>{/if}
    <button class:primary={!compact} onclick={choose}>{multiple ? t("Choose files") : t("Choose a file")}</button>
    {#if notice}<p class="error" role="status">{notice}</p>{/if}
  </div>
</div>

<style>
  /* The empty state is a sheet of paper with a folded corner, waiting for a file. */
  .zone { max-width: 460px; margin: 7vh auto 0; filter: drop-shadow(0 8px 14px rgb(20 28 36 / 0.16)); }
  .paper {
    position: relative;
    display: grid;
    justify-items: center;
    gap: 12px;
    padding: 52px 40px 42px;
    background: var(--sheet);
    color: var(--ink-soft);
    text-align: center;
    clip-path: polygon(0 0, calc(100% - 40px) 0, 100% 40px, 100% 100%, 0 100%);
  }
  .paper::after {
    content: "";
    position: absolute;
    top: 0;
    right: 0;
    width: 40px;
    height: 40px;
    background: color-mix(in srgb, var(--desk) 55%, var(--sheet));
    border-left: 1px solid var(--line);
    border-bottom: 1px solid var(--line);
  }
  .invite { font: 38px/1.08 var(--serif); color: var(--ink); }
  .paper button { margin-top: 8px; }
  .zone.over .paper { background: color-mix(in srgb, var(--blue) 8%, var(--sheet)); }

  .zone.compact { max-width: none; margin: 0; filter: none; }
  .zone.compact .paper {
    display: flex;
    align-items: center;
    padding: 8px 8px 8px 14px;
    background: none;
    border: 1px dashed color-mix(in srgb, var(--ink-soft) 55%, transparent);
    border-radius: 8px;
    clip-path: none;
    text-align: left;
  }
  .zone.compact .paper::after { content: none; }
  .zone.compact .invite { font: inherit; color: inherit; flex: 1; }
  .zone.compact .paper button { margin: 0; }
  .zone.compact.over .paper { border-color: var(--blue); background: color-mix(in srgb, var(--blue) 10%, transparent); color: var(--ink); }
</style>
