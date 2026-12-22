// margin://capture (#1631): how a link's url / title / body prefill a capture template.
import { linkFor } from "./weblink.ts";

export type Prefill = { template: string | null; url: string; title: string; body: string };

/** `%i` (selection) is the body, `%a` (link) is `[[url][title]]` (the bare title when there is no url). */
export function prefillVars(p: Prefill): { selection: string; link: string } {
  return { selection: p.body, link: p.url ? linkFor(p.url, p.title) : p.title };
}

/** The template whose key is the link's `template=`; null (the picker) when missing or unknown. */
export const prefillTemplate = <T extends { key: string }>(tpls: T[], p: Prefill): T | null => (p.template && tpls.find((t) => t.key === p.template)) || null;

/** Prompt answers the prefill supplies: any prompt named like a link (`clip-link`, `Link`) gets the link. */
export function prefillAnswers(names: string[], p: Prefill): Record<string, string> {
  const link = prefillVars(p).link;
  return link ? Object.fromEntries(names.filter((n) => /link/i.test(n)).map((n) => [n, link])) : {};
}

/** Silent filing (`deep_link_silent`): the answers when the setting is on and the link fills every prompt of the template
 *  (so no `%^t`/`%^g`, no unrelated text prompt), else null and the prompt dialog shows. */
export function silentAnswers(on: boolean, prompts: { name: string; kind: string }[], p: Prefill): Record<string, string> | null {
  if (!on) return null;
  const given = prefillAnswers(prompts.filter((q) => q.kind === "text").map((q) => q.name), p);
  return prompts.every((q) => q.kind === "text" && q.name in given) ? given : null;
}
