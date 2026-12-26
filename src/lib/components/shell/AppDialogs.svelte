<script lang="ts">
  import ArtistPicture from "#lib/components/ArtistPicture.svelte";
  import CoverPicker from "#lib/components/CoverPicker.svelte";
  import LanguagePicker from "#lib/components/dialogs/LanguagePicker.svelte";
  import FixAlbum from "#lib/components/FixAlbum.svelte";
  import FixInfo from "#lib/components/FixInfo.svelte";
  import FolderBrowser from "#lib/components/FolderBrowser.svelte";
  import PlaylistPicker from "#lib/components/PlaylistPicker.svelte";
  import PlaylistTransfer from "#lib/components/PlaylistTransfer.svelte";
  import PhonePairAsk from "#lib/components/settings/PhonePairAsk.svelte";
  import SkippedSongs from "#lib/components/SkippedSongs.svelte";
  import SmartEditor from "#lib/components/SmartEditor.svelte";
  import TagEditor from "#lib/components/TagEditor.svelte";
  import { songLanguages } from "#lib/songLanguages.svelte.js";
  import { app } from "#lib/store.svelte.js";
</script>

{#if app.picker}<PlaylistPicker />{/if}
{#if songLanguages.editing}<LanguagePicker />{/if}
{#if app.smartEditing}<SmartEditor />{/if}
<PlaylistTransfer />
{#if app.tagEditing}<TagEditor />{/if}
<PhonePairAsk />
{#if app.fixing}{#key app.fixing.id}<FixInfo />{/key}{/if}
{#if app.fixingAlbum}{#key app.fixingAlbum.id}<FixAlbum />{/key}{/if}
{#if app.artistEditing}{#key app.artistEditing}<ArtistPicture />{/key}{/if}
{#if app.skippedOpen}<SkippedSongs />{/if}
{#if app.coverEditing}{#key app.coverEditing}<CoverPicker />{/key}{/if}
{#if app.folderBrowser}<FolderBrowser />{/if}
