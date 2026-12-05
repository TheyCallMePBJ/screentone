<script lang="ts">
  import DuiForm from '../components/DuiForm.svelte';
  import { api } from '../lib/api';
  import { backTo } from '../lib/router.svelte';

  let { source }: { source: string } = $props();
  let name = $state('');
  $effect(() => {
    api.installedSources().then((list) => (name = list.find((s) => s.id === source)?.name ?? source));
  });
</script>

<div class="page narrow">
  <div class="page-header">
    <button class="btn small ghost" onclick={() => backTo(['sources'])}>‹ Back</button>
    <h1>{name || source}</h1>
  </div>
  {#key source}
    <DuiForm {source} open={() => api.sourceMenu(source)} />
  {/key}
</div>

<style>
  .narrow {
    max-width: 640px;
  }
  h1 {
    margin: 0;
  }
</style>
