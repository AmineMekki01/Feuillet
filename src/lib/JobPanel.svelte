<script lang="ts">
  import type { Snippet } from "svelte";
  import { open } from "@tauri-apps/plugin-dialog";
  import { revealItemInDir } from "@tauri-apps/plugin-opener";
  import { errorText, fileName, folderOf, formatBytes, promptPassword, type AppError, type JobEvent, type Source } from "./api";
  import DropZone from "./DropZone.svelte";
  import { m, t } from "./i18n.svelte";

  // Reasons the Rust side gives for skipping a file; listed so they get translated.
  m("Already as small as it gets");
  m("Already under that size");
  m("Still above the size you asked for. Only photos and scans are reduced, and these are as small as they go; the rest is text, drawings and fonts.");

  let {
    accept,
    label,
    actionLabel,
    canRun = true,
    showSizes = false,
    run,
    children,
  }: {
    accept: string[];
    /** What to drop, already translated, e.g. "PDF files". */
    label: string;
    actionLabel: string;
    /** False while the tool's own options are incomplete. */
    canRun?: boolean;
    showSizes?: boolean;
    run: (sources: Source[], outDir: string, onEvent: (e: JobEvent) => void) => Promise<void>;
    /** The tool's options. */
    children?: Snippet;
  } = $props();

  type Row = {
    source: Source;
    status: "waiting" | "working" | "done" | "skipped" | "failed";
    output?: string;
    bytesIn?: number;
    bytesOut?: number;
    note?: string;
    error?: AppError;
  };

  let rows = $state<Row[]>([]);
  let outDir = $state("");
  let busy = $state(false);
  let problem = $state("");

  const pending = $derived(rows.filter((r) => r.status !== "done" && r.status !== "skipped"));
  const finished = $derived(rows.filter((r) => r.status === "done"));
  const saved = $derived(finished.reduce((sum, r) => sum + (r.bytesIn ?? 0) - (r.bytesOut ?? 0), 0));
  const locked = (r: Row) => r.error?.kind === "NeedsPassword" || r.error?.kind === "WrongPassword";

  function add(paths: string[]) {
    const have = new Set(rows.map((r) => r.source.path));
    rows.push(...paths.filter((p) => !have.has(p)).map((path): Row => ({ source: { path }, status: "waiting" })));
    outDir ||= folderOf(paths[0]);
  }

  async function chooseFolder() {
    const picked = await open({ directory: true, defaultPath: outDir });
    if (picked) outDir = picked;
  }

  async function start(todo: Row[]) {
    busy = true;
    problem = "";
    for (const row of todo) Object.assign(row, { status: "waiting", error: undefined, note: undefined });
    try {
      await run(
        todo.map((r) => $state.snapshot(r.source)),
        outDir,
        (e) => {
          const row = todo[e.index];
          if (e.type === "Started") Object.assign(row, { status: "working", note: undefined });
          else if (e.type === "Progress") row.note = e.note;
          else if (e.type === "Finished") Object.assign(row, { status: "done", output: e.output, bytesIn: e.bytes_in, bytesOut: e.bytes_out, note: e.note ?? undefined });
          else if (e.type === "Skipped") Object.assign(row, { status: "skipped", note: e.reason });
          else Object.assign(row, { status: "failed", error: e.error });
        },
      );
    } catch (e) {
      problem = errorText(e);
    } finally {
      busy = false;
    }
  }

  async function unlockRow(row: Row) {
    if (await promptPassword(row.source, row.error?.kind === "WrongPassword")) await start([row]);
  }

  function percent(row: Row): string {
    if (!row.bytesIn) return "";
    const change = Math.round((1 - (row.bytesOut ?? 0) / row.bytesIn) * 100);
    return change > 0 ? ` (-${change}%)` : change < 0 ? ` (+${-change}%)` : "";
  }
</script>

<section class="tool">
  <div class="work">
    {#if rows.length === 0}
      <DropZone {accept} {label} onfiles={add} />
    {:else}
      <ul>
        {#each rows as row (row.source.path)}
          <li class={row.status}>
            <span class="state" aria-hidden="true">
              {{ waiting: "·", working: "…", done: "✓", skipped: "–", failed: "!" }[row.status]}
            </span>
            <span class="name">
              <strong>{fileName(row.source.path)}</strong>
              {#if row.status === "failed"}
                <span class="error">{errorText(row.error)}</span>
              {:else if row.status === "skipped"}
                <span class="soft">{t(row.note ?? "")}</span>
              {:else if row.status === "done"}
                <span class="soft">
                  {#if showSizes}
                    {t("{before} to {after}{change}, saved as {name}", { before: formatBytes(row.bytesIn ?? 0), after: formatBytes(row.bytesOut ?? 0), change: percent(row), name: fileName(row.output ?? "") })}
                  {:else}
                    {t("Saved as {name}", { name: fileName(row.output ?? "") })}
                  {/if}
                </span>
                {#if row.note}<span class="error wrap">{t(row.note)}</span>{/if}
              {:else if row.status === "working"}
                <span class="soft">{row.note ?? t("Working…")}</span>
              {/if}
            </span>
            {#if row.status === "failed" && locked(row)}
              <button onclick={() => unlockRow(row)} disabled={busy || !canRun}>{t("Enter password")}</button>
            {/if}
            {#if row.status === "done" && row.output}
              <button onclick={() => revealItemInDir(row.output!)}>{t("Show in folder")}</button>
            {/if}
            {#if !busy && row.status !== "done"}
              <button class="quiet" aria-label={t("Remove {name}", { name: fileName(row.source.path) })} onclick={() => (rows = rows.filter((r) => r !== row))}>✕</button>
            {/if}
          </li>
        {/each}
      </ul>
      <DropZone {accept} {label} compact onfiles={add} />
    {/if}
    {#if problem}<p class="error" role="alert">{problem}</p>{/if}
  </div>

  <div class="actions">
    {@render children?.()}
    <div class="row">
      {#if rows.length}
        <span class="soft">{t("Save in")}</span> <span class="path">{outDir}</span>
        <button onclick={chooseFolder} disabled={busy}>{t("Choose folder")}</button>
      {/if}
      <span class="grow"></span>
      {#if rows.length}
        <span class="soft" role="status">
          {t("Done {done} of {total}", { done: rows.length - pending.length, total: rows.length })}{#if showSizes && saved > 0}{t(", {size} saved", { size: formatBytes(saved) })}{/if}
        </span>
        <button class="quiet" onclick={() => (rows = [])} disabled={busy}>{t("Clear")}</button>
      {/if}
      <button class="primary" onclick={() => start(pending)} disabled={busy || !canRun || pending.length === 0}>
        {busy ? t("Working…") : actionLabel}
      </button>
    </div>
  </div>
</section>

<style>
  ul { list-style: none; margin: 0 0 10px; padding: 0; background: var(--sheet); border: 1px solid var(--line); border-radius: 8px; }
  li { display: flex; align-items: center; gap: 10px; min-height: 52px; padding: 6px 8px 6px 14px; border-bottom: 1px solid var(--line); }
  li:last-child { border-bottom: 0; }
  .state { width: 1.2em; text-align: center; font-weight: 700; }
  li.done .state { color: var(--ok); }
  li.failed .state { color: var(--danger); }
  .name { flex: 1; min-width: 0; display: grid; }
  .name > * { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .name > .wrap { white-space: normal; }
  .actions { display: grid; gap: 10px; }
  .path { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; max-width: 40ch; }
</style>
