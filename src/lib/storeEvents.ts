import { listen } from "@tauri-apps/api/event";
import { listenHere } from "./windowEvents";
import { setWindowVisible } from "./showing.svelte.js";
import { announceInterrupted } from "./backupNotice";
import {
  api,
  type ArtistNamesStatus,
  type HealthProgress,
  type JobProgress,
  type LbImportStatus,
  type Playlist,
  type Status,
  type VoiceBatch,
  type VoiceJob,
  type VoiceStatus,
  type WaveformJob,
} from "./api";
import { savedTheme, type Theme } from "./storeHelpers";
import { songLanguages } from "./songLanguages.svelte.js";

export interface StoreEventHost {
  tracks: { length: number };
  status: Status | null;
  scan: { done: number; total: number } | null;
  adding: boolean;
  identity: unknown;
  ai: unknown;
  aiReady: boolean;
  aiMixes: { length: number };
  playlists: Playlist[];
  skipped: string[];
  skipInstrumentals: boolean;
  listenbrainzSignedOut: number;
  sleepEndsAt: number | null;
  artistImages: Record<string, import("./api").ArtistImage>;
  theme: Theme;
  coverJob: JobProgress | null;
  coversFoundCount: number;
  fixAllJob: JobProgress | null;
  fixAllFoundCount: number;
  fixJobsDone: number;
  artistJob: JobProgress | null;
  healthJob: HealthProgress | null;
  backupRunning: boolean;
  namesJob: ArtistNamesStatus | null;
  lbImportJob: LbImportStatus | null;
  lyricIndexJob: { done: number; total: number } | null;
  lyricIndexAt: number;
  waveJob: WaveformJob | null;
  analysis: { done: number; total: number } | null;
  voice: VoiceStatus | null;
  voiceDone: { trackId: string; error: string; at: number } | null;
  sonic: import("./api").SonicStatus | null;
  changesVersion: number;
  applyStatus(s: Status): void;
  startedAdding(on?: boolean): void;
  searchKeysOutdated(now?: boolean): void;
  identityRun(): Promise<void>;
  identityChanged(v: unknown): void;
  loadLibrary(): Promise<void>;
  loadMarks(): Promise<void>;
  dropOwnedSuggestions(): Promise<void>;
  loadDuplicates(): Promise<void>;
  loadHealth(): Promise<void>;
  loadArtistPairsCount(): Promise<void>;
  loadAttentionPrefs(): Promise<void>;
  loadSonic(): Promise<void>;
  loadAiMixes(refresh: boolean): Promise<void>;
  loadAiNew(refresh: boolean): Promise<void>;
  historyLater(): void;
  showToast(message: string, action?: { label: string; run: () => void } | null, ms?: number): void;
  go(view: { name: "attention" }): void;
  watchPointer(): void;
}

function bindPlaybackAndLibrary(host: StoreEventHost) {
  return [
    listenHere<Omit<Status, "queue"> & { queue?: string[] }>("player-status", (e) => {
      const queue = e.payload.queue ?? host.status?.queue;
      if (queue) host.applyStatus({ ...e.payload, queue });
    }),
    listenHere<boolean>("window-visible", (e) => setWindowVisible(e.payload)),
    listen("library-changed", async () => {
      host.searchKeysOutdated();
      songLanguages.invalidate(true);
      if (!host.identity) void host.identityRun();
      await Promise.all([host.loadLibrary(), host.loadMarks()]);
      host.scan = null;
      host.startedAdding(false);
      await host.dropOwnedSuggestions();
      await Promise.all([host.loadDuplicates(), host.loadHealth(), host.loadArtistPairsCount()]);
    }),
    listen<{ done: number; total: number }>("library-progress", (e) => {
      host.scan = e.payload;
      if (host.adding) host.startedAdding(false);
    }),
    listen("library-scanned", () => {
      host.scan = null;
      host.startedAdding(false);
    }),
    listen("attention-changed", () => host.loadAttentionPrefs()),
    listen("history-changed", () => host.historyLater()),
    listen("marks-changed", () => host.loadMarks()),
    listen("song-languages-changed", () => songLanguages.invalidate(true)),
    listen("changes-changed", () => host.changesVersion++),
    listen("playlists-changed", () => api.playlists().then((p) => (host.playlists = p)).catch(() => {})),
    listen("skips-changed", () =>
      api.skips().then((s) => { if (s) { host.skipped = s.ids; host.skipInstrumentals = s.instrumentals; } }).catch(() => {}),
    ),
    listen("listenbrainz-signed-out", () => {
      host.listenbrainzSignedOut++;
      host.showToast("ListenBrainz signed you out. Connect it again in Settings to keep sending your listens.", null, 8000);
    }),
    listen<number | null>("sleep-timer", (e) => (host.sleepEndsAt = e.payload)),
    listen<number>("artist-identity-changed", (e) => {
      host.identityChanged(e.payload);
      host.searchKeysOutdated();
      songLanguages.invalidate(true);
    }),
    listen("search-keys-changed", () => host.searchKeysOutdated(true)),
  ];
}

function bindBackgroundJobs(host: StoreEventHost) {
  return [
    listen<JobProgress>("cover-job-progress", (e) => {
      host.coverJob = e.payload.running ? e.payload : null;
      host.coversFoundCount = e.payload.found ?? 0;
      if (e.payload.running) return;
      host.fixJobsDone++;
      if (e.payload.total > 0) {
        const n = e.payload.found ?? 0;
        if (n) host.showToast(`Found covers for ${n} ${n === 1 ? "album" : "albums"}: check before saving`, { label: "Check", run: () => host.go({ name: "attention" }) }, 8000);
        else host.showToast("No covers found for those albums");
      }
    }),
    listen<HealthProgress>("health-progress", (e) => (host.healthJob = e.payload.running ? e.payload : null)),
    listen<{ running: boolean }>("backup-progress", (e) => (host.backupRunning = !!e.payload?.running)),
    listen("health-done", () => host.loadHealth()),
    listen<JobProgress>("fix-all-progress", (e) => {
      host.fixAllJob = e.payload.running ? e.payload : null;
      host.fixAllFoundCount = e.payload.found ?? 0;
      if (e.payload.running) return;
      host.fixJobsDone++;
      if (e.payload.total > 0) {
        const n = e.payload.found ?? 0;
        if (n) host.showToast(`Found the info of ${n} ${n === 1 ? "song" : "songs"}: check before saving`, { label: "Check", run: () => host.go({ name: "attention" }) }, 8000);
        else host.showToast("None of the songs without info were found in the catalogues");
      }
    }),
    listen<JobProgress>("artist-check-progress", (e) => {
      host.artistJob = e.payload.running ? e.payload : null;
      if (e.payload.running) return;
      host.fixJobsDone++;
      host.loadArtistPairsCount();
    }),
    listen<ArtistNamesStatus>("artist-names-progress", (e) => (host.namesJob = e.payload?.running ? e.payload : null)),
    listen<LbImportStatus>("listenbrainz-import-progress", (e) => (host.lbImportJob = e.payload?.phase === "scanning" ? e.payload : null)),
    listen<{ done: number; total: number; running: boolean }>("lyric-index-progress", (e) => (host.lyricIndexJob = e.payload?.running && e.payload.total > 0 ? e.payload : null)),
    listen("lyric-index-ready", () => (host.lyricIndexAt = Date.now())),
    listen<WaveformJob>("waveform-progress", (e) => (host.waveJob = e.payload?.running ? e.payload : null)),
    listen<{ done: number; total: number }>("analysis-progress", (e) => {
      host.analysis = e.payload.done >= e.payload.total ? null : e.payload;
    }),
    listen<VoiceJob>("voice-progress", (e) => { if (host.voice) host.voice = { ...host.voice, job: e.payload }; }),
    listen<{ trackId: string; error: string }>("voice-done", (e) => {
      if (host.voice) host.voice = { ...host.voice, job: null };
      host.voiceDone = { ...e.payload, at: Date.now() };
    }),
    listen<VoiceBatch | null>("voice-batch", (e) => { if (host.voice) host.voice = { ...host.voice, batch: e.payload }; }),
    listen<[number, number]>("voice-install", async (e) => {
      const [done, total] = e.payload;
      if (total && host.voice) host.voice = { ...host.voice, installing: [done, total] };
      else host.voice = await api.voiceStatus();
    }),
    listen<{ done: number; total: number }>("sonic-progress", (e) => {
      const { done, total } = e.payload;
      if (done >= total) void host.loadSonic();
      else if (host.sonic) host.sonic = { ...host.sonic, analyzed: host.sonic.total - total + done, running: true };
    }),
  ];
}

export async function bindAllEvents(host: StoreEventHost) {
  await Promise.all([...bindPlaybackAndLibrary(host), ...bindBackgroundJobs(host)]);
}

export function loadStartupExtras(host: StoreEventHost) {
  void host.loadSonic();
  api.voiceStatus().then((v) => { if (v) host.voice = v; }).catch(() => {});
  api.aiSettings().then((a) => {
    if (!a) return;
    host.ai = a;
    if (host.tracks.length >= 8 && !host.aiMixes.length) void host.loadAiMixes(false);
    if (host.aiReady) void host.loadAiNew(false);
  }).catch(() => {});
  api.artistImages().then((m) => { if (m) host.artistImages = m; }).catch(() => {});
  window.addEventListener("storage", (e) => e.key === "cadence-theme" && (host.theme = savedTheme()));
  host.watchPointer();
  void host.loadMarks();
  api.sleepTimer().then((t) => (host.sleepEndsAt = t)).catch(() => {});
  api.backupInfo().then((b) => {
    if (b?.running) host.backupRunning = true;
    announceInterrupted(b, (m) => host.showToast(m, null, 12000));
  }).catch(() => {});
  api.skips().then((s) => {
    if (!s) return;
    host.skipped = s.ids;
    host.skipInstrumentals = s.instrumentals;
  }).catch(() => {});
}
