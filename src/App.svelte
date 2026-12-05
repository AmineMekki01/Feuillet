<script lang="ts">
  import { invoke } from "@tauri-apps/api/core";
  import { open } from "@tauri-apps/plugin-dialog";

  let message = $state("");
  let thumb = $state("");

  async function choose() {
    const path = await open({ filters: [{ name: "PDF", extensions: ["pdf"] }] });
    if (!path) return;
    try {
      const source = { path };
      const info = await invoke<{ pages: unknown[] }>("pdf_info", { source });
      message = `${info.pages.length} pages`;
      const bytes = await invoke<ArrayBuffer>("render_thumb", { source, page: 0, width: 300 });
      thumb = URL.createObjectURL(new Blob([bytes], { type: "image/jpeg" }));
    } catch (e) {
      message = JSON.stringify(e);
    }
  }
</script>

<main>
  <h1>Feuillet</h1>
  <button onclick={choose}>Choose PDF</button>
  <p>{message}</p>
  {#if thumb}<img src={thumb} alt="First page" />{/if}
</main>
