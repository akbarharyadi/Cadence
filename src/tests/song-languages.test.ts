import { render, screen, waitFor, within } from "@testing-library/svelte";
import userEvent from "@testing-library/user-event";
import { beforeEach, describe, expect, test } from "vitest";
import LanguagePicker from "#lib/components/dialogs/LanguagePicker.svelte";
import SmartEditor from "#lib/components/SmartEditor.svelte";
import { languageCounts, languageSmartPlaylist } from "#lib/languages.js";
import { describe as describeSmart, evaluate, type Smart } from "#lib/smart.js";
import { songLanguages } from "#lib/songLanguages.svelte.js";
import { app } from "#lib/store.svelte.js";
import PlaylistView from "#lib/views/PlaylistView.svelte";
import Songs from "#lib/views/Songs.svelte";
import { makeAlbum, makePlaylist, makeTrack, mockBackend, resetApp, settle } from "./helpers";

function fixture() {
  const tracks = [
    makeTrack({ id: "en1", title: "Harbor Glass", artist: "North Wind", album: "Coast", albumId: "al1" }),
    makeTrack({ id: "en2", title: "Paper Lantern", artist: "North Wind", album: "Coast", albumId: "al1" }),
    makeTrack({ id: "ja1", title: "あさのかぜ", artist: "Kaze Trio", album: "Morning", albumId: "al2" }),
    makeTrack({ id: "zh1", title: "夜色微光", artist: "Silver Moon", album: "Dusk", albumId: "al3" }),
    makeTrack({ id: "u1", title: "Aurora", artist: "Driftwood", album: "Sky", albumId: "al4" }),
  ];
  const albums = [makeAlbum([tracks[0], tracks[1]]), makeAlbum([tracks[2]]), makeAlbum([tracks[3]]), makeAlbum([tracks[4]])];
  const langs: Record<string, string> = { en1: "en", en2: "en", ja1: "ja", zh1: "zh" };
  return { tracks, albums, langs };
}

beforeEach(() => {
  resetApp();
});

describe("Language smart playlist rules", () => {
  test("matches is, isNot, and unknown, describes nicely, and waits for languages to load", () => {
    const { tracks, langs } = fixture();
    const isJa: Smart = { match: "all", rules: [{ field: "language", op: "is", value: "ja" }], limit: 0, sort: "title" };
    const notEn: Smart = { match: "all", rules: [{ field: "language", op: "isNot", value: "en" }], limit: 0, sort: "title" };
    const unknown: Smart = { match: "all", rules: [{ field: "language", op: "is", value: "unknown" }], limit: 0, sort: "title" };

    expect(evaluate(isJa, tracks, null, {}, "", null)).toEqual([]);
    expect(evaluate(isJa, tracks, null, {}, "", langs).map((t) => t.id)).toEqual(["ja1"]);
    expect(evaluate(notEn, tracks, null, {}, "", langs).map((t) => t.id)).toEqual(["u1", "ja1", "zh1"]);
    expect(evaluate(unknown, tracks, null, {}, "", langs).map((t) => t.id)).toEqual(["u1"]);
    expect(describeSmart(isJa)).toBe("language is Japanese");
    expect(describeSmart(notEn)).toBe("language is not English");
    expect(languageCounts(tracks, langs).map((c) => `${c.code}:${c.count}`)).toEqual(["en:2", "ja:1", "zh:1", "unknown:1"]);
  });
});

describe("Songs page language filter", () => {
  test("shows sorted filter pills, filters songs, plays/shuffles only matching ids, and opens smart playlist draft", async () => {
    const { tracks, albums, langs } = fixture();
    resetApp({ tracks, albums });
    const backend = mockBackend({
      get_song_languages: () => ({ langs, overrides: {} }),
    });
    const user = userEvent.setup();
    render(Songs);

    const group = await screen.findByRole("group", { name: "Filter by language" });
    const labels = within(group).getAllByRole("button").map((b) => b.textContent?.replace(/\s+/g, " ").trim());
    expect(labels).toEqual(["All 5", "English 2", "Japanese 1", "Chinese 1", "Unknown 1"]);

    await user.click(within(group).getByRole("button", { name: /Japanese/ }));
    await waitFor(() => expect(screen.getByText("1 Japanese song")).toBeInTheDocument());
    expect(screen.getByText("あさのかぜ")).toBeInTheDocument();
    expect(screen.queryByText("Harbor Glass")).not.toBeInTheDocument();

    await user.click(screen.getByRole("button", { name: "Play" }));
    expect(backend.last("play_tracks")).toMatchObject({ ids: ["ja1"] });

    await user.click(screen.getByRole("button", { name: "Shuffle" }));
    expect(backend.last("play_shuffled")).toEqual({ ids: ["ja1"] });

    await user.click(screen.getByRole("button", { name: "Save as smart playlist" }));
    expect(app.smartEditing?.name).toBe("Japanese songs");
    expect(app.smartEditing?.smart?.rules).toEqual([{ field: "language", op: "is", value: "ja" }]);
  });
});

describe("SmartEditor and PlaylistView with language rules", () => {
  test("loads song languages and shows matching songs in SmartEditor and PlaylistView", async () => {
    const { tracks, albums, langs } = fixture();
    const playlist = makePlaylist([], { ...languageSmartPlaylist("en"), id: "pl-en" });
    resetApp({ tracks, albums, playlists: [playlist] });
    const backend = mockBackend({
      get_song_languages: () => ({ langs, overrides: {} }),
    });

    app.smartEditing = structuredClone(playlist);
    const editor = render(SmartEditor);
    await waitFor(() => expect(screen.getByText("2 songs match")).toBeInTheDocument());
    expect(backend.to("get_song_languages").length).toBeGreaterThanOrEqual(1);
    editor.unmount();

    songLanguages.reset();
    render(PlaylistView, { id: "pl-en" });
    await waitFor(() => expect(screen.getByText("Harbor Glass")).toBeInTheDocument());
    expect(screen.getByText("Paper Lantern")).toBeInTheDocument();
    expect(screen.queryByText("あさのかぜ")).not.toBeInTheDocument();
  });
});

describe("LanguagePicker and context menus", () => {
  test("sets a song language, updates state, supports undo, and resets to automatic", async () => {
    const { tracks, albums, langs } = fixture();
    resetApp({ tracks, albums });
    let current = { langs: { ...langs }, overrides: {} as Record<string, string> };
    const backend = mockBackend({
      get_song_languages: () => ({ langs: { ...current.langs }, overrides: { ...current.overrides } }),
      set_song_languages: (args) => {
        const ids = args.ids as string[];
        const lang = args.lang as string | null;
        for (const id of ids) {
          if (lang === null) {
            delete current.overrides[id];
            if (langs[id]) current.langs[id] = langs[id];
            else delete current.langs[id];
          } else {
            current.overrides[id] = lang;
            if (lang === "unknown") delete current.langs[id];
            else current.langs[id] = lang;
          }
        }
        return { langs: { ...current.langs }, overrides: { ...current.overrides } };
      },
    });
    const user = userEvent.setup();

    // Right-click menus expose Set Language…
    app.trackMenu(new MouseEvent("contextmenu"), tracks, 0);
    expect(app.menu?.items.some((i) => i.label === "Set Language…")).toBe(true);
    app.albumMenu(new MouseEvent("contextmenu"), albums[0]);
    expect(app.menu?.items.some((i) => i.label === "Set Language…")).toBe(true);

    // Override u1 to Korean.
    songLanguages.editing = [tracks[4]];
    const first = render(LanguagePicker);
    await waitFor(() => expect(screen.getByText("Currently: Unknown (not detected)")).toBeInTheDocument());
    await user.click(screen.getByRole("button", { name: /^Korean$/ }));
    await waitFor(() => expect(backend.last("set_song_languages")).toEqual({ ids: ["u1"], lang: "ko" }));
    expect(songLanguages.langs?.u1).toBe("ko");
    expect(songLanguages.overrides.u1).toBe("ko");
    expect(app.toast).toContain("Set language to Korean");
    first.unmount();

    // Undo restores previous automatic state (lang: null).
    app.toastAction?.run();
    await settle();
    expect(backend.last("set_song_languages")).toEqual({ ids: ["u1"], lang: null });
    expect(songLanguages.langs?.u1).toBeUndefined();
    expect(songLanguages.overrides.u1).toBeUndefined();

    // Choosing Automatic (detect) passes lang: null.
    songLanguages.editing = [tracks[0]];
    render(LanguagePicker);
    await waitFor(() => expect(screen.getByText("Currently: English (detected)")).toBeInTheDocument());
    await user.click(screen.getByRole("button", { name: /Automatic \(detect\)/ }));
    await waitFor(() => expect(backend.last("set_song_languages")).toEqual({ ids: ["en1"], lang: null }));
  });
});
