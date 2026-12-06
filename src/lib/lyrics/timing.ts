import type { LyricLine, Track, TranslateLang } from "#lib/api.js";

export interface Piece {
  text: string;
  start: number;
  end: number;
}

export const LANG_NAMES: Record<TranslateLang, string> = {
  en: "English",
  id: "Indonesian",
  ja: "Japanese",
  ko: "Korean",
  zh: "Chinese",
};

export const CREDIT_LABELS: Record<string, string> = {
  embedded: "Lyrics from the song’s file",
  file: "Lyrics from a .lrc file",
  lrclib: "Lyrics from LRCLIB",
  amll: "Word-by-word lyrics from AMLL",
  pasted: "Lyrics you pasted",
  ai: "Lyrics found by the AI DJ",
};

const OFFSETS = "cadence-lyric-offsets";

export const isTranslateLang = (s: string | null): s is TranslateLang => !!s && s in LANG_NAMES;

export function systemLang(): TranslateLang {
  const n = (typeof navigator !== "undefined" ? navigator.language : "en").toLowerCase();
  if (n.startsWith("id") || n.startsWith("in")) return "id";
  for (const c of ["ja", "ko", "zh"] as const) if (n.startsWith(c)) return c;
  return "en";
}

export function detectRomanName(allText: string): string {
  if (/[\u3040-\u30ff]/.test(allText)) return "Romaji";
  if (/[\uac00-\ud7a3]/.test(allText)) return "Romanization";
  if (/[\u3400-\u9fff]/.test(allText)) return "Pinyin";
  return "";
}

export function detectRubyName(romanName: string, allText: string): string {
  if (romanName === "Romaji") return /[㐀-鿿]/.test(allText) ? "Furigana" : "";
  return romanName === "Pinyin" ? "Pinyin above" : "";
}

export function readLyricOffsets(): Record<string, number> {
  if (typeof localStorage === "undefined") return {};
  try {
    return JSON.parse(localStorage.getItem(OFFSETS) ?? "{}");
  } catch {
    return {};
  }
}

export function nudgeOffset(key: string, current: number, by: number): number {
  const next = by === 0 ? 0 : Math.round((current + by) * 100) / 100;
  if (typeof localStorage !== "undefined") {
    const all = readLyricOffsets();
    if (next) all[key] = next;
    else delete all[key];
    localStorage.setItem(OFFSETS, JSON.stringify(all));
  }
  return next;
}

/** Index of the line being sung (slightly early, so the eye gets there in time). */
export function activeLineIndex(lines: readonly LyricLine[], pos: number): number {
  const t = pos + 0.25;
  let i = -1;
  for (let k = 0; k < lines.length && lines[k].time <= t; k++) i = k;
  return i;
}

/** Splits after every whitespace character ("a b" -> "a ", "b"); avoids lookbehind for older WebKit. */
export function splitAfterSpace(text: string): string[] {
  return text.match(/[^\s]*\s|[^\s]+$/g) ?? [text];
}

/** Splits a timed line into sweep pieces (word timings when present, else estimated by character length). */
export function pieces(line: LyricLine, next: LyricLine | undefined): Piece[] {
  if (line.words?.length) {
    return line.words.map((w, i) => ({
      text: w.text,
      start: w.time,
      end: w.end ?? line.words![i + 1]?.time ?? Math.min(next?.time ?? w.time + 1, w.time + 1.5),
    }));
  }
  const parts = /\s/.test(line.text) ? splitAfterSpace(line.text) : [...line.text];
  const chars = parts.reduce((n, p) => n + p.trim().length, 0) || 1;
  const cjk = (line.text.match(/[\u3040-\u30ff\u3400-\u9fff\uac00-\ud7a3]/g) ?? []).length;
  const quick = Math.max(1.2, cjk * 0.33 + (chars - cjk) * 0.07);
  const gap = next ? next.time - line.time : Infinity;
  const span = Math.max(0.3, gap <= quick * 5 + 1 ? gap - 0.25 : quick * 1.8);
  let t = line.time;
  return parts.map((p) => {
    const d = (span * Math.max(p.trim().length, 0.5)) / chars;
    const piece = { text: p, start: t, end: t + d };
    t += d;
    return piece;
  });
}

export const pieceProgress = (p: Piece, pos: number): number =>
  Math.min(1, Math.max(0, (pos + 0.1 - p.start) / (p.end - p.start)));

export function lineFillProgress(sweep: readonly Piece[], pos: number): number {
  let total = 0;
  let done = 0;
  for (const p of sweep) {
    const n = p.text.trim().length || 0.5;
    total += n;
    done += n * pieceProgress(p, pos);
  }
  return total ? done / total : 0;
}

export function romanWords(text: string): { text: string; from: number; to: number }[] {
  const words = splitAfterSpace(text);
  const total = words.reduce((n, w) => n + w.trim().length, 0) || 1;
  let at = 0;
  return words.map((w) => {
    const from = at / total;
    at += w.trim().length;
    return { text: w, from, to: at / total };
  });
}

export const wordFillProgress = (w: { from: number; to: number }, lineFill: number): number =>
  Math.min(1, Math.max(0, (lineFill - w.from) / Math.max(w.to - w.from, 0.001))) * 100;

export function buildSearchQuery(track: Track | undefined) {
  if (!track) return { title: "", artist: "", album: "" };
  const title = track.title.split(/[(\[（【]/)[0].trim();
  const latin = title.replace(/[^\x00-\x7F]/g, "").trim();
  return {
    title: latin.replace(/[^A-Za-z0-9]/g, "").length >= 2 ? latin : title,
    artist: track.artist ?? "",
    album: track.album ?? "",
  };
}

export const isInstrumentalTitle = (title: string): boolean =>
  /\b(instrumental|inst\.?|off[ -]?vocal|karaoke)\b/i.test(title);

export function formatCredit(source: string | undefined, instrumental: boolean): string {
  return [
    instrumental ? "An instrumental: the sung version’s lyrics, to sing along" : "",
    CREDIT_LABELS[source ?? ""] ?? "",
  ]
    .filter(Boolean)
    .join(" · ");
}
