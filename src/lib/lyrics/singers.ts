import type { LyricLine, Lyrics } from "#lib/api.js";

/** Each singer's colour (r, g, b): the first stays white; lines sung together are lavender. */
export const SINGER_COLORS = [
  "255, 255, 255",
  "255, 158, 207",
  "130, 210, 255",
  "255, 210, 120",
  "165, 235, 165",
  "255, 170, 140",
  "200, 170, 255",
];

export const TOGETHER = "205, 185, 255";

export function singerName(lyrics: Lyrics | null, i: number): string {
  const name = lyrics?.singers?.[i];
  if (name) return name;
  if (lyrics?.singersFrom === "voice") return i === 0 ? "Lower voice" : "Higher voice";
  return `Singer ${i + 1}`;
}

export function singerColor(line: LyricLine, singersOn: boolean): string {
  const s = line.singers ?? [];
  if (!singersOn || !s.length) return SINGER_COLORS[0];
  return s.length > 1 ? TOGETHER : SINGER_COLORS[s[0] % SINGER_COLORS.length];
}

/** Quarter tint of the singer's colour so un-sung lines remain readable on any album theme. */
export function tintRgb(rgb: string): string {
  return rgb
    .split(",")
    .map((c) => Math.round(255 * 0.75 + +c * 0.25))
    .join(", ");
}

/** Labels to display above lines, only when the active singer changes. */
export function computeSingerLabels(lyrics: Lyrics | null, singersOn: boolean): string[] {
  const out: string[] = [];
  let last = "";
  for (const line of lyrics?.synced ?? []) {
    const s = line.singers ?? [];
    const key = s.join(",");
    if (!singersOn || !line.text || !s.length || key === last) {
      out.push("");
      if (line.text && s.length) last = key;
      continue;
    }
    last = key;
    const all = s.length > 1 && s.length === (lyrics?.singers?.length ?? 0);
    const named = s.every((k) => !!lyrics?.singers?.[k]);
    out.push(all && (!named || s.length > 2) ? (s.length > 2 ? "Everyone" : "Both") : s.map((i) => singerName(lyrics, i)).join(" & "));
  }
  return out;
}
