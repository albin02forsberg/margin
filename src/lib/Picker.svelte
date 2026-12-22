<script lang="ts" module>
  export type Item = { label: string; value: unknown; detail?: string; dim?: boolean; warn?: boolean };
  export type PickOpts = {
    prompt: string;
    items?: (string | Item)[];
    /** Live results computed from the query (replaces fuzzy filtering of `items`). */
    source?: (query: string) => Promise<Item[]>;
    /** One-line feedback for the typed text, e.g. a parsed date. */
    preview?: (query: string) => Promise<string>;
    hint?: string;
    /** Text shown in full above the list, e.g. what is about to be sent somewhere. */
    body?: string;
    initial?: string;
    /** Cursor at the end of `initial` instead of selecting it (typing goes on from there). */
    caret?: boolean;
    /** Mask the typed text (a passphrase). */
    secret?: boolean;
    allowCustom?: boolean;
    /** Single keys that pick a value while the query is empty (one-keypress prompts). */
    keys?: Record<string, unknown>;
    /** Ctrl/Cmd+key acts on the selected item: resolves `{ action, value }` (e.g. `{ r: "rename" }`). */
    actions?: Record<string, string>;
    /** Index of the item selected on open (a prompt reopened after a toggle keeps its place). */
    at?: number;
  };

  /** Orderless fuzzy match: every space-separated word must match as a subsequence. */
  function score(label: string, query: string): number {
    const l = label.toLowerCase();
    let total = 0;
    for (const w of query.toLowerCase().split(/\s+/).filter(Boolean)) {
      if (l.includes(w)) { total += 10 + (l.startsWith(w) ? 5 : 0); continue; }
      let qi = 0, last = -2, s = 0;
      for (let i = 0; i < l.length && qi < w.length; i++) {
        if (l[i] === w[qi]) { s += last === i - 1 ? 2 : 1; last = i; qi++; }
      }
      if (qi < w.length) return -1;
      total += s;
    }
    return total - l.length * 0.01;
  }
</script>

<script lang="ts">
  import { tick } from "svelte";

  let active = $state(false);
  let o = $state.raw<PickOpts>({ prompt: "" });
  let query = $state("");
  let items = $state.raw<Item[]>([]);
  /** The query `items` came from (source mode): Enter on an older list takes the typed text when that is allowed. */
  let itemsFor = "";
  let previewText = $state("");
  let sel = $state(0);
  let input = $state<HTMLInputElement>();
  let list = $state<HTMLUListElement>();
  let resolve: ((v: unknown) => void) | null = null;
  let prevFocus: HTMLElement | null = null;

  const toItems = (xs: (string | Item)[]) => xs.map((i) => (typeof i === "string" ? { label: i, value: i } : i));
  const hasList = $derived(!!o.items?.length || !!o.source);
  const filtered = $derived.by(() => {
    if (o.source || !query.trim()) return items.slice(0, 300);
    return items
      .map((it) => [score(it.label + " " + (it.detail ?? ""), query), it] as const)
      .filter(([s]) => s >= 0)
      .sort((a, b) => b[0] - a[0])
      .slice(0, 300)
      .map(([, it]) => it);
  });

  const emptyText = $derived(o.source && !query ? "Start typing…" : (o.allowCustom ? `↵ use “${query}”` : "No matches"));

  export const isOpen = () => active;
  /** Closes the picker as if cancelled (a progress prompt whose work finished). */
  export const close = () => done(null);

  /** Resolves to the chosen item's value, the typed text (custom/plain prompt), or null on cancel. */
  export async function open(opts: PickOpts): Promise<any> {
    resolve?.(null);
    reqId++; // results still in flight for the previous picker are stale
    if (!active) prevFocus = document.activeElement as HTMLElement | null;
    o = opts;
    items = toItems(opts.items ?? []);
    itemsFor = "";
    query = opts.initial ?? "";
    previewText = "";
    sel = Math.max(0, Math.min(opts.at ?? 0, items.length - 1));
    active = true;
    await tick();
    input?.focus();
    if (opts.caret) input?.setSelectionRange(query.length, query.length);
    else input?.select();
    return new Promise((r) => (resolve = r));
  }

  // Bumped per query and on open/close, so late source/preview results of an earlier query or picker are dropped.
  let reqId = 0;
  // Live source / preview, debounced.
  $effect(() => {
    const q = query;
    if (!active || (!o.source && !o.preview)) return;
    const t = setTimeout(async () => {
      const id = ++reqId;
      const cur = o;
      if (cur.source) {
        const r = await cur.source(q).catch(() => []);
        if (id !== reqId) return; // a newer query was issued while this one ran
        items = r;
        itemsFor = q;
        sel = 0;
      }
      if (cur.preview) {
        const p = q.trim() ? await cur.preview(q).catch(() => "") : "";
        if (id === reqId) previewText = p;
      }
    }, 120);
    return () => clearTimeout(t);
  });

  function done(v: unknown) {
    if (!active) return;
    active = false;
    reqId++;
    if (o.secret) query = "";
    prevFocus?.focus();
    const r = resolve;
    resolve = null;
    r?.(v);
  }

  function key(e: KeyboardEvent) {
    const c = e.ctrlKey || e.metaKey;
    if (e.key === "Escape") done(null);
    else if (o.keys && !query && !c && !e.altKey && Object.hasOwn(o.keys, e.key)) done(o.keys[e.key]);
    else if (c && o.actions && Object.hasOwn(o.actions, e.key) && filtered.length) done({ action: o.actions[e.key], value: filtered[sel].value });
    else if (e.key === "Enter") {
      const custom = o.allowCustom ?? !hasList;
      if (!hasList || ((c || e.shiftKey || (o.source && itemsFor !== query)) && custom)) done(query);
      else if (filtered.length) done(filtered[sel].value);
      else if (custom) done(query);
    } else if (e.key === "ArrowDown" || (c && (e.key === "n" || e.key === "j"))) sel = Math.min(sel + 1, filtered.length - 1);
    else if (e.key === "ArrowUp" || (c && (e.key === "p" || e.key === "k"))) sel = Math.max(sel - 1, 0);
    else if (e.key === "Tab" && filtered.length) query = filtered[sel].label;
    else return;
    e.preventDefault();
    e.stopPropagation();
  }

  $effect(() => {
    list?.children[sel]?.scrollIntoView({ block: "nearest" });
  });
</script>

{#if active}
  <div class="backdrop" onmousedown={() => done(null)} role="presentation"></div>
  <div class="picker" role="dialog" aria-modal="true" aria-label={o.prompt}>
    <label>
      <span>{o.prompt}</span>
      <input bind:this={input} bind:value={query} type={o.secret ? "password" : "text"} autocomplete="off" role={o.secret ? undefined : "combobox"} aria-expanded={o.secret ? undefined : hasList} aria-controls={hasList ? "picker-list" : undefined} aria-autocomplete={hasList ? "list" : undefined} aria-activedescendant={hasList && filtered.length ? "picker-opt-" + sel : undefined} oninput={() => (sel = 0)} onkeydown={key} onblur={() => document.hasFocus() && done(null)} spellcheck="false" />
    </label>
    {#if o.body}<pre class="body">{o.body}</pre>{/if}
    {#if previewText}<div class="preview" class:bad={previewText.startsWith("✗")}>{previewText}</div>{/if}
    {#if hasList}
      <ul bind:this={list} id="picker-list" role="listbox">
        {#each filtered as it, i}
          <li id={"picker-opt-" + i} role="option" aria-selected={i === sel} class:sel={i === sel} class:dim={it.dim} class:warn={it.warn} onmousedown={(e) => { e.preventDefault(); done(it.value); }}>
            <span>{it.label}</span>{#if it.detail}<small>{it.detail}</small>{/if}
          </li>
        {/each}
        {#if !filtered.length}
          <li class="empty" aria-hidden="true">{emptyText}</li>
        {/if}
      </ul>
      <span class="sr" role="status">{filtered.length ? "" : emptyText}</span>
    {/if}
    <footer>{o.hint ?? ""}{o.hint ? " · " : ""}↵ choose{o.allowCustom && hasList ? " · Ctrl+↵ use typed text" : ""} · ↑↓ move · Esc cancel</footer>
  </div>
{/if}

<style>
  .backdrop { position: fixed; inset: 0; z-index: 499; background: var(--scrim); }
  .picker {
    position: fixed; top: 12%; left: 50%; transform: translateX(-50%);
    width: min(680px, calc(100vw - 32px)); background: var(--card); border: 1px solid var(--border);
    border-radius: var(--r); box-shadow: var(--pshadow); z-index: 500; overflow: hidden;
    animation: pop-in 160ms var(--ease) both;
  }
  /* opening only: no outro, so chained prompts never leave a stale .picker */
  @keyframes pop-in { from { opacity: 0.4; transform: translateX(-50%) scale(0.98); } }
  @media (prefers-reduced-motion: reduce) { .picker { animation: none; } }

  label { display: flex; flex-direction: column; gap: 6px; padding: var(--s3) 14px; border-bottom: 1px solid var(--border); }
  label span { color: var(--dim); font-size: var(--fs-sm); }
  input { background: none; border: 0; outline: 0; color: var(--fg); font: 16px var(--sans); }
  .body { margin: 0; padding: var(--s2) 14px; max-height: 40vh; overflow-y: auto; white-space: pre-wrap; font: var(--fs-sm) var(--mono); color: var(--dim); border-bottom: 1px solid var(--border); }
  .preview { padding: 6px 14px; color: var(--done); font-size: var(--fs-md); border-bottom: 1px solid var(--border); }
  .preview.bad { color: var(--todo); }
  ul { list-style: none; margin: 0; padding: var(--s1); max-height: 50vh; overflow-y: auto; }
  li { padding: 6px 10px; display: flex; justify-content: space-between; gap: var(--s3); cursor: pointer; border-radius: var(--radius); font-size: var(--fs-base); }
  li span { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  li.sel { background: var(--sel); }
  li small { color: var(--dim); overflow: hidden; text-overflow: ellipsis; white-space: nowrap; flex-shrink: 1; max-width: 50%; }
  li.empty { color: var(--dim); cursor: default; }
  li.dim > span { color: var(--dim); }
  li.warn > small { color: var(--todo); }
  .sr { position: absolute; width: 1px; height: 1px; overflow: hidden; clip-path: inset(50%); white-space: nowrap; }
  footer { padding: 6px 14px; font-size: var(--fs-xs); color: var(--dim); border-top: 1px solid var(--border); }
</style>
