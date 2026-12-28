/**
 * Turns pointer and keyboard events on a button into one press and one release.
 * Letting go anywhere, losing the window or leaving the page all count as a release, so the
 * button can't stay down by accident.
 */
export function hold(press: () => void, release: () => void) {
  return (node: HTMLElement) => {
    let down = false;
    const start = () => {
      if (down) return;
      down = true;
      press();
    };
    const end = () => {
      if (!down) return;
      down = false;
      release();
    };
    const isKey = (e: KeyboardEvent) => e.key === ' ' || e.key === 'Enter';
    const hidden = () => {
      if (document.hidden) end();
    };
    const off = new AbortController();
    const on = { signal: off.signal };
    node.addEventListener('pointerdown', (e) => {
      if (e.button !== 0 || !e.isPrimary) return;
      node.setPointerCapture(e.pointerId);
      start();
    }, on);
    node.addEventListener('pointerup', end, on);
    node.addEventListener('pointercancel', end, on);
    node.addEventListener('lostpointercapture', end, on);
    // A long press opens a menu on phones, which would end the hold.
    node.addEventListener('contextmenu', (e) => e.preventDefault(), on);
    node.addEventListener('keydown', (e) => {
      if (!isKey(e)) return;
      e.preventDefault();
      if (!e.repeat) start();
    }, on);
    node.addEventListener('keyup', (e) => {
      if (isKey(e)) end();
    }, on);
    node.addEventListener('blur', end, on);
    window.addEventListener('blur', end, on);
    document.addEventListener('visibilitychange', hidden, on);
    return () => {
      end();
      off.abort();
    };
  };
}
