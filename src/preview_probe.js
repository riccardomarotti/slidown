(() => {
  if (!window.Reveal || !Reveal.isReady()) return { ready: false, url: location.href };
  const screen = document.querySelector(".slidown-chrome-screen");
  const header = screen && screen.querySelector(".slidown-header");
  const footer = screen && screen.querySelector(".slidown-footer");
  const logo = header && header.querySelector("img");
  const bounds = el => {
    if (!el) return null;
    const r = el.getBoundingClientRect(), s = getComputedStyle(el);
    return { x: r.x, y: r.y, width: r.width, height: r.height,
      display: s.display, visibility: s.visibility, text: el.textContent,
      hidden: el.hidden };
  };
  const visible = el => {
    if (!el || !el.getClientRects().length || getComputedStyle(el).visibility === "hidden") return false;
    const r = el.getBoundingClientRect();
    return r.width > 0 && r.height > 0 && r.left >= -1 && r.right <= innerWidth + 1 &&
      r.top >= -1 && r.bottom <= innerHeight + 1;
  };
  return {
    ready: true, scroll: Reveal.isScrollView(),
    background: getComputedStyle(document.body).backgroundColor,
    header: visible(header) && header.textContent.includes("HEADERMARK"),
    footer: visible(footer) && footer.textContent.includes("FOOTERMARK 1/2"),
    logo: visible(logo) && logo.complete && logo.naturalWidth > 0,
    details: { viewport: [innerWidth, innerHeight], scale: Reveal.getScale(),
      screen: bounds(screen), header: bounds(header), footer: bounds(footer),
      logo: bounds(logo), logoLoaded: logo && logo.naturalWidth,
      current: Reveal.getCurrentSlide()?.dataset.slidownIndex,
      source: Boolean(document.getElementById("slidown-chrome-config")) }
  };
})()
