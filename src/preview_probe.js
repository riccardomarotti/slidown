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
  // Visibility alone misses an unstyled clone: all three cells may be
  // stacked vertically and both bands may be at the top. Check geometry.
  const rect = el => el && el.getBoundingClientRect();
  const frameRect = rect(screen);
  const headerRect = rect(header), footerRect = rect(footer);
  const centerX = r => r.left + r.width / 2;
  const centerY = r => r.top + r.height / 2;
  const row = band => {
    if (!band) return false;
    const cells = ["left", "center", "right"].map(side =>
      band.querySelector(".slidown-band-" + side));
    if (cells.some(cell => !cell || !cell.textContent.trim())) return false;
    const [left, middle, right] = cells.map(rect);
    const bandRect = rect(band);
    return getComputedStyle(band).display === "grid" &&
      getComputedStyle(band).position === "absolute" &&
      left.width > 0 && middle.width > 0 && right.width > 0 &&
      centerX(left) < centerX(middle) && centerX(middle) < centerX(right) &&
      Math.abs(centerX(middle) - centerX(bandRect)) <= 2 &&
      Math.abs(centerY(left) - centerY(middle)) <= 2 &&
      Math.abs(centerY(right) - centerY(middle)) <= 2 &&
      left.right <= middle.left + 1 && middle.right <= right.left + 1;
  };
  const logoRect = rect(logo);
  const logoCell = logo && rect(logo.closest(".slidown-band-cell"));
  const scale = frameRect && screen.offsetWidth ? frameRect.width / screen.offsetWidth : 0;
  const maxLogoHeight = header ? Math.min(44, Number(header.dataset.size) * 1.45) : 0;
  const positioned = Boolean(frameRect && headerRect && footerRect &&
    headerRect.top >= frameRect.top - 1 &&
    headerRect.top <= frameRect.top + frameRect.height * 0.15 &&
    footerRect.bottom <= frameRect.bottom + 1 &&
    footerRect.bottom >= frameRect.bottom - frameRect.height * 0.15 &&
    headerRect.bottom < footerRect.top);
  // The test fixture is a 1600x800 SVG. Some WebKit versions report
  // naturalWidth/naturalHeight for SVGs at their CSS-resolved size, not
  // their original intrinsic dimensions. Check the actual rendered box
  // against the known fixture and the permitted height/width instead.
  const fixtureWidth = 1600, fixtureHeight = 800;
  const sizedLogo = Boolean(logoRect && logoCell && scale > 0 &&
    logoRect.width > 0 && logoRect.height > 0 &&
    logoRect.height <= maxLogoHeight * scale + 1 &&
    logoRect.width <= logoCell.width * 0.55 + 1 &&
    logoRect.width < fixtureWidth * scale &&
    logoRect.height < fixtureHeight * scale &&
    Math.abs(logoRect.width - logoRect.height * fixtureWidth / fixtureHeight) <= 1);
  return {
    ready: true, scroll: Reveal.isScrollView(),
    layout: Boolean(document.head.querySelector("#slidown-chrome-style")) &&
      positioned && row(header) && row(footer) && sizedLogo,
    geometry: { positioned, headerRow: row(header), footerRow: row(footer), sizedLogo,
      cssInHead: Boolean(document.head.querySelector("#slidown-chrome-style")),
      logoNatural: logo && [logo.naturalWidth, logo.naturalHeight] },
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
