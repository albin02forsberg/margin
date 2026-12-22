import { test } from "node:test";
import assert from "node:assert/strict";
import { worked, parseWhen, naive, dayTime, inactiveStamp, focusLeft, overLong, nextDay } from "./clock.ts";

test("focus countdown: minutes to the break, due once reached, empty when off", () => {
  const now = new Date(2026, 9, 13, 10, 0, 30);
  assert.equal(focusLeft("2026-10-13T09:22:00", 50, now), "break in 12m"); // 11.5 left, rounded up
  assert.equal(focusLeft("2026-10-13T09:00:00", 90, now), "break in 30m");
  assert.equal(focusLeft("2026-10-13T08:00:00", 150, now), "break in 30m");
  assert.equal(focusLeft("2026-10-13T07:00:00", 240, now), "break in 1h 00m");
  assert.equal(focusLeft("2026-10-13T09:10:00", 50, now), "break due");
  assert.equal(focusLeft("2026-10-13T09:22:00", 0, now), "");
  assert.equal(focusLeft(null, 50, now), "");
});

const day = (date: string, hours: number, expected: number) => ({ date, hours, expected, leave: "", leave_hours: 0 });

test("worked today: progress against the day's target, capped, with time left", () => {
  const week = [day("2026-10-12", 8, 8), day("2026-10-13", 5.6, 8), day("2026-10-14", 9, 8)];
  assert.deepEqual(worked(week, "2026-10-13"), { hours: 5.6, expected: 8, progress: 0.7, left: 8 - 5.6 });
  assert.deepEqual(worked(week, "2026-10-14"), { hours: 9, expected: 8, progress: 1, left: 0 });
});

test("worked today: no target (weekend, time off) or no data", () => {
  assert.deepEqual(worked([day("2026-10-18", 0, 0)], "2026-10-18"), { hours: 0, expected: 0, progress: 0, left: 0 });
  assert.equal(worked([day("2026-10-18", 2, 0)], "2026-10-18").progress, 1);
  assert.deepEqual(worked([], "2026-10-18"), { hours: 0, expected: 0, progress: 0, left: 0 });
});

test("parseWhen: minutes ago, HH:MM today, yesterday rollover, garbage", () => {
  const now = new Date(2026, 9, 14, 10, 0, 0);
  assert.equal(naive(parseWhen("25", now)!), "2026-10-14T09:35:00");
  assert.equal(naive(parseWhen(" 9:05 ", now)!), "2026-10-14T09:05:00");
  assert.equal(naive(parseWhen("23:30", now)!), "2026-10-13T23:30:00");
  for (const bad of ["", "abc", "25:00", "10:75", "-5", "1.5"]) assert.equal(parseWhen(bad, now), null, bad);
});
test("parseWhen: am/pm, a time still ahead is yesterday", () => {
  const now = new Date(2026, 9, 14, 10, 0, 0);
  assert.equal(naive(parseWhen("9am", now)!), "2026-10-14T09:00:00");
  assert.equal(naive(parseWhen("9:30 AM", now)!), "2026-10-14T09:30:00");
  assert.equal(naive(parseWhen("3pm", now)!), "2026-10-13T15:00:00");
  assert.equal(naive(parseWhen("12am", now)!), "2026-10-14T00:00:00");
  assert.equal(naive(parseWhen("12pm", now)!), "2026-10-13T12:00:00");
  for (const bad of ["0pm", "13pm", "3:75pm", "pm", "3 p"]) assert.equal(parseWhen(bad, now), null, bad);
});

test("dayTime: HH:MM or HHMM on a day, else null", () => {
  assert.equal(dayTime("2026-10-13", "9:30"), "2026-10-13T09:30:00");
  assert.equal(dayTime("2026-10-13", " 0930 "), "2026-10-13T09:30:00");
  for (const bad of ["", "9", "24:00", "12:60", "ab:cd", "9:3"]) assert.equal(dayTime("2026-10-13", bad), null, bad);
});

test("inactiveStamp: English weekday, zero-padded local time", () => {
  assert.equal(inactiveStamp(new Date(2026, 9, 12, 9, 5)), "[2026-10-12 Mon 09:05]");
  assert.equal(inactiveStamp(new Date(2026, 0, 4, 0, 0)), "[2026-01-04 Sun 00:00]");
});

test("overLong: the running session has passed max_session_hours", () => {
  const now = new Date("2026-10-13T12:00:00");
  assert.equal(overLong("2026-10-13T08:00:00", 4, now), true); // at
  assert.equal(overLong("2026-10-13T08:01:00", 4, now), false);
  assert.equal(overLong("2026-10-13T09:00:00", 2.5, now), true);
  assert.equal(overLong("2026-10-13T08:00:00", 0, now), false); // off
  assert.equal(overLong(null, 4, now), false);
});

test("midnight rollover: today's view follows, a browsed day stays", () => {
  assert.equal(nextDay("2026-10-13", "2026-10-13", "2026-10-14"), "2026-10-14");
  assert.equal(nextDay("2026-10-10", "2026-10-13", "2026-10-14"), "2026-10-10");
});
