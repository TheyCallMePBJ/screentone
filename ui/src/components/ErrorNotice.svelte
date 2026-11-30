<script lang="ts">
  import { api, errorMessage, isAppError } from '../lib/api';

  let {
    error,
    source,
    onretry,
    cloudflare = false,
  }: {
    error: unknown;
    /** Needed to offer the Cloudflare check. */
    source?: string;
    onretry?: () => void;
    /** Treat as a Cloudflare block even if `error` isn't tagged as one. */
    cloudflare?: boolean;
  } = $props();

  let isCloudflare = $derived(cloudflare || (isAppError(error) && error.kind === 'cloudflare'));
  let solving = $state(false);
  let solveError = $state<string | null>(null);

  async function solve() {
    if (!source) return;
    solving = true;
    solveError = null;
    try {
      await api.solveCloudflare(source);
      onretry?.();
    } catch (e) {
      solveError = errorMessage(e);
    } finally {
      solving = false;
    }
  }
</script>

<div class="notice" class:cf={isCloudflare} role="alert">
  {#if isCloudflare}
    <strong>This source is behind a Cloudflare check.</strong>
    <p>Open the check in a browser window and pass it; the window closes by itself afterwards.</p>
    <div class="actions">
      <button class="btn primary" onclick={solve} disabled={solving || !source}>
        {solving ? 'Waiting for the check…' : 'Open the check'}
      </button>
      {#if onretry}<button class="btn" onclick={onretry} disabled={solving}>Retry</button>{/if}
    </div>
    {#if solveError}<p class="detail">{solveError}</p>{/if}
  {:else}
    <strong>Something went wrong.</strong>
    <p class="detail">{errorMessage(error)}</p>
    {#if onretry}
      <div class="actions"><button class="btn" onclick={onretry}>Try again</button></div>
    {/if}
  {/if}
</div>

<style>
  .notice {
    border: 1px solid var(--border);
    background: var(--surface);
    border-left: 4px solid var(--danger);
    border-radius: var(--radius);
    padding: 14px 16px;
    margin: 12px 0;
    max-width: 680px;
  }
  .notice.cf {
    border-left-color: var(--accent);
  }
  p {
    margin: 6px 0 0;
  }
  .detail {
    color: var(--muted);
    white-space: pre-wrap;
    word-break: break-word;
    font-size: 0.92rem;
  }
  .actions {
    display: flex;
    gap: 8px;
    margin-top: 12px;
  }
</style>
