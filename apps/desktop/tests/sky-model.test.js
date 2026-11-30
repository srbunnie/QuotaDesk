import test from "node:test";
import assert from "node:assert/strict";
import { dropsFor, isLively, lightning, skyState, weatherKind } from "../ui/sky-model.js";

test("WMO codes map to the same weather kinds as the WinForms scene", () => {
  assert.equal(weatherKind(0), "clear");
  assert.equal(weatherKind(2), "partly");
  assert.equal(weatherKind(3), "cloudy");
  assert.equal(weatherKind(48), "fog");
  assert.equal(weatherKind(53), "drizzle");
  assert.equal(weatherKind(63), "rain");
  assert.equal(weatherKind(81), "rain");
  assert.equal(weatherKind(75), "snow");
  assert.equal(weatherKind(95), "storm");
  assert.equal(weatherKind(null), "clear");
  assert.ok(isLively("rain") && isLively("storm") && !isLively("cloudy"));
  assert.equal(dropsFor("storm"), 34);
});

test("the sky follows the sun and greys out in bad weather", () => {
  const noon = skyState({ minutes: 720, sunrise: 330, sunset: 1110 });
  assert.equal(noon.night, 0);
  assert.deepEqual(noon.top, [58, 142, 232]);
  const midnight = skyState({ minutes: 30, sunrise: 330, sunset: 1110 });
  assert.equal(midnight.night, 1);
  const storm = skyState({ minutes: 720, sunrise: 330, sunset: 1110, code: 95, cloudCover: 100 });
  assert.equal(storm.kind, "storm");
  assert.ok(storm.top[2] < noon.top[2], "a storm sky is darker than a clear one");
  assert.equal(storm.cloud, 100);
  assert.equal(skyState({ minutes: 720, alwaysNight: true }).night, 1);
});

test("lightning strikes now and then, never every frame", () => {
  const strikes = Array.from({ length: 4000 }, (_, frame) => lightning(frame)).filter(Boolean).length;
  assert.ok(strikes > 20 && strikes < 400, `strikes: ${strikes}`);
});
