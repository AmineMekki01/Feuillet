<script lang="ts">
  import { setPasswordPrompt } from "./api";
  import { t } from "./i18n.svelte";

  let dialog: HTMLDialogElement;
  let name = $state("");
  let wrong = $state(false);
  let value = $state("");
  let resolve: ((password: string | null) => void) | undefined;

  setPasswordPrompt(
    (fileName, wasWrong) =>
      new Promise((r) => {
        name = fileName;
        wrong = wasWrong;
        value = "";
        resolve = r;
        dialog.showModal();
      }),
  );

  function finish(password: string | null) {
    dialog.close();
    resolve?.(password);
    resolve = undefined;
  }
</script>

<dialog
  bind:this={dialog}
  oncancel={(e) => {
    e.preventDefault();
    finish(null);
  }}
>
  <form
    onsubmit={(e) => {
      e.preventDefault();
      finish(value);
    }}
  >
    <h2>{t("This file is locked")}</h2>
    <p class="soft">{name}</p>
    <label>
      {t("Password")}
      <!-- svelte-ignore a11y_autofocus -->
      <input type="password" bind:value autofocus autocomplete="off" />
    </label>
    {#if wrong}<p class="error" role="alert">{t("Wrong password. Try again.")}</p>{/if}
    <div class="row">
      <span class="grow"></span>
      <button type="button" onclick={() => finish(null)}>{t("Cancel")}</button>
      <button class="primary" disabled={!value}>{t("Unlock")}</button>
    </div>
  </form>
</dialog>

<style>
  dialog {
    border: 1px solid var(--line);
    border-radius: 8px;
    background: var(--sheet);
    color: var(--ink);
    padding: 20px;
    width: min(380px, 90vw);
    box-shadow: var(--lift);
  }
  dialog::backdrop { background: rgb(23 33 42 / 0.45); }
  form { display: grid; gap: 12px; }
  h2 { font-size: 17px; }
  p { overflow-wrap: anywhere; }
  label { display: grid; gap: 4px; }
</style>
