import type { Track } from "./api";

/** One album-artist / album-title variant of a split album. */
export interface SplitVariant {
  albumArtist: string;
  album: string;
  tracks: Track[];
}

/** One album (same folder or same artist+title across punctuation) shown as several albums. */
export interface SplitAlbum {
  key: string;
  album: string;
  folder: string;
  /** True when variants also differ in album title punctuation/casing. */
  albumVaries: boolean;
  /** Each variant the songs are under, most songs first. */
  variants: SplitVariant[];
}

const fold = (s: string) => s.normalize("NFKD").replace(/\p{M}/gu, "").toLowerCase().trim();

/** Folds an album title ignoring punctuation and parentheses so edition variants group together. */
export function foldAlbumKey(album: string): string {
  return album
    .normalize("NFKD")
    .replace(/\p{M}/gu, "")
    .toLowerCase()
    .replace(/[^\p{L}\p{N}]+/gu, " ")
    .trim();
}

const folderOf = (path: string) => path.replace(/[\\/][^\\/]*$/, "");

function toSplitAlbum(key: string, tracks: Track[]): SplitAlbum {
  const by = new Map<string, SplitVariant>();
  for (const t of tracks) {
    const k = `${t.albumArtist}\0${t.album}`;
    const existing = by.get(k);
    if (existing) existing.tracks.push(t);
    else by.set(k, { albumArtist: t.albumArtist, album: t.album, tracks: [t] });
  }
  const variants = [...by.values()].sort((a, b) => b.tracks.length - a.tracks.length);
  const albumVaries = new Set(variants.map((v) => v.album)).size > 1;
  return {
    key,
    album: variants[0].album,
    folder: folderOf(tracks[0].path),
    albumVaries,
    variants,
  };
}

/** Finds albums split across multiple albumIds in the same folder or across title/case differences. */
export function findSplitAlbums(tracks: Track[], needsInfo: (t: Track) => boolean): SplitAlbum[] {
  const folderGroups = new Map<string, Track[]>();
  const eligible: Track[] = [];
  for (const t of tracks) {
    if (needsInfo(t) || !t.album.trim()) continue;
    eligible.push(t);
    const key = `${folderOf(t.path)}|${foldAlbumKey(t.album)}`;
    const g = folderGroups.get(key);
    if (g) g.push(t);
    else folderGroups.set(key, [t]);
  }

  const splits: SplitAlbum[] = [];
  const claimedAlbums = new Set<string>();
  for (const [key, group] of folderGroups) {
    const ids = new Set(group.map((t) => t.albumId));
    if (ids.size < 2) continue;
    for (const id of ids) claimedAlbums.add(id);
    splits.push(toSplitAlbum(key, group));
  }

  const titleGroups = new Map<string, Track[]>();
  for (const t of eligible) {
    if (claimedAlbums.has(t.albumId)) continue;
    const artistKey = fold(t.albumArtist);
    if (!artistKey || artistKey === "unknown artist" || artistKey === "various artists") continue;
    const key = `title|${artistKey}|${foldAlbumKey(t.album)}`;
    const g = titleGroups.get(key);
    if (g) g.push(t);
    else titleGroups.set(key, [t]);
  }
  for (const [key, group] of titleGroups) {
    if (new Set(group.map((t) => t.albumId)).size < 2) continue;
    const differs = new Set(group.map((t) => t.album)).size > 1 || new Set(group.map((t) => t.albumArtist)).size > 1;
    if (!differs) continue;
    splits.push(toSplitAlbum(key, group));
  }

  splits.sort((a, b) => a.album.localeCompare(b.album));
  return splits;
}
