import { flushSync } from "svelte";

export const MIN_ZOOM = 1;
export const MAX_ZOOM = 5;
export const clampZoom = (zoom: number) => Math.min(MAX_ZOOM, Math.max(MIN_ZOOM, zoom));

/**
 * Lets a page be zoomed with a pinch on a trackpad, or with the wheel while Ctrl or Cmd
 * is held. `by` is called with how much to multiply the zoom by and must resize the page;
 * the point under the pointer then stays where it is.
 */
export function pinch(page: HTMLElement, by: (factor: number) => void) {
  function zoom(factor: number, e: { clientX: number; clientY: number }) {
    const before = page.getBoundingClientRect();
    const [fx, fy] = [(e.clientX - before.left) / before.width, (e.clientY - before.top) / before.height];
    flushSync(() => by(factor));
    const after = page.getBoundingClientRect();
    // The page scrolls sideways in its parent and up and down in the work area.
    if (page.parentElement) page.parentElement.scrollLeft += after.left + fx * after.width - e.clientX;
    const work = page.closest(".work");
    if (work) work.scrollTop += after.top + fy * after.height - e.clientY;
  }
  // Chromium and WebView2 report a pinch as a wheel turn with Ctrl held.
  function wheel(e: WheelEvent) {
    if (!e.ctrlKey && !e.metaKey) return;
    e.preventDefault();
    zoom(Math.exp(-Math.max(-50, Math.min(50, e.deltaY)) * 0.01), e);
  }
  // WebKit, the window on a Mac, reports it as gesture events carrying the total scale.
  let last = 1;
  function gesture(e: Event) {
    e.preventDefault();
    const { scale, clientX, clientY } = e as Event & { scale: number; clientX: number; clientY: number };
    if (e.type === "gesturechange") zoom(scale / last, { clientX, clientY });
    last = e.type === "gesturechange" ? scale : 1;
  }
  const area = page.parentElement ?? page;
  area.addEventListener("wheel", wheel, { passive: false });
  for (const type of ["gesturestart", "gesturechange", "gestureend"]) area.addEventListener(type, gesture);
  return {
    destroy() {
      area.removeEventListener("wheel", wheel);
      for (const type of ["gesturestart", "gesturechange", "gestureend"]) area.removeEventListener(type, gesture);
    },
  };
}
