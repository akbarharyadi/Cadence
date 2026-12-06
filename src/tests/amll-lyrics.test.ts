import { render, screen, waitFor } from "@testing-library/svelte";
import userEvent from "@testing-library/user-event";
import { describe, expect, test } from "vitest";
import Settings from "#lib/views/Settings.svelte";
import LyricsView from "#lib/components/LyricsView.svelte";
import type { Lyrics } from "#lib/api.js";
import { app } from "#lib/store.svelte.js";
import { makeAlbum, makeLibrary, makeStatus, makeTrack, mockBackend, resetApp, settle } from "./helpers";

describe("AMLL word-by-word lyrics", () => {
  test("Settings shows AMLL toggle and saves changes", async () => {
    const backend = mockBackend({
      get_app_settings: () => ({
        closeToTray: true,
        globalHotkeys: true,
        lyricsOnline: true,
        amllLyricsOnline: false,
        fixTagsOnline: true,
        listenbrainzUser: "",
        artistNamesOnline: true,
        listenbrainzLoved: true,
        newReleasesOnline: true,
      }),
    });
    resetApp(makeLibrary(3));
    render(Settings);
    const toggle = screen.getByRole("switch", { name: "Word-by-word lyrics (AMLL)" });
    await waitFor(() => expect(toggle).toHaveAttribute("aria-checked", "false"));

    const user = userEvent.setup();
    await user.click(toggle);
    expect(backend.to("set_amll_lyrics_online").map((c) => c.args)).toEqual([{ enabled: true }]);
    expect(toggle).toHaveAttribute("aria-checked", "true");
  });

  test("LyricsView credits AMLL when word-by-word lyrics come from AMLL", async () => {
    const song = makeTrack({ title: "Bright Lanterns", artist: "Example Artist", duration: 120 });
    // Invented lines (no real song lyrics in fixtures).
    const lyrics: Lyrics = {
      source: "amll",
      plain: "Bright lanterns fade into the dawn",
      instrumental: false,
      lookup: "",
      synced: [
        {
          time: 1,
          text: "Bright lanterns fade into the dawn",
          words: [
            { time: 1, text: "Bright ", end: 1.5 },
            { time: 1.6, text: "lanterns ", end: 2.2 },
            { time: 2.3, text: "fade into the dawn", end: 3.5 },
          ],
        },
      ],
    };
    mockBackend({ get_lyrics: () => lyrics, romanize_lyrics: () => [""], ruby_lyrics: () => [[]] });
    resetApp({ tracks: [song], albums: [makeAlbum([song])], status: makeStatus({ queue: [song.id], index: 0, duration: 120 }) });
    app.position = 1.2;

    render(LyricsView, { trackId: song.id });
    await settle();
    expect(await screen.findByText("Word-by-word lyrics from AMLL")).toBeInTheDocument();
  });
});
