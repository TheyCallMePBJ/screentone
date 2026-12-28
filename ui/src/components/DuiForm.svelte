<script lang="ts">
  // Renders an extension's form (settings, login, tracker progress). The form
  // lives in the extension; every change goes there and comes back rendered.
  import { onDestroy, untrack } from 'svelte';
  import { api, errorMessage, imageUrl, isAppError, type Form, type FormAction, type FormRow } from '../lib/api';
  import Spinner from './Spinner.svelte';

  let {
    source,
    open,
    submitLabel = 'Save',
    onsubmitted,
  }: {
    /** The extension the form belongs to. */
    source: string;
    /** Opens the root form. */
    open: () => Promise<Form>;
    submitLabel?: string;
    onsubmitted?: () => void;
  } = $props();

  interface Frame {
    form: Form;
    title: string | null;
  }

  let stack = $state<Frame[]>([]);
  let loading = $state(true);
  let busy = $state(false);
  let error = $state<string | null>(null);
  let top = $derived(stack.at(-1));
  /** Input rows being typed in, by row id (sent on change, not per key). */
  let drafts = $state<Record<string, string>>({});
  let destroyed = false;

  async function load() {
    loading = true;
    error = null;
    try {
      const form = await open();
      if (destroyed) return void api.formAction(source, form.handle, { type: 'close' }).catch(() => {});
      stack = [{ form, title: null }];
    } catch (e) {
      error = errorMessage(e);
    } finally {
      loading = false;
    }
  }

  // Actions run one at a time, in order: leaving a text field sends its
  // value, and a click on Save right after must wait for it, not be lost.
  let queue: Promise<unknown> = Promise.resolve();
  let running = 0;

  function run(f: () => Promise<Form | null>, replace = true): Promise<Form | null | undefined> {
    running++;
    busy = true;
    const p = queue.then(async () => {
      if (!top) return undefined;
      error = null;
      try {
        const form = await f();
        if (form && replace) stack[stack.length - 1] = { ...stack[stack.length - 1], form };
        return form;
      } catch (e) {
        if (!(isAppError(e) && e.kind === 'cancelled')) error = errorMessage(e);
        return undefined;
      } finally {
        busy = --running > 0;
      }
    });
    queue = p;
    return p;
  }

  const act = (action: FormAction) => run(() => api.formAction(source, top!.form.handle, action));

  function set(row: string, value: unknown) {
    delete drafts[row];
    return act({ type: 'set', row, value });
  }

  async function openNested(row: FormRow) {
    const form = await run(() => api.formAction(source, top!.form.handle, { type: 'open', row: row.id }), false);
    if (form) stack.push({ form, title: 'label' in row ? row.label : null });
  }

  function back() {
    const frame = stack.pop();
    if (frame) close(frame.form.handle);
    // The parent may show what the nested form changed.
    act({ type: 'render' });
  }

  let submitting = $state(false);
  async function submit() {
    submitting = true;
    const nested = stack.length > 1;
    const done = await run(async () => {
      await api.formAction(source, top!.form.handle, { type: 'submit' });
      return null;
    });
    submitting = false;
    if (done !== null) return;
    // A nested form (a pick list) goes back to the form that opened it.
    if (nested) back();
    else onsubmitted?.();
  }

  function close(handle: number) {
    api.formAction(source, handle, { type: 'close' }).catch(() => {});
  }

  function stepper(row: Extract<FormRow, { kind: 'stepper' }>, dir: number) {
    const step = row.step ?? 1;
    let v = Math.round((row.value + dir * step) / step) * step;
    v = Number(v.toFixed(6));
    if (row.min !== null) v = Math.max(row.min, v);
    if (row.max !== null) v = Math.min(row.max, v);
    set(row.id, v);
  }

  function toggle(row: Extract<FormRow, { kind: 'select' }>, value: string, on: boolean) {
    const next = on ? [...row.value, value] : row.value.filter((v) => v !== value);
    // Keep the extension's option order.
    set(row.id, row.options.map((o) => o.value).filter((v) => next.includes(v)));
  }

  untrack(load);
  onDestroy(() => {
    destroyed = true;
    for (const frame of stack) close(frame.form.handle);
  });
</script>

<div class="dui" aria-busy={busy || loading}>
  {#if loading}
    <Spinner />
  {:else if top}
    {#if stack.length > 1}
      <div class="nav">
        <button class="btn small ghost" onclick={back} disabled={busy}>‹ Back</button>
        {#if top.title}<strong>{top.title}</strong>{/if}
      </div>
    {/if}
    {#each top.form.sections as section (section.id)}
      <section>
        {#if section.header}<h3>{section.header}</h3>{/if}
        <div class="rows">
          {#each section.rows as row (row.id)}
            <div class="row row-{row.kind}" data-row={row.id}>
              {#if row.kind === 'header'}
                {#if row.image_url}<img class="avatar" src={imageUrl(source, row.image_url)} alt="" />{/if}
                <div class="head-text">
                  <strong>{row.title}</strong>
                  {#if row.subtitle}<span class="muted">{row.subtitle}</span>{/if}
                </div>
              {:else if row.kind === 'label' && row.selectable}
                <button class="pick" disabled={busy} onclick={() => act({ type: 'tap', row: row.id })}>
                  <span class="text">
                    <span class="label">{row.label}</span>
                    {#if row.subtitle}<span class="subtitle muted">{row.subtitle}</span>{/if}
                  </span>
                  {#if row.value}<span class="value">{row.value}</span>{/if}
                </button>
              {:else if row.kind === 'label'}
                <span class="text">
                  <span class="label">{row.label}</span>
                  {#if row.subtitle}<span class="subtitle muted">{row.subtitle}</span>{/if}
                </span>
                {#if row.value}<span class="value muted">{row.value}</span>{/if}
              {:else if row.kind === 'multiline_label'}
                <span class="label">{row.label}</span>
                <p class="multiline muted">{row.value ?? ''}</p>
              {:else if row.kind === 'link'}
                <span class="label">{row.label}</span>
                <span class="value link">{row.value ?? ''}</span>
              {:else if row.kind === 'button'}
                <button class="btn" disabled={busy} onclick={() => act({ type: 'tap', row: row.id })}>{row.label}</button>
              {:else if row.kind === 'navigation_button'}
                <button class="btn nav-btn" disabled={busy} onclick={() => openNested(row)}>
                  <span class="text">
                    <span>{row.label}</span>
                    {#if row.subtitle}<span class="subtitle muted">{row.subtitle}</span>{/if}
                  </span>
                  <span class="nav-end">
                    {#if row.value}<span class="muted">{row.value}</span>{/if}
                    <span aria-hidden="true">›</span>
                  </span>
                </button>
              {:else if row.kind === 'oauth'}
                <button class="btn primary" disabled={busy} onclick={() => run(() => api.oauthLogin(source, top!.form.handle, row.id))}>
                  {row.label}
                </button>
                {#if row.subtitle}<span class="subtitle muted">{row.subtitle}</span>{/if}
              {:else if row.kind === 'select' && !row.multi}
                <label class="label" for="dui-{row.id}">{row.label}</label>
                <select
                  id="dui-{row.id}"
                  class="input"
                  disabled={busy}
                  value={row.value[0] ?? ''}
                  onchange={(e) => set(row.id, [e.currentTarget.value])}
                >
                  {#if !row.value.length}<option value="" disabled>Choose…</option>{/if}
                  {#each row.options as o (o.value)}<option value={o.value}>{o.label}</option>{/each}
                </select>
              {:else if row.kind === 'select'}
                <fieldset>
                  <legend class="label">{row.label}</legend>
                  {#each row.options as o (o.value)}
                    <label class="check">
                      <input
                        type="checkbox"
                        disabled={busy}
                        checked={row.value.includes(o.value)}
                        onchange={(e) => toggle(row, o.value, e.currentTarget.checked)}
                      />
                      {o.label}
                    </label>
                  {/each}
                </fieldset>
              {:else if row.kind === 'stepper'}
                <span class="text">
                  <span class="label">{row.label}</span>
                  {#if row.subtitle}<span class="subtitle muted">{row.subtitle}</span>{/if}
                </span>
                <div class="stepper">
                  <button
                    class="btn small"
                    aria-label="Decrease {row.label}"
                    disabled={busy || (row.min !== null && row.value <= row.min)}
                    onclick={() => stepper(row, -1)}>−</button
                  >
                  <input
                    class="input"
                    type="number"
                    aria-label={row.label}
                    value={row.value}
                    min={row.min ?? undefined}
                    max={row.max ?? undefined}
                    step={row.step ?? 1}
                    disabled={busy}
                    onchange={(e) => {
                      const v = e.currentTarget.valueAsNumber;
                      if (Number.isFinite(v)) set(row.id, v);
                    }}
                  />
                  <button
                    class="btn small"
                    aria-label="Increase {row.label}"
                    disabled={busy || (row.max !== null && row.value >= row.max)}
                    onclick={() => stepper(row, 1)}>+</button
                  >
                </div>
              {:else if row.kind === 'switch'}
                <label class="check switch">
                  <span class="text">
                    <span class="label">{row.label}</span>
                    {#if row.subtitle}<span class="subtitle muted">{row.subtitle}</span>{/if}
                  </span>
                  <input
                    type="checkbox"
                    role="switch"
                    disabled={busy}
                    checked={row.value}
                    onchange={(e) => set(row.id, e.currentTarget.checked)}
                  />
                </label>
              {:else if row.kind === 'input'}
                <label class="label" for="dui-{row.id}">{row.label}</label>
                <input
                  id="dui-{row.id}"
                  class="input"
                  type={row.secure ? 'password' : 'text'}
                  value={drafts[row.id] ?? row.value}
                  disabled={busy}
                  oninput={(e) => (drafts[row.id] = e.currentTarget.value)}
                  onchange={(e) => set(row.id, e.currentTarget.value)}
                />
              {:else}
                <span class="label muted">{row.label}</span>
              {/if}
            </div>
          {/each}
        </div>
        {#if section.footer}<p class="footer muted">{section.footer}</p>{/if}
      </section>
    {/each}
    {#if top.form.submittable}
      <div class="actions">
        <button class="btn primary submit" disabled={submitting} onclick={submit}>{submitting ? 'Saving…' : submitLabel}</button>
      </div>
    {/if}
  {/if}
  {#if error}
    <p class="error" role="alert">
      {error}
      {#if !top}<button class="btn small" onclick={load}>Retry</button>{/if}
    </p>
  {/if}
</div>

<style>
  .dui {
    display: flex;
    flex-direction: column;
    gap: 18px;
  }
  .nav {
    display: flex;
    align-items: center;
    gap: 10px;
  }
  section h3 {
    margin: 0 0 6px;
    font-size: 0.8rem;
    font-weight: 600;
    text-transform: uppercase;
    letter-spacing: 0.04em;
    color: var(--muted);
  }
  .rows {
    display: flex;
    flex-direction: column;
    border: 1px solid var(--border);
    border-radius: var(--radius);
    background: var(--surface);
    overflow: hidden;
  }
  .row {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 12px;
    min-height: 44px;
    padding: 8px 14px;
    flex-wrap: wrap;
  }
  .row + .row {
    border-top: 1px solid var(--border);
  }
  .row-multiline_label,
  .row-select:has(fieldset) {
    flex-direction: column;
    align-items: stretch;
  }
  .multiline {
    margin: 0;
    white-space: pre-wrap;
  }
  .text {
    display: flex;
    flex-direction: column;
    gap: 2px;
    min-width: 0;
  }
  .subtitle {
    font-size: 0.8rem;
  }
  .pick {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 12px;
    width: 100%;
    margin: -8px -14px;
    padding: 8px 14px;
    min-height: 44px;
    box-sizing: content-box;
    border: 0;
    background: none;
    color: inherit;
    font: inherit;
    text-align: left;
    cursor: pointer;
  }
  .pick:hover:not(:disabled) {
    background: var(--hover, rgba(127, 127, 127, 0.08));
  }
  .pick .value {
    color: var(--accent);
    font-weight: 600;
  }
  .nav-end {
    display: flex;
    align-items: center;
    gap: 8px;
  }
  .value {
    text-align: right;
    overflow-wrap: anywhere;
  }
  .link {
    user-select: all;
  }
  .row-header {
    justify-content: flex-start;
  }
  .avatar {
    width: 44px;
    height: 44px;
    border-radius: 50%;
    object-fit: cover;
    background: var(--surface-2);
  }
  .head-text {
    display: flex;
    flex-direction: column;
  }
  .row-button .btn,
  .row-oauth .btn,
  .nav-btn {
    width: 100%;
  }
  .nav-btn {
    display: flex;
    justify-content: space-between;
  }
  .row select {
    min-width: 160px;
  }
  fieldset {
    border: none;
    margin: 0;
    padding: 0;
    display: flex;
    flex-direction: column;
    gap: 6px;
  }
  legend {
    margin-bottom: 4px;
  }
  .check {
    display: flex;
    align-items: center;
    gap: 8px;
  }
  .switch {
    width: 100%;
    justify-content: space-between;
  }
  .switch input {
    width: 18px;
    height: 18px;
  }
  .stepper {
    display: flex;
    align-items: center;
    gap: 6px;
  }
  .stepper .input {
    width: 84px;
    text-align: center;
  }
  .row-input .input {
    flex: 1;
    min-width: 180px;
  }
  .footer {
    margin: 6px 2px 0;
    font-size: 0.82rem;
  }
  .actions {
    display: flex;
    justify-content: flex-end;
  }
  .error {
    color: var(--danger);
    display: flex;
    gap: 10px;
    align-items: center;
  }
</style>
