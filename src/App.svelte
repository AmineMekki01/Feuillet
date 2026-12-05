<script lang="ts">
  import { invoke } from "@tauri-apps/api/core";
  import { open } from "@tauri-apps/plugin-dialog";

  let message = $state("");

  async function choose() {
    const path = await open({ filters: [{ name: "PDF", extensions: ["pdf"] }] });
    if (!path) return;
    try {
      message = `${await invoke<number>("page_count", { path })} pages`;
    } catch (e) {
      message = String(e);
    }
  }
</script>

<main>
  <h1>Feuillet</h1>
  <button onclick={choose}>Choose PDF</button>
  <p>{message}</p>
</main>
