import type { ListeningStats, StatItem } from "#lib/api.js";

export interface YearSummary {
  year: number;
  minutes: number;
  hoursText: string;
  finished: number;
  plays: number;
  finishedPct: number;
  artists: number;
  albums: number;
  songs: number;
  topArtist: StatItem | null;
  topSong: StatItem | null;
  topAlbum: StatItem | null;
  topArtists: StatItem[];
  topSongs: StatItem[];
  longestStreak: number;
  peakHour: string | null;
  peakWeekday: string | null;
  topLanguage: string | null;
  topDecade: string | null;
  firstSong: { id: string; name: string; sub: string } | null;
}

const WEEKDAYS = ["Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday", "Sunday"];

function formatHours(minutes: number): string {
  if (minutes >= 120) return `${Math.round(minutes / 60)} h`;
  if (minutes >= 60) return `${Math.floor(minutes / 60)} h ${minutes % 60} min`;
  return `${minutes} min`;
}

function formatHour(hour: number): string {
  const h = ((hour % 24) + 24) % 24;
  if (h === 0) return "12 AM";
  if (h < 12) return `${h} AM`;
  if (h === 12) return "12 PM";
  return `${h - 12} PM`;
}

function maxIndex(values: number[] | undefined): number | null {
  if (!values?.length) return null;
  let best = -1;
  let idx = -1;
  for (let i = 0; i < values.length; i++) {
    if (values[i] > best) {
      best = values[i];
      idx = i;
    }
  }
  return best > 0 && idx >= 0 ? idx : null;
}

export function summarizeYear(stats: ListeningStats): YearSummary {
  const year = stats.firstSong?.at ? new Date(stats.firstSong.at * 1000).getFullYear() : new Date().getFullYear();
  const peakH = stats.clock?.length === 24 ? maxIndex(stats.clock) : null;
  const peakD = stats.weekdays?.length === 7 ? maxIndex(stats.weekdays) : null;
  const topLang = stats.languages?.length ? [...stats.languages].sort((a, b) => b.plays - a.plays)[0] : null;
  const topDec = stats.decades?.length ? [...stats.decades].sort((a, b) => b.plays - a.plays)[0] : null;

  return {
    year,
    minutes: stats.minutes,
    hoursText: formatHours(stats.minutes),
    finished: stats.finished,
    plays: stats.plays,
    finishedPct: stats.plays ? Math.round((stats.finished / stats.plays) * 100) : 0,
    artists: stats.artists,
    albums: stats.albums,
    songs: stats.songs,
    topArtist: stats.topArtists[0] ?? null,
    topSong: stats.topSongs[0] ?? null,
    topAlbum: stats.topAlbums[0] ?? null,
    topArtists: stats.topArtists.slice(0, 5),
    topSongs: stats.topSongs.slice(0, 5),
    longestStreak: stats.streak?.longest ?? 0,
    peakHour: peakH !== null ? formatHour(peakH) : null,
    peakWeekday: peakD !== null ? WEEKDAYS[peakD] : null,
    topLanguage: topLang?.name ?? null,
    topDecade: topDec ? `${topDec.decade}s` : null,
    firstSong: stats.firstSong ? { id: stats.firstSong.id, name: stats.firstSong.name, sub: stats.firstSong.sub } : null,
  };
}

export function formatYearText(s: YearSummary): string {
  const lines = [
    `My ${s.year} in Cadence`,
    `${s.hoursText} listening · ${s.finished} songs finished (${s.finishedPct}%) · ${s.artists} artists · ${s.albums} albums`,
  ];
  if (s.topArtist) lines.push(`Top artist: ${s.topArtist.name} (${s.topArtist.finished} plays)`);
  if (s.topSong) lines.push(`Top song: ${s.topSong.name}${s.topSong.sub ? ` — ${s.topSong.sub}` : ""} (${s.topSong.finished} plays)`);
  if (s.topAlbum) lines.push(`Top album: ${s.topAlbum.name}${s.topAlbum.sub ? ` — ${s.topAlbum.sub}` : ""}`);
  if (s.topArtists.length > 1) lines.push(`Top 5 artists: ${s.topArtists.map((a, i) => `${i + 1}. ${a.name}`).join(", ")}`);
  if (s.topSongs.length > 1) lines.push(`Top 5 songs: ${s.topSongs.map((t, i) => `${i + 1}. ${t.name}`).join(", ")}`);
  const notes = [
    s.longestStreak >= 2 ? `${s.longestStreak}-day streak` : "",
    s.peakHour ? `Peak hour ${s.peakHour}` : "",
    s.peakWeekday ? `Peak day ${s.peakWeekday}` : "",
    s.topLanguage ? `Most sung in ${s.topLanguage}` : "",
    s.topDecade ? `Top decade ${s.topDecade}` : "",
  ].filter(Boolean);
  if (notes.length) lines.push(notes.join(" · "));
  if (s.firstSong) lines.push(`First song of ${s.year}: ${s.firstSong.name}${s.firstSong.sub ? ` — ${s.firstSong.sub}` : ""}`);
  return lines.join("\n");
}

function escapeXml(value: string): string {
  return value
    .replaceAll("&", "&amp;")
    .replaceAll("<", "&lt;")
    .replaceAll(">", "&gt;")
    .replaceAll('"', "&quot;")
    .replaceAll("'", "&apos;");
}

function clip(value: string, max = 38): string {
  const chars = [...value];
  return chars.length > max ? `${chars.slice(0, max - 1).join("")}…` : value;
}

function svgRows(items: StatItem[], x: number, color: string): string {
  return items
    .map(
      (item, i) =>
        `<text x="${x}" y="${650 + i * 54}" font-size="28" fill="#f4f4f8" font-family="system-ui, -apple-system, sans-serif"><tspan fill="${color}" font-weight="700">${i + 1}.</tspan> ${escapeXml(clip(item.name, 26))}</text>`,
    )
    .join("");
}

function svgMeta(s: YearSummary): string {
  return [
    s.longestStreak >= 2 ? `${s.longestStreak}-day streak` : "",
    s.peakHour ? `Peak: ${s.peakHour}` : "",
    s.peakWeekday ?? "",
    s.topLanguage ?? "",
    s.topDecade ?? "",
  ]
    .filter(Boolean)
    .join("  •  ");
}

export function buildYearCardSvg(s: YearSummary): string {
  const artistRows = svgRows(s.topArtists, 84, "#8b7cff");
  const songRows = svgRows(s.topSongs, 560, "#6fd3c8");
  const metaParts = svgMeta(s);
  const topAlbumLine = s.topAlbum ? `${clip(s.topAlbum.name, 34)}${s.topAlbum.sub ? ` — ${clip(s.topAlbum.sub, 24)}` : ""}` : "—";
  const firstLine = s.firstSong ? `${clip(s.firstSong.name, 34)}${s.firstSong.sub ? ` — ${clip(s.firstSong.sub, 24)}` : ""}` : "";

  return `<svg xmlns="http://www.w3.org/2000/svg" width="1080" height="1350" viewBox="0 0 1080 1350">
  <defs>
    <linearGradient id="bg" x1="0" y1="0" x2="1" y2="1">
      <stop offset="0%" stop-color="#121218"/>
      <stop offset="100%" stop-color="#1c1c28"/>
    </linearGradient>
    <linearGradient id="accent" x1="0" y1="0" x2="1" y2="0">
      <stop offset="0%" stop-color="#8b7cff"/>
      <stop offset="100%" stop-color="#6fd3c8"/>
    </linearGradient>
  </defs>
  <rect width="1080" height="1350" fill="url(#bg)"/>
  <rect x="64" y="64" width="952" height="1222" rx="36" fill="#181822" stroke="#2c2d3d" stroke-width="2"/>
  <rect x="64" y="64" width="952" height="8" rx="4" fill="url(#accent)"/>
  <text x="84" y="142" font-size="24" font-weight="700" letter-spacing="3" fill="#8b7cff" font-family="system-ui, -apple-system, sans-serif">CADENCE • YOUR ${s.year} IN MUSIC</text>
  <text x="84" y="246" font-size="82" font-weight="800" fill="#f4f4f8" font-family="system-ui, -apple-system, sans-serif">${escapeXml(s.hoursText)}</text>
  <text x="84" y="294" font-size="28" fill="#9fa0b2" font-family="system-ui, -apple-system, sans-serif">${s.finished} songs finished (${s.finishedPct}%)  •  ${s.artists} artists  •  ${s.albums} albums</text>
  <rect x="84" y="346" width="436" height="168" rx="22" fill="#222230"/>
  <text x="112" y="392" font-size="20" fill="#9fa0b2" font-family="system-ui, -apple-system, sans-serif">TOP ARTIST</text>
  <text x="112" y="446" font-size="34" font-weight="700" fill="#f4f4f8" font-family="system-ui, -apple-system, sans-serif">${escapeXml(s.topArtist ? clip(s.topArtist.name, 22) : "—")}</text>
  <text x="112" y="484" font-size="22" fill="#8b7cff" font-family="system-ui, -apple-system, sans-serif">${s.topArtist ? `${s.topArtist.finished} plays` : ""}</text>
  <rect x="560" y="346" width="436" height="168" rx="22" fill="#222230"/>
  <text x="588" y="392" font-size="20" fill="#9fa0b2" font-family="system-ui, -apple-system, sans-serif">TOP SONG</text>
  <text x="588" y="446" font-size="34" font-weight="700" fill="#f4f4f8" font-family="system-ui, -apple-system, sans-serif">${escapeXml(s.topSong ? clip(s.topSong.name, 22) : "—")}</text>
  <text x="588" y="484" font-size="22" fill="#6fd3c8" font-family="system-ui, -apple-system, sans-serif">${escapeXml(s.topSong ? `${clip(s.topSong.sub || "", 24)} • ${s.topSong.finished} plays` : "")}</text>
  <text x="84" y="592" font-size="22" font-weight="700" letter-spacing="2" fill="#9fa0b2" font-family="system-ui, -apple-system, sans-serif">TOP ARTISTS</text>
  <text x="560" y="592" font-size="22" font-weight="700" letter-spacing="2" fill="#9fa0b2" font-family="system-ui, -apple-system, sans-serif">TOP SONGS</text>
  ${artistRows}
  ${songRows}
  <rect x="84" y="950" width="912" height="136" rx="22" fill="#222230"/>
  <text x="112" y="998" font-size="20" fill="#9fa0b2" font-family="system-ui, -apple-system, sans-serif">TOP ALBUM</text>
  <text x="112" y="1048" font-size="30" font-weight="700" fill="#f4f4f8" font-family="system-ui, -apple-system, sans-serif">${escapeXml(topAlbumLine)}</text>
  ${firstLine ? `<text x="84" y="1148" font-size="24" fill="#9fa0b2" font-family="system-ui, -apple-system, sans-serif">First song of ${s.year}: <tspan fill="#f4f4f8" font-weight="600">${escapeXml(firstLine)}</tspan></text>` : ""}
  ${metaParts ? `<text x="84" y="1212" font-size="24" fill="#8b7cff" font-family="system-ui, -apple-system, sans-serif">${escapeXml(metaParts)}</text>` : ""}
</svg>`;
}
