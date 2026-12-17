<script lang="ts">
  // Says a new version of the app is out, with a way to get it.
  import { api } from '../lib/api';
  import { appUpdate, installAppUpdate } from '../lib/appupdate.svelte';

  let u = $derived(appUpdate.available);
</script>

{#if u && !appUpdate.dismissed}
  <div class="banner" role="status">
    <span class="text">
      <strong>screentone {u.version} is out.</strong>
      {#if appUpdate.installing}
        Downloading{appUpdate.progress !== null ? ` · ${Math.round(appUpdate.progress * 100)}%` : '…'} The app restarts when
        it's done.
      {:else if appUpdate.error}
        <span class="error">{appUpdate.error}</span>
      {:else if u.managed_by}
        Update it with your package manager (this copy came from {u.managed_by}).
      {/if}
    </span>
    <span class="buttons">
      <button class="btn small ghost" onclick={() => api.openLink(u.page)}>What's new</button>
      {#if u.can_install}
        <button class="btn small primary" disabled={appUpdate.installing} onclick={installAppUpdate}>
          {appUpdate.installing ? 'Installing…' : 'Install and restart'}
        </button>
      {:else if !u.managed_by}
        <button class="btn small primary" onclick={() => api.openLink(u.page)}>Download</button>
      {/if}
      <button class="btn small ghost" disabled={appUpdate.installing} onclick={() => (appUpdate.dismissed = true)}>Later</button>
    </span>
  </div>
{/if}

<style>
  .banner {
    position: sticky;
    top: 0;
    z-index: 5;
    display: flex;
    align-items: center;
    justify-content: space-between;
    flex-wrap: wrap;
    gap: 8px 16px;
    padding: 8px 16px;
    background: var(--surface);
    border-bottom: 1px solid var(--border);
  }
  .text {
    min-width: 0;
  }
  .buttons {
    display: flex;
    gap: 6px;
  }
  .error {
    color: var(--danger);
  }
</style>
