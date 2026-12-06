<script lang="ts">
  import { api, formatTime, type Lyrics, type LyricsHit, type LyricsTranslation, type RubyPart, type TranslateLang } from "#lib/api.js";
  import { checkedRuby, rubyPieces } from "#lib/ruby.js";
  import { createLyricScroller } from "#lib/lyrics/scroll.js";
  import { computeSingerLabels, singerColor, singerName, tintRgb } from "#lib/lyrics/singers.js";
  import {
    activeLineIndex,
    buildSearchQuery,
    detectRomanName,
    detectRubyName,
    formatCredit,
    isInstrumentalTitle,
    isTranslateLang,
    LANG_NAMES,
    lineFillProgress,
    nudgeOffset,
    pieceProgress,
    pieces,
    readLyricOffsets,
    romanWords,
    systemLang,
    wordFillProgress,
  } from "#lib/lyrics/timing.js";
  import { app } from "#lib/store.svelte.js";
  import { untrack } from "svelte";
  import { SvelteSet } from "svelte/reactivity";
  import Icon from "./Icon.svelte";

  let { trackId }: { trackId: string } = $props();

  const stored = (key: string) => (typeof localStorage !== "undefined" ? localStorage.getItem(key) : null);
  const track = $derived(app.trackById.get(trackId));
  let lyrics = $state<Lyrics | null>(null);
  let loading = $state(true);
  let box = $state<HTMLDivElement>();
  const songId = $derived(trackId);
  let panel = $state<"search" | "paste" | "voice" | null>(null);

  $effect(() => {
    const id = songId;
    loading = true;
    lyrics = null;
    panel = null;
    api
      .lyrics(id)
      .then((l) => { if (id === songId) lyrics = l; })
      .catch(() => {})
      .finally(() => { if (id === songId) loading = false; });
  });

  // Pronunciation & ruby readings
  const allText = $derived(lyrics ? lyrics.synced.map((l) => l.text).join("\n") + "\n" + (lyrics.plain ?? "") : "");
  const plainLines = $derived(lyrics?.plain ? lyrics.plain.split("\n") : []);
  const shownLines = $derived(lyrics ? (lyrics.synced.length ? lyrics.synced.map((x) => x.text) : plainLines) : []);
  const romanName = $derived(detectRomanName(allText));
  const rubyName = $derived(detectRubyName(romanName, allText));
  let pronounce = $state(stored("cadence-pronounce") === "on");
  let furigana = $state(stored("cadence-furigana") === "on");
  const rubyOn = $derived(furigana && !!rubyName);
  let roman = $state<string[]>([]);
  let rubyRaw = $state<RubyPart[][] | null>(null);
  const rubyLines = $derived(rubyOn ? checkedRuby(shownLines, rubyRaw) : []);

  $effect(() => {
    const l = lyrics;
    roman = [];
    rubyRaw = null;
    if (!l) return;
    const lines = l.synced.length ? l.synced.map((x) => x.text) : (l.plain ?? "").split("\n");
    if (pronounce && romanName) {
      api.romanize(lines).then((r) => { if (lyrics === l) roman = r; }).catch(() => {});
    }
    if (rubyOn) {
      api.rubyLyrics(untrack(() => shownLines)).then((r) => { if (lyrics === l) rubyRaw = r; }).catch(() => {});
    }
  });
  function togglePronounce() {
    pronounce = !pronounce;
    localStorage.setItem("cadence-pronounce", pronounce ? "on" : "off");
  }
  function toggleFurigana() {
    furigana = !furigana;
    localStorage.setItem("cadence-furigana", furigana ? "on" : "off");
  }

  // Translation under each line
  let translateOn = $state(stored("cadence-translate") === "on");
  const savedLang = stored("cadence-translate-lang");
  let translateLang = $state<TranslateLang>(isTranslateLang(savedLang) ? savedLang : systemLang());
  let translation = $state<LyricsTranslation | null>(null);
  let translateState = $state<"off" | "translating" | "shown" | "needs-ai" | "same" | "error">("off");
  let translateError = $state("");
  const hasText = $derived(!!lyrics && !lyrics.instrumental && (lyrics.synced.length > 0 || !!lyrics.plain?.trim()));
  const translateFor = $derived(translateOn && lyrics && hasText ? `${songId}\u0000${translateLang}\u0000${shownLines.length}\u0000${shownLines.join("\n")}` : "");

  $effect(() => {
    const key = translateFor;
    translation = null;
    translateError = "";
    if (!key) { translateState = "off"; return; }
    const [id, lang, count] = [untrack(() => songId), untrack(() => translateLang), untrack(() => shownLines.length)];
    translateState = "translating";
    let current = true;
    api
      .translateLyrics(id, lang)
      .then((t) => {
        if (!current) return;
        if (!t || !Array.isArray(t.lines)) throw new Error("No translation came back.");
        if (t.from === "needs-ai") translateState = "needs-ai";
        else if (t.from === "same" || t.from === "none") translateState = "same";
        else if (t.lines.length !== count) throw new Error("The translation didn’t line up with the lyrics.");
        else { translation = t; translateState = "shown"; }
      })
      .catch((e) => {
        if (!current) return;
        translateState = "error";
        translateError = e instanceof Error ? e.message : String(e);
      });
    return () => { current = false; api.translateCancel(id)?.catch?.(() => {}); };
  });
  const translatedLines = $derived(translateState === "shown" && translation ? translation.lines.map((x) => (typeof x === "string" ? x : "")) : []);
  function toggleTranslate() {
    translateOn = !translateOn;
    localStorage.setItem("cadence-translate", translateOn ? "on" : "off");
  }
  function setTranslateLang(lang: string) {
    if (!isTranslateLang(lang)) return;
    translateLang = lang;
    localStorage.setItem("cadence-translate-lang", lang);
  }
  function openAiSettings() {
    app.nowPlayingOpen = false;
    app.go({ name: "settings" });
  }

  // Timing offset, live 30 Hz cursor, and karaoke sweep
  const voiceSpeed =
    typeof navigator !== "undefined" && navigator.userAgent.includes("Windows")
      ? "well under a minute per song with a graphics card, 2–3 minutes without"
      : "about 2–3 minutes per song";
  let offsetTick = $state(0);
  const offsetKey = $derived(lyrics?.voice === "on" ? `${songId}:voice` : songId);
  const offset = $derived((void offsetTick, readLyricOffsets()[offsetKey] ?? 0));
  let timingOpen = $state(false);
  const reducedMotion = () => typeof matchMedia !== "undefined" && matchMedia("(prefers-reduced-motion: reduce)").matches;
  function nudge(by: number) {
    nudgeOffset(offsetKey, offset, by);
    offsetTick++;
  }

  let live = $state(app.position);
  const visible = $derived(app.showing);
  const playing = $derived(!!app.status?.playing);
  $effect(() => {
    if (!(lyrics?.synced.length && panel === null && playing && visible)) { live = app.position; return; }
    live = untrack(() => app.exactPosition());
    const timer = setInterval(() => (live = app.exactPosition()), 33);
    return () => clearInterval(timer);
  });
  const pos = $derived(live - offset);
  const active = $derived(lyrics?.synced ? activeLineIndex(lyrics.synced, pos) : -1);
  const scroller = createLyricScroller();
  const syncSize = (el: HTMLElement) => ({ destroy: scroller.observeResize(el, () => untrack(() => active)) });

  $effect(() => {
    const i = active;
    void roman; void translatedLines; void rubyLines;
    scroller.centreActive(box, i, !reducedMotion());
  });

  const sweep = $derived(active >= 0 && lyrics ? pieces(lyrics.synced[active], lyrics.synced[active + 1]) : []);
  const sweepRuby = $derived(rubyPieces(sweep, active >= 0 ? rubyLines[active] : undefined));
  const progress = (p: import("#lib/lyrics/timing.js").Piece) => pieceProgress(p, pos);
  const lineFill = $derived(lineFillProgress(sweep, pos));
  const wordFill = (w: { from: number; to: number }) => wordFillProgress(w, lineFill);

  // Search / paste panels
  let query = $state({ title: "", artist: "", album: "" });
  let searchedFor = "";
  let hits = $state<LyricsHit[] | null>(null);
  let busy = $state<"" | "search" | "ai" | "use">("");
  let error = $state("");
  let pasted = $state("");

  function openSearch() {
    panel = "search";
    error = "";
    if (searchedFor !== trackId && track) {
      searchedFor = trackId;
      hits = null;
      query = buildSearchQuery(track);
    }
    if (!hits) runSearch();
  }
  async function runSearch() {
    const { title, artist, album } = query;
    if (!title.trim() && !artist.trim()) return;
    const id = trackId;
    busy = "search";
    error = "";
    try {
      const found = await api.searchLyrics(id, title, artist, album);
      if (id === trackId) hits = found;
    } catch (e) {
      if (id === trackId) error = String(e);
    } finally { busy = ""; }
  }
  async function choose(h: LyricsHit) {
    busy = "use";
    try { lyrics = await api.useLyrics(trackId, h.id); panel = null; }
    catch (e) { error = String(e); }
    finally { busy = ""; }
  }
  async function findWithAi() {
    busy = "ai";
    error = "";
    try { lyrics = await api.aiFindLyrics(trackId); panel = null; }
    catch (e) { error = String(e); }
    finally { busy = ""; }
  }
  async function hideLyrics() {
    await api.hideLyrics(trackId);
    lyrics = { source: "", synced: [], plain: "", instrumental: false, lookup: "hidden" };
  }
  async function savePasted() {
    try { lyrics = await api.pasteLyrics(trackId, pasted); panel = null; pasted = ""; }
    catch (e) { error = String(e); }
  }

  // Follow the singer (voice alignment)
  const placeable = $derived(!!lyrics && !lyrics.instrumental && (lyrics.synced.length > 0 || !!lyrics.plain?.trim()));
  const asked = new SvelteSet<string>();
  let voiceError = $state("");
  const lyricsMismatch = $derived(voiceError.includes("find these lyrics"));
  const listening = $derived(app.voice?.job?.trackId === songId ? app.voice.job : null);
  const waiting = $derived(asked.has(songId) && !listening && !lyrics?.voice && !voiceError && !!app.voice?.job);

  function follow() {
    if (!app.voice?.installed) { panel = "voice"; return; }
    voiceError = "";
    asked.add(songId);
    api.voiceFollow(songId);
  }
  let lastVoiceDone: typeof app.voiceDone = null;
  $effect(() => {
    const id = songId;
    const sourceWords = !!lyrics?.synced.some((l) => l.words?.length);
    if (placeable && !lyrics?.voice && !sourceWords && app.voice?.installed && app.voice.auto && !untrack(() => asked.has(id))) {
      asked.add(id);
      voiceError = "";
      api.voiceFollow(id).catch(() => {});
    }
    if (panel === "voice" && app.voice?.installed && !app.voice.installing) {
      panel = null;
      follow();
    }
    const done = app.voiceDone;
    if (!done || done === lastVoiceDone || done.trackId !== id) return;
    lastVoiceDone = done;
    if (done.error) { if (asked.has(id)) voiceError = done.error; return; }
    api.lyrics(id).then((l) => { if (id === songId) lyrics = l; }).catch(() => {});
  });
  async function toggleVoice() {
    if (!lyrics?.voice) return;
    const id = songId;
    const l = await api.voiceUse(id, lyrics.voice !== "on");
    if (id === songId) lyrics = l;
  }
  async function downloadVoice() {
    await api.voiceInstall();
    app.voice = await api.voiceStatus();
  }

  // Singers & menu
  let showSingers = $state(stored("cadence-singers") !== "off");
  const hasSingers = $derived(!!lyrics?.singers?.length && !!lyrics.synced.some((l) => l.singers?.length));
  const singersOn = $derived(showSingers && hasSingers);
  const lineColor = (line: import("#lib/api.js").LyricLine) => singerColor(line, singersOn);
  const singerLabels = $derived(computeSingerLabels(lyrics, singersOn));
  function toggleSingers() {
    showSingers = !showSingers;
    localStorage.setItem("cadence-singers", showSingers ? "on" : "off");
  }
  let findingSingers = $state(false);
  async function findSingers() {
    if (findingSingers) return;
    findingSingers = true;
    if (app.aiReady) app.showToast("The AI is searching the web for the singers; this can take a minute or two.");
    const id = songId;
    try {
      const l = await api.findSingers(id);
      if (id !== songId) return;
      lyrics = l;
      showSingers = true;
      localStorage.setItem("cadence-singers", "on");
      if (l.singers?.length) app.showToast(`Singers: ${l.singers.map((_, i) => singerName(l, i)).join(", ")}`);
      else if (app.voice?.job) app.showToast("Listening to the voices; the singers show when that’s done.");
      else app.showToast(app.aiReady ? "No second credited singer was found for this song." : "Cadence tells singers apart only in songs credited to several singers.");
    } catch (e) { app.showToast(String(e)); }
    finally { findingSingers = false; }
  }

  function moreMenu(e: MouseEvent) {
    const timed = !!lyrics?.synced.length;
    const canFind = timed && lyrics?.singersFrom !== "lyrics" && (app.aiReady || !!app.voice?.installed);
    const followItem = !app.voice?.supported || !placeable || listening || waiting ? []
      : lyrics?.voice ? [{ label: lyrics.voice === "on" ? "Use the Lyrics’ Own Timing" : "Follow the Singer Again", icon: "lyrics", action: toggleVoice }]
      : [{ label: "Follow the Singer", icon: "lyrics", action: follow }];
    app.openMenu(e, [
      ...followItem,
      ...(timed ? [{ label: "Adjust Timing…", icon: "clock", action: () => (timingOpen = true) }] : []),
      ...(hasSingers ? [{ label: showSingers ? "Hide singers" : "Show singers", icon: "artist", action: toggleSingers }] : []),
      ...(canFind ? [{ label: findingSingers ? "Finding who sings…" : app.aiReady ? "Who sings? (AI)" : "Tell the singers apart", icon: "sparkle", action: findSingers }] : []),
      { label: timed ? "Search for other lyrics" : "Find timed lyrics", icon: "search", action: openSearch },
      { label: "Paste lyrics", icon: "edit", action: () => (panel = "paste") },
      { label: "Hide these lyrics", icon: "close", action: hideLyrics },
    ]);
  }

  const instrumentalTrack = $derived(isInstrumentalTitle(track?.title ?? ""));
  const vocals = $derived(1 - (app.dsp?.vocalCut ?? 0));
  const singing = $derived((app.dsp?.vocalCut ?? 0) > 0);
  const toggleSinging = () => app.updateDsp((d) => (d.vocalCut = singing ? 0 : 0.85));
  const credit = $derived(formatCredit(lyrics?.source, instrumentalTrack));
</script>

<!-- A line's pieces with their readings above (furigana, pinyin). -->
{#snippet withRuby(parts: RubyPart[])}{#each parts as r}{#if r.ruby}<ruby>{r.text}<rt>{r.ruby}</rt></ruby>{:else}{r.text}{/if}{/each}{/snippet}

<div class="wrap">
  {#if panel === "search"}
    <div class="panel">
      <div class="panel-head">
        <h3>Search lyrics</h3>
        <button class="icon-btn" aria-label="Close" onclick={() => (panel = null)}><Icon name="close" size={16} /></button>
      </div>
      <form class="query" onsubmit={(e) => { e.preventDefault(); runSearch(); }}>
        <div class="search">
          <Icon name="search" size={16} />
          <input bind:value={query.title} placeholder="Title" aria-label="Title" />
          <button class="pill" type="submit" disabled={busy === "search"}>{busy === "search" ? "Searching…" : "Search"}</button>
        </div>
        <div class="credits">
          <label class="search small-field"><span>Artist</span><input bind:value={query.artist} placeholder="Any" /></label>
          <label class="search small-field"><span>Album</span><input bind:value={query.album} placeholder="Any" /></label>
        </div>
      </form>
      {#if app.aiReady}
        <button class="ai" onclick={findWithAi} disabled={busy === "ai"}>
          <Icon name="sparkle" size={15} />{busy === "ai" ? "The AI is searching the web…" : "Let the AI find them"}
        </button>
      {/if}
      {#if error}<p class="err">{error}</p>{/if}
      <ul class="hits">
        {#each hits ?? [] as h (h.id)}
          {@const close = track && Math.abs(h.duration - track.duration) <= 4}
          <li>
            <button onclick={() => choose(h)} disabled={busy === "use"}>
              <span class="hit-main">
                <span class="hit-title">{h.title}</span>
                <span class="hit-sub">{h.artist}{h.album ? `, ${h.album}` : ""}</span>
                {#if h.preview}<span class="hit-preview">{h.preview}</span>{/if}
              </span>
              <span class="hit-meta">
                {#if h.synced}<span class="tag synced">Synced</span>{:else if h.instrumental}<span class="tag">Instrumental</span>{:else}<span class="tag">Text only</span>{/if}
                <span class="dur" class:match={close}>{formatTime(h.duration)}</span>
              </span>
            </button>
          </li>
        {:else}
          {#if hits && busy !== "search"}<li class="none">Nothing found. Try fewer words, no album, or the title in another language.</li>{/if}
        {/each}
      </ul>
      <button class="link small" onclick={() => (panel = "paste")}>Paste lyrics instead</button>
    </div>
  {:else if panel === "paste"}
    <div class="panel">
      <div class="panel-head">
        <h3>Paste lyrics</h3>
        <button class="icon-btn" aria-label="Close" onclick={() => (panel = null)}><Icon name="close" size={16} /></button>
      </div>
      <p class="hint">Plain text, or LRC with timings like [01:02.50] to sing along.</p>
      <textarea class="field" rows="14" bind:value={pasted} aria-label="Lyrics" spellcheck="false"></textarea>
      {#if error}<p class="err">{error}</p>{/if}
      <div class="row">
        <button class="pill" onclick={savePasted} disabled={!pasted.trim()}>Use these lyrics</button>
        <button class="pill ghost" onclick={() => (panel = "search")}>Back to search</button>
      </div>
    </div>
  {:else if panel === "voice" && app.voice}
    {@const v = app.voice}
    <div class="panel">
      <div class="panel-head">
        <h3>Follow the singer</h3>
        <button class="icon-btn" aria-label="Close" onclick={() => (panel = null)}><Icon name="close" size={16} /></button>
      </div>
      <p class="hint">
        Cadence can listen to a song, separate the singing from the music, and place every word of the lyrics on the singing,
        so the highlight moves with the singer, syllable by syllable. It runs on this computer ({voiceSpeed}), and each song
        is listened to only once.
      </p>
      <p class="hint">It needs a one-time download of {Math.round(v.downloadSize / 1e6)} MB: ONNX Runtime, the MDX-Net vocal separator and Meta’s MMS aligner.</p>
      {#if v.installing}
        <p class="hint">Downloading… {Math.round(v.installing[0] / 1e6)} of {Math.round(v.installing[1] / 1e6)} MB</p>
      {:else}
        {#if v.error}<p class="err">{v.error}</p>{/if}
        <div class="row">
          <button class="pill" onclick={downloadVoice}><Icon name="download" size={15} />Download and follow</button>
          <button class="pill ghost" onclick={() => (panel = null)}>Not now</button>
        </div>
      {/if}
    </div>
  {:else}
    <div class="lyrics" class:furi={rubyOn} role="presentation" bind:this={box} use:syncSize onwheel={scroller.markUser} ontouchmove={scroller.markUser} onkeydown={scroller.onKey} onscroll={scroller.onScroll} onscrollend={scroller.hasScrollEnd ? scroller.onScrollEnd : undefined}>
      {#if loading}
        <p class="status">Looking for lyrics…</p>
      {:else if lyrics?.instrumental}
        <p class="status big">Instrumental</p>
      {:else if lyrics?.synced.length}
        <div class="pad"></div>
        {#each lyrics.synced as line, i}
          <button class="line" class:active={i === active} class:past={i < active} class:gap={!line.text} style="--c: {lineColor(line)}; --ct: {tintRgb(lineColor(line))}" onclick={() => app.seek(Math.max(0, line.time + offset))}>
            {#if singerLabels[i]}<span class="who"><i></i>{singerLabels[i]}</span>{/if}
            {#if i === active && line.text}
              {#each sweepRuby as p}<span class="w" style="--p: {progress(p) * 100}%">{@render withRuby(p.parts)}</span>{/each}
            {:else if line.text && rubyLines[i]}
              {@render withRuby(rubyLines[i] ?? [])}
            {:else}
              {line.text || "♪"}
            {/if}
            {#if roman[i]}
              <span class="roman">
                {#if i === active}
                  {#each romanWords(roman[i]) as w}<span class="w" style="--p: {wordFill(w)}%">{w.text}</span>{/each}
                {:else}
                  {roman[i]}
                {/if}
              </span>
            {/if}
            {#if translatedLines[i] && line.text}<span class="tr">{translatedLines[i]}</span>{/if}
          </button>
        {/each}
        {#if credit}<p class="credit">{credit}</p>{/if}
        <div class="pad"></div>
      {:else if lyrics?.plain}
        {#if roman.length || translatedLines.length || rubyLines.some(Boolean)}
          <div class="plain">
            {#each plainLines as text, i}<p>{#if rubyLines[i]}{@render withRuby(rubyLines[i] ?? [])}{:else}{text}{/if}{#if roman[i]}<span class="roman">{roman[i]}</span>{/if}{#if translatedLines[i] && text.trim()}<span class="tr">{translatedLines[i]}</span>{/if}</p>{/each}
          </div>
        {:else}
          <p class="plain">{lyrics.plain}</p>
        {/if}
        {#if credit}<p class="credit">{credit}</p>{/if}
      {:else}
        <div class="status">
          {#if lyrics?.lookup === "hidden"}
            <p class="big">Lyrics hidden</p>
            <p>You marked this song’s lyrics as wrong. Search for the right ones, or paste them.</p>
          {:else if lyrics?.lookup === "unavailable"}
            <p class="big">Lyrics service is busy</p>
            <p>LRCLIB couldn’t be reached just now. Try searching, or Cadence will look again next time.</p>
          {:else}
            <p class="big">No lyrics found yet</p>
            <p>Search for them, let the AI find them, or paste your own.</p>
          {/if}
          <div class="actions">
            {#if app.aiReady}
              <button class="pill" onclick={findWithAi} disabled={busy === "ai"}><Icon name="sparkle" size={15} />{busy === "ai" ? "Searching the web…" : "Find with AI"}</button>
            {/if}
            <button class="pill" class:ghost={app.aiReady} onclick={openSearch}><Icon name="search" size={15} />Search</button>
            <button class="pill ghost" onclick={() => (panel = "paste")}><Icon name="edit" size={15} />Paste</button>
          </div>
          {#if error}<p class="err">{error}</p>{/if}
        </div>
      {/if}
    </div>
    <!-- What's used often stays here: sing along, Latin letters, and anything going on (listening
         to the song, a timing nudge). The rest is in ⋯. -->
    <div class="foot">
      <div class="tools">
        {#if lyrics?.synced.length && app.dsp && !instrumentalTrack}
          <button class="chip" class:on={singing} aria-pressed={singing} onclick={toggleSinging} title="Turn the singer down to sing along yourself">
            <Icon name="song" size={14} />Sing along
          </button>
          {#if singing}
            <input type="range" class="slider level" min="0" max="0.9" step="0.05" value={vocals}
              style="--pct: {(vocals / 0.9) * 100}%; --fill: white"
              oninput={(e) => app.updateDsp((d) => (d.vocalCut = Math.max(0.1, 1 - +e.currentTarget.value)))}
              aria-label="How much of the singer is left" title="How much of the singer is left: {Math.round(vocals * 100)}%" />
          {/if}
        {/if}
        {#if romanName && lyrics && (lyrics.synced.length || lyrics.plain)}
          <button class="chip" class:on={pronounce} aria-pressed={pronounce} onclick={togglePronounce} title="Show the lyrics in Latin letters">
            <span class="aa">Aa</span>{romanName}
          </button>
        {/if}
        {#if rubyName && hasText}
          <button class="chip" class:on={furigana} aria-pressed={furigana} onclick={toggleFurigana}
            title={rubyName === "Furigana" ? "Show how the kanji are read, above them" : "Show each character’s pinyin above it"}>
            <span class="aa">{rubyName === "Furigana" ? "ふり" : "pīn"}</span>{rubyName}
          </button>
        {/if}
        {#if hasText}
          <button class="chip" class:on={translateOn} class:busy={translateState === "translating"} aria-pressed={translateOn} onclick={toggleTranslate}
            title={translateState === "needs-ai" ? "Translations come with some lyrics; for the others Cadence asks the AI DJ, which isn’t set up" : translateState === "same" ? `These lyrics are in ${LANG_NAMES[translateLang]} already` : translateState === "error" ? translateError : `Show a translation into ${LANG_NAMES[translateLang]} under each line`}>
            <span class="aa">文A</span>{translateState === "translating" ? "Translating…" : "Translation"}
          </button>
          {#if translateOn}
            <select class="lang" aria-label="Translate into" value={translateLang} onchange={(e) => setTranslateLang(e.currentTarget.value)}>
              {#each Object.entries(LANG_NAMES) as [code, name] (code)}<option value={code}>{name}</option>{/each}
            </select>
            {#if translateState === "needs-ai"}
              <button class="chip warn" onclick={openAiSettings} title="Turn on the AI DJ in Settings to translate lyrics that don’t come with a translation">Needs the AI DJ: Settings</button>
            {:else if translateState === "error"}
              <span class="chip warn" title={translateError}>Couldn’t translate</span>
            {/if}
          {/if}
        {/if}
        {#if app.voice?.supported && placeable}
          {#if listening}
            <span class="chip busy" title="Cadence is listening to this song once, to place its lyrics on the singing">
              <Icon name="lyrics" size={14} />Following the singer <span class="pct">{Math.round((listening.done / Math.max(listening.total, 1)) * 100)}%</span>
            </span>
          {:else if waiting}
            <span class="chip busy" title="Cadence is listening to another song first"><Icon name="lyrics" size={14} />Waiting…</span>
          {:else if voiceError && lyricsMismatch}
            <!-- Trying again gives the same answer: the lyrics are the problem (often another version's). -->
            <button class="chip warn" onclick={openSearch} title="Most of these lyrics aren’t in the singing: they may be another version’s (an acoustic or live one sings other lines). Search for this version’s lyrics.">
              <Icon name="search" size={14} />Lyrics don’t match this version
            </button>
          {:else if voiceError}
            <button class="chip warn" onclick={follow} title={voiceError}><Icon name="lyrics" size={14} />Couldn’t follow the singer: try again</button>
          {/if}
        {/if}
        {#if lyrics?.synced.length && (timingOpen || offset !== 0)}
          <span class="timing" title="Lyrics early or late for this song? Nudge them.">
            <button class="nudge" onclick={() => nudge(-0.25)} aria-label="Lyrics earlier" title="Earlier">−</button>
            <button class="value" onclick={() => nudge(0)} title="Back to the lyrics' own timing">
              {offset === 0 ? "Timing" : `${offset > 0 ? "+" : ""}${offset.toFixed(2)} s`}
            </button>
            <button class="nudge" onclick={() => nudge(0.25)} aria-label="Lyrics later" title="Later">+</button>
            {#if offset === 0}
              <button class="nudge" onclick={() => (timingOpen = false)} aria-label="Close timing" title="Done"><Icon name="close" size={12} /></button>
            {/if}
          </span>
        {/if}
      </div>
      {#if lyrics && !lyrics.instrumental && (lyrics.synced.length || lyrics.plain)}
        <button class="chip round more" onclick={moreMenu} aria-label="Lyrics options" title="Lyrics options: follow the singer, timing, other lyrics, paste, hide">
          <Icon name="more" size={16} />
        </button>
      {/if}
    </div>
  {/if}
</div>

<style>
  .wrap {
    height: 100%;
    display: flex;
    flex-direction: column;
    min-height: 0;
  }
  .lyrics {
    flex: 1;
    min-height: 0;
    overflow-y: auto;
    padding: 0 8px;
    mask-image: linear-gradient(to bottom, transparent, black 14%, black 86%, transparent);
    scrollbar-width: none;
  }
  .lyrics::-webkit-scrollbar {
    display: none;
  }
  .pad {
    height: 38vh;
  }
  .line {
    display: block;
    width: 100%;
    text-align: left;
    padding: 8px 12px;
    margin: 2px 0;
    border-radius: var(--r-md);
    font-family: var(--display);
    font-size: clamp(22px, 2.4vw, 34px);
    font-weight: 700;
    line-height: 1.25;
    letter-spacing: -0.015em;
    /* Upcoming lines are readable (about 5:1 on the darkened backdrop) so the eye can read ahead;
       sung lines step back further. */
    color: rgba(var(--ct, 255, 255, 255), 0.6);
    transition:
      color 0.35s,
      transform 0.35s;
    transform-origin: left center;
  }
  .line:hover {
    color: rgba(var(--ct, 255, 255, 255), 0.85);
    background: rgba(255, 255, 255, 0.06);
  }
  .line.past {
    color: rgba(var(--ct, 255, 255, 255), 0.38);
  }
  .line.active {
    transform: scale(1.02);
  }
  @media (prefers-reduced-motion: reduce) {
    .line,
    .line.active {
      transition: none;
      transform: none;
    }
  }
  /* Each word fills from left to right as it's sung. */
  .w {
    color: transparent;
    background: linear-gradient(90deg, rgb(var(--c, 255, 255, 255)) var(--p), rgba(var(--ct, 255, 255, 255), 0.6) var(--p));
    -webkit-background-clip: text;
    background-clip: text;
    white-space: pre-wrap;
  }
  /* Who sings, where the singer changes: a small name in the singer's colour. */
  .who {
    display: flex;
    align-items: center;
    gap: 6px;
    margin-bottom: 2px;
    font-family: var(--sans, inherit);
    font-size: 12.5px;
    font-weight: 600;
    letter-spacing: 0.02em;
    color: rgba(var(--c, 255, 255, 255), 0.75);
  }
  .who i {
    width: 7px;
    height: 7px;
    border-radius: 50%;
    background: rgb(var(--c, 255, 255, 255));
  }
  .line.active .who {
    color: rgb(var(--c, 255, 255, 255));
  }
  .line.gap {
    font-size: 20px;
  }
  .plain {
    white-space: pre-wrap;
    font-family: var(--display);
    font-size: 22px;
    font-weight: 600;
    line-height: 1.6;
    color: rgba(255, 255, 255, 0.85);
    padding: 10vh 12px;
    user-select: text;
  }
  .status {
    padding: 28vh 12px 0;
    color: rgba(255, 255, 255, 0.65);
    max-width: 46ch;
  }
  .status p {
    margin: 0 0 8px;
  }
  .big {
    font-family: var(--display);
    font-size: 26px;
    font-weight: 700;
    color: rgba(255, 255, 255, 0.9);
  }
  .actions {
    display: flex;
    flex-wrap: wrap;
    gap: 10px;
    margin-top: 18px;
  }
  /* One calm row: the lyrics' tools on the left, the vocal level on the right. Nothing in it
     wraps onto a second line; on a narrow window the vocal level moves under the tools. */
  .foot {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 10px 14px;
    padding: 10px 12px 18px;
    font-size: 12.5px;
    color: rgba(255, 255, 255, 0.5);
    min-height: 48px;
  }
  .tools {
    display: flex;
    align-items: center;
    gap: 6px;
    min-width: 0;
  }
  /* Readings above the characters: the room for them is kept on every line while they're on (not
     just the sung one), so no line grows or shrinks as the song plays. */
  .furi .line,
  .furi .plain {
    line-height: 2.05;
  }
  .furi .line {
    padding-top: 4px;
  }
  ruby {
    ruby-position: over;
  }
  rt {
    font-family: var(--sans, inherit);
    font-size: 0.42em;
    font-weight: 600;
    letter-spacing: 0;
    line-height: 1;
    color: rgba(var(--ct, 255, 255, 255), 0.75);
  }
  /* In the sung line the base text is drawn by the sweep; its reading stays plainly readable. */
  .w rt {
    -webkit-text-fill-color: rgba(255, 255, 255, 0.85);
    color: rgba(255, 255, 255, 0.85);
  }
  /* The translation under each line: like the pronunciation, a little dimmer, never swept. */
  .tr {
    display: block;
    margin-top: 3px;
    font-family: var(--sans, inherit);
    font-size: 0.5em;
    font-weight: 500;
    letter-spacing: 0;
    line-height: 1.35;
    opacity: 0.72;
  }
  .line.active .tr {
    color: rgba(255, 255, 255, 0.8);
  }
  .lang {
    height: 28px;
    padding: 0 6px;
    border-radius: 99px;
    border: 0;
    font-size: 12px;
    color: rgba(255, 255, 255, 0.8);
    background: rgba(255, 255, 255, 0.08);
  }
  .lang option {
    color: #10111a;
  }
  /* The pronunciation under each line: smaller and lighter, but following the line's state. */
  .roman {
    display: block;
    margin-top: 3px;
    font-family: var(--sans, inherit);
    font-size: 0.52em;
    font-weight: 500;
    letter-spacing: 0;
    line-height: 1.35;
    opacity: 0.82;
  }
  .line.active .roman {
    color: rgba(255, 255, 255, 0.85);
  }
  .plain p {
    margin: 0 0 10px;
  }
  .timing {
    display: inline-flex;
    align-items: center;
    gap: 2px;
    height: 28px;
    padding: 0 3px;
    white-space: nowrap;
    border-radius: 99px;
    background: rgba(255, 255, 255, 0.08);
  }
  .timing .nudge {
    width: 22px;
    height: 22px;
    border-radius: 50%;
    font-size: 15px;
    line-height: 1;
    color: rgba(255, 255, 255, 0.8);
  }
  .timing .nudge:hover {
    background: rgba(255, 255, 255, 0.14);
  }
  .timing .value {
    min-width: 50px;
    font-size: 12px;
    color: rgba(255, 255, 255, 0.75);
    font-variant-numeric: tabular-nums;
  }
  .chip {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    height: 28px;
    padding: 0 11px 0 8px;
    border-radius: 99px;
    font-size: 12.5px;
    color: rgba(255, 255, 255, 0.75);
    background: rgba(255, 255, 255, 0.08);
    transition: background 0.15s, color 0.15s;
  }
  .chip:hover {
    background: rgba(255, 255, 255, 0.14);
  }
  .chip.on {
    color: #10111a;
    background: rgba(255, 255, 255, 0.9);
  }
  .aa {
    font-weight: 700;
    font-size: 11px;
    padding: 1px 4px;
    border-radius: 5px;
    background: rgba(255, 255, 255, 0.14);
  }
  .chip.on .aa {
    background: rgba(16, 17, 26, 0.12);
  }
  .chip {
    white-space: nowrap;
  }
  .chip.round {
    width: 28px;
    padding: 0;
    justify-content: center;
  }
  .chip.warn {
    color: var(--warn);
  }
  .pct {
    display: inline-block;
    min-width: 3ch;
    text-align: right;
  }
  /* Working (translating, following the singer, waiting): said in words (and a percentage), and
     dimmed; no pulsing, which ran at the display's rate for as long as a job took (unbounded if
     a request hung). */
  .chip.busy {
    cursor: default;
    font-variant-numeric: tabular-nums;
    opacity: 0.72;
  }
  /* How much of the singer is left, while singing along. */
  .level {
    width: 80px;
  }
  /* Lyrics options, at the end of the row. */
  .more {
    margin-left: auto;
    flex: none;
  }
  /* Where the lyrics come from, under the last line. */
  .credit {
    margin: 18px 12px 0;
    font-size: 12.5px;
    color: rgba(255, 255, 255, 0.6);
  }
  .small {
    font-size: 12.5px;
  }
  .panel .link {
    align-self: flex-start;
  }
  .err {
    color: var(--warn);
    font-size: 13px;
    margin: 10px 0 0;
  }
  .panel {
    flex: 1;
    min-height: 0;
    display: flex;
    flex-direction: column;
    gap: 12px;
    padding: 24px 12px 20px;
    max-width: 640px;
  }
  .panel-head {
    display: flex;
    align-items: center;
    justify-content: space-between;
  }
  .panel h3 {
    margin: 0;
    font-family: var(--display);
    font-size: 24px;
    font-weight: 700;
  }
  .search {
    display: flex;
    align-items: center;
    gap: 10px;
    padding: 5px 5px 5px 14px;
    border-radius: 999px;
    background: rgba(0, 0, 0, 0.25);
    box-shadow: inset 0 0 0 1px rgba(255, 255, 255, 0.14);
    color: rgba(255, 255, 255, 0.7);
  }
  .search input {
    flex: 1;
    min-width: 0;
    background: none;
    border: 0;
    outline: none;
    font-size: 14.5px;
    color: white;
    user-select: text;
  }
  .query {
    display: flex;
    flex-direction: column;
    gap: 8px;
  }
  /* Artist and album: smaller fields under the title, in the same glass. */
  .credits {
    display: flex;
    flex-wrap: wrap;
    gap: 8px;
  }
  .search.small-field {
    flex: 1 1 180px;
    min-width: 0;
    padding: 6px 14px;
    gap: 8px;
  }
  .small-field span {
    flex: none;
    font-size: 12px;
    color: rgba(255, 255, 255, 0.5);
  }
  .small-field input {
    font-size: 13.5px;
  }
  .ai {
    align-self: flex-start;
    display: inline-flex;
    align-items: center;
    gap: 8px;
    font-size: 13.5px;
    font-weight: 600;
    color: var(--accent);
  }
  .hits {
    list-style: none;
    margin: 0;
    padding: 0;
    overflow-y: auto;
    flex: 1;
    min-height: 0;
  }
  .hits button {
    width: 100%;
    display: flex;
    align-items: center;
    gap: 14px;
    padding: 9px 10px;
    border-radius: var(--r-md);
    text-align: left;
  }
  .hits button:hover {
    background: rgba(255, 255, 255, 0.07);
  }
  .hit-main {
    flex: 1;
    min-width: 0;
    display: flex;
    flex-direction: column;
    gap: 2px;
  }
  .hit-title {
    font-weight: 600;
  }
  .hit-sub,
  .hit-preview {
    font-size: 12.5px;
    color: rgba(255, 255, 255, 0.55);
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .hit-preview {
    font-style: italic;
    color: rgba(255, 255, 255, 0.42);
  }
  .hit-meta {
    display: flex;
    align-items: center;
    gap: 10px;
    flex: none;
    font-size: 12px;
  }
  .tag {
    padding: 2px 8px;
    border-radius: 999px;
    background: rgba(255, 255, 255, 0.08);
    color: rgba(255, 255, 255, 0.6);
  }
  .tag.synced {
    background: color-mix(in srgb, var(--accent) 30%, transparent);
    color: white;
  }
  .dur {
    color: rgba(255, 255, 255, 0.45);
    font-variant-numeric: tabular-nums;
  }
  .dur.match {
    color: var(--good);
  }
  .none {
    padding: 14px 10px;
    color: rgba(255, 255, 255, 0.55);
    font-size: 13px;
  }
  .hint {
    margin: 0;
    font-size: 13px;
    color: rgba(255, 255, 255, 0.55);
  }
  textarea.field {
    flex: 1;
    min-height: 200px;
    resize: none;
    font-family: inherit;
    font-size: 14px;
    line-height: 1.5;
    color: white;
    background: rgba(0, 0, 0, 0.25);
  }
  .row {
    display: flex;
    gap: 10px;
  }
  @media (max-width: 720px) {
    .line {
      font-size: 24px;
      padding: 6px 8px;
    }
    .pad {
      height: 24vh;
    }
    .foot {
      gap: 8px 14px;
      padding: 6px 8px 8px;
    }
    .tools {
      flex-wrap: wrap;
    }
  }
</style>
