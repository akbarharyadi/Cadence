import { render, screen, within } from "@testing-library/svelte";
import userEvent from "@testing-library/user-event";
import { describe, expect, test } from "vitest";
import SkippedSongs from "#lib/components/SkippedSongs.svelte";
import type { Removed } from "#lib/api.js";
import { app } from "#lib/store.svelte.js";
import { makeAlbum, makeTrack, mockBackend, resetApp, settle } from "./helpers";

describe("Skipped songs: move to Recycle Bin", () => {
  test("per-song trash button asks confirmation, cancels cleanly, and deletes on confirm", async () => {
    const s1 = makeTrack({ id: "sk1", title: "Skip Me", artist: "Band", size: 12_000_000 });
    const removed: Removed = { deleted: 1, freed: 12_000_000, skipped: [], change: "chg1", recycled: true };
    const backend = mockBackend({
      delete_skipped_songs: () => removed,
      get_skips: () => ({ ids: [], instrumentals: false }),
    });
    resetApp({ tracks: [s1], albums: [makeAlbum([s1])] });
    app.skipped = [s1.id];
    render(SkippedSongs);
    const user = userEvent.setup();

    await user.click(screen.getByRole("button", { name: "Move Skip Me to the Recycle Bin" }));
    const confirmDialog = screen.getByRole("dialog", { name: /Move song to the Recycle Bin\?/ });
    expect(confirmDialog).toBeInTheDocument();
    expect(backend.to("delete_skipped_songs")).toHaveLength(0);

    await user.click(within(confirmDialog).getByRole("button", { name: "Cancel" }));
    expect(screen.queryByRole("dialog", { name: /Move song to the Recycle Bin\?/ })).not.toBeInTheDocument();
    expect(backend.to("delete_skipped_songs")).toHaveLength(0);

    await user.click(screen.getByRole("button", { name: "Move Skip Me to the Recycle Bin" }));
    const secondConfirm = screen.getByRole("dialog", { name: /Move song to the Recycle Bin\?/ });
    await user.click(within(secondConfirm).getByRole("button", { name: "Move to Recycle Bin" }));
    await settle();

    expect(backend.last("delete_skipped_songs")).toEqual({ ids: [s1.id] });
    expect(app.toast).toContain("Moved 1 song to the Recycle Bin");
    expect(app.toastAction?.label).toBe("Undo");
  });

  test("bulk move skips CUE-split songs and sends only removable IDs", async () => {
    const s1 = makeTrack({ id: "sk_a", title: "Alpha", artist: "Band", size: 10_000_000 });
    const s2 = makeTrack({ id: "sk_b", title: "Beta", artist: "Band", size: 20_000_000 });
    const cue = makeTrack({ id: "sk_cue", title: "Cue Song", artist: "Band", size: 50_000_000, cue: { start: 0, end: 180 } });
    const backend = mockBackend({
      delete_skipped_songs: () => ({ deleted: 2, freed: 30_000_000, skipped: [], change: "chg2", recycled: true }),
      get_skips: () => ({ ids: [cue.id], instrumentals: false }),
    });
    resetApp({ tracks: [s1, s2, cue], albums: [makeAlbum([s1, s2, cue])] });
    app.skipped = [s1.id, s2.id, cue.id];
    render(SkippedSongs);
    const user = userEvent.setup();

    await user.click(screen.getByRole("button", { name: /Move all 2 to Recycle Bin/ }));
    const confirmDialog = screen.getByRole("dialog", { name: /Move 2 songs to the Recycle Bin\?/ });
    await user.click(within(confirmDialog).getByRole("button", { name: "Move to Recycle Bin" }));
    await settle();

    expect(backend.last("delete_skipped_songs")).toEqual({ ids: [s1.id, s2.id] });
    expect(app.toastAction?.label).toBe("Undo");
  });
});
