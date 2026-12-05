<script lang="ts">
  import { renderThumb, type Source } from "./api";

  let {
    source,
    page,
    width,
    rotate = 0,
  }: { source: Source; page: number; width: number; rotate?: number } = $props();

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
        renderThumb(source, page, width * devicePixelRatio).then(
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
    <span class="soft">No preview</span>
  {/if}
</div>

<style>
  .frame { display: grid; place-items: center; }
  img {
    max-width: 100%;
    max-height: 100%;
    background: #fff;
    box-shadow: var(--lift);
    transition: transform 0.15s ease;
  }
</style>
