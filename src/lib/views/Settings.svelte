<script lang="ts">
  import { api, khz } from "#lib/api.js";
  import { onDestroy, onMount, untrack } from "svelte";
  import { getVersion } from "@tauri-apps/api/app";
  import { updates } from "#lib/updates.svelte.js";
  import AiSettings from "#lib/components/AiSettings.svelte";
  import BackupSettings from "#lib/components/BackupSettings.svelte";
  import PhoneSyncSettings from "#lib/components/settings/PhoneSyncSettings.svelte";
  import PhoneLinkSettings from "#lib/components/settings/PhoneLinkSettings.svelte";
  import { onPhone } from "#lib/phoneSync.svelte.js";
  import Icon from "#lib/components/Icon.svelte";
  import ProgressBar from "#lib/components/ui/ProgressBar.svelte";
  import ListenBrainzTools from "#lib/components/ListenBrainzTools.svelte";
  import Toggle from "#lib/components/Toggle.svelte";
  import Licenses from "#lib/components/Licenses.svelte";
  import Segmented from "#lib/components/Segmented.svelte";
  import { openUrl } from "@tauri-apps/plugin-opener";
  import { android, app, isInstrumental, systemMixer } from "#lib/store.svelte.js";
  import { openHelp } from "#lib/palette.svelte.js";
  import { fold } from "#lib/searchIndex.js";
  import { ALL_SHORTCUTS, MOD } from "#lib/shortcuts.js";
  import { uiZoom, ZOOM_STEPS } from "#lib/uiZoom.svelte.js";

  let version = $state("");
  let showLicenses = $state(false);
  getVersion().then((v) => (version = v));
  let closeToTray = $state(true);
  let globalHotkeys = $state(true);
  const droid = android();
  let playOnBluetooth = $state(droid?.getPlayOnBluetooth?.() ?? true);
  let lyricsOnline = $state(true);
  let amllLyricsOnline = $state(true);
  let fixTags = $state(true);
  let artistNames = $state(true);
  let newReleases = $state(true);
  let names = $state<import("#lib/api.js").ArtistNamesStatus | null>(null);
  const loadNames = () => api.artistNamesStatus().then((n) => (names = n ?? null)).catch(() => {});
  let lbUser = $state("");
  let lbToken = $state("");
  let lbBusy = $state(false);
  let lbError = $state("");
  async function readSettings() {
    try {
      const s = await api.appSettings();
      if (!s) return;
      closeToTray = s.closeToTray;
      globalHotkeys = s.globalHotkeys;
      lyricsOnline = s.lyricsOnline;
      amllLyricsOnline = s.amllLyricsOnline ?? true;
      fixTags = s.fixTagsOnline;
      artistNames = s.artistNamesOnline ?? true;
      newReleases = s.newReleasesOnline ?? true;
      lbUser = s.listenbrainzUser;
    } catch {
      // The toggles keep what they show.
    }
    loadNames();
  }
  onMount(readSettings);
  // A backup was restored: its settings are the ones in use now.
  $effect(() => {
    if (!app.restored) return;
    untrack(() => void readSettings());
  });

  // ListenBrainz refused the token while Cadence was open: the account was cleared in the backend.
  $effect(() => {
    if (!app.listenbrainzSignedOut) return;
    api.appSettings().then((s) => (lbUser = s.listenbrainzUser)).catch(() => {});
  });

  async function connectLb() {
    lbBusy = true;
    lbError = "";
    try {
      lbUser = await api.connectListenBrainz(lbToken.trim());
      lbToken = "";
    } catch (e) {
      lbError = String(e);
    } finally {
      lbBusy = false;
    }
  }

  async function disconnectLb() {
    await api.disconnectListenBrainz();
    lbUser = "";
  }

  const skippedCount = $derived(app.skipped.filter((id) => app.trackById.has(id)).length);
  const instrumentalCount = $derived(app.tracks.filter((t) => isInstrumental(t.title)).length);

  const out = $derived(app.status?.output);
  const src = $derived(app.status?.source);

  async function addFolder() {
    await app.pickFolders();
  }

  /** "2 h 15 min", "40 min", "under a minute". */
  function timeLeft(seconds: number) {
    const m = Math.round(seconds / 60);
    if (m < 1) return "under a minute";
    if (m < 60) return `${m} min`;
    return `${Math.floor(m / 60)} h${m % 60 ? ` ${m % 60} min` : ""}`;
  }
  /** Following the singer runs on the graphics card on Windows (DirectML), on the processor elsewhere. */
  const voiceSpeed =
    typeof navigator !== "undefined" && navigator.userAgent.includes("Windows")
      ? "well under a minute per song with a graphics card (2–3 minutes without)"
      : "about 2–3 minutes per song";
  const os = (() => {
    const ua = typeof navigator === "undefined" ? "" : navigator.userAgent;
    return ua.includes("Windows") ? "windows" : ua.includes("Android") ? "android" : ua.includes("Mac OS") ? "mac" : "linux";
  })();
  /** Where the system keeps the ListenBrainz token. */
  const tokenStore = { windows: "Windows Credential Manager", android: "this device’s private storage", mac: "your Keychain", linux: "your system keyring" }[os];
  const isSong = (path: string) => /\.(flac|alac|wav|aiff?|mp3|m4a|aac|ogg|opus)$/i.test(path);

  async function remove(path: string) {
    app.folders = await api.removeFolder(path);
  }

  const shortcuts: [string[], string][] = ALL_SHORTCUTS.map((s) => [s.keys, s.action]);

  // ---------- search: hides the sections (or, in Appearance, the rows) that don't match ----------
  // Done on the page's own elements (the `hidden` attribute), not by re-rendering the sections: they
  // keep their state, and a key press costs one pass over the text of ~20 sections. A section
  // matches when every typed word is in its title, description or hints.
  let pageEl = $state<HTMLElement>();
  let filter = $state("");
  /** The typed words, folded, ~80 ms after the last key. */
  let needle = $state("");
  let anyShown = $state(true);
  let filterTimer: ReturnType<typeof setTimeout> | undefined;
  function onFilter(value: string) {
    filter = value;
    clearTimeout(filterTimer);
    const next = fold(value.trim()).replace(/\s+/g, " ");
    if (!next) needle = "";
    else filterTimer = setTimeout(() => (needle = next), 80);
  }
  const hits = (el: Element, words: string[]) => {
    const text = fold(el.textContent ?? "");
    return words.every((w) => text.includes(w));
  };
  function applyFilter(root: HTMLElement, text: string) {
    const words = text ? text.split(" ") : [];
    let shown = 0;
    for (const sec of Array.from(root.children)) {
      if (sec.tagName !== "SECTION" || sec.hasAttribute("data-keep")) continue;
      const rows = Array.from(sec.children).filter((c) => c.classList.contains("title-row"));
      let show = true;
      if (words.length) {
        if (rows.length > 1) {
          // A section of several settings (Appearance): each row on its own.
          show = false;
          for (const r of rows) {
            const hit = hits(r, words);
            r.toggleAttribute("hidden", !hit);
            show ||= hit;
          }
        } else show = hits(sec, words);
      } else for (const r of rows) r.removeAttribute("hidden");
      sec.toggleAttribute("hidden", !show);
      if (show) shown++;
    }
    anyShown = shown > 0;
  }
  $effect(() => {
    const el = pageEl;
    const text = needle;
    if (!el) return;
    applyFilter(el, text);
    if (!text) return;
    // A section that appears later (voice models found, a phone's settings) is filtered too.
    const watch = new MutationObserver(() => applyFilter(el, text));
    watch.observe(el, { childList: true });
    return () => watch.disconnect();
  });
  onDestroy(() => clearTimeout(filterTimer));

  /** The Sound page's settings: findable here too, each opening that page. */
  const SOUND: { title: string; about: string }[] = [
    { title: "Direct output", about: "Straight to the device, bit-perfect, exclusive mode, USB DAC" },
    { title: "Sound Check", about: "Same loudness for every song, ReplayGain, leveling" },
    { title: "Tone per song", about: "Automatic adjustments for each song" },
    { title: "Equalizer", about: "EQ, bass, treble, presets, parametric" },
    { title: "Crossfade", about: "Blend songs, gapless" },
    { title: "Headphone crossfeed", about: "Headphones, channels, stereo" },
  ];
  const soundHits = $derived.by(() => {
    if (!needle) return [];
    const words = needle.split(" ");
    return SOUND.filter((s) => {
      const text = fold(`${s.title} ${s.about} sound`);
      return words.every((w) => text.includes(w));
    });
  });

  function onFilterKey(e: KeyboardEvent) {
    if (e.key !== "Escape") return;
    // Empty the box first; a second Escape leaves it.
    if (filter) {
      e.preventDefault();
      e.stopPropagation();
      onFilter("");
    } else (e.currentTarget as HTMLInputElement).blur();
  }
</script>

<div class="page" bind:this={pageEl}>
  <h1 class="page-title">Settings</h1>

  <div class="find" data-keep>
    <Icon name="search" size={15} />
    <input
      type="search"
      placeholder="Search settings"
      aria-label="Search settings"
      value={filter}
      oninput={(e) => onFilter(e.currentTarget.value)}
      onkeydown={onFilterKey}
      spellcheck="false"
      autocomplete="off"
    />
  </div>
  {#if needle && !anyShown && !soundHits.length}
    <p class="no-match secondary" role="status">No matching settings. Try another word.</p>
  {/if}
  {#if soundHits.length}
    <section data-keep class="sound-hits">
      <h2 class="section-title">On the Sound page</h2>
      <ul>
        {#each soundHits as s (s.title)}
          <li>
            <button onclick={() => app.go({ name: "sound" })}>
              <Icon name="eq" size={18} />
              <span class="name">{s.title}</span>
              <span class="about">{s.about}</span>
              <Icon name="chevron" size={15} />
            </button>
          </li>
        {/each}
      </ul>
    </section>
  {/if}

  <section>
    <div class="title-row">
      <div>
        <h2 class="section-title">Music folders</h2>
        <p class="desc">Cadence finds FLAC, ALAC, WAV, AIFF, MP3, AAC and Ogg files in these folders.{droid ? "" : " You can also drop folders onto the window."}</p>
      </div>
      <button class="pill" onclick={addFolder}><Icon name="plus" size={15} />Add folder</button>
    </div>
    <ul class="folders">
      {#each app.folders as f (f)}
        <li>
          <!-- A song opened from another app is added on its own. -->
          <Icon name={isSong(f) ? "song" : "folder"} size={18} />
          <span class="path" title={f}>{isSong(f) ? f.split(/[\\/]/).pop() : f}</span>
          <button class="icon-btn" aria-label="Remove {f}" title="Remove from Cadence (your files stay where they are)" onclick={() => remove(f)}>
            <Icon name="trash" size={16} />
          </button>
        </li>
      {:else}
        <li class="none">No folders yet. Add one to start your library.</li>
      {/each}
    </ul>
    <div class="row">
      <span class="secondary small">{app.tracks.length} songs in {app.albums.length} albums</span>
      <button class="link small" onclick={() => api.rescan()} disabled={!!app.scan}>{app.scan ? "Looking for changes…" : "Look for changes now"}</button>
    </div>
  </section>

  <section>
    <h2 class="section-title">Sound analysis</h2>
    <p class="desc">Cadence listens to each song once (tempo, timbre, loudness and harmony) to make mixes by sound, sound radio and “sounds like” lists. It all happens on this {droid ? "phone" : "computer"}.</p>
    {#if app.sonic}
      {@const s = app.sonic}
      <div class="meter"><ProgressBar value={s.total ? s.analyzed / s.total : 0} max={s.total} now={s.analyzed} label="Songs analysed" /></div>
      <p class="hint">
        {#if s.total === 0}Nothing to analyse yet: add some music first{:else if s.running}Listening… {s.analyzed} of {s.total} songs{:else if s.analyzed >= s.total}All {s.total} songs analysed{:else}{s.analyzed} of {s.total} songs analysed{/if}{app.mixes.length ? `, ${app.mixes.length} ${app.mixes.length === 1 ? "mix" : "mixes"} on Home` : ""}.
      </p>
    {/if}
  </section>

  <section>
    <AiSettings />
  </section>

  <section>
    <div class="title-row">
      <div>
        <h2 class="section-title">Audio output</h2>
        <p class="desc">Cadence plays through your default output device.</p>
      </div>
      <button class="pill ghost" onclick={() => app.go({ name: "sound" })}><Icon name="eq" size={15} />Sound settings</button>
    </div>
    {#if out?.device}
      <dl class="facts">
        <dt>Device</dt>
        <dd>{out.device}</dd>
        <dt>Device format</dt>
        <dd>
          {khz(out.sampleRate)}, {out.channels} channels, {out.mode === "exclusive" ? `${out.bits ? `${out.bits}-bit, ` : ""}straight to the device` : `through the ${systemMixer}`}
        </dd>
        {#if src}
          <dt>Playing</dt>
          <dd>{src.codec} {src.bits ? `${src.bits}-bit/` : ""}{khz(src.sampleRate)}</dd>
        {/if}
      </dl>
      {#if out.resampling && src}
        <div class="tip">
          <Icon name="wave" size={18} />
          <p>
            Your device runs at {khz(out.sampleRate)}, so this {khz(src.sampleRate)} music is converted on the way (with a high-quality resampler).
            {#if os === "windows"}
              To play it at its own rate, open Windows Sound settings, choose {out.device}, and set its format to <b>{khz(src.sampleRate)}</b>.
            {:else if os === "mac"}
              To play it at its own rate, open Audio MIDI Setup, choose {out.device}, and set its format to <b>{khz(src.sampleRate)}</b>.
            {:else if os === "android"}
              To play it at its own rate, use a USB DAC and turn on Direct output on the Sound page.
            {:else}
              To play it at its own rate, set the format of {out.device} to <b>{khz(src.sampleRate)}</b> in your system’s sound settings, or turn on Direct output on the Sound page.
            {/if}
          </p>
        </div>
      {/if}
    {:else}
      <p class="desc">{app.status?.error ?? "No audio device found. Connect speakers or headphones and Cadence will pick them up."}</p>
    {/if}
  </section>

  <section>
    <div class="title-row">
      <div>
        <h2 class="section-title">Appearance</h2>
        <p class="desc">
          {#if app.theme === "album"}Cadence takes its colours from the album that’s playing.
          {:else if app.theme === "dark"}Cadence stays dark grey with its own violet, whatever plays.
          {:else}True black with neutral greys, whatever plays. On phones with an OLED screen it also saves battery.{/if}
        </p>
      </div>
      <Segmented
        label="Theme"
        options={[
          { value: "album", label: "Album colours" },
          { value: "dark", label: "Dark" },
          { value: "black", label: "Black" },
        ]}
        value={app.theme}
        onchange={(v) => app.setTheme(v)}
      />
    </div>
    <div class="title-row">
      <div>
        <h2 class="section-title">Waveform seek bar</h2>
        <p class="desc">
          Now Playing’s seek bar shows the shape of the song. Each song’s waveform is drawn once, in the background, when its loudness
          is measured or the first time it plays.
        </p>
        {#if app.waveformSeek}
          <p class="hint">
            {#if app.waveJob}
              {app.waveJob.paused ? "Paused at" : "Preparing"} {app.waveJob.done} of {app.waveJob.total} songs{app.waveJob.paused ? "." : "…"}
              <button class="link" onclick={() => api.waveformsPause(!app.waveJob?.paused)}>{app.waveJob.paused ? "Resume" : "Pause"}</button>
              <button class="link" onclick={() => api.waveformsStop()}>Stop</button>
            {:else}
              <button class="link small" onclick={() => api.waveformsPrepare()}>Prepare waveforms for all songs</button>
            {/if}
          </p>
        {/if}
      </div>
      <Toggle checked={app.waveformSeek} label="Waveform seek bar" onchange={(v) => app.setWaveformSeek(v)} />
    </div>
    {#if !droid}
      <div class="title-row">
        <div>
          <h2 class="section-title">Player position</h2>
          <p class="desc">
            {#if app.playerPosition === "top"}The player is the window’s top bar: buttons on the left, the song in the middle.
            {:else}The player runs along the bottom of the window: the song on the left, the buttons and seek line in the middle.{/if}
          </p>
        </div>
        <Segmented
          label="Player position"
          options={[
            { value: "top", label: "Top" },
            { value: "bottom", label: "Bottom" },
          ]}
          value={app.playerPosition}
          onchange={(v) => app.setPlayerPosition(v)}
        />
      </div>
      <div class="title-row">
        <div>
          <h2 class="section-title">Interface size</h2>
          <p class="desc">Makes text and controls larger or smaller. {MOD} + = and {MOD} + - change it from anywhere, {MOD} + 0 puts it back to 100%.</p>
        </div>
        <Segmented
          label="Interface size"
          options={ZOOM_STEPS.map((z) => ({ value: String(z), label: `${Math.round(z * 100)}%` }))}
          value={String(uiZoom.value)}
          onchange={(v) => uiZoom.set(parseFloat(v))}
        />
      </div>
    {/if}
  </section>

  {#if droid?.getPlayOnBluetooth}
    <section>
      <div class="title-row">
        <div>
          <h2 class="section-title">Play when Bluetooth connects</h2>
          <p class="desc">
            When your car, headphones or a speaker connects, carry on playing. When they disconnect, Cadence always pauses instead of
            playing through the phone’s speaker.
          </p>
        </div>
        <Toggle checked={playOnBluetooth} label="Play when Bluetooth connects" onchange={(v) => { playOnBluetooth = v; droid.setPlayOnBluetooth(v); }} />
      </div>
    </section>
  {/if}

  {#if !droid}
  <section>
    <div class="title-row">
      <div>
        <h2 class="section-title">Keep playing in the tray</h2>
        <p class="desc">When you close the window, the music keeps playing and Cadence stays in the system tray. Click the tray icon to bring it back; quit from its menu.</p>
      </div>
      <Toggle checked={closeToTray} label="Keep playing in the tray" onchange={(v) => { closeToTray = v; api.setCloseToTray(v); }} />
    </div>
  </section>

  <section>
    <div class="title-row">
      <div>
        <h2 class="section-title">Hotkeys that work in any app</h2>
        <p class="desc">
          <kbd>Ctrl</kbd> <kbd>Alt</kbd> + <kbd>Space</kbd> play or pause, <kbd>←</kbd> <kbd>→</kbd> previous and next,
          <kbd>↑</kbd> <kbd>↓</kbd> volume, <kbd>H</kbd> add the playing song to Favorites. They work while Cadence is in the tray.
          Turn them off if another program needs these keys.
        </p>
      </div>
      <Toggle checked={globalHotkeys} label="Hotkeys that work in any app" onchange={(v) => { globalHotkeys = v; api.setGlobalHotkeys(v); }} />
    </div>
  </section>
  {/if}

  <section>
    <div class="title-row">
      <div>
        <h2 class="section-title">Find lyrics online</h2>
        <p class="desc">When a song has no lyrics in the file or a .lrc next to it, look them up on LRCLIB, a free lyrics database. Only the artist, title and album are sent.</p>
      </div>
      <Toggle checked={lyricsOnline} label="Find lyrics online" onchange={(v) => { lyricsOnline = v; api.setLyricsOnline(v); }} />
    </div>
  </section>

  <section>
    <div class="title-row">
      <div>
        <h2 class="section-title">Word-by-word lyrics (AMLL)</h2>
        <p class="desc">Download a weekly index from the community AMLL TTML lyrics database and match your songs on this device. Only the matching song’s lyrics file is fetched when found.</p>
      </div>
      <Toggle checked={amllLyricsOnline} label="Word-by-word lyrics (AMLL)" onchange={(v) => { amllLyricsOnline = v; api.setAmllLyricsOnline(v); }} />
    </div>
  </section>

  {#if app.voice?.supported}
    {@const v = app.voice}
    <section>
      <div class="title-row">
        <div>
          <h2 class="section-title">Lyrics follow the singer</h2>
          <p class="desc">
            Cadence listens to a song once, separates the singing from the music, and places every word of the lyrics on the
            singing, so the karaoke highlight moves with the singer, syllable by syllable. It works for Japanese, Chinese, Korean,
            English, Indonesian and most other languages and runs on this computer in the background: for songs whose lyrics you
            open (plus the next one in the queue), or for all your songs with lyrics at once. Each song is listened to once; the
            result is kept.
          </p>
        </div>
        {#if v.installed}
          <Toggle checked={v.auto} label="Follow the singer automatically" onchange={(on) => { app.voice = { ...v, auto: on }; api.voiceSetAuto(on); }} />
        {/if}
      </div>
      {#if v.installing}
        <div class="meter"><ProgressBar value={v.installing[1] ? v.installing[0] / v.installing[1] : 0} max={v.installing[1]} now={v.installing[0]} label="Downloaded" /></div>
        <p class="hint">Downloading… {Math.round(v.installing[0] / 1e6)} of {Math.round(v.installing[1] / 1e6)} MB</p>
      {:else if v.installed}
        {@const b = v.batch}
        {#if b?.running}
          {@const part = v.job ? v.job.done / Math.max(v.job.total, 1) : 0}
          <div class="meter"><ProgressBar value={b.total ? (b.done + part) / b.total : 0} max={b.total} now={b.done} label="Songs done" /></div>
          <div class="row">
            <p class="hint">
              {#if b.preparing}Finding your songs with lyrics…{:else}
                {b.done} of {b.total} songs{v.job ? ` · now “${v.job.title}”, ${Math.round((v.job.done / Math.max(v.job.total, 1)) * 100)}%` : ""}{b.secondsLeft != null ? ` · about ${timeLeft(b.secondsLeft)} left` : ""}
              {/if}
            </p>
            <button class="link small" onclick={() => api.voiceBatchStop()}>Stop</button>
          </div>
        {:else}
          <div class="row">
            <button class="pill" onclick={() => api.voiceBatch()}><Icon name="lyrics" size={15} />Follow the singer in all songs with lyrics</button>
            <p class="hint">
              {#if b && b.total === 0}Every song with lyrics already follows the singer.
              {:else if b && b.done >= b.total}Done: {b.done - b.failed} songs follow the singer{b.failed ? `; ${b.failed} couldn’t be matched` : ""}.
              {:else if b}Stopped after {b.done} of {b.total} songs. Start again to carry on.
              {:else}Most-played first, {voiceSpeed}. You can keep listening.{/if}
            </p>
          </div>
        {/if}
        <div class="row">
          <p class="hint">{v.auto ? "On for every song whose lyrics you open." : "Off: turn it on per song with “Follow singer” under the lyrics."}</p>
          <button class="link small" onclick={async () => { await api.voiceRemove(); app.voice = await api.voiceStatus(); }} disabled={!!b?.running}>Remove the voice models</button>
        </div>
      {:else}
        <div class="row">
          <button class="pill" onclick={async () => { await api.voiceInstall(); app.voice = await api.voiceStatus(); }}>
            <Icon name="download" size={15} />Download voice models ({Math.round(v.downloadSize / 1e6)} MB)
          </button>
          <p class="hint">ONNX Runtime, the MDX-Net vocal separator and Meta’s MMS aligner, needed once.</p>
        </div>
        {#if v.error}<p class="error">{v.error}</p>{/if}
      {/if}
    </section>
  {/if}

  <section>
    <div class="title-row">
      <div>
        <h2 class="section-title">Fill in missing song info</h2>
        <p class="desc">
          When a song with no tags plays (for example a file named “Artist - Title”), find it in the iTunes or Deezer catalogue and save
          its title, artist, album, year and cover into the file. Only the file name is sent, and only matches with the same
          title and artist are used.
        </p>
      </div>
      <Toggle checked={fixTags} label="Fill in missing song info" onchange={(v) => { fixTags = v; api.setFixTagsOnline(v); }} />
    </div>
  </section>

  <section>
    <div class="title-row">
      <div>
        <h2 class="section-title">Look for new releases online</h2>
        <p class="desc">
          Once a day, when Discover opens, ask ListenBrainz which albums, EPs and singles came out lately, and show those by artists in
          your library. It needs no account, and nothing about you or your library is sent: it’s the same list everyone gets, and
          Cadence picks out your artists itself.
        </p>
      </div>
      <Toggle checked={newReleases} label="Look for new releases online" onchange={(v) => { newReleases = v; void api.setNewReleasesOnline(v); }} />
    </div>
  </section>

  <section>
    <div class="title-row">
      <div>
        <h2 class="section-title">Learn artist names online</h2>
        <p class="desc">
          Ask MusicBrainz, a free music database, what else each artist in your library is called (米津玄師 is also Kenshi Yonezu), so
          an artist written two ways is one artist, and search finds them by any name. Only artist names are sent, one about every
          second, once each. Your files aren’t changed.
        </p>
      </div>
      <Toggle checked={artistNames} label="Learn artist names online" onchange={(v) => { artistNames = v; void api.setArtistNamesOnline(v).then(loadNames); }} />
    </div>
    {#if artistNames && (app.namesJob ?? names)}
      {@const n = app.namesJob ?? names}
      <p class="hint">
        {#if n?.running}
          Checking {n.done} of {n.total} names…
          <button class="link" onclick={() => api.artistNamesPause(true).then(loadNames)}>Pause</button>
          <button class="link" onclick={() => api.artistNamesStop().then(loadNames)}>Stop</button>
        {:else if n?.paused}
          Paused{n.waiting ? `, ${n.waiting} ${n.waiting === 1 ? "name" : "names"} to go` : ""}.
          <button class="link" onclick={() => api.artistNamesPause(false).then(loadNames)}>Resume</button>
        {:else if n}
          {n.known} {n.known === 1 ? "artist" : "artists"} found{n.waiting ? `, ${n.waiting} ${n.waiting === 1 ? "name" : "names"} to check` : ""}.
          {#if n.waiting}<button class="link" onclick={() => api.artistNamesPause(false).then(loadNames)}>Check now</button>{/if}
        {/if}
      </p>
    {/if}
  </section>

  <section>
    <div class="title-row">
      <div>
        <h2 class="section-title">Skipped songs</h2>
        <p class="desc">
          Left out when an album, playlist, mix or shuffle plays. They stay in your library, and play when you pick them yourself.
        </p>
      </div>
      <button class="pill ghost" onclick={() => (app.skippedOpen = true)}><Icon name="skip" size={15} />Manage</button>
    </div>
    <div class="skip-summary">
      <button class="stat" onclick={() => (app.skippedOpen = true)}>
        <strong>{skippedCount}</strong>
        <span>{skippedCount === 1 ? "song" : "songs"} you skip</span>
      </button>
      <div class="stat rule">
        <div>
          <strong>{instrumentalCount}</strong>
          <span>instrumental {instrumentalCount === 1 ? "version" : "versions"}{app.skipInstrumentals ? ", skipped" : ""}</span>
        </div>
        <Toggle checked={app.skipInstrumentals} label="Skip instrumental versions" onchange={(v) => app.setSkipInstrumentals(v)} />
      </div>
    </div>
    <p class="hint">Instrumental, karaoke and off-vocal versions are found by their titles. Skip any other song from its menu or the ⊘ button in the player.</p>
  </section>

  <section>
    <h2 class="section-title">Scrobbling</h2>
    <p class="desc">Keep a record of what you listen to on ListenBrainz, a free and open listening history. A song counts once you’ve heard half of it or four minutes.</p>
    {#if lbUser}
      <div class="connected">
        <span class="dot"></span>
        <span>Sending your listens to ListenBrainz as <b>{lbUser}</b></span>
        <button class="pill ghost" onclick={disconnectLb}>Disconnect</button>
      </div>
      <ListenBrainzTools />
    {:else}
      <form class="connect" onsubmit={(e) => { e.preventDefault(); connectLb(); }}>
        <input class="field" type="password" bind:value={lbToken} placeholder="Paste your ListenBrainz user token" aria-label="ListenBrainz user token" autocomplete="off" />
        <button class="pill" type="submit" disabled={!lbToken.trim() || lbBusy}>{lbBusy ? "Checking…" : "Connect"}</button>
      </form>
      {#if app.listenbrainzSignedOut}<p class="error">ListenBrainz no longer accepts the saved token. Paste a token to connect again.</p>{/if}
      <p class="hint">Find your token at listenbrainz.org, under your account settings. It’s stored in {tokenStore}, not in Cadence’s files.</p>
      {#if lbError}<p class="error">{lbError}</p>{/if}
    {/if}
  </section>

  {#if onPhone}
    <section>
      <PhoneLinkSettings />
    </section>
  {:else}
    <section>
      <PhoneSyncSettings />
    </section>
  {/if}

  <!-- One title row: the search box matches the whole section (backup, restore, snapshots). -->
  <section>
    <BackupSettings />
  </section>

  <section>
    <div class="title-row">
      <div>
        <h2 class="section-title">Keyboard shortcuts</h2>
        <p class="desc">Press <kbd>?</kbd> anywhere to see them in a window, or <kbd>{MOD}</kbd> <kbd>K</kbd> to find any page or action.</p>
      </div>
      <button class="pill ghost" onclick={openHelp}><Icon name="settings" size={15} />Show shortcuts</button>
    </div>
    <dl class="keys">
      {#each shortcuts as [keys, action]}
        <dt>{#each keys as k}<kbd>{k}</kbd>{/each}</dt>
        <dd>{action}</dd>
      {/each}
    </dl>
  </section>

  <section>
    <div class="title-row">
      <div>
        <h2 class="section-title">Updates</h2>
        <p class="desc">
          Cadence {version}.
          {#if updates.phase === "checking"}Checking…
          {:else if updates.phase === "current"}You have the latest version.
          {:else if updates.phase === "downloading"}Downloading {updates.next}… {Math.round(updates.progress * 100)}%
          {:else if updates.phase === "ready"}Version {updates.next} is downloaded: restart Cadence to finish.{#if updates.message} {updates.message}{/if}
          {:else if updates.phase === "available"}Version {updates.next} is available.
          {:else if updates.phase === "error"}{updates.message}{/if}
        </p>
        <div class="update-actions">
          {#if updates.phase === "ready" || updates.phase === "available"}
            <button class="pill" disabled={updates.installing} onclick={() => updates.apply()}>{updates.phase === "ready" ? "Restart to update" : "Update"}</button>
          {:else}
            <button class="pill ghost" disabled={updates.phase === "checking" || updates.phase === "downloading"} onclick={() => updates.check()}>Check now</button>
          {/if}
        </div>
      </div>
      <Toggle checked={updates.auto} label="Update automatically" onchange={(v) => updates.setAuto(v)} />
    </div>
    <p class="hint">Checks GitHub for new versions every few hours. Updates are signed, so only genuine releases install.</p>
  </section>

  <section>
    <h2 class="section-title">About</h2>
    <p class="desc">
      Cadence {version}, a free, open-source lossless music player for your own files. Rust audio engine with ReplayGain 2.0
      leveling, a 64-bit parametric equalizer, crossfeed and high-quality resampling. Free software under the GNU GPL v3.
    </p>
    <p class="desc">
      Built on open-source projects, among them Tauri, Svelte, Symphonia, lofty, cpal, bliss-audio, kakasi and pinyin, with
      lyrics from LRCLIB and song info from the iTunes and Deezer catalogues. Written with the help of Claude, an AI assistant.
    </p>
    <div class="row about-links">
      <button class="link small" onclick={() => (showLicenses = true)}>Open-source licenses</button>
      <button class="link small" onclick={() => openUrl("https://github.com/akbarharyadi/cadence")}>Source code</button>
      <button class="link small" onclick={() => openUrl("https://github.com/akbarharyadi/cadence/issues")}>Report a problem</button>
    </div>
  </section>
  {#if showLicenses}<Licenses onclose={() => (showLicenses = false)} />{/if}
</div>

<style>
  .page {
    max-width: 1000px;
  }
  section {
    margin-top: 32px;
    padding-top: 26px;
    border-top: 1px solid var(--line);
  }
  section:first-of-type {
    border-top: 0;
    padding-top: 0;
    margin-top: 28px;
  }
  .title-row {
    display: flex;
    align-items: flex-start;
    justify-content: space-between;
    gap: 24px;
  }
  /* A setting the search box above filtered out: a row's own display would show it anyway. */
  .page :global(.title-row[hidden]) {
    display: none;
  }
  .find {
    display: flex;
    align-items: center;
    gap: 8px;
    height: 38px;
    max-width: 420px;
    padding: 0 12px;
    margin-top: 6px;
    border-radius: var(--r-sm);
    background: var(--hover);
    box-shadow: inset 0 0 0 1px var(--line);
    color: var(--text-3);
  }
  .find:focus-within {
    box-shadow: inset 0 0 0 1px var(--accent);
    color: var(--text-2);
  }
  .find input {
    flex: 1;
    min-width: 0;
    border: 0;
    outline: 0;
    background: none;
    font-size: 14px;
    user-select: text;
  }
  .find input:focus-visible {
    outline: none;
  }
  .no-match {
    margin-top: 22px;
  }
  .sound-hits ul {
    list-style: none;
    margin: 0;
    padding: 0;
  }
  .sound-hits button {
    width: 100%;
    display: flex;
    align-items: center;
    gap: 12px;
    padding: 10px 12px;
    border-radius: var(--r-sm);
    text-align: left;
    color: var(--text-2);
  }
  .sound-hits button:hover {
    background: var(--active);
    color: var(--text);
  }
  .sound-hits .name {
    color: var(--text);
    font-weight: 500;
  }
  .sound-hits .about {
    flex: 1;
    min-width: 0;
    font-size: 12.5px;
    color: var(--text-3);
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .title-row + .title-row {
    margin-top: 22px;
  }
  .desc {
    margin: 6px 0 0;
    color: var(--text-2);
    max-width: 64ch;
  }
  .skip-summary {
    display: grid;
    grid-template-columns: repeat(auto-fit, minmax(220px, 1fr));
    gap: 12px;
    margin-top: 18px;
  }
  .stat {
    display: flex;
    flex-direction: column;
    align-items: flex-start;
    gap: 2px;
    padding: 14px 16px;
    border-radius: var(--r-md);
    background: var(--hover);
    box-shadow: inset 0 0 0 1px var(--line);
    text-align: left;
  }
  button.stat:hover {
    background: var(--active);
  }
  .stat strong {
    font-family: var(--display);
    font-size: 24px;
    font-weight: 700;
    font-variant-numeric: tabular-nums;
  }
  .stat span {
    font-size: 13px;
    color: var(--text-2);
  }
  .stat.rule {
    flex-direction: row;
    align-items: center;
    justify-content: space-between;
    gap: 12px;
  }
  .stat.rule > div {
    display: flex;
    flex-direction: column;
    gap: 2px;
  }
  .folders {
    list-style: none;
    margin: 18px 0 0;
    padding: 0;
  }
  .folders li {
    display: flex;
    align-items: center;
    gap: 12px;
    padding: 8px 6px 8px 12px;
    border-radius: var(--r-sm);
    color: var(--text-3);
  }
  .folders li:hover {
    background: var(--hover);
  }
  .folders .none {
    color: var(--text-2);
  }
  .path {
    flex: 1;
    color: var(--text);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    user-select: text;
  }
  .row {
    display: flex;
    align-items: center;
    gap: 16px;
    margin-top: 10px;
    padding-left: 12px;
  }
  .small {
    font-size: 13px;
  }
  .link:disabled {
    color: var(--text-3);
    text-decoration: none;
  }
  .facts,
  .keys {
    display: grid;
    grid-template-columns: 140px 1fr;
    gap: 10px 20px;
    margin: 18px 0 0;
  }
  dt {
    color: var(--text-2);
  }
  dd {
    margin: 0;
  }
  .keys {
    grid-template-columns: 140px 1fr;
    align-items: center;
  }
  .keys dt {
    display: flex;
    gap: 5px;
  }
  kbd {
    display: inline-block;
    min-width: 26px;
    text-align: center;
    padding: 2px 7px;
    border-radius: 5px;
    background: var(--hover);
    box-shadow:
      inset 0 0 0 1px var(--line-strong),
      0 1px 0 var(--line-strong);
    color: var(--text);
    font: inherit;
    font-size: 12px;
  }
  .connected {
    display: flex;
    align-items: center;
    gap: 12px;
    margin-top: 16px;
  }
  .connected .dot {
    width: 8px;
    height: 8px;
    border-radius: 50%;
    background: var(--good);
    box-shadow: 0 0 8px var(--good);
  }
  .connected .pill {
    margin-left: auto;
  }
  .connect {
    display: flex;
    gap: 10px;
    margin-top: 16px;
    max-width: 560px;
  }
  .connect .field {
    flex: 1;
    font-size: 14px;
    padding: 8px 12px;
  }
  .meter {
    max-width: 420px;
    margin-top: 16px;
    --bar-height: 6px;
    --bar-radius: 99px;
    --bar-track: var(--surface-2);
  }
  .update-actions {
    margin-top: 12px;
  }
  .hint {
    margin: 8px 0 0;
    font-size: 12.5px;
    color: var(--text-3);
  }
  .error {
    margin: 8px 0 0;
    font-size: 13px;
    color: var(--warn);
  }
  .tip {
    display: flex;
    gap: 12px;
    margin-top: 18px;
    padding: 14px 16px;
    border-radius: var(--r-md);
    background: color-mix(in srgb, var(--accent) 9%, transparent);
    color: var(--accent);
  }
  .tip p {
    margin: 0;
    color: var(--text);
    font-size: 13px;
    line-height: 1.55;
  }
</style>
