const NAV_KEYS = new Set(["ArrowUp", "ArrowDown", "PageUp", "PageDown", "Home", "End", " "]);

/** Coordinates auto-centering vs manual scrolling inside LyricsView without reacting to own scrolls. */
export function createLyricScroller() {
  let userScrolledAt = 0;
  let ownScrollUntil = 0;
  const hasScrollEnd = typeof window !== "undefined" && "onscrollend" in window;

  const markUser = () => {
    userScrolledAt = Date.now();
  };

  function onScrollEnd() {
    ownScrollUntil = Date.now() + 100;
  }

  function onScroll() {
    if (Date.now() > ownScrollUntil) markUser();
  }

  function onKey(e: KeyboardEvent) {
    if (NAV_KEYS.has(e.key)) markUser();
  }

  function centre(el: HTMLElement | undefined, smooth: boolean) {
    if (!el) return;
    ownScrollUntil = Date.now() + (smooth ? (hasScrollEnd ? 5000 : 1200) : 150);
    el.scrollIntoView({ behavior: smooth ? "smooth" : "instant", block: "center" });
  }

  function centreActive(box: HTMLElement | undefined, active: number, smooth: boolean) {
    if (active < 0 || !box || Date.now() - userScrolledAt < 4000) return;
    centre(box.querySelectorAll<HTMLElement>(".line")[active], smooth);
  }

  function observeResize(el: HTMLElement, getActive: () => number) {
    let last = el.clientWidth + el.clientHeight * 10000;
    const ro = new ResizeObserver(() => {
      const now = el.clientWidth + el.clientHeight * 10000;
      if (now === last) return;
      last = now;
      if (Date.now() - userScrolledAt < 4000) return;
      centre(el.querySelectorAll<HTMLElement>(".line")[getActive()], false);
    });
    ro.observe(el);
    return () => ro.disconnect();
  }

  return { hasScrollEnd, markUser, onScrollEnd, onScroll, onKey, centreActive, observeResize };
}
