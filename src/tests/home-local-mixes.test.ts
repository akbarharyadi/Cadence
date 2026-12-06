import { render, screen } from "@testing-library/svelte";
import { describe, expect, test } from "vitest";
import Home from "#lib/views/Home.svelte";
import type { AiMix } from "#lib/api.js";
import { app } from "#lib/store.svelte.js";
import { makeAlbum, makeTrack, mockBackend, resetApp, settle } from "./helpers";

describe("Made for you today: local mixes without AI", () => {
  test("loads and displays local daily mixes when AI is off", async () => {
    const tracks = Array.from({ length: 10 }, (_, i) =>
      makeTrack({ id: `loc${i}`, title: `Local Song ${i}`, artist: `Artist ${i}`, albumId: `al_loc_${i % 2}` }),
    );
    const localMix: AiMix = {
      title: "Right now",
      reason: "Songs the listener tends to play around this time of day.",
      lane: "Right now",
      trackIds: tracks.slice(0, 6).map((t) => t.id),
      discover: [],
    };
    const backend = mockBackend({
      get_library: () => ({ tracks, albums: [makeAlbum(tracks.slice(0, 5), { id: "al_loc_0" }), makeAlbum(tracks.slice(5), { id: "al_loc_1" })] }),
      get_folders: () => [],
      get_history: () => ({ plays: {}, skips: {}, lastPlayed: {}, recentAlbums: [], totalListened: 0 }),
      get_playlists: () => [],
      get_status: () => null,
      sonic_status: () => ({ analyzed: 0, total: 10, running: false }),
      sound_mixes: () => [],
      get_ai_settings: () => ({ settings: { provider: "off", service: "claude", cloudUrl: "", cloudModel: "", claudeModel: "", webSearch: false, djOrder: true }, hasKey: false }),
      ai_mixes: () => [localMix],
    });
    resetApp();
    await app.init().catch(() => {});
    await settle();

    expect(app.aiReady).toBe(false);
    expect(backend.to("ai_mixes").length).toBeGreaterThanOrEqual(1);
    expect(app.aiMixes).toHaveLength(1);

    render(Home);
    await settle();

    expect(screen.getByText("Made for you today")).toBeInTheDocument();
    expect(screen.getAllByText("Right now").length).toBeGreaterThanOrEqual(1);
    expect(screen.queryByText("New music for you")).not.toBeInTheDocument();
  });
});
