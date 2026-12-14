<script lang="ts">
  // Shows `lib/notices` messages in the bottom corner.
  import { dismiss, hold, notices } from '../lib/notices.svelte';
</script>

<div class="toasts" aria-live="polite">
  {#each notices as n (n.id)}
    <div class="toast" role="alert" onpointerenter={() => hold(n.id, true)} onpointerleave={() => hold(n.id, false)}>
      <div class="text">
        <strong>{n.title}{n.count > 1 ? ` (×${n.count})` : ''}</strong>
        <span>{n.detail}</span>
      </div>
      <button class="btn small ghost" aria-label="Dismiss" onclick={() => dismiss(n.id)}>✕</button>
    </div>
  {/each}
</div>

<style>
  .toasts {
    position: fixed;
    right: 16px;
    bottom: 16px;
    z-index: 100;
    display: flex;
    flex-direction: column;
    gap: 8px;
    width: min(400px, calc(100vw - 32px));
    pointer-events: none;
  }
  .toast {
    pointer-events: auto;
    display: flex;
    align-items: flex-start;
    gap: 8px;
    padding: 10px 8px 10px 14px;
    background: var(--surface);
    color: var(--text);
    border: 1px solid var(--border);
    border-left: 4px solid var(--danger);
    border-radius: var(--radius);
    box-shadow: var(--shadow);
  }
  .text {
    flex: 1;
    min-width: 0;
    display: flex;
    flex-direction: column;
    gap: 2px;
  }
  .text span {
    color: var(--muted);
    font-size: 0.85rem;
    overflow-wrap: anywhere;
  }
</style>
