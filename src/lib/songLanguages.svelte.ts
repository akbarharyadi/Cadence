// Reactive cache and override editor state for song languages.
import { api, type SongLanguages, type Track } from "./api";
import { langLabel, type LangCode } from "./languages";
import { app } from "./store.svelte.js";
import { coalesced } from "./storeHelpers";

function isSongLanguages(value: unknown): value is SongLanguages {
  return !!value && typeof value === "object" && "langs" in value && !!(value as SongLanguages).langs && typeof (value as SongLanguages).langs === "object";
}

class SongLanguagesState {
  data = $state.raw<SongLanguages | null>(null);
  loading = $state(false);
  editing = $state<Track[] | null>(null);
  filter = $state<LangCode | "all">("all");
  private stale = true;

  get langs(): Record<string, string> | null {
    return this.data?.langs ?? null;
  }

  get overrides(): Record<string, string> {
    return this.data?.overrides ?? {};
  }

  private loadRun = coalesced(async () => {
    this.loading = true;
    try {
      const res = await api.songLanguages();
      if (isSongLanguages(res)) {
        this.data = res;
        this.stale = false;
      }
    } catch {
      // Leave previous data intact; the next ensure() retries.
    } finally {
      this.loading = false;
    }
  });

  ensure(): Promise<void> {
    if (this.data && !this.stale) return Promise.resolve();
    return this.loadRun();
  }

  invalidate(reloadIfLoaded = true) {
    this.stale = true;
    if (reloadIfLoaded && this.data !== null) void this.loadRun();
  }

  reset() {
    this.data = null;
    this.loading = false;
    this.editing = null;
    this.filter = "all";
    this.stale = true;
  }

  async set(tracks: Track[], lang: LangCode | null): Promise<SongLanguages | null> {
    const unique = [...new Map(tracks.map((t) => [t.id, t])).values()];
    if (!unique.length) return this.data;
    const ids = unique.map((t) => t.id);
    const prevByValue = new Map<string | null, string[]>();
    for (const id of ids) {
      const prev = this.data?.overrides?.[id] ?? null;
      const list = prevByValue.get(prev);
      if (list) list.push(id);
      else prevByValue.set(prev, [id]);
    }
    const res = await api.setSongLanguages(ids, lang);
    if (isSongLanguages(res)) {
      this.data = res;
      this.stale = false;
    }
    const one = unique.length === 1 ? `“${unique[0].title}”` : `${unique.length} songs`;
    const msg = lang === null ? `Reset language to automatic for ${one}` : `Set language to ${langLabel(lang)} for ${one}`;
    app.showToast(msg, {
      label: "Undo",
      run: () => void this.undo(prevByValue),
    });
    return this.data;
  }

  private async undo(prevByValue: Map<string | null, string[]>) {
    app.toast = app.toastAction = null;
    try {
      let latest: SongLanguages | null = null;
      for (const [prev, ids] of prevByValue) {
        const res = await api.setSongLanguages(ids, prev);
        if (isSongLanguages(res)) latest = res;
      }
      if (latest) {
        this.data = latest;
        this.stale = false;
      }
    } catch (e) {
      app.showToast(`Couldn’t undo language change: ${e}`);
    }
  }
}

export const songLanguages = new SongLanguagesState();
