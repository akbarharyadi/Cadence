import { describe, expect, test } from "vitest";
import { splitCredit } from "#lib/api.js";
import { findSplitAlbums, foldAlbumKey } from "#lib/attentionSplits.js";
import { canonicalGenreKey, genreMatches } from "#lib/genres.js";
import { evaluate } from "#lib/smart.js";
import { makeTrack } from "./helpers";

describe("Split albums, localized genres, and CJK credits", () => {
  test("groups album variants that differ only by parentheses or casing", () => {
    expect(foldAlbumKey("Hybrid Theory (20th Anniversary Edition)")).toBe(foldAlbumKey("Hybrid Theory 20th Anniversary Edition"));
    const a = makeTrack({
      id: "h1",
      path: "D:\\Music\\Linkin Park\\Hybrid Theory (20th Anniversary Edition)\\01 Papercut.flac",
      album: "Hybrid Theory (20th Anniversary Edition)",
      albumArtist: "LINKIN PARK",
      albumId: "al_ht1",
    });
    const b = makeTrack({
      id: "h2",
      path: "D:\\Music\\Linkin Park\\Hybrid Theory 20th Anniversary Edition\\02 One Step Closer.flac",
      album: "Hybrid Theory 20th Anniversary Edition",
      albumArtist: "Linkin Park",
      albumId: "al_ht2",
    });
    const splits = findSplitAlbums([a, b], () => false);
    expect(splits).toHaveLength(1);
    expect(splits[0].albumVaries).toBe(true);
    expect(splits[0].variants).toHaveLength(2);
  });

  test("unifies localized and spaced genre names in smart playlists", () => {
    expect(canonicalGenreKey("アニメ")).toBe("anime");
    expect(canonicalGenreKey("J-Pop")).toBe(canonicalGenreKey("JPop"));
    expect(canonicalGenreKey("サウンドトラック")).toBe("soundtrack");
    expect(canonicalGenreKey("テレビゲーム")).toBe("videogame");

    expect(genreMatches("アニメ", "Anime", "is")).toBe(true);
    expect(genreMatches("JPop", "J-Pop", "is")).toBe(true);
    expect(genreMatches("Soundtracks", "サウンドトラック", "contains")).toBe(true);

    const t = makeTrack({ genre: "アニメ" });
    const list = evaluate(
      { match: "all", rules: [{ field: "genre", op: "is", value: "Anime" }], limit: 0, sort: "title" },
      [t],
      null,
      {},
    );
    expect(list.map((x) => x.id)).toEqual([t.id]);
  });

  test("splits CJK fullwidth artist separators and unspaced feat.", () => {
    expect(splitCredit("鳴潮＆やなぎなぎ")).toEqual(["鳴潮", "やなぎなぎ"]);
    expect(splitCredit("鸣潮先约电台／jixwang、VISION SOUND")).toEqual(["鸣潮先约电台", "jixwang", "VISION SOUND"]);
    expect(splitCredit("鳴潮feat. Laco")).toEqual(["鳴潮", "Laco"]);
  });
});
