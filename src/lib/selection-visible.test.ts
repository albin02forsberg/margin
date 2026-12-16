import { test } from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";

// The selection is drawn below the text, so line/mark backgrounds must be translucent.
const src = readFileSync(new URL("./editor.ts", import.meta.url), "utf8");
for (const sel of [".cm-activeLine", ".cm-org-tag", ".cm-org-ts-inactive", ".cm-org-em-v, .cm-org-em-c", ".cm-org-block"]) {
  test(`${sel} background is translucent`, () => {
    const line = src.split("\n").find((l) => l.includes(`"${sel}": {`));
    assert.ok(line, "rule found");
    const m = line.match(/background(?:Color)?: "([^"]*)"/);
    assert.ok(m && m[1].startsWith("color-mix(") && m[1].endsWith("transparent)"), String(m?.[1]));
  });
}
