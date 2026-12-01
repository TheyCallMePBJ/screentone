<script lang="ts">
  import type { Snippet } from 'svelte';

  let { title, onclose, children }: { title: string; onclose: () => void; children: Snippet } = $props();

  let dialog = $state<HTMLDialogElement>();
  $effect(() => {
    dialog?.showModal();
  });
</script>

<dialog
  bind:this={dialog}
  aria-label={title}
  onclose={onclose}
  onclick={(e) => {
    // A click on the backdrop (the dialog element itself) closes it.
    if (e.target === dialog) dialog?.close();
  }}
>
  <div class="body">
    <header>
      <h2>{title}</h2>
      <button class="btn small ghost close" aria-label="Close" onclick={() => dialog?.close()}>✕</button>
    </header>
    {@render children()}
  </div>
</dialog>

<style>
  dialog {
    padding: 0;
    border: 1px solid var(--border);
    border-radius: 14px;
    background: var(--bg);
    color: var(--text);
    width: min(560px, calc(100vw - 32px));
    max-height: calc(100vh - 48px);
    box-shadow: var(--shadow);
  }
  dialog::backdrop {
    background: rgb(0 0 0 / 0.45);
  }
  .body {
    padding: 18px 20px 22px;
  }
  header {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 12px;
    margin-bottom: 14px;
  }
  h2 {
    margin: 0;
    font-size: 1.15rem;
  }
</style>
