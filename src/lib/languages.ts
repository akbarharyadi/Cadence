// Song languages: labels, counts, smart-playlist drafts, and search synonyms.
import type { Playlist, Track } from "./api";
import type { Smart } from "./smart";

export type LangCode = "en" | "ja" | "zh" | "ko" | "id" | "ms" | "unknown";

export const KNOWN_LANGUAGES: { code: Exclude<LangCode, "unknown">; label: string }[] = [
  { code: "en", label: "English" },
  { code: "ja", label: "Japanese" },
  { code: "zh", label: "Chinese" },
  { code: "ko", label: "Korean" },
  { code: "id", label: "Indonesian" },
  { code: "ms", label: "Malay" },
];

export const LANGUAGES: { code: LangCode; label: string }[] = [
  ...KNOWN_LANGUAGES,
  { code: "unknown", label: "Unknown" },
];

export const LANGUAGE_OPTIONS: { value: LangCode; label: string }[] = LANGUAGES.map((l) => ({
  value: l.code,
  label: l.label,
}));

export const LANGUAGE_WORDS: Record<Exclude<LangCode, "unknown">, string> = {
  ja: "japanese jap jp jpop jrock anime",
  zh: "chinese mandarin cantonese cpop mandopop cantopop",
  ko: "korean kpop kr",
  en: "english eng",
  id: "indonesian indo bahasa",
  ms: "malay melayu",
};

const LABEL_BY_CODE = new Map<string, string>(LANGUAGES.map((l) => [l.code, l.label]));
const ORDER_BY_CODE = new Map<string, number>(KNOWN_LANGUAGES.map((l, i) => [l.code, i]));

export function langLabel(code: string): string {
  return LABEL_BY_CODE.get(code) ?? "Unknown";
}

export function langOf(trackId: string, langs: Record<string, string> | null | undefined): LangCode {
  const code = langs?.[trackId];
  return code && LABEL_BY_CODE.has(code) ? (code as LangCode) : "unknown";
}

/** One pass over `tracks`: known languages sorted by count desc (tie-broken by standard order),
 *  with Unknown at the end when present. Returns `[]` while languages aren't loaded yet. */
export function languageCounts(
  tracks: Track[],
  langs: Record<string, string> | null | undefined,
): { code: LangCode; label: string; count: number }[] {
  if (!langs) return [];
  const counts = new Map<LangCode, number>();
  for (const t of tracks) {
    const code = langOf(t.id, langs);
    counts.set(code, (counts.get(code) ?? 0) + 1);
  }
  const known = KNOWN_LANGUAGES.filter((l) => (counts.get(l.code) ?? 0) > 0)
    .map((l) => ({ code: l.code as LangCode, label: l.label, count: counts.get(l.code) ?? 0 }))
    .sort((a, b) => b.count - a.count || (ORDER_BY_CODE.get(a.code) ?? 0) - (ORDER_BY_CODE.get(b.code) ?? 0));
  const unknown = counts.get("unknown") ?? 0;
  if (unknown > 0) known.push({ code: "unknown", label: "Unknown", count: unknown });
  return known;
}

export function smartUsesLanguage(smart: Smart | null | undefined): boolean {
  return !!smart?.rules?.some((r) => r.field === "language" && r.value.trim() !== "");
}

export function languageSmartPlaylist(code: LangCode): Playlist {
  return {
    id: "",
    name: code === "unknown" ? "Unknown language" : `${langLabel(code)} songs`,
    trackIds: [],
    smart: {
      match: "all",
      rules: [{ field: "language", op: "is", value: code }],
      limit: 0,
      sort: "title",
    },
    created: 0,
    updated: 0,
  };
}
