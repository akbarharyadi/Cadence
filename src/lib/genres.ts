// Localized and punctuation-variant genre key unification (mirrors src-tauri/src/mixes/genres.rs).

const ALIASES: Record<string, string> = {
  アニメ: "anime",
  anime: "anime",
  サウンドトラック: "soundtrack",
  soundtracks: "soundtrack",
  soundtrack: "soundtrack",
  ost: "soundtrack",
  テレビゲーム: "videogame",
  ゲーム: "videogame",
  videogame: "videogame",
  videogames: "videogame",
  game: "videogame",
  games: "videogame",
  jpop: "jpop",
  japanesepop: "jpop",
  jrock: "jrock",
  japaneserock: "jrock",
  kpop: "kpop",
  koreanpop: "kpop",
  altrock: "alternativerock",
  alternativerock: "alternativerock",
  poprock: "poprock",
};

function foldGenre(raw: string): string {
  return raw
    .normalize("NFKC")
    .replace(/[\u00C0-\u024F]/g, (c) => c.normalize("NFKD").replace(/\p{M}/gu, ""))
    .toLowerCase()
    .replace(/[^\p{L}\p{N}]+/gu, "");
}

/** Canonical genre key unifying localized Japanese, plural, and hyphen/space variants. */
export function canonicalGenreKey(raw: string): string {
  const f = foldGenre(raw);
  return ALIASES[f] ?? f;
}

/** Matches a song's genre tag against a smart-playlist genre rule, respecting localized aliases. */
export function genreMatches(trackGenre: string, query: string, op: "contains" | "notContains" | "is"): boolean {
  const rawTrack = trackGenre.toLowerCase();
  const rawQuery = query.trim().toLowerCase();
  const qKey = canonicalGenreKey(query);
  const parts = trackGenre
    .split(/[;/,|]/)
    .map((s) => s.trim())
    .filter(Boolean);
  const keys = parts.map(canonicalGenreKey).filter(Boolean);

  if (op === "is") {
    return rawTrack === rawQuery || (!!qKey && keys.some((k) => k === qKey));
  }
  const hit = rawTrack.includes(rawQuery) || (!!qKey && keys.some((k) => k === qKey || k.includes(qKey)));
  return op === "notContains" ? !hit : hit;
}
