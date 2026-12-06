<script lang="ts">
  import type { ListeningStats } from "#lib/api.js";
  import Icon from "#lib/components/Icon.svelte";
  import { app } from "#lib/store.svelte.js";
  import { buildYearCardSvg, formatYearText, summarizeYear } from "./yearCard";

  interface Props {
    stats: ListeningStats;
    onOpenArtist?: (name: string) => void;
    onOpenAlbum?: (id: string) => void;
    onPlaySong?: (id: string) => void;
  }

  let { stats, onOpenArtist, onOpenAlbum, onPlaySong }: Props = $props();
  const summary = $derived(summarizeYear(stats));

  async function copyRecap() {
    const text = formatYearText(summary);
    try {
      if (navigator.clipboard?.writeText) await navigator.clipboard.writeText(text);
      app.showToast("Copied your year recap");
    } catch {
      app.showToast("Couldn’t copy the recap to your clipboard");
    }
  }

  function saveCard() {
    const svg = buildYearCardSvg(summary);
    const blob = new Blob([svg], { type: "image/svg+xml;charset=utf-8" });
    const url = URL.createObjectURL(blob);
    const a = document.createElement("a");
    a.href = url;
    a.download = `cadence-year-${summary.year}.svg`;
    a.click();
    setTimeout(() => URL.revokeObjectURL(url), 1000);
    app.showToast(`Saved your ${summary.year} card`);
  }
</script>

<section class="year-card" aria-label={`Your ${summary.year} in music`}>
  <div class="top">
    <div>
      <p class="eyebrow"><Icon name="sparkle" size={14} />Your {summary.year} in music</p>
      <h2 class="headline">{summary.hoursText} listening across {summary.artists} {summary.artists === 1 ? "artist" : "artists"}</h2>
      <p class="meta">
        {summary.finished} {summary.finished === 1 ? "song" : "songs"} finished ({summary.finishedPct}%)
        {#if summary.longestStreak >= 2} · {summary.longestStreak}-day streak{/if}
        {#if summary.peakHour} · Peak at {summary.peakHour}{/if}
        {#if summary.peakWeekday} · Most on {summary.peakWeekday}{/if}
      </p>
    </div>
    <div class="actions">
      <button class="pill ghost" onclick={copyRecap}>Copy recap</button>
      <button class="pill" onclick={saveCard}><Icon name="download" size={14} />Save card</button>
    </div>
  </div>

  <div class="highlights">
    {#if summary.topArtist}
      <button class="spot" onclick={() => summary.topArtist && onOpenArtist?.(summary.topArtist.name)}>
        <span class="label">Top artist</span>
        <span class="val">{summary.topArtist.name}</span>
        <span class="detail">{summary.topArtist.finished} {summary.topArtist.finished === 1 ? "play" : "plays"}</span>
      </button>
    {/if}
    {#if summary.topSong}
      <button class="spot" onclick={() => summary.topSong && onPlaySong?.(summary.topSong.id)}>
        <span class="label">Top song</span>
        <span class="val">{summary.topSong.name}</span>
        <span class="detail">{summary.topSong.sub || `${summary.topSong.finished} plays`}</span>
      </button>
    {/if}
    {#if summary.topAlbum}
      <button class="spot" onclick={() => summary.topAlbum && onOpenAlbum?.(summary.topAlbum.id)}>
        <span class="label">Top album</span>
        <span class="val">{summary.topAlbum.name}</span>
        <span class="detail">{summary.topAlbum.sub || `${summary.topAlbum.finished} plays`}</span>
      </button>
    {/if}
    {#if summary.topLanguage || summary.topDecade || summary.firstSong}
      <div class="spot static">
        <span class="label">Signature</span>
        <span class="val">{[summary.topLanguage, summary.topDecade].filter(Boolean).join(" · ") || summary.firstSong?.name}</span>
        {#if summary.firstSong}
          <span class="detail">First song: {summary.firstSong.name}</span>
        {/if}
      </div>
    {/if}
  </div>
</section>

<style>
  .year-card {
    margin-bottom: 26px;
    padding: 20px 22px;
    border-radius: var(--r-lg);
    background: linear-gradient(135deg, color-mix(in srgb, var(--accent) 14%, var(--surface)) 0%, var(--hover) 100%);
    box-shadow: inset 0 0 0 1px var(--line);
  }
  .top {
    display: flex;
    align-items: flex-start;
    justify-content: space-between;
    gap: 16px;
    flex-wrap: wrap;
    margin-bottom: 16px;
  }
  .eyebrow {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    margin: 0 0 6px;
    font-size: 12px;
    font-weight: 600;
    letter-spacing: 0.04em;
    text-transform: uppercase;
    color: var(--accent);
  }
  .headline {
    margin: 0;
    font-family: var(--display);
    font-size: 22px;
    font-weight: 700;
    letter-spacing: -0.02em;
    color: var(--text);
  }
  .meta {
    margin: 6px 0 0;
    font-size: 13px;
    color: var(--text-2);
  }
  .actions {
    display: flex;
    gap: 8px;
    flex-wrap: wrap;
  }
  .highlights {
    display: grid;
    grid-template-columns: repeat(auto-fit, minmax(180px, 1fr));
    gap: 10px;
  }
  .spot {
    display: flex;
    flex-direction: column;
    gap: 3px;
    padding: 12px 14px;
    border-radius: var(--r-md);
    background: var(--surface);
    box-shadow: inset 0 0 0 1px var(--line);
    text-align: left;
    min-width: 0;
  }
  button.spot:hover {
    background: var(--hover);
  }
  .label {
    font-size: 11.5px;
    color: var(--text-2);
  }
  .val {
    font-size: 15px;
    font-weight: 600;
    color: var(--text);
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .detail {
    font-size: 12px;
    color: var(--text-2);
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  :global(html.phone) .year-card {
    padding: 16px;
  }
  :global(html.phone) .headline {
    font-size: 19px;
  }
</style>
