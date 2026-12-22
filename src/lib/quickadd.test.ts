import { test } from "node:test";
import assert from "node:assert/strict";
import { parseQuickAdd } from "./quickadd.ts";

test("tags and priority from the end", () => {
  const q = parseQuickAdd("Call Anna #work #home !a");
  assert.deepEqual([q.title, q.tags, q.priority], ["Call Anna", ["work", "home"], "A"]);
});
test("date candidates longest first", () => {
  const q = parseQuickAdd("Call Anna fri 14:00 #work !A");
  assert.equal(q.title, "Call Anna fri 14:00");
  assert.deepEqual(q.dates, [{ title: "Call Anna", date: "fri 14:00" }, { title: "Call Anna fri", date: "14:00" }]);
});
test("mid-title tokens untouched", () => {
  const q = parseQuickAdd("monday #1 meeting notes");
  assert.deepEqual([q.title, q.tags, q.dates], ["monday #1 meeting notes", [], []]);
});
test("title never empty", () => {
  assert.equal(parseQuickAdd("#work").title, "#work");
  assert.deepEqual(parseQuickAdd("tomorrow").dates, []);
  assert.equal(parseQuickAdd("#").title, "#");
  assert.deepEqual(parseQuickAdd("x #a #a").tags, ["a"]);
});
test("multi-word date phrases", () => {
  assert.deepEqual(parseQuickAdd("Call Anna next fri 14:00").dates[0], { title: "Call Anna", date: "next fri 14:00" });
  assert.deepEqual(parseQuickAdd("Pay rent in 3 days").dates[0], { title: "Pay rent", date: "in 3 days" });
  assert.deepEqual(parseQuickAdd("Call back in 2 hours").dates[0], { title: "Call back", date: "in 2 hours" });
  assert.deepEqual(parseQuickAdd("Tea in 30 min").dates[0], { title: "Tea", date: "in 30 min" });
  assert.deepEqual(parseQuickAdd("Tea in 2h #home").dates[0], { title: "Tea", date: "in 2h" });
  assert.deepEqual(parseQuickAdd("Tea in 2m").dates, []); // m is months in org, not minutes
  assert.deepEqual(parseQuickAdd("Report eom").dates, [{ title: "Report", date: "eom" }]);
  assert.deepEqual(parseQuickAdd("Report eoy").dates, [{ title: "Report", date: "eoy" }]);
  assert.deepEqual(parseQuickAdd("Report end of year").dates[0], { title: "Report", date: "end of year" });
  assert.deepEqual(parseQuickAdd("Call this fri 14:00").dates[0], { title: "Call", date: "this fri 14:00" });
  assert.deepEqual(parseQuickAdd("Gym +2tue").dates, [{ title: "Gym", date: "+2tue" }]);
  assert.deepEqual(parseQuickAdd("Gym -wed").dates, [{ title: "Gym", date: "-wed" }]);
  assert.deepEqual(parseQuickAdd("Plan -x").dates, []);
  assert.deepEqual(parseQuickAdd("Close books end of month").dates[0], { title: "Close books", date: "end of month" });
  assert.deepEqual(parseQuickAdd("Plan the next").dates, []);
  assert.deepEqual(parseQuickAdd("next week").dates, []); // the title never ends up empty
});
test("month names and am/pm", () => {
  assert.deepEqual(parseQuickAdd("Dentist jun 5 3pm").dates[0], { title: "Dentist", date: "jun 5 3pm" });
  assert.deepEqual(parseQuickAdd("Lunch 5 june").dates[0], { title: "Lunch", date: "5 june" });
  assert.deepEqual(parseQuickAdd("Trip June 5th, 2027").dates[0], { title: "Trip", date: "June 5th, 2027" });
  assert.deepEqual(parseQuickAdd("Call Bob fri 3 pm").dates[0], { title: "Call Bob", date: "fri 3 pm" });
  assert.deepEqual(parseQuickAdd("Standup noon").dates, [{ title: "Standup", date: "noon" }]);
  assert.deepEqual(parseQuickAdd("Plan may party").dates, []);
});
