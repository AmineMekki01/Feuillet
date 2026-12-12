<script lang="ts">
  import { compressBatch, type CompressLevel } from "../lib/api";
  import { m, t } from "../lib/i18n.svelte";
  import JobPanel from "../lib/JobPanel.svelte";

  let level = $state<CompressLevel | "Under">("Balanced");
  let under = $state(1);
  let unit = $state<"KB" | "MB">("MB");

  const levels: { value: CompressLevel; name: string; note: string }[] = [
    { value: "Light", name: m("Light"), note: m("barely visible") },
    { value: "Balanced", name: m("Balanced"), note: m("good for email") },
    { value: "Strong", name: m("Strong"), note: m("smallest, images visibly softer") },
  ];
  const maxBytes = $derived(Math.round(under * (unit === "MB" ? 1024 * 1024 : 1024)));
  const ok = $derived(level !== "Under" || (Number.isFinite(under) && maxBytes >= 1024));
</script>

<JobPanel
  accept={["pdf"]}
  label={t("PDF files")}
  actionLabel={t("Compress")}
  showSizes
  canRun={ok}
  run={(sources, outDir, onEvent) =>
    level === "Under"
      ? compressBatch(sources, "Balanced", maxBytes, outDir, onEvent)
      : compressBatch(sources, level, null, outDir, onEvent)}
>
  <fieldset class="row">
    {#each levels as l}
      <label class="choice">
        <input type="radio" bind:group={level} value={l.value} />
        {t(l.name)} <span class="soft">{t(l.note)}</span>
      </label>
    {/each}
    <label class="choice">
      <input type="radio" bind:group={level} value="Under" />
      {t("Under a size")}
    </label>
    {#if level === "Under"}
      <input type="number" min="0.1" step="0.1" bind:value={under} aria-label={t("Size")} />
      <select bind:value={unit} aria-label={t("Unit")}><option>KB</option><option>MB</option></select>
    {/if}
  </fieldset>
  {#if level === "Under"}
    {#if !ok}<p class="error" role="status">{t("Type a size of 1 KB or more.")}</p>{/if}
    <p class="soft">{t("Each file is compressed just enough to get under this size. Text stays sharp; only photos and scans get softer. Originals are kept.")}</p>
  {:else}
    <p class="soft">{t("Shrinks the photos and scans inside each PDF. Text stays sharp. Originals are kept.")}</p>
  {/if}
</JobPanel>

<style>
  input[type="number"] { width: 80px; }
</style>
