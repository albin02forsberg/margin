<script lang="ts" module>
  export type TaskSpec = { title: string; scheduled: string; deadline: string; priority: string; tags: string[]; file: string };
</script>

<script lang="ts">
  import { trapTab } from "$lib/focustrap";
  // "New task" form. SUBMIT throws to keep the dialog open with an error.
  import { invoke } from "@tauri-apps/api/core";
  import { tick } from "svelte";
  import { parseQuickAdd } from "./quickadd";

  let active = $state(false);
  let spec = $state<TaskSpec>({ title: "", scheduled: "", deadline: "", priority: "", tags: [], file: "" });
  let tagText = $state("");
  let files = $state.raw<string[]>([]);
  let error = $state("");
  let schedPreview = $state("");
  let duePreview = $state("");
  let titleInput = $state<HTMLInputElement>();
  let submit: (s: TaskSpec) => Promise<void> = async () => {};
  let prevFocus: HTMLElement | null = null;
  let closed = () => {};

  export const isOpen = () => active;

  /** Resolves when the dialog closes (saved or cancelled). */
  export async function open(init: Partial<TaskSpec> & { files: string[] }, onSubmit: (s: TaskSpec) => Promise<void>) {
    prevFocus = document.activeElement as HTMLElement | null;
    files = init.files;
    spec = { title: "", scheduled: "", deadline: "", priority: "", tags: [], file: init.files[0] ?? "", ...init };
    tagText = spec.tags.join(" ");
    error = "";
    submit = onSubmit;
    active = true;
    await tick();
    titleInput?.focus();
    return new Promise<void>((r) => (closed = r));
  }

  function close() {
    active = false;
    prevFocus?.focus();
    closed();
  }

  // Quick-add tokens typed at the end of the title; explicit fields win over them.
  const qa = $derived(parseQuickAdd(spec.title));
  let qdate = $state<{ title: string; date: string } | null>(null);
  const valid = async (d: string) => {
    const p = await preview(d, "SCHEDULED");
    return !!p && !p.startsWith("✗");
  };
  async function findDate() {
    if (spec.scheduled.trim()) return null;
    for (const c of qa.dates) if (await valid(c.date)) return c;
    return null;
  }
  $effect(() => {
    const dates = qa.dates, off = !!spec.scheduled.trim();
    if (off || !dates.length) return void (qdate = null);
    const t = setTimeout(async () => (qdate = await findDate()), 100);
    return () => clearTimeout(t);
  });

  async function save() {
    try {
      const d = await findDate();
      const tags = [...new Set([...tagText.split(/[\s,:]+/).filter(Boolean), ...qa.tags])];
      const s = { ...spec, tags };
      if (d) (s.title = d.title), (s.scheduled = d.date);
      else if (qa.tags.length || qa.priority) s.title = qa.title;
      if (!spec.priority) s.priority = qa.priority;
      await submit(s);
      close();
    } catch (e) {
      error = String(e);
    }
  }

  const preview = (s: string, kind?: string) => invoke<string>("date_preview", { input: s, kind }).catch(() => "");
  $effect(() => {
    const s = spec.scheduled;
    const t = setTimeout(async () => (schedPreview = await preview(s, "SCHEDULED")), 100);
    return () => clearTimeout(t);
  });
  $effect(() => {
    const s = spec.deadline;
    const t = setTimeout(async () => (duePreview = await preview(s)), 100);
    return () => clearTimeout(t);
  });

  function key(e: KeyboardEvent) {
    trapTab(e, e.currentTarget as HTMLElement);
    e.stopPropagation();
    if (e.key === "Escape") close();
    else if (e.key === "Enter" && !(e.target instanceof HTMLSelectElement)) save();
    else if (e.altKey && "0123".includes(e.key)) spec.priority = ["", "A", "B", "C"][+e.key];
    else return;
    e.preventDefault();
  }

  const quick = (field: "scheduled" | "deadline", v: string) => (spec[field] = v);
</script>

{#if active}
  <div class="backdrop" onmousedown={close} role="presentation"></div>
  <div class="dialog" onkeydown={key} role="dialog" aria-modal="true" aria-label="New task" tabindex="-1">
    <h2>New task</h2>
    <input class="title" bind:this={titleInput} bind:value={spec.title} placeholder="What needs to be done?" spellcheck="false" />
    {#if qdate || qa.tags.length || qa.priority}
      <div class="chips qa" aria-label="Recognised from title">
        {#if qdate}<span class="tok">{qdate.date}</span>{/if}
        {#if qa.priority}<span class="tok">!{qa.priority}</span>{/if}
        {#each qa.tags as t}<span class="tok">#{t}</span>{/each}
      </div>
    {/if}

    <div class="grid">
      <label for="sched">When</label>
      <div>
        <input id="sched" bind:value={spec.scheduled} placeholder="today, next fri, in 3 days, eom, 12-24 14:00" spellcheck="false" />
        <div class="chips">
          {#each [["Today", "today"], ["Tomorrow", "tomorrow"], ["Next week", "next week"], ["Every week", "today +1w"], ["No date", ""]] as [l, v]}
            <button type="button" class:on={spec.scheduled === v} onclick={() => quick("scheduled", v)}>{l}</button>
          {/each}
          <span class="pv" class:bad={schedPreview.startsWith("✗")}>{schedPreview}</span>
        </div>
      </div>

      <label for="due">Due</label>
      <div>
        <input id="due" bind:value={spec.deadline} placeholder="optional deadline, fri -3d warns early" spellcheck="false" />
        <span class="pv" class:bad={duePreview.startsWith("✗")}>{duePreview}</span>
      </div>

      <span class="lbl">Priority</span>
      <div class="chips">
        {#each [["", "None"], ["A", "High"], ["B", "Medium"], ["C", "Low"]] as [v, l], i}
          <button type="button" class="prio p{v}" class:on={spec.priority === v} onclick={() => (spec.priority = v)} title="Alt+{i}">{l}</button>
        {/each}
      </div>

      <label for="tags">Tags</label>
      <input id="tags" bind:value={tagText} placeholder="work home" spellcheck="false" />

      <label for="file">Save in</label>
      <select id="file" bind:value={spec.file}>
        {#each files as f}<option value={f}>{f}</option>{/each}
      </select>
    </div>

    {#if error}<p class="error">{error}</p>{/if}
    <footer>
      <span>↵ add · Esc cancel · Alt+0–3 priority</span>
      <button type="button" onclick={close}>Cancel</button>
      <button type="button" class="primary" onclick={save}>Add task</button>
    </footer>
  </div>
{/if}

<style>
  .backdrop { position: fixed; inset: 0; z-index: 499; background: var(--scrim); }
  .dialog {
    position: fixed; top: 10%; left: 50%; transform: translateX(-50%); z-index: 500;
    width: min(560px, calc(100vw - 32px)); background: var(--card); border: 1px solid var(--border);
    border-radius: var(--r); box-shadow: var(--pshadow); padding: 18px 20px; outline: none;
    animation: pop-in 160ms var(--ease) both;
  }
  /* opening only, no outro */
  @keyframes pop-in { from { opacity: 0.4; transform: translateX(-50%) scale(0.98); } }
  @media (prefers-reduced-motion: reduce) { .dialog { animation: none; } }

  h2 { margin: 0 0 var(--s3); font-size: var(--fs-md); color: var(--dim); font-weight: 600; text-transform: uppercase; letter-spacing: 0.05em; }
  input, select { background: var(--bg); border: 1px solid var(--border); border-radius: var(--radius); color: var(--fg); font: var(--fs-base) var(--sans); padding: 7px 9px; width: 100%; box-sizing: border-box; }
  input:focus, select:focus { outline: 2px solid var(--accent); outline-offset: -1px; }
  .title { font-size: 17px; padding: 10px var(--s3); margin-bottom: 14px; }
  .grid { display: grid; grid-template-columns: 70px 1fr; gap: 10px var(--s3); align-items: start; }
  .grid label, .lbl { color: var(--dim); font-size: var(--fs-md); padding-top: var(--s2); }
  .chips { display: flex; flex-wrap: wrap; gap: 6px; align-items: center; margin-top: 6px; }
  .grid > .chips { margin-top: 2px; }
  .chips button { background: var(--bg); border: 1px solid var(--border); color: var(--fg); border-radius: 999px; padding: 3px 10px; font: var(--fs-sm) var(--sans); cursor: pointer; }
  .chips button.on { border-color: var(--accent); color: var(--accent); }
  .prio.pA.on { border-color: var(--todo); color: var(--todo); }
  .qa { margin: -8px 0 12px; }
  .tok { border: 1px solid var(--accent); color: var(--accent); border-radius: 999px; padding: 1px 9px; font-size: var(--fs-sm); }
  .pv { font-size: var(--fs-sm); color: var(--done); margin-left: var(--s1); }
  .pv.bad { color: var(--todo); }
  .error { color: var(--todo); font-size: var(--fs-md); margin: var(--s3) 0 0; }
  footer { display: flex; gap: var(--s2); align-items: center; margin-top: 18px; }
  footer span { flex: 1; color: var(--dim); font-size: var(--fs-xs); }
  footer button { background: var(--bg); border: 1px solid var(--border); color: var(--fg); border-radius: var(--radius); padding: 7px 14px; font: var(--fs-md) var(--sans); cursor: pointer; }
  footer .primary { background: var(--accent); border-color: var(--accent); color: var(--bg); font-weight: 600; }
</style>
