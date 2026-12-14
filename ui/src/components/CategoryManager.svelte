<script lang="ts">
  // Settings → Categories: make, rename, reorder and delete the library's
  // categories. Deleting one leaves its titles in the library.
  import { api, errorMessage, type Category } from '../lib/api';

  let list = $state<Category[] | null>(null);
  let error = $state<string | null>(null);
  let newName = $state('');
  /** The category whose Delete was pressed once (press again to delete). */
  let confirming = $state<number | null>(null);

  async function load() {
    try {
      list = await api.categories();
    } catch (e) {
      error = errorMessage(e);
    }
  }
  load();

  async function run(f: () => Promise<unknown>) {
    error = null;
    try {
      await f();
    } catch (e) {
      error = errorMessage(e);
    }
    await load();
  }

  function add(e: SubmitEvent) {
    e.preventDefault();
    const name = newName;
    run(async () => {
      await api.addCategory(name);
      newName = '';
    });
  }

  function rename(c: Category, name: string) {
    if (name.trim() === c.name) return;
    run(() => api.renameCategory(c.id, name));
  }

  function move(i: number, by: number) {
    if (!list) return;
    const ids = list.map((c) => c.id);
    const [id] = ids.splice(i, 1);
    ids.splice(i + by, 0, id);
    run(() => api.orderCategories(ids));
  }

  function remove(c: Category) {
    if (confirming !== c.id) {
      confirming = c.id;
      return;
    }
    confirming = null;
    run(() => api.removeCategory(c.id));
  }
</script>

<div class="card">
  {#if list}
    {#each list as c, i (c.id)}
      <div class="line category">
        <input
          class="input name"
          value={c.name}
          aria-label="Category name"
          onchange={(e) => rename(c, e.currentTarget.value)}
          onkeydown={(e) => e.key === 'Enter' && e.currentTarget.blur()}
        />
        <span class="buttons">
          <button class="btn small ghost" disabled={i === 0} aria-label="Move {c.name} up" onclick={() => move(i, -1)}>↑</button>
          <button class="btn small ghost" disabled={i === list.length - 1} aria-label="Move {c.name} down" onclick={() => move(i, 1)}>↓</button>
          <button class="btn small ghost" class:danger={confirming === c.id} onclick={() => remove(c)} onblur={() => (confirming = null)}>
            {confirming === c.id ? 'Delete it?' : 'Delete'}
          </button>
        </span>
      </div>
    {/each}
  {/if}
  <form class="line" onsubmit={add}>
    <input class="input name" placeholder="New category" bind:value={newName} aria-label="New category name" />
    <button class="btn small" disabled={!newName.trim()}>Add</button>
  </form>
</div>
{#if error}<p class="error small">{error}</p>{/if}

<style>
  .card {
    border: 1px solid var(--border);
    border-radius: var(--radius);
    background: var(--surface);
  }
  .line {
    padding: 10px 14px;
    display: flex;
    align-items: center;
    gap: 12px;
  }
  .line + .line {
    border-top: 1px solid var(--border);
  }
  .name {
    flex: 1;
    min-width: 0;
  }
  .buttons {
    display: flex;
    gap: 4px;
  }
  .danger {
    color: var(--danger);
  }
  .small {
    font-size: 0.85rem;
  }
</style>
