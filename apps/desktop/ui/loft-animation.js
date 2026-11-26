export function createLoftAnimation({ isReady, isVisible, hasFocus, onFrame, schedule, cancel }) {
  let timer = null;

  return {
    start() {
      if (timer !== null || !isReady() || !isVisible() || !hasFocus()) return false;
      onFrame();
      timer = schedule(onFrame, 1200);
      return true;
    },

    stop() {
      if (timer === null) return false;
      cancel(timer);
      timer = null;
      return true;
    },
  };
}
