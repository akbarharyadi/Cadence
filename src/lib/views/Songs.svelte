<script lang="ts">
  import { untrack } from "svelte";
  import Icon from "#lib/components/Icon.svelte";
  import TrackList from "#lib/components/TrackList.svelte";
  import { langLabel, langOf, languageCounts, languageSmartPlaylist } from "#lib/languages.js";
  import { songLanguages } from "#lib/songLanguages.svelte.js";
  import { app } from "#lib/store.svelte.js";

  // One collator for the whole sort (the same order as `localeCompare`, several times faster on
  // 20,000 songs: `localeCompare` sets up its comparison again on every call).
  const collator = new Intl.Collator();
  const sorted = $derived([...app.tracks].sort((a, b) => collator.compare(a.title, b.title)));
  const counts = $derived(languageCounts(app.tracks, songLanguages.langs));
  const lang = $derived(songLanguages.filter);
  const songs = $derived(
    lang === "all" || !songLanguages.langs
      ? sorted
      : sorted.filter((t) => langOf(t.id, songLanguages.langs) === lang),
  );
  const skipped = $derived(songs.filter((t) => app.isSkipped(t)).length);
  const langName = $derived(lang === "all" ? "" : lang === "unknown" ? "unknown-language" : langLabel(lang));
  const hasActivePill = $derived(lang === "all" || counts.some((c) => c.code === lang));

  $effect(() => {
    if (app.tracks.length > 0) untrack(() => void songLanguages.ensure());
  });
</script>

<div class="page">
  <header>
    <div>
      <h1 class="page-title">Songs</h1>
      <p class="secondary count">
        {#if lang === "all"}
          {songs.length} {songs.length === 1 ? "song" : "songs"}{#if skipped}, {skipped} skipped{/if}
        {:else}
          {songs.length} {langName} {songs.length === 1 ? "song" : "songs"}{#if skipped}, {skipped} skipped{/if}
        {/if}
      </p>
    </div>
    <div class="actions">
      {#if lang === "all"}
        <button class="pill ghost" onclick={() => app.go({ name: "favorites" })}><Icon name="heart" size={15} />Favorites</button>
        <button class="pill" onclick={() => app.playTracks(songs)}><Icon name="play" size={15} />Play</button>
        <button class="pill ghost" onclick={() => app.shuffleTracks(songs)}><Icon name="shuffle" size={15} />Shuffle</button>
      {:else}
        <button class="pill" onclick={() => app.playTracks(songs)} disabled={!songs.length}><Icon name="play" size={15} />Play</button>
        <button class="pill ghost" onclick={() => app.shuffleTracks(songs)} disabled={!songs.length}><Icon name="shuffle" size={15} />Shuffle</button>
        <button class="pill ghost" onclick={() => (app.smartEditing = languageSmartPlaylist(lang))}><Icon name="smart" size={15} />Save as smart playlist</button>
      {/if}
    </div>
  </header>

  {#if counts.length > 0}
    <div class="langs" role="group" aria-label="Filter by language">
      <button class="chip" class:active={lang === "all"} aria-pressed={lang === "all"} onclick={() => (songLanguages.filter = "all")}>
        <span>All</span> <span class="chip-count">{app.tracks.length}</span>
      </button>
      {#each counts as item (item.code)}
        <button
          class="chip"
          class:active={lang === item.code}
          aria-pressed={lang === item.code}
          onclick={() => (songLanguages.filter = item.code)}
        >
          <span>{item.label}</span> <span class="chip-count">{item.count}</span>
        </button>
      {/each}
      {#if !hasActivePill && lang !== "all"}
        <button class="chip active" aria-pressed="true" onclick={() => (songLanguages.filter = lang)}>
          <span>{langLabel(lang)}</span> <span class="chip-count">0</span>
        </button>
      {/if}
    </div>
  {/if}

  {#if lang !== "all" && songs.length === 0}
    <div class="empty">
      <p class="secondary">No {lang === "unknown" ? "unknown-language" : langLabel(lang)} songs in your library.</p>
      <button class="pill ghost" onclick={() => (songLanguages.filter = "all")}>Show all songs</button>
    </div>
  {:else}
    <TrackList tracks={songs} showArt showAlbum identity={lang} />
  {/if}
</div>

<style>
  header {
    display: flex;
    align-items: flex-end;
    justify-content: space-between;
    gap: 20px;
    margin-bottom: 18px;
  }
  .count {
    margin: 6px 0 0;
    font-size: 13px;
  }
  .actions {
    display: flex;
    flex-wrap: wrap;
    gap: 10px;
  }
  .langs {
    display: flex;
    flex-wrap: wrap;
    gap: 8px;
    margin-bottom: 18px;
  }
  .chip {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    height: 32px;
    padding: 0 12px;
    border-radius: 999px;
    font-size: 13px;
    font-weight: 550;
    color: var(--text-2);
    background: var(--hover);
    border: 1px solid var(--line);
    white-space: nowrap;
    flex: none;
    transition:
      background 0.14s ease,
      color 0.14s ease,
      border-color 0.14s ease;
  }
  .chip:hover {
    background: var(--active);
    color: var(--text);
  }
  .chip.active {
    background: var(--accent);
    border-color: var(--accent);
    color: var(--ink);
  }
  .chip-count {
    font-size: 11.5px;
    font-variant-numeric: tabular-nums;
    opacity: 0.72;
  }
  .empty {
    display: flex;
    flex-direction: column;
    align-items: flex-start;
    gap: 12px;
    padding: 16px 0;
  }
  .empty p {
    margin: 0;
  }
  @media (max-width: 720px) {
    header {
      flex-direction: column;
      align-items: flex-start;
      gap: 12px;
    }
    .langs {
      flex-wrap: nowrap;
      overflow-x: auto;
      padding-bottom: 4px;
      scrollbar-width: none;
    }
  }
  :global(html.phone) header {
    flex-direction: column;
    align-items: flex-start;
    gap: 12px;
  }
  :global(html.phone) .langs {
    flex-wrap: nowrap;
    overflow-x: auto;
    padding-bottom: 4px;
    scrollbar-width: none;
  }
</style>
