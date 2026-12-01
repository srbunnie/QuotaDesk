export function createLoftAnimation({ isReady, isVisible, hasFocus = () => true, onFrame, schedule, cancel, intervalMs = 125 }) {
  let timer = null;

  return {
    start() {
      if (timer !== null || !isReady() || !isVisible() || !hasFocus()) return false;
      onFrame();
      timer = schedule(onFrame, intervalMs);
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
