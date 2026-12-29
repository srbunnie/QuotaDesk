import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import test from "node:test";
import * as model from "../ui/monitor-model.js";

test("card menu keyboard navigation wraps and jumps to either boundary", () => {
  assert.equal(model.menuNavigationIndex("ArrowDown", 2, 3), 0);
  assert.equal(model.menuNavigationIndex("ArrowUp", 0, 3), 2);
  assert.equal(model.menuNavigationIndex("Home", 2, 3), 0);
  assert.equal(model.menuNavigationIndex("End", 0, 3), 2);
  assert.equal(model.menuNavigationIndex("Tab", 1, 3), -1);
  assert.equal(model.menuNavigationIndex("ArrowDown", -1, 0), -1);
});

test("history table exposes all samples over bounded pages in reverse time order", () => {
  const points = Array.from({ length: 103 }, (_, index) => ({ ts: index + 1 }));
  const newest = model.historySamplePage(points, 0);
  const oldest = model.historySamplePage(points, 100);
  assert.equal(newest.points.length, 100);
  assert.equal(newest.points[0].ts, 103);
  assert.deepEqual(oldest.points.map(p => p.ts), [3, 2, 1]);
  assert.equal(oldest.page, 1);
  assert.equal(oldest.pageCount, 2);
  assert.equal(points[0].ts, 1);
  assert.deepEqual(model.historySamplePage([], 0).points, []);
});

test("history dialog offers a labeled semantic table as an alternative to canvas", () => {
  const html = readFileSync(new URL("../ui/index.html", import.meta.url), "utf8");
  const dialog = html.match(/<dialog id="history-dialog"[\s\S]*?<\/dialog>/)[0];
  assert.match(dialog, /<summary>Amostras em tabela<\/summary>/);
  assert.match(dialog, /<caption[^>]*>[^<]+<\/caption>/);
  assert.match(dialog, /<th scope="col">Data e hora<\/th>/);
  assert.match(dialog, /<tbody id="history-sample-rows">/);
});
