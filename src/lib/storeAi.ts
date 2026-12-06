import { api, type AiMix, type DiscoverBasis, type ListeningProfile, type NewSong, type Recommendations } from "./api";

export interface AiStoreHost {
  tracks: { length: number };
  aiReady: boolean;
  aiMixes: AiMix[];
  aiMixesState: "idle" | "loading" | "error";
  aiMixesError: string;
  aiNew: NewSong[];
  aiNewState: "idle" | "loading" | "error";
  aiNewError: string;
  discover: Recommendations | null;
  discoverState: "idle" | "loading" | "error";
  discoverError: string;
  daily: Recommendations | null;
  dailyState: "idle" | "loading" | "error";
  dailyError: string;
  profile: ListeningProfile | null;
}

export async function runLoadAiMixes(host: AiStoreHost, refresh: boolean) {
  if (host.tracks.length < 8 || host.aiMixesState === "loading") return;
  host.aiMixesState = "loading";
  try {
    const mixes = await api.aiMixes(refresh);
    host.aiMixes = Array.isArray(mixes) ? mixes : [];
    host.aiMixesState = "idle";
  } catch (e) {
    host.aiMixesError = String(e);
    host.aiMixesState = "error";
  }
}

export async function runLoadDiscover(host: AiStoreHost) {
  host.profile = await api.listeningProfile();
  if (!host.discover) {
    const last = await api.aiRecommended();
    if (last.picks.length) host.discover = last;
  }
}

export async function runLoadDaily(host: AiStoreHost, refresh: boolean) {
  if (!host.aiReady || host.dailyState === "loading" || host.aiNewState === "loading") return;
  host.dailyState = "loading";
  host.dailyError = "";
  host.aiNewState = "loading";
  try {
    host.daily = await api.aiDailyPicks(refresh);
    host.aiNew = host.daily.picks;
    host.dailyState = "idle";
    host.aiNewState = "idle";
  } catch (e) {
    host.dailyError = String(e);
    host.dailyState = "error";
    host.aiNewError = String(e);
    host.aiNewState = "error";
  }
}

export async function runDropOwnedSuggestions(host: AiStoreHost) {
  const [daily, found, aiNew] = [host.daily, host.discover, host.aiNew];
  const still = (picks: NewSong[]) => (picks.length ? api.aiStillNew(picks) : Promise.resolve(picks));
  try {
    const [d, f, n] = await Promise.all([still(daily?.picks ?? []), still(found?.picks ?? []), still(aiNew)]);
    if (daily && host.daily === daily) host.daily = { ...daily, picks: d };
    if (found && host.discover === found) host.discover = { ...found, picks: f };
    if (host.aiNew === aiNew) host.aiNew = n;
  } catch {
    // Kept as they are.
  }
}

export async function runRecommend(host: AiStoreHost, basis: DiscoverBasis, value: string) {
  if (!host.aiReady || host.discoverState === "loading") return;
  host.discoverState = "loading";
  host.discoverError = "";
  try {
    host.discover = await api.aiRecommend(basis, value);
    host.discoverState = "idle";
  } catch (e) {
    host.discoverError = String(e);
    host.discoverState = "error";
  }
}

export async function runLoadAiNew(host: AiStoreHost, refresh: boolean) {
  if (!host.aiReady || host.aiNewState === "loading" || host.dailyState === "loading") return;
  host.aiNewState = "loading";
  host.dailyState = "loading";
  host.dailyError = "";
  try {
    const daily = await api.aiDailyPicks(refresh);
    host.daily = daily;
    host.aiNew = daily.picks;
    host.aiNewState = "idle";
    host.dailyState = "idle";
  } catch (e) {
    host.aiNewError = String(e);
    host.aiNewState = "error";
    host.dailyError = String(e);
    host.dailyState = "error";
  }
}
