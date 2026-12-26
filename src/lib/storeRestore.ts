import { api, type AiSettings, type ArtistImage, type AttentionState, type DspSettings, type HistoryStats, type Mark, type Playlist, type Snapshot, type Status, type VoiceStatus } from "./api";
import { songLanguages } from "./songLanguages.svelte.js";

export interface RestoreHost {
  tracks: { length: number };
  folders: string[];
  listening: HistoryStats | null;
  playlists: Playlist[];
  marks: Record<string, Mark>;
  skipped: string[];
  skipInstrumentals: boolean;
  ai: { settings: AiSettings; hasKey: boolean; ready?: boolean } | null;
  artistImages: Record<string, ArtistImage>;
  sleepEndsAt: number | null;
  attentionPrefs: AttentionState;
  dsp: DspSettings | null;
  dspStale: boolean;
  dspSeq: number;
  voice: VoiceStatus | null;
  aiMixes: { length: number };
  restored: number;
  clearPendingDsp(): void;
  setLibrary(lib: Snapshot | null | undefined): void;
  applyStatus(s: Status): void;
  identityRun(): Promise<void>;
  searchKeysOutdated(): void;
  loadDuplicates(): Promise<void>;
  loadHealth(): Promise<void>;
  loadArtistPairsCount(): Promise<void>;
  loadAiMixes(refresh: boolean): Promise<void>;
}

export async function runReloadAfterRestore(host: RestoreHost) {
  host.clearPendingDsp();
  const dspSeq = ++host.dspSeq;
  const get = <T,>(p: Promise<T>): Promise<T | undefined> => p.then((v) => v ?? undefined, () => undefined);
  const [lib, folders, status, dsp, history, playlists, marks, skips, ai, images, sleep, prefs] = await Promise.all([
    get(api.library()),
    get(api.folders()),
    get(api.status()),
    get(api.dsp()),
    get(api.history()),
    get(api.playlists()),
    get(api.marks()),
    get(api.skips()),
    get(api.aiSettings()),
    get(api.artistImages()),
    get(api.sleepTimer()),
    get(api.attentionState()),
  ]);
  if (lib && Array.isArray(lib.tracks) && Array.isArray(lib.albums)) host.setLibrary(lib);
  if (Array.isArray(folders)) host.folders = folders;
  if (history) host.listening = history;
  if (Array.isArray(playlists)) host.playlists = playlists;
  if (marks) host.marks = marks;
  if (skips) {
    host.skipped = Array.isArray(skips.ids) ? skips.ids : [];
    host.skipInstrumentals = !!skips.instrumentals;
  }
  if (ai) host.ai = ai;
  if (images) host.artistImages = images;
  host.sleepEndsAt = sleep ?? null;
  if (prefs) host.attentionPrefs = prefs;
  if (dsp && dspSeq === host.dspSeq) {
    host.dsp = dsp;
    host.dspStale = false;
  }
  if (status && Array.isArray(status.queue)) host.applyStatus(status);
  void host.identityRun();
  host.searchKeysOutdated();
  songLanguages.invalidate(true);
  api.voiceStatus().then((v) => v && (host.voice = v)).catch(() => {});
  host.loadDuplicates().catch(() => {});
  host.loadHealth().catch(() => {});
  host.loadArtistPairsCount().catch(() => {});
  if (host.tracks.length >= 8 && !host.aiMixes.length) void host.loadAiMixes(false);
  host.restored++;
}
