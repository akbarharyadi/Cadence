<script lang="ts">
  import { onMount } from "svelte";
  import { LANGUAGES, langLabel, langOf, type LangCode } from "#lib/languages.js";
  import { songLanguages } from "#lib/songLanguages.svelte.js";
  import Icon from "../Icon.svelte";
  import Modal from "../Modal.svelte";

  const unique = $derived([...new Map((songLanguages.editing ?? []).map((t) => [t.id, t])).values()]);
  const title = $derived(unique.length === 1 ? `Language for “${unique[0].title}”` : `Language for ${unique.length} songs`);
  const effectiveList = $derived(unique.map((t) => langOf(t.id, songLanguages.langs)));
  const overrideList = $derived(unique.map((t) => songLanguages.overrides[t.id] ?? null));
  const allAuto = $derived(overrideList.every((v) => v === null));
  const sharedOverride = $derived(overrideList.length > 0 && overrideList.every((v) => v === overrideList[0]) ? overrideList[0] : undefined);

  const summary = $derived.by(() => {
    if (!songLanguages.data) return "Checking song languages…";
    if (!unique.length) return "";
    if (unique.length === 1) {
      const lang = effectiveList[0];
      if (overrideList[0] !== null) return `Currently: ${langLabel(lang)} (set by you)`;
      return lang === "unknown" ? "Currently: Unknown (not detected)" : `Currently: ${langLabel(lang)} (detected)`;
    }
    const same = effectiveList.every((l) => l === effectiveList[0]);
    if (!same) return "Currently: Mixed";
    return sharedOverride ? `Currently: ${langLabel(effectiveList[0])} (set by you)` : `Currently: ${langLabel(effectiveList[0])}`;
  });

  let busy = $state(false);
  let error = $state("");

  onMount(() => {
    void songLanguages.ensure();
  });

  const close = () => (songLanguages.editing = null);

  async function choose(lang: LangCode | null) {
    if (busy || !unique.length) return;
    busy = true;
    error = "";
    try {
      await songLanguages.set(unique, lang);
      close();
    } catch (e) {
      error = `Couldn’t save the language: ${e}`;
    } finally {
      busy = false;
    }
  }
</script>

<Modal {title} onclose={close} width="420px">
  {#if summary}<p class="summary">{summary}</p>{/if}
  {#if error}<p class="error">{error}</p>{/if}
  <ul class="options">
    <li>
      <button class:selected={!!songLanguages.data && allAuto} disabled={busy} onclick={() => void choose(null)}>
        <span class="label">
          <span>Automatic (detect)</span>
          <span class="sub">Use script, lyrics, artist country, and album</span>
        </span>
        {#if songLanguages.data && allAuto}<span class="mark"><Icon name="check" size={16} /></span>{/if}
      </button>
    </li>
    {#each LANGUAGES as item (item.code)}
      {@const selected = sharedOverride === item.code}
      <li>
        <button class:selected disabled={busy} onclick={() => void choose(item.code)}>
          <span class="label">
            <span>{item.label}</span>
            {#if item.code === "unknown"}<span class="sub">Won’t be auto-detected</span>{/if}
          </span>
          {#if selected}<span class="mark"><Icon name="check" size={16} /></span>{/if}
        </button>
      </li>
    {/each}
  </ul>
</Modal>

<style>
  .summary {
    margin: 0 0 12px;
    font-size: 13px;
    color: var(--text-2);
  }
  .error {
    margin: 0 0 12px;
    font-size: 13px;
    color: var(--warn);
  }
  .options {
    list-style: none;
    margin: 0;
    padding: 0;
    display: flex;
    flex-direction: column;
    gap: 2px;
  }
  .options button {
    width: 100%;
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 12px;
    padding: 10px 12px;
    border-radius: var(--r-sm);
    text-align: left;
    color: var(--text);
  }
  .options button:hover:not(:disabled),
  .options button:focus-visible {
    background: var(--active);
    outline: none;
  }
  .options button.selected {
    background: var(--hover);
  }
  .options button:disabled {
    opacity: 0.6;
  }
  .label {
    display: flex;
    flex-direction: column;
    gap: 2px;
    min-width: 0;
    font-weight: 500;
  }
  .sub {
    font-size: 12px;
    font-weight: 400;
    color: var(--text-3);
  }
  .mark {
    color: var(--accent);
    flex: none;
  }
</style>
