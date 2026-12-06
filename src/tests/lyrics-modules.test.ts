import { describe, expect, test } from "vitest";
import type { Lyrics } from "#lib/api.js";
import { activeLineIndex, detectRomanName, detectRubyName, formatCredit, nudgeOffset, pieces, romanWords } from "#lib/lyrics/timing.js";
import { computeSingerLabels, singerColor, tintRgb } from "#lib/lyrics/singers.js";
import { createLyricScroller } from "#lib/lyrics/scroll.js";

describe("lyrics helper modules", () => {
  test("timing: pieces, active line, romanization words, offsets, scripts", () => {
    // Invented lines (no real song lyrics in fixtures).
    const line1 = {
      time: 1.0,
      text: "Bright lanterns",
      words: [
        { time: 1.0, text: "Bright ", end: 1.6 },
        { time: 1.7, text: "lanterns", end: 2.5 },
      ],
    };
    const line2 = { time: 4.0, text: "晴れた空" };
    expect(pieces(line1, line2)).toEqual([
      { text: "Bright ", start: 1.0, end: 1.6 },
      { text: "lanterns", start: 1.7, end: 2.5 },
    ]);
    const cjkPieces = pieces(line2, undefined);
    expect(cjkPieces.map((p) => p.text)).toEqual(["晴", "れ", "た", "空"]);
    expect(activeLineIndex([line1, line2], 0.5)).toBe(-1);
    expect(activeLineIndex([line1, line2], 0.8)).toBe(0);
    expect(activeLineIndex([line1, line2], 3.8)).toBe(1);
    expect(romanWords("hare ta")).toHaveLength(2);
    expect(detectRomanName("晴れた空")).toBe("Romaji");
    expect(detectRubyName("Romaji", "晴れた空")).toBe("Furigana");
    expect(formatCredit("amll", true)).toBe("An instrumental: the sung version’s lyrics, to sing along · Word-by-word lyrics from AMLL");

    localStorage.clear();
    expect(nudgeOffset("track-1", 0, 0.25)).toBe(0.25);
    expect(nudgeOffset("track-1", 0.25, 0)).toBe(0);
  });

  test("singers: labels change only when singer changes, colors & tinting", () => {
    const l: Lyrics = {
      source: "amll",
      plain: "",
      instrumental: false,
      lookup: "",
      singers: ["Sora", "Haru"],
      singersFrom: "lyrics",
      synced: [
        { time: 1, text: "Line one", singers: [0] },
        { time: 2, text: "Line two", singers: [0] },
        { time: 3, text: "Line three", singers: [0, 1] },
      ],
    };
    expect(computeSingerLabels(l, true)).toEqual(["Sora", "", "Sora & Haru"]);
    const unnamed: Lyrics = { ...l, singers: ["", ""] };
    expect(computeSingerLabels(unnamed, true)).toEqual(["Singer 1", "", "Both"]);
    expect(singerColor(l.synced[2], true)).toBe("205, 185, 255");
    expect(tintRgb("255, 255, 255")).toBe("255, 255, 255");
  });

  test("scroll: tracks user scroll vs programmatic centering", () => {
    const s = createLyricScroller();
    const box = document.createElement("div");
    const line = document.createElement("button");
    line.className = "line";
    line.scrollIntoView = () => {};
    box.appendChild(line);

    // Programmatic centering suppresses user scroll detection during its window.
    s.centreActive(box, 0, false);
    s.onScroll();
    // Keyboard navigation marks user scroll and stops centering.
    let scrolled = false;
    line.scrollIntoView = () => {
      scrolled = true;
    };
    s.onKey(new KeyboardEvent("keydown", { key: "ArrowDown" }));
    s.centreActive(box, 0, false);
    expect(scrolled).toBe(false);
  });
});
