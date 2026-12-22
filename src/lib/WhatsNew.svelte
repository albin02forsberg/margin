<script lang="ts">
  import { trapTab } from "$lib/focustrap";
  // "What's new" modal (#1491): the release notes after an update; read-only, Esc / Enter / click outside closes.
  import { tick } from "svelte";

  let active = $state(false);
  let title = $state("");
  let body = $state("");
  let box = $state<HTMLElement>();
  let prevFocus: HTMLElement | null = null;

  export const isOpen = () => active;

  export async function open(t: string, b: string) {
    prevFocus = document.activeElement as HTMLElement | null;
    [title, body, active] = [t, b, true];
    await tick();
    box?.focus();
  }

  function close() {
    active = false;
    prevFocus?.focus();
  }

  function key(e: KeyboardEvent) {
    trapTab(e, e.currentTarget as HTMLElement);
    e.stopPropagation();
    if (e.key === "Escape" || e.key === "Enter") (e.preventDefault(), close());
  }
</script>

{#if active}
  <div class="backdrop" onmousedown={close} role="presentation"></div>
  <div class="dialog whatsnew" bind:this={box} onkeydown={key} role="dialog" aria-modal="true" aria-label="What's new" tabindex="-1">
    <h2>{title}</h2>
    <pre class="body">{body}</pre>
    <footer>Esc to close</footer>
  </div>
{/if}

<style>
  .backdrop { position: fixed; inset: 0; z-index: 499; background: var(--scrim); }
  .dialog {
    position: fixed; top: 8%; left: 50%; transform: translateX(-50%); z-index: 500; max-height: 84vh; display: flex; flex-direction: column;
    width: min(620px, calc(100vw - 32px)); background: var(--card); border: 1px solid var(--border);
    border-radius: var(--r); box-shadow: var(--pshadow); padding: 18px 20px; outline: none; box-sizing: border-box;
  }
  h2 { margin: 0 0 var(--s3); font-size: var(--fs-md); font-weight: 600; }
  .body { margin: 0; overflow: auto; min-height: 0; white-space: pre-wrap; font: var(--fs-sm) var(--mono); }
  footer { margin-top: var(--s3); color: var(--dim); font-size: var(--fs-xs); }
</style>
