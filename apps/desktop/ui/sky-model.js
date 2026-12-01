// The sky behind the office windows, ported from the WinForms SkyService/SharedOfficeScene so both
// editions read the same weather the same way. Pure functions: the drawing lives in loft.js.

/** WMO weather code (Open-Meteo, MET Norway mapped to it) to the scene's weather kind. */
export function weatherKind(code) {
  if (code == null || !Number.isFinite(Number(code))) return "clear";
  const c = Number(code);
  if (c === 0) return "clear";
  if (c === 1 || c === 2) return "partly";
  if (c === 3) return "cloudy";
  if (c === 45 || c === 48) return "fog";
  if (c >= 51 && c <= 57) return "drizzle";
  if ((c >= 61 && c <= 67) || (c >= 80 && c <= 82)) return "rain";
  if ((c >= 71 && c <= 77) || c === 85 || c === 86) return "snow";
  if (c >= 95) return "storm";
  return "clear";
}

/** Weather that needs every animation frame (falling drops, flakes, lightning). */
export const isLively = (kind) => ["drizzle", "rain", "storm", "snow"].includes(kind);

const NIGHT = { top: [6, 12, 32], bottom: [22, 36, 78], night: 1 };
const DAWN_DEEP = { top: [22, 30, 76], bottom: [120, 80, 140], night: .75 };
const DAWN = { top: [70, 110, 190], bottom: [255, 170, 120], night: .3 };
const DAY = { top: [58, 142, 232], bottom: [168, 214, 250], night: 0 };
const GOLDEN = { top: [80, 104, 186], bottom: [255, 164, 84], night: .15 };
const DUSK = { top: [34, 36, 96], bottom: [214, 84, 96], night: .6 };
const GREY = { cloudy: .45, fog: .6, drizzle: .5, rain: .62, storm: .78, snow: .5, partly: .12 };

export function mix(a, b, t) {
  return a.map((value, i) => Math.round(value + (b[i] - value) * t));
}

export const rgb = (color, alpha = 1) => `rgba(${color[0]},${color[1]},${color[2]},${alpha})`;

/**
 * Sky colours for a minute of the day, interpolated between the same key frames as WinForms, then greyed
 * by bad weather. Minutes are local; sunrise/sunset default to 06:00/18:00 when the place is unknown.
 */
export function skyState({ minutes, sunrise = 360, sunset = 1080, code = null, cloudCover = null, alwaysNight = false }) {
  const kind = weatherKind(code);
  const keys = [
    [sunrise - 55, NIGHT], [sunrise - 15, DAWN_DEEP], [sunrise + 20, DAWN], [sunrise + 80, DAY],
    [sunset - 90, DAY], [sunset - 25, GOLDEN], [sunset + 12, DUSK], [sunset + 50, NIGHT],
  ];
  let sky = NIGHT;
  if (!alwaysNight && minutes > keys[0][0] && minutes < keys[keys.length - 1][0]) {
    let i = 0;
    while (minutes > keys[i + 1][0]) i++;
    const t = (minutes - keys[i][0]) / (keys[i + 1][0] - keys[i][0]);
    const [a, b] = [keys[i][1], keys[i + 1][1]];
    sky = { top: mix(a.top, b.top, t), bottom: mix(a.bottom, b.bottom, t), night: a.night + (b.night - a.night) * t };
  }
  const grey = GREY[kind] ?? 0;
  if (grey > 0) {
    const greyTop = mix([104, 114, 132], [16, 18, 28], sky.night);
    const greyBottom = mix([150, 158, 172], [30, 34, 48], sky.night);
    sky = { top: mix(sky.top, greyTop, grey), bottom: mix(sky.bottom, greyBottom, grey), night: sky.night };
  }
  const defaultCloud = { clear: 5, partly: 45, cloudy: 90, fog: 80 }[kind] ?? 95;
  return {
    ...sky, kind,
    cloud: Number.isFinite(Number(cloudCover)) && cloudCover !== null ? Number(cloudCover) : (code == null ? 10 : defaultCloud),
    sunT: (minutes - sunrise) / Math.max(1, sunset - sunrise),
  };
}

/** Same deterministic scatter as the WinForms scene (Hash), so drops and stars do not jump between frames. */
export function hash(value) {
  let x = (value | 0) >>> 0;
  x = Math.imul(x ^ (x >>> 16), 0x45d9f3b) >>> 0;
  x = Math.imul(x ^ (x >>> 16), 0x45d9f3b) >>> 0;
  return (x ^ (x >>> 16)) >>> 0;
}

/** A lightning strike on roughly one frame in forty, held for two frames. */
export const lightning = (frame) => hash(Math.floor(frame / 2) * 31 + 7) % 40 === 0;

/** Drops per window, as in WinForms; wide canvases get proportionally more. */
export function dropsFor(kind) {
  return { drizzle: 10, rain: 22, storm: 34 }[kind] ?? 0;
}
