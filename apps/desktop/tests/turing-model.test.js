import test from "node:test";
import assert from "node:assert/strict";

import {
  computeCardBodyRect,
  computeCardTypography,
  computeTuringLayout,
  normalizeTuringPageSeconds,
  normalizeTuringPerPage,
  normalizeTuringTextScale,
  resolveTuringProviders,
  sliceTuringPage,
  turingPageCount,
} from "../ui/turing-model.js";

test("normalizes Turing customization values and falls back cleanly", () => {
  assert.equal(normalizeTuringPerPage(1), 1);
  assert.equal(normalizeTuringPerPage("2"), 2);
  assert.equal(normalizeTuringPerPage(99), 3);
  assert.equal(normalizeTuringTextScale("xlarge"), "xlarge");
  assert.equal(normalizeTuringTextScale("huge"), "normal");
  assert.equal(normalizeTuringPageSeconds(0), 0);
  assert.equal(normalizeTuringPageSeconds(12), 12);
  assert.equal(normalizeTuringPageSeconds(7), 8);
});

test("filters Turing providers in panel order and preserves a fallback if all filtered out", () => {
  const ordered = ["codex", "claude", "antigravity", "openrouter"];
  assert.deepEqual(resolveTuringProviders(ordered, []), ordered);
  assert.deepEqual(resolveTuringProviders(ordered, ["openrouter", "codex"]), ["codex", "openrouter"]);
  assert.deepEqual(resolveTuringProviders(ordered, ["figma"]), ordered);
});

test("pages Turing providers according to chosen providers-per-page", () => {
  const providers = ["codex", "claude", "antigravity", "openrouter"];
  assert.equal(turingPageCount(providers.length, 1), 4);
  assert.equal(turingPageCount(providers.length, 2), 2);
  assert.equal(turingPageCount(providers.length, 3), 2);
  assert.deepEqual(sliceTuringPage(providers, 1, 2), ["antigravity", "openrouter"]);
  assert.deepEqual(sliceTuringPage(providers, 99, 2), ["antigravity", "openrouter"]);
});

test("hiding personas and header dedicates the whole Turing screen to larger cards", () => {
  const withPersonas = computeTuringLayout({
    landscape: true,
    pageCount: 2,
    totalProviders: 4,
    perPage: 2,
    showPersonas: true,
    showHeader: true,
    textScale: "normal",
  });
  const dataOnly = computeTuringLayout({
    landscape: true,
    pageCount: 2,
    totalProviders: 4,
    perPage: 2,
    showPersonas: false,
    showHeader: false,
    textScale: "xlarge",
  });
  assert.ok(withPersonas.sceneRect !== null);
  assert.equal(dataOnly.sceneRect, null);
  assert.equal(dataOnly.headerH, 0);
  assert.ok(dataOnly.cardRects[0].h > withPersonas.cardRects[0].h + 100);
  assert.ok(dataOnly.typography[0].percentFontPx > withPersonas.typography[0].percentFontPx);
  assert.ok(dataOnly.typography[0].barH > withPersonas.typography[0].barH);
});

test("1-provider landscape view keeps side-by-side loft without cutting cards into footer", () => {
  const layout = computeTuringLayout({
    landscape: true,
    pageCount: 1,
    totalProviders: 4,
    perPage: 1,
    showPersonas: true,
    showHeader: true,
    textScale: "large",
  });
  assert.equal(layout.cardRects.length, 1);
  assert.ok(layout.sceneRect.w < 180);
  assert.ok(layout.cardRects[0].w > 280);
  assert.ok(layout.cardRects[0].y + layout.cardRects[0].h <= layout.height - layout.footerH);
});

test("typography scales monotonically and clamps safely inside compact cards", () => {
  const compactRect = { x: 6, y: 120, w: 152, h: 170 };
  const normal = computeCardTypography(compactRect, "normal");
  const large = computeCardTypography(compactRect, "large");
  const xlarge = computeCardTypography(compactRect, "xlarge");
  assert.ok(large.percentFontPx >= normal.percentFontPx);
  assert.ok(xlarge.percentFontPx >= large.percentFontPx);
  assert.ok(xlarge.percentFontPx <= 44);
  assert.ok(xlarge.barH <= 18);
});

test("card body rect ignores card y offset and stacked quota rows fit without overlap across modes", () => {
  for (const landscape of [true, false]) {
    for (const perPage of [1, 2, 3]) {
      for (const showPersonas of [true, false]) {
        for (const textScale of ["normal", "large", "xlarge"]) {
          const layout = computeTuringLayout({
            landscape,
            pageCount: perPage,
            totalProviders: 4,
            perPage,
            showPersonas,
            showHeader: true,
            textScale,
          });
          layout.cardRects.forEach((rect, index) => {
            const t = layout.typography[index];
            const body = computeCardBodyRect(rect, t.cardHeaderH);
            assert.equal(body.h, Math.max(24, rect.h - t.cardHeaderH - 10));
            const rowH = t.wideSideBySide ? body.h : body.h / 2;
            const rowContentH = Math.max(t.labelFontPx + 2, t.percentFontPx) + 3 + t.barH + Math.max(3, Math.round(t.subFontPx * 0.35)) + t.subFontPx;
            assert.ok(
              rowContentH <= rowH,
              `row content ${rowContentH}px exceeded rowH ${rowH}px (landscape=${landscape}, perPage=${perPage}, personas=${showPersonas}, scale=${textScale})`,
            );
          });
        }
      }
    }
  }
  const portrait3 = computeTuringLayout({ landscape: false, pageCount: 3, totalProviders: 4, perPage: 3, showPersonas: true });
  assert.equal(portrait3.typography[0].wideSideBySide, true);
});
