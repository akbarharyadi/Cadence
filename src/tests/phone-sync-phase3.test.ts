import { render, screen } from "@testing-library/svelte";
import userEvent from "@testing-library/user-event";
import { describe, expect, test } from "vitest";
import PhoneLinkSettings from "#lib/components/settings/PhoneLinkSettings.svelte";
import type { PhoneLink, PhoneSyncJob } from "#lib/phone.js";
import { shouldAutoSync, syncLine } from "#lib/phoneSync.svelte.js";
import { mockBackend, settle } from "./helpers";

const baseLink: PhoneLink = {
  supported: true,
  paired: true,
  computer: "DESK",
  address: "192.168.1.20:47300",
  folder: "/storage/emulated/0/Music/Cadence",
  songs: 42,
  lastSync: 1_900_000_000,
  lastResult: "Up to date.",
  autoSync: true,
};

describe("Phone sync Phases 3 & 4", () => {
  test("syncLine describes the two-way data sync phase", () => {
    const job: PhoneSyncJob = {
      running: true,
      paused: false,
      phase: "syncing",
      done: 5,
      total: 5,
      bytesDone: 100,
      bytesTotal: 100,
      current: "",
      message: "",
      failed: false,
    };
    expect(syncLine(job)).toBe("Syncing plays, favorites and playlists");
  });

  test("shouldAutoSync gates on paired, autoSync, charging on Wi-Fi, idle, and 30-minute cooldown", () => {
    const now = baseLink.lastSync + 1800;
    expect(shouldAutoSync(baseLink, true, false, now)).toBe(true);
    expect(shouldAutoSync({ ...baseLink, autoSync: false }, true, false, now)).toBe(false);
    expect(shouldAutoSync({ ...baseLink, paired: false }, true, false, now)).toBe(false);
    expect(shouldAutoSync(baseLink, false, false, now)).toBe(false);
    expect(shouldAutoSync(baseLink, true, true, now)).toBe(false);
    expect(shouldAutoSync(baseLink, true, false, baseLink.lastSync + 600)).toBe(false);
  });

  test("PhoneLinkSettings toggles auto-sync when charging on Wi-Fi", async () => {
    let current = { ...baseLink, autoSync: false };
    const backend = mockBackend({
      phone_link: () => current,
      set_phone_auto_sync: ({ enabled }) => (current = { ...current, autoSync: !!enabled }),
    });
    render(PhoneLinkSettings);
    await settle();

    const toggle = screen.getByRole("switch", { name: "Sync automatically when charging on Wi-Fi" });
    expect(toggle).toHaveAttribute("aria-checked", "false");
    await userEvent.click(toggle);
    await settle();

    expect(backend.last("set_phone_auto_sync")).toEqual({ enabled: true });
    expect(screen.getByRole("switch", { name: "Sync automatically when charging on Wi-Fi" })).toHaveAttribute("aria-checked", "true");
  });
});
