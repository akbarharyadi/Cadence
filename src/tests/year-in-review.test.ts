import { render, screen } from "@testing-library/svelte";
import userEvent from "@testing-library/user-event";
import { describe, expect, test, vi } from "vitest";
import YearInReview from "#lib/views/stats/YearInReview.svelte";
import { buildYearCardSvg, formatYearText, summarizeYear } from "#lib/views/stats/yearCard.js";
import type { ListeningStats } from "#lib/api.js";
import { app } from "#lib/store.svelte.js";
import { resetApp } from "./helpers";

const yearStats: ListeningStats = {
  range: "year",
  plays: 120,
  finished: 108,
  skipped: 12,
  minutes: 540,
  songs: 45,
  artists: 12,
  albums: 18,
  topSongs: [
    { id: "s1", name: "RE:I AM & <Shadow>", sub: "Aimer", finished: 18, plays: 20, minutes: 90 },
    { id: "s2", name: "Niji No Kanatani", sub: "ReoNa", finished: 12, plays: 12, minutes: 60 },
  ],
  topArtists: [
    { id: "a1", name: "Linkin Park", sub: "", finished: 32, plays: 35, minutes: 140 },
    { id: "a2", name: "Aimer", sub: "", finished: 21, plays: 22, minutes: 100 },
  ],
  topAlbums: [{ id: "al1", name: "Meteora", sub: "Linkin Park", finished: 14, plays: 16, minutes: 65 }],
  timeline: [40, 50, 60],
  clock: Array.from({ length: 24 }, (_, h) => (h === 21 ? 42 : 2)),
  weekdays: [5, 8, 7, 6, 15, 22, 10],
  streak: { current: 5, longest: 14, longestFrom: "2026-05-01", longestTo: "2026-05-14", days: 100 },
  firstSong: { id: "s1", name: "RE:I AM & <Shadow>", sub: "Aimer", at: 1_767_225_600 },
  decades: [{ decade: 2020, plays: 80, minutes: 320 }],
  languages: [{ code: "ja", name: "Japanese", plays: 70, minutes: 280 }],
};

describe("Year in Review", () => {
  test("summarizes stats, formats recap text, and escapes XML/CJK in SVG", () => {
    const summary = summarizeYear(yearStats);
    expect(summary.year).toBe(new Date(1_767_225_600 * 1000).getFullYear());
    expect(summary.hoursText).toBe("9 h");
    expect(summary.finishedPct).toBe(90);
    expect(summary.peakHour).toBe("9 PM");
    expect(summary.peakWeekday).toBe("Saturday");
    expect(summary.topLanguage).toBe("Japanese");
    expect(summary.topDecade).toBe("2020s");

    const text = formatYearText(summary);
    expect(text).toContain("Linkin Park");
    expect(text).toContain("RE:I AM & <Shadow>");
    expect(text).toContain("14-day streak");

    const svg = buildYearCardSvg(summary);
    expect(svg).toContain("<svg");
    expect(svg).toContain("RE:I AM &amp; &lt;Shadow&gt;");
    expect(svg).not.toContain("RE:I AM & <Shadow>");
  });

  test("renders YearInReview card and copies recap", async () => {
    resetApp();
    render(YearInReview, { stats: yearStats });

    expect(screen.getByRole("region", { name: /Your \d{4} in music/ })).toBeInTheDocument();
    expect(screen.getByText(/9 h listening across 12 artists/)).toBeInTheDocument();
    expect(screen.getAllByText("Linkin Park").length).toBeGreaterThanOrEqual(1);
    expect(screen.getByText("Meteora")).toBeInTheDocument();

    const user = userEvent.setup();
    const writeText = vi.spyOn(navigator.clipboard, "writeText").mockResolvedValue(undefined);
    await user.click(screen.getByRole("button", { name: "Copy recap" }));
    expect(writeText).toHaveBeenCalledTimes(1);
    expect(app.toast).toBe("Copied your year recap");
  });
});
