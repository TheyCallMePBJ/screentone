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

  // What went wrong, by kind (see src-tauri error.rs), and what might help.
  const KINDS: Record<string, [string, string | null]> = {
    network: ["Couldn't reach the site.", 'Check your connection; the site may also be down for now.'],
    timeout: ['The site took too long to answer.', 'It may be busy or down for now. Trying again often works.'],
    extension: ['The source ran into an error.', 'The site may have changed; an update to the source may fix it (Sources → Update).'],
    limit: ['The source stopped responding.', 'It ran out of memory or ran too long, and was stopped.'],
    unsupported: ["The source can't do that.", null],
  };
  let kind = $derived(isAppError(error) ? KINDS[error.kind] : undefined);
  let solving = $state(false);
  let solveError = $state<string | null>(null);

  async function solve() {
    if (!source) return;
    solving = true;
    solveError = null;
    try {
      const outcome = await api.solveCloudflare(source);
      if (outcome === 'not_needed') {
        solveError =
          "The site opened without a check, so it's blocking the app some other way. Trying again may work; if it keeps failing, please report it with the log attached (Settings → About).";
      }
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
    <strong>{kind?.[0] ?? 'Something went wrong.'}</strong>
    {#if kind?.[1]}<p>{kind[1]}</p>{/if}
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
