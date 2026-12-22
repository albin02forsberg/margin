import test from "node:test";
import assert from "node:assert/strict";
import { prefillAnswers, prefillTemplate, prefillVars } from "./deepcapture.ts";

const p = { template: "r", url: "https://a.b/x", title: "A page", body: "quote" };

test("url and title become %a, body becomes %i", () => {
  assert.deepEqual(prefillVars(p), { selection: "quote", link: "[[https://a.b/x][A page]]" });
  assert.equal(prefillVars({ ...p, title: "" }).link, "[[https://a.b/x]]");
  assert.equal(prefillVars({ ...p, url: "" }).link, "A page");
});

test("link-named prompts are prefilled", () => {
  assert.deepEqual(prefillAnswers(["clip-link", "Title", "Link"], p), { "clip-link": "[[https://a.b/x][A page]]", Link: "[[https://a.b/x][A page]]" });
  assert.deepEqual(prefillAnswers(["clip-link"], { ...p, url: "", title: "" }), {});
});

test("template is matched by key, unknown or missing falls back to the picker", () => {
  const ts = [{ key: "n" }, { key: "r" }];
  assert.equal(prefillTemplate(ts, p), ts[1]);
  assert.equal(prefillTemplate(ts, { ...p, template: "zz" }), null);
  assert.equal(prefillTemplate(ts, { ...p, template: null }), null);
});
