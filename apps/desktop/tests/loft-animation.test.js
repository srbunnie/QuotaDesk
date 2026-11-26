import test from "node:test";
import assert from "node:assert/strict";
import { createLoftAnimation } from "../ui/loft-animation.js";

function createHarness() {
  const state = { ready: false, visible: true, focused: true, frames: 0, nextTimer: 1 };
  const timers = new Map();
  const cleared = [];
  const animation = createLoftAnimation({
    isReady: () => state.ready,
    isVisible: () => state.visible,
    hasFocus: () => state.focused,
    onFrame: () => { state.frames++; },
    schedule: (callback, delay) => {
      const id = state.nextTimer++;
      timers.set(id, { callback, delay });
      return id;
    },
    cancel: (id) => { cleared.push(id); timers.delete(id); },
  });
  return { animation, state, timers, cleared };
}

test("animation starts only after the UI is ready, visible, and focused", () => {
  const { animation, state, timers } = createHarness();

  assert.equal(animation.start(), false);
  assert.equal(timers.size, 0);
  state.ready = true;
  state.visible = false;
  assert.equal(animation.start(), false);
  state.visible = true;
  state.focused = false;
  assert.equal(animation.start(), false);
  assert.equal(state.frames, 0);
  assert.equal(timers.size, 0);
});

test("animation renders immediately, keeps one timer, and stops cleanly", () => {
  const { animation, state, timers, cleared } = createHarness();
  state.ready = true;

  assert.equal(animation.start(), true);
  assert.equal(state.frames, 1);
  assert.equal(timers.size, 1);
  const [timerId, timer] = [...timers.entries()][0];
  assert.equal(timer.delay, 1200);

  assert.equal(animation.start(), false);
  assert.equal(timers.size, 1);
  timer.callback();
  assert.equal(state.frames, 2);

  assert.equal(animation.stop(), true);
  assert.deepEqual(cleared, [timerId]);
  assert.equal(timers.size, 0);
  assert.equal(animation.stop(), false);

  assert.equal(animation.start(), true);
  assert.equal(state.frames, 3);
  assert.equal(timers.size, 1);
});
