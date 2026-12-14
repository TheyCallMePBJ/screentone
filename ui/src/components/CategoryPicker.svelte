<script lang="ts">
  // A library title's categories, on its page: which it's in, and a dialog
  // to change them (or make a new one on the spot).
  import { api, errorMessage, type Category } from '../lib/api';
  import { href } from '../lib/router.svelte';
  import Modal from './Modal.svelte';

  let {
    source,
    manga,
    assigned,
    onchange,
  }: { source: string; manga: string; assigned: number[]; onchange: (ids: number[]) => void } = $props();

  let all = $state<Category[] | null>(null);
  let open = $state(false);
  let busy = $state(false);
  let error = $state<string | null>(null);
  let newName = $state('');

  async function loadAll() {
    try {
      all = await api.categories();
    } catch (e) {
      error = errorMessage(e);
    }
  }
  loadAll();

  let names = $derived(
    (all ?? [])
      .filter((c) => assigned.includes(c.id))
      .map((c) => c.name),
  );

  async function set(ids: number[]) {
    busy = true;
    error = null;
    try {
      onchange(await api.setMangaCategories(source, manga, ids));
    } catch (e) {
      error = errorMessage(e);
    } finally {
      busy = false;
    }
  }

  function toggle(id: number, on: boolean) {
    set(on ? [...assigned, id] : assigned.filter((x) => x !== id));
  }

  async function create(e: SubmitEvent) {
    e.preventDefault();
    if (!newName.trim()) return;
    busy = true;
    error = null;
    try {
      const c = await api.addCategory(newName);
      newName = '';
      await loadAll();
      await set([...assigned, c.id]);
    } catch (err) {
      error = errorMessage(err);
    } finally {
      busy = false;
    }
  }
</script>

<div class="categories">
  <span class="muted small">
    {#if names.length}In {names.join(' · ')}{:else}Not in a category{/if}
  </span>
  <button class="btn small ghost" onclick={() => (open = true)}>{names.length ? 'Change' : 'Add to a category'}</button>
</div>

{#if open}
  <Modal title="Categories" onclose={() => (open = false)}>
    {#if all && all.length}
      <ul class="choices">
        {#each all as c (c.id)}
          <li>
            <label>
              <input
                type="checkbox"
                checked={assigned.includes(c.id)}
                disabled={busy}
                onchange={(e) => toggle(c.id, e.currentTarget.checked)}
              />
              {c.name}
            </label>
          </li>
        {/each}
      </ul>
    {:else if all}
      <p class="muted">No categories yet. Make one below; more can be managed in <a href={href(['settings'])} onclick={() => (open = false)}>Settings</a>.</p>
    {/if}
    <form class="new" onsubmit={create}>
      <input class="input" placeholder="New category" bind:value={newName} aria-label="New category name" />
      <button class="btn" disabled={busy || !newName.trim()}>Add</button>
    </form>
    {#if error}<p class="error small">{error}</p>{/if}
  </Modal>
{/if}

<style>
  .categories {
    display: flex;
    align-items: center;
    gap: 8px;
    flex-wrap: wrap;
    margin: -4px 0 12px;
  }
  .small {
    font-size: 0.85rem;
  }
  .choices {
    list-style: none;
    margin: 0 0 14px;
    padding: 0;
    display: flex;
    flex-direction: column;
    gap: 4px;
  }
  .choices label {
    display: flex;
    align-items: center;
    gap: 8px;
    padding: 6px 4px;
  }
  .new {
    display: flex;
    gap: 8px;
  }
  .new .input {
    flex: 1;
  }
</style>
