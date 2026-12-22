<script lang="ts">
  import { trapTab } from "$lib/focustrap";
  // Flashcard review: the question, Space/Enter reveals the answer, 1-4 grades it; "again" comes back at the end; s skips, b buries until tomorrow, e stops and opens the card's note.
  import { tick } from "svelte";
  import { cloze, summarise, type Card, type Grade } from "./drill";

  const labels = ["Again", "Hard", "Good", "Easy"];
  let active = $state(false);
  let queue = $state<Card[]>([]);
  let shown = $state(false);
  let info = $state(""); // the deck and its forecast
  let done = $state(0);
  let editing: Card | undefined; // e: open this card's note after closing
  let finals = new Map<Card, Grade>(); // each graded card's last grade
  let started = 0;
  let summary = $state<ReturnType<typeof summarise> | null>(null); // the end-of-session screen, closed with Enter
  let skipped = $state(0); // skipped or buried, not graded
  let box = $state<HTMLElement>();
  let prevFocus: HTMLElement | null = null;
  let busy = false; // a grade is being saved
  let onGrade: (c: Card, g: Grade) => Promise<boolean> = async () => true;
  let onBury: (c: Card) => Promise<boolean> = async () => true;
  let closed: (r: { n: number; skipped: number; edit?: Card }) => void = () => {};

  const parts = $derived(queue[0] ? cloze(queue[0].body) : null); // a cloze card: the body blanked, then revealed

  export const isOpen = () => active;

  /** Review CARDS; GRADE saves one (false: skip the card); ABOUT is shown under the header. BURY pushes a scheduled card to tomorrow (false: failed). Resolves with the numbers graded and skipped, and the card to edit when `e` ended the session. */
  export async function open(cards: Card[], grade: (c: Card, g: Grade) => Promise<boolean>, about = "", bury: (c: Card) => Promise<boolean> = async () => true): Promise<{ n: number; skipped: number; edit?: Card }> {
    prevFocus = document.activeElement as HTMLElement | null;
    [queue, shown, done, skipped, editing, onGrade, onBury, info, summary, active] = [[...cards], false, 0, 0, undefined, grade, bury, about, null, true];
    [finals, started] = [new Map(), Date.now()];
    await tick();
    box?.focus();
    return new Promise((r) => (closed = r));
  }

  function close() {
    active = false;
    prevFocus?.focus();
    closed({ n: done, skipped, edit: editing });
  }

  /** Show the numbers when something was graded, else just close. */
  function finish() {
    if (finals.size) (summary = summarise([...finals.values()], Date.now() - started)), (queue = []);
    else close();
  }

  async function rate(g: Grade) {
    const c = queue[0];
    if (!c || !shown || busy) return;
    busy = true;
    const ok = await onGrade(c, g).finally(() => (busy = false));
    if (ok) (done++, finals.set(c, g));
    queue = ok && g === 1 ? [...queue.slice(1), c] : queue.slice(1);
    shown = false;
    if (!queue.length) finish();
  }

  /** Drop the card without grading; BURIED first writes tomorrow's due date (scheduled cards only). */
  async function skip(buried: boolean) {
    const c = queue[0];
    if (!c || busy) return;
    busy = true;
    const ok = !buried || !c.due || (await onBury(c).finally(() => (busy = false)));
    busy = false;
    if (!ok) return;
    skipped++;
    queue = queue.slice(1);
    shown = false;
    if (!queue.length) finish();
  }

  function key(e: KeyboardEvent) {
    trapTab(e, e.currentTarget as HTMLElement);
    e.stopPropagation();
    if (summary) { if (e.key !== "Escape" && e.key !== "Enter") return e.preventDefault(); close(); }
    else if (e.key === "Escape") finish();
    else if ((e.key === " " || e.key === "Enter") && !shown) shown = true;
    else if (e.key === "e" && queue[0] && !busy) (editing = queue[0]), close();
    else if (e.key === "s" || e.key === "b") skip(e.key === "b");
    else if (shown && /^[1-4]$/.test(e.key)) rate(+e.key as Grade);
    else return;
    e.preventDefault();
  }
</script>

{#if active && (queue[0] || summary)}
  <div class="backdrop" onmousedown={() => (summary ? close() : finish())} role="presentation"></div>
  <div class="dialog" bind:this={box} onkeydown={key} role="dialog" aria-modal="true" aria-label="Flashcard review" tabindex="-1">
    {#if summary}
      <h2>Review done</h2>
      <div class="q">{summary.n} card{summary.n === 1 ? "" : "s"} reviewed in {summary.time}</div>
      <p class="sum">{#each labels as l, i}{l} {summary.counts[i]}{i < 3 ? " · " : ""}{/each} · {summary.again}% Again{skipped ? ` · ${skipped} skipped` : ""}</p>
      <footer><span>↵ or Esc closes</span><button type="button" class="primary" onclick={close}>Done</button></footer>
    {:else}
    <h2>Review · {queue.length} left</h2>
    {#if info}<p class="info">{info}</p>{/if}
    <div class="q">{queue[0].title}</div>
    {#if parts}
      <div class="a">{#each parts as p}{#if typeof p === "string"}{p}{:else if shown}<mark>{p.answer}</mark>{:else}<span class="gap">[{p.hint ?? "..."}]</span>{/if}{/each}</div>
    {:else if shown}
      <div class="a">{queue[0].body}</div>
    {/if}
    {#if shown}
      <footer>
        {#each labels as l, i}
          <button type="button" onclick={() => rate((i + 1) as Grade)}><kbd>{i + 1}</kbd> {l}</button>
        {/each}
      </footer>
      <p class="hint">s skips · b buries until tomorrow · e edits the note</p>
    {:else}
      <footer><span>Space or ↵ shows the answer · s skips · b buries · e edits · Esc stops</span><button type="button" class="primary" onclick={() => (shown = true)}>Show answer</button></footer>
    {/if}
    {/if}
  </div>
{/if}

<style>
  .backdrop { position: fixed; inset: 0; z-index: 499; background: var(--scrim); }
  .dialog {
    position: fixed; top: 12%; left: 50%; transform: translateX(-50%); z-index: 500;
    width: min(560px, calc(100vw - 32px)); background: var(--card); border: 1px solid var(--border);
    border-radius: var(--r); box-shadow: var(--pshadow); padding: 18px 20px; outline: none; box-sizing: border-box;
  }
  h2 { margin: 0 0 var(--s3); font-size: var(--fs-md); color: var(--dim); font-weight: 600; text-transform: uppercase; letter-spacing: 0.05em; }
  .info { margin: calc(-1 * var(--s2)) 0 var(--s3); color: var(--dim); font-size: var(--fs-xs); }
  .q { font-size: var(--fs-lg, 1.2em); font-weight: 600; }
  .a { margin-top: var(--s3); padding-top: var(--s3); border-top: 1px solid var(--border); white-space: pre-wrap; font-family: var(--mono); max-height: 50vh; overflow: auto; }
  mark { background: var(--accent); color: var(--bg); border-radius: 3px; padding: 0 2px; }
  .gap { color: var(--accent); font-weight: 600; }
  footer { display: flex; gap: var(--s2); align-items: center; margin-top: 18px; }
  .sum { margin: var(--s2) 0 0; color: var(--dim); font-size: var(--fs-xs); }
  .hint { margin: var(--s2) 0 0; color: var(--dim); font-size: var(--fs-xs); }
  footer span { flex: 1; color: var(--dim); font-size: var(--fs-xs); }
  footer button { background: var(--bg); border: 1px solid var(--border); color: var(--fg); border-radius: var(--radius); padding: 7px 14px; font: var(--fs-md) var(--sans); cursor: pointer; }
  footer .primary { background: var(--accent); border-color: var(--accent); color: var(--bg); font-weight: 600; }
  kbd { color: var(--dim); font: var(--fs-xs) var(--mono); }
</style>
