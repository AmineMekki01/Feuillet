<script lang="ts">
  import { protectBatch, unlockBatch } from "../lib/api";
  import JobPanel from "../lib/JobPanel.svelte";

  let mode = $state<"protect" | "unlock">("protect");
  let password = $state("");
  let again = $state("");
  let show = $state(false);

  const mismatch = $derived(again !== "" && password !== again);
  const ready = $derived(mode === "unlock" || (password !== "" && password === again));
</script>

<JobPanel
  accept={["pdf"]}
  label="PDF files"
  actionLabel={mode === "protect" ? "Add password" : "Remove password"}
  canRun={ready}
  run={(sources, outDir, onEvent) =>
    mode === "protect" ? protectBatch(sources, password, outDir, onEvent) : unlockBatch(sources, outDir, onEvent)}
>
  <fieldset class="row">
    <label class="choice"><input type="radio" bind:group={mode} value="protect" /> Add a password</label>
    <label class="choice"><input type="radio" bind:group={mode} value="unlock" /> Remove the password</label>
  </fieldset>
  {#if mode === "protect"}
    <div class="row">
      <label>Password <input type={show ? "text" : "password"} bind:value={password} autocomplete="off" /></label>
      <label>Again <input type={show ? "text" : "password"} bind:value={again} autocomplete="off" /></label>
      <label class="choice"><input type="checkbox" bind:checked={show} /> Show</label>
      {#if mismatch}<span class="error" role="status">The two passwords differ.</span>{/if}
    </div>
    <p class="soft">There is no way to recover a lost password. Originals are kept; protected copies are saved next to them.</p>
  {:else}
    <p class="soft">You will be asked for each file's password. Unlocked copies are saved next to the originals.</p>
  {/if}
</JobPanel>
