<script lang="ts">
  import { t } from "./i18n.svelte";

  let {
    load,
    width,
    rotate = 0,
  }: {
    /** Fetches the picture at the given pixel width. */
    load: (width: number) => Promise<Blob>;
    width: number;
    rotate?: number;
  } = $props();

  let frame: HTMLDivElement;
  let url = $state("");
  let failed = $state(false);

  // Render only once the tile scrolls near the viewport.
  $effect(() => {
    let made = "";
    let gone = false;
    const seen = new IntersectionObserver(
      ([entry]) => {
        if (!entry.isIntersecting) return;
        seen.disconnect();
        load(width * devicePixelRatio).then(
          (blob) => {
            if (gone) return;
            url = made = URL.createObjectURL(blob);
          },
          () => (failed = true),
        );
      },
      { rootMargin: "200px" },
    );
    seen.observe(frame);
    return () => {
      gone = true;
      seen.disconnect();
      if (made) URL.revokeObjectURL(made);
    };
  });
</script>

<!-- Square frame: a page turned a quarter still fits without re-rendering. -->
<div class="frame" bind:this={frame} style:width="{width}px" style:height="{width}px">
  {#if url}
    <img src={url} alt="" draggable="false" style:transform="rotate({rotate}deg)" />
  {:else if failed}
    <span class="soft">{t("No preview")}</span>
  {/if}
</div>

<style>
  /* Flex, not grid: the picture's percentage limits need the frame's fixed height. */
  .frame { display: flex; align-items: center; justify-content: center; }
  img {
    max-width: 100%;
    max-height: 100%;
    min-width: 0;
    min-height: 0;
    background: #fff;
    box-shadow: var(--lift);
    transition: transform 0.15s ease;
  }
</style>
