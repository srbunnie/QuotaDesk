export function normalizeTuringPerPage(value) {
  const numeric = Number(value);
  return numeric === 1 || numeric === 2 || numeric === 3 ? numeric : 3;
}

export function normalizeTuringTextScale(value) {
  const text = String(value ?? "").trim().toLowerCase();
  return text === "large" || text === "xlarge" || text === "normal" ? text : "normal";
}

export function normalizeTuringPageSeconds(value) {
  const numeric = Number(value);
  return [0, 5, 8, 12, 20].includes(numeric) ? numeric : 8;
}

export function resolveTuringProviders(orderedPanelIds, turingFilterIds) {
  const panelList = Array.isArray(orderedPanelIds) ? [...orderedPanelIds] : [];
  if (!Array.isArray(turingFilterIds) || !turingFilterIds.length) return panelList;
  const wanted = new Set(turingFilterIds);
  const filtered = panelList.filter((id) => wanted.has(id));
  return filtered.length ? filtered : panelList;
}

export function turingPageCount(totalProviders, perPage) {
  const safeTotal = Math.max(0, Number(totalProviders) || 0);
  const safePerPage = normalizeTuringPerPage(perPage);
  return Math.max(1, Math.ceil(safeTotal / safePerPage));
}

export function sliceTuringPage(providers, pageIndex, perPage) {
  const list = Array.isArray(providers) ? providers : [];
  const safePerPage = normalizeTuringPerPage(perPage);
  const pages = turingPageCount(list.length, safePerPage);
  const safePage = Math.max(0, Math.min(Number(pageIndex) || 0, pages - 1));
  return list.slice(safePage * safePerPage, safePage * safePerPage + safePerPage);
}

export function computeTuringLayout({
  landscape = false,
  width = landscape ? 480 : 320,
  height = landscape ? 320 : 480,
  pageCount = 0,
  totalProviders = pageCount,
  perPage = 3,
  showPersonas = true,
  showHeader = true,
  textScale = "normal",
  roomAspectWidth = 498,
  sceneHeight = 320,
} = {}) {
  const pad = 6;
  const gap = 6;
  const safePerPage = normalizeTuringPerPage(perPage);
  const safeCount = Math.max(0, Math.min(safePerPage, Number(pageCount) || 0));
  const safeScale = normalizeTuringTextScale(textScale);
  const headerH = showHeader ? (landscape ? 28 : 34) : 0;
  const footerH = totalProviders > safePerPage ? 18 : 0;
  const topY = headerH ? headerH + 5 : pad;
  const availH = Math.max(40, height - topY - pad - footerH);

  let sceneRect = null;
  let cardRects = [];

  if (landscape) {
    if (showPersonas && safeCount === 1) {
      const sceneW = 158;
      sceneRect = { x: pad, y: topY, w: sceneW, h: availH };
      cardRects = [{
        x: pad + sceneW + gap,
        y: topY,
        w: Math.max(120, width - pad * 2 - sceneW - gap),
        h: availH,
      }];
    } else {
      let cardsTop = topY;
      if (showPersonas && safeCount > 0) {
        const maxSceneH = safeCount >= 3 ? 84 : safeCount === 2 ? 96 : 114;
        const naturalH = (width - pad * 2) * sceneHeight / (roomAspectWidth * safeCount);
        const sceneH = Math.round(Math.min(maxSceneH, naturalH));
        sceneRect = { x: pad, y: topY, w: width - pad * 2, h: sceneH };
        cardsTop = sceneRect.y + sceneRect.h + gap;
      }
      const cardsH = Math.max(40, height - cardsTop - pad - footerH);
      const cols = Math.max(1, safeCount);
      const cardW = (width - pad * 2 - gap * (cols - 1)) / cols;
      cardRects = Array.from({ length: safeCount }, (_, i) => ({
        x: pad + i * (cardW + gap),
        y: cardsTop,
        w: cardW,
        h: cardsH,
      }));
    }
  } else {
    let cardsTop = topY;
    if (showPersonas && safeCount > 0) {
      const maxSceneH = safeCount >= 3 ? 78 : 96;
      const naturalH = (width - pad * 2) * sceneHeight / (roomAspectWidth * safeCount);
      const sceneH = Math.round(Math.min(maxSceneH, naturalH));
      sceneRect = { x: pad, y: topY, w: width - pad * 2, h: sceneH };
      cardsTop = sceneRect.y + sceneRect.h + gap;
    }
    const slots = Math.max(1, safeCount);
    const cardsH = Math.max(40, height - cardsTop - pad - footerH);
    const cardH = (cardsH - gap * (slots - 1)) / slots;
    cardRects = Array.from({ length: safeCount }, (_, i) => ({
      x: pad,
      y: cardsTop + i * (cardH + gap),
      w: width - pad * 2,
      h: cardH,
    }));
  }

  return {
    width,
    height,
    pad,
    gap,
    headerH,
    footerH,
    sceneRect,
    cardRects,
    typography: cardRects.map((rect) => computeCardTypography(rect, safeScale)),
  };
}

export function computeCardBodyRect(rect, cardHeaderH) {
  const x = (Number(rect?.x) || 0) + 9;
  const headerH = Number(cardHeaderH) || 0;
  const y = (Number(rect?.y) || 0) + headerH + 4;
  const w = Math.max(40, (Number(rect?.w) || 120) - 18);
  const h = Math.max(24, (Number(rect?.h) || 80) - headerH - 10);
  return { x, y, w, h };
}

export function computeCardTypography(rect, textScale = "normal", rowCount = 2) {
  const safeScale = normalizeTuringTextScale(textScale);
  const mul = safeScale === "xlarge" ? 1.28 : safeScale === "large" ? 1.14 : 1.0;
  const w = Math.max(100, Number(rect?.w) || 150);
  const h = Math.max(80, Number(rect?.h) || 160);
  const safeRows = Math.max(1, Math.min(2, Number(rowCount) || 2));

  const inlineStatus = w >= 210;
  const wideSideBySide = safeRows > 1 && ((w >= 350 && h < 190) || (w >= 280 && h < 145));
  const logoSize = Math.round(clamp(Math.min(w * 0.11, h * 0.15) * (0.9 + (mul - 1) * 0.4), 22, 36));
  const nameFontPx = Math.round(clamp((w >= 260 ? 18 : w >= 200 ? 15.5 : 13.5) * mul, 13, 24));
  const statusFontPx = Math.round(clamp((inlineStatus ? 11 : 10.5) * (0.95 + (mul - 1) * 0.45), 10, 14));
  const cardHeaderH = inlineStatus
    ? Math.max(logoSize + 12, Math.round(nameFontPx + 18))
    : Math.max(logoSize + 18, Math.round(nameFontPx + statusFontPx + 14));

  const bodyH = Math.max(36, h - cardHeaderH - 10);
  const rowH = safeRows === 1 || wideSideBySide ? bodyH : bodyH / 2;

  const baseLabel = w >= 280 ? 14.5 : w >= 210 ? 12.5 : 11.2;
  const basePct = w >= 280 && rowH >= 95 ? 34 : w >= 210 && rowH >= 85 ? 27 : rowH >= 85 ? 23 : 18.5;
  const baseSub = w >= 280 ? 13 : w >= 210 ? 11.5 : 10.5;
  const baseBar = rowH >= 100 ? 14 : rowH >= 75 ? 11 : 8;

  // Clamp vertically with sub-bounds ordered (min <= max) so 2 stacked rows never collide even at xlarge scale.
  const maxSub = Math.max(10, Math.min(16, Math.floor(rowH * 0.21)));
  const subFontPx = Math.round(clamp(baseSub * mul, Math.min(10.5, maxSub), maxSub));
  const maxLabel = Math.max(10, Math.min(20, maxSub + 2));
  const labelFontPx = Math.round(clamp(baseLabel * mul, Math.min(11, maxLabel), maxLabel));
  const maxBar = Math.max(6, Math.floor(rowH * 0.18));
  const barH = Math.round(clamp(baseBar * (0.95 + (mul - 1) * 0.35), Math.min(7, maxBar), maxBar));
  const budgetForPct = Math.max(16, Math.floor(rowH - barH - subFontPx - 14));
  const maxPct = Math.min(44, Math.max(16, Math.min(Math.floor(rowH * 0.46), budgetForPct)));
  const percentFontPx = Math.round(clamp(basePct * mul, Math.min(17, maxPct), maxPct));

  return {
    inlineStatus,
    wideSideBySide,
    logoSize,
    cardHeaderH,
    nameFontPx,
    statusFontPx,
    labelFontPx,
    percentFontPx,
    subFontPx,
    barH,
  };
}

function clamp(value, min, max) {
  return Math.max(min, Math.min(max, value));
}
