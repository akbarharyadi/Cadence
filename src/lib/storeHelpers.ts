import { flushSync, tick } from "svelte";
import { db, khz, type Album, type ArtistGroup, type AttentionState, type DupGroup, type HealthReport, type Status, type Track } from "./api";
import { findSplitAlbums, type SplitAlbum } from "./attentionSplits";

export type { SplitAlbum };

/**
 * One request at a time: calls while one runs ask for exactly one more run after it (never
 * several), and all of them get the promise of the run that covers them. The last run's error,
 * if it failed, is passed on.
 */
export function coalesced(run: () => Promise<void>): () => Promise<void> {
  let current: Promise<void> | null = null;
  let again = false;
  return () => {
    if (current) {
      again = true;
      return current;
    }
    current = (async () => {
      try {
        let failed = false;
        let error: unknown;
        do {
          again = false;
          try {
            await run();
            failed = false;
          } catch (e) {
            failed = true;
            error = e;
          }
        } while (again);
        if (failed) throw error;
      } finally {
        current = null;
      }
    })();
    return current;
  };
}

/** What the Android app offers the page (see MainActivity.Bridge). */
export interface AndroidBridge {
  update(json: string): void;
  installApk(path: string): string;
  hasMusicPermission(): boolean;
  requestMusicPermission(): void;
  getPlayOnBluetooth(): boolean;
  setPlayOnBluetooth(on: boolean): void;
  setBackground?(color: string): void;
  storageVolumes?(): string;
  takeOpenedFile?(): string;
  takePairLink?(): string;
  syncProgress?(running: boolean, text: string, done: number, total: number): void;
  isChargingOnWifi?(): boolean;
}

export type Theme = "album" | "dark" | "black";
export type PlayerPosition = "top" | "bottom";
export const DEFAULT_ACCENT = "#8b7cff";
export const DEFAULT_TINT = "#1b1c33";

let transitions = 0;

export function savedPlayerPosition(): PlayerPosition {
  return typeof localStorage !== "undefined" && localStorage.getItem("cadence-player-position") === "bottom" ? "bottom" : "top";
}

export function savedTheme(): Theme {
  const t = typeof localStorage === "undefined" ? null : localStorage.getItem("cadence-theme");
  return t === "dark" || t === "black" ? t : "album";
}

export const systemMixer = (() => {
  const ua = typeof navigator === "undefined" ? "" : navigator.userAgent;
  if (ua.includes("Windows")) return "Windows mixer";
  if (ua.includes("Android")) return "Android mixer";
  if (ua.includes("Mac OS")) return "macOS mixer";
  return "system mixer";
})();

export function android(): AndroidBridge | undefined {
  return typeof window === "undefined" ? undefined : (window as unknown as { CadenceAndroid?: AndroidBridge }).CadenceAndroid;
}

export function sameView(a: unknown, b: unknown): boolean {
  try {
    return JSON.stringify(a) === JSON.stringify(b);
  } catch {
    return false;
  }
}

export function contentScroll(): number {
  return (typeof document !== "undefined" && document.querySelector<HTMLElement>(".content")?.scrollTop) || 0;
}

/** Runs a view change inside a view transition (app.css) when motion is allowed. */
export function animateTransition(kind: "forward" | "back" | "tab", change: () => void, after?: () => void) {
  const doc = document as Document & { startViewTransition?: (cb: () => void) => unknown };
  if (!doc.startViewTransition || matchMedia("(prefers-reduced-motion: reduce)").matches || document.documentElement.classList.contains("phone")) {
    change();
    if (after) tick().then(after);
    return;
  }
  const root = document.documentElement;
  root.dataset.nav = kind;
  const run = ++transitions;
  const t = doc.startViewTransition(() => {
    flushSync(change);
    after?.();
  }) as { finished?: Promise<void> } | undefined;
  t?.finished?.finally(() => {
    if (run === transitions) delete root.dataset.nav;
  });
}

export function trackLabel(tracks: Track[], quoted = false) {
  if (tracks.length !== 1) return `${tracks.length} songs`;
  return quoted ? `“${tracks[0].title}”` : tracks[0].title;
}

export interface ArtistEntry {
  name: string;
  albums: Album[];
  trackCount: number;
  also?: string[];
}

export function mergeSpellings(entries: ArtistEntry[], groupOf: Map<string, ArtistGroup>): ArtistEntry[] {
  if (!groupOf.size) return entries;
  const out: ArtistEntry[] = [];
  const byGroup = new Map<ArtistGroup, ArtistEntry[]>();
  for (const e of entries) {
    const g = groupOf.get(e.name.toLowerCase());
    if (!g) out.push(e);
    else byGroup.set(g, [...(byGroup.get(g) ?? []), e]);
  }
  for (const [g, list] of byGroup) {
    const rank = (n: string) => {
      const i = g.names.findIndex((x) => x.toLowerCase() === n.toLowerCase());
      return i < 0 ? Infinity : i;
    };
    const best = [...list].sort((a, b) => b.trackCount - a.trackCount || rank(a.name) - rank(b.name))[0];
    const seen = new Set<string>();
    const albums: Album[] = [];
    for (const e of list) for (const al of e.albums) if (!seen.has(al.id)) (seen.add(al.id), albums.push(al));
    const also: string[] = [];
    for (const n of g.names) {
      const k = n.toLowerCase();
      if (k !== best.name.toLowerCase() && !also.some((x) => x.toLowerCase() === k)) also.push(n);
    }
    out.push({ name: best.name, albums, trackCount: albums.reduce((s, a) => s + a.trackIds.length, 0), also });
  }
  return out;
}

export function isInstrumental(title: string): boolean {
  const t = title.toLowerCase();
  return ["instrumental", "off vocal", "off-vocal", "offvocal", "karaoke", "backing track", "(inst", "[inst", "- inst", "inst.)", "inst.]"].some((w) => t.includes(w));
}

export function shuffled<T>(list: T[]): T[] {
  const a = [...list];
  for (let i = a.length - 1; i > 0; i--) {
    const j = Math.floor(Math.random() * (i + 1));
    [a[i], a[j]] = [a[j], a[i]];
  }
  return a;
}

export interface SignalPath {
  tier: "bitperfect" | "lossless" | "enhanced";
  label: string;
  steps: string[];
}

export function buildSignalPath(s: Status | null, vocalCut: number): SignalPath | null {
  const o = s?.output;
  const src = s?.source;
  if (!s || !o?.device || !src) return null;
  const steps: string[] = [];
  if (o.leveling != null && o.leveling !== 0) steps.push(`Leveling ${db(o.leveling)}`);
  if (vocalCut) steps.push(`Vocals ${Math.round((1 - vocalCut) * 100)}%`);
  if (o.tone) steps.push(o.tone.smart ? "Smart EQ" : "Loudness compensation");
  if (o.eq) steps.push(o.eqHeadroom < 0 ? `EQ (pre-amp ${db(o.eqHeadroom)})` : "EQ");
  if (o.crossfeed) steps.push("Crossfeed");
  if (o.remixing) steps.push(`${src.channels} → ${o.channels} channels`);
  if (o.resampling) steps.push(`${khz(src.sampleRate)} → ${khz(o.sampleRate)}`);
  if (s.volume < 1) steps.push(`Volume ${Math.round(Math.sqrt(s.volume) * 100)}%`);
  if (o.deviceVolumeDb != null) steps.push(`DAC volume ${db(o.deviceVolumeDb)}`);
  if (o.bitPerfect) return { tier: "bitperfect", label: "Bit-perfect", steps };
  const mixer = systemMixer[0].toUpperCase() + systemMixer.slice(1);
  if (o.unaltered) return { tier: "lossless", label: "Lossless", steps: ["Unaltered by Cadence", ...(o.mode === "shared" ? [mixer] : [])] };
  return { tier: "enhanced", label: "Enhanced", steps: [...steps, ...(o.mode === "shared" ? [mixer] : [])] };
}

export function computeAttention(tracks: Track[], albums: Album[], trackById: Map<string, Track>, needsInfo: (t: Track) => boolean) {
  const untagged = tracks.filter(needsInfo);
  const splits = findSplitAlbums(tracks, needsInfo);
  const real = albums.filter((a) => a.artist !== "Unknown Artist");
  const incomplete: { album: Album; missing: number[] }[] = [];
  for (const a of real) {
    const discs = new Map<number, Set<number>>();
    for (const id of a.trackIds) {
      const t = trackById.get(id);
      if (!t?.trackNo || t.cue) continue;
      const d = t.discNo ?? 1;
      (discs.get(d) ?? discs.set(d, new Set()).get(d)!).add(t.trackNo);
    }
    const missing: number[] = [];
    for (const nos of discs.values()) {
      const top = Math.max(...nos);
      if (nos.size < 3 || top > 99) continue;
      const gaps = Array.from({ length: top }, (_, i) => i + 1).filter((n) => !nos.has(n));
      if (gaps.length && gaps.length <= top / 2) missing.push(...gaps);
    }
    if (missing.length) incomplete.push({ album: a, missing });
  }
  return { splits, untagged, coverless: real.filter((a) => !a.art), noYear: real.filter((a) => !a.year), noGenre: real.filter((a) => !a.genre.trim()), incomplete };
}

export function computeIssues(
  prefs: AttentionState,
  ignoredSet: Set<string>,
  attention: ReturnType<typeof computeAttention>,
  health: HealthReport | null,
  duplicates: DupGroup[],
  trackById: Map<string, Track>,
) {
  const hidden = new Set(prefs.hidden);
  const keep = <T,>(kind: string, items: T[], key: (x: T) => string) => (hidden.has(kind) ? [] : items.filter((x) => !ignoredSet.has(`${kind}|${key(x)}`)));
  const damaged = keep("damaged", (health?.integrity ?? []).filter((r) => trackById.has(r.id)), (r) => r.id);
  const copies = keep("copies", duplicates, (g) => g.songs.find((s) => !s.keep)?.id ?? g.songs[0].id);
  const copyIds = new Set(duplicates.filter((g) => g.kind === "untagged").flatMap((g) => g.songs.filter((s) => !s.keep).map((s) => s.id)));
  const untagged = keep("untagged", attention.untagged.filter((t) => !copyIds.has(t.id)), (t) => t.id);
  const splits = keep("splits", attention.splits, (s) => s.key);
  const quality = keep("quality", (health?.quality ?? []).filter((r) => trackById.has(r.id)), (r) => r.id);
  return {
    damaged,
    copies,
    splits,
    untagged,
    quality,
    covers: keep("covers", attention.coverless, (x) => x.id),
    incomplete: keep("incomplete", attention.incomplete, (x) => x.album.id),
    year: keep("year", attention.noYear, (x) => x.id),
    genre: keep("genre", attention.noGenre, (x) => x.id),
    hidden,
  };
}
