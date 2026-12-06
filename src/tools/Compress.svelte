<script lang="ts">
  import { compressBatch, type CompressLevel } from "../lib/api";
  import { m, t } from "../lib/i18n.svelte";
  import JobPanel from "../lib/JobPanel.svelte";

  let level = $state<CompressLevel>("Balanced");

  const levels: { value: CompressLevel; name: string; note: string }[] = [
    { value: "Light", name: m("Light"), note: m("barely visible") },
    { value: "Balanced", name: m("Balanced"), note: m("good for email") },
    { value: "Strong", name: m("Strong"), note: m("smallest, images visibly softer") },
  ];
</script>

<JobPanel
  accept={["pdf"]}
  label={t("PDF files")}
  actionLabel={t("Compress")}
  showSizes
  run={(sources, outDir, onEvent) => compressBatch(sources, level, outDir, onEvent)}
>
  <fieldset class="row">
    {#each levels as l}
      <label class="choice">
        <input type="radio" bind:group={level} value={l.value} />
        {t(l.name)} <span class="soft">{t(l.note)}</span>
      </label>
    {/each}
  </fieldset>
  <p class="soft">{t("Shrinks the photos and scans inside each PDF. Text stays sharp. Originals are kept.")}</p>
</JobPanel>
