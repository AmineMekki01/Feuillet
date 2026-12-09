<script lang="ts">
  import { cleanBatch, type HiddenData } from "../lib/api";
  import { m, t } from "../lib/i18n.svelte";
  import JobPanel from "../lib/JobPanel.svelte";

  let what = $state<HiddenData>({ details: true, bookmarks: true, attachments: true, comments: true });

  const choices: { key: keyof HiddenData; name: string; note: string }[] = [
    { key: "details", name: m("Document details"), note: m("title, author, software, dates, and where photos were taken") },
    { key: "comments", name: m("Comments"), note: m("notes and highlights; stamps and drawings stay, without their author's name") },
    { key: "bookmarks", name: m("Bookmarks"), note: m("the outline shown beside the pages") },
    { key: "attachments", name: m("Attached files and scripts"), note: m("files and small programs carried inside the PDF") },
  ];
</script>

<JobPanel
  accept={["pdf"]}
  label={t("PDF files")}
  actionLabel={t("Remove them")}
  canRun={Object.values(what).some(Boolean)}
  run={(sources, outDir, onEvent) => cleanBatch(sources, $state.snapshot(what), outDir, onEvent)}
>
  <fieldset>
    {#each choices as c}
      <label class="choice">
        <input type="checkbox" bind:checked={what[c.key]} />
        {t(c.name)} <span class="soft">{t(c.note)}</span>
      </label>
    {/each}
  </fieldset>
  <p class="soft">{t("What you see on the pages does not change. Originals are kept; clean copies are saved next to them.")}</p>
</JobPanel>

<style>
  fieldset { display: grid; gap: 8px; }
</style>
