(() => {
  const source = document.getElementById("slidown-chrome-config");
  if (!source || typeof Reveal === "undefined") return;
  const reveal = document.querySelector(".reveal");
  const slidesRoot = reveal.querySelector(".slides");
  const sections = node => Array.from(node.children).filter(el => el.tagName === "SECTION");
  const leaves = sections(slidesRoot).flatMap(slide => {
    const children = sections(slide);
    return children.length ? children : [slide];
  });
  leaves.forEach((slide, index) => { slide.dataset.slidownIndex = String(index + 1); });
  const bands = Array.from(source.querySelectorAll(".slidown-band"));
  const frame = () => {
    const el = document.createElement("div");
    el.className = "slidown-chrome-frame";
    el.setAttribute("aria-hidden", "true");
    return el;
  };
  const populate = (target, slide) => {
    target.replaceChildren();
    if (!slide) return;
    const index = Number(slide.dataset.slidownIndex);
    const values = {
      title: source.dataset.title || "", author: source.dataset.author || "",
      date: source.dataset.date || "", slide: String(index || ""), total: String(leaves.length)
    };
    for (const band of bands) {
      const kind = band.dataset.kind;
      const stack = slide.parentElement;
      const hidden = el => el && el.classList &&
        (el.classList.contains("no-chrome") || el.classList.contains("no-" + kind));
      if ((index === 1 && band.dataset.hideFirst === "true") ||
          hidden(slide) || (stack && stack.tagName === "SECTION" && hidden(stack))) continue;
      const clone = band.cloneNode(true);
      clone.style.setProperty("--slidown-size", band.dataset.size + "px");
      clone.style.setProperty("--slidown-inset", band.dataset.inset + "px");
      if (band.dataset.color) clone.style.setProperty("--slidown-color", band.dataset.color);
      for (const span of clone.querySelectorAll(".slidown-band-text")) {
        span.textContent = span.textContent.replace(/\{(title|author|date|slide|total)\}/g,
          (_, key) => values[key]);
      }
      target.appendChild(clone);
    }
  };
  // Copy stack opt-outs onto leaf slides before Reveal's print view reparents
  // them (also survives fragment clones).
  for (const slide of leaves) {
    const stack = slide.parentElement;
    if (stack && stack.tagName === "SECTION") {
      for (const cls of ["no-chrome", "no-header", "no-footer"]) {
        if (stack.classList.contains(cls)) slide.classList.add(cls);
      }
    }
  }
  const screen = frame();
  screen.classList.add("slidown-chrome-screen");
  reveal.appendChild(screen);
  function updateScreen() {
    if (!Reveal.isReady()) return;
    if (Reveal.isPrintView() || Reveal.isScrollView() || Reveal.isOverview()) {
      screen.hidden = true;
      return;
    }
    screen.hidden = false;
    const size = Reveal.getComputedSlideSize();
    const margin = Reveal.getConfig().margin;
    screen.style.width = Math.floor(size.width * (1 + margin)) + "px";
    screen.style.height = Math.floor(size.height * (1 + margin)) + "px";
    screen.style.transform = "translate(-50%, -50%) scale(" + Reveal.getScale() + ")";
    populate(screen, Reveal.getCurrentSlide());
  }
  function updatePrint() {
    screen.hidden = true;
    const config = Reveal.getConfig();
    const size = Reveal.getComputedSlideSize(window.innerWidth, window.innerHeight);
    const pageHeight = Math.floor(size.height * (1 + config.margin));
    const stride = Math.max(1, pageHeight + (config.pdfPageHeightOffset || 0));
    for (const page of reveal.querySelectorAll(".pdf-page")) {
      const slide = Array.from(page.children).find(el => el.tagName === "SECTION");
      if (!slide) continue;
      for (const old of page.querySelectorAll(":scope > .slidown-chrome-frame")) old.remove();
      const count = Math.max(1, Math.round(page.offsetHeight / stride));
      for (let i = 0; i < count; ++i) {
        const printFrame = frame();
        printFrame.style.left = "0";
        printFrame.style.right = "0";
        printFrame.style.top = (i * stride) + "px";
        printFrame.style.height = pageHeight + "px";
        populate(printFrame, slide);
        page.appendChild(printFrame);
      }
    }
  }
  for (const event of ["ready", "slidechanged", "resize", "overviewshown", "overviewhidden", "scrollviewshown", "scrollviewhidden"]) {
    Reveal.on(event, updateScreen);
  }
  Reveal.on("pdf-ready", updatePrint);
  window.addEventListener("resize", updateScreen);
  if (Reveal.isReady()) updateScreen();
  if (reveal.querySelector(".pdf-page")) updatePrint();
  // Some embedded browsers finalize dimensions after the ready event.
  // Observe the wrapper as well as window resize and slide events.
  if (typeof ResizeObserver !== "undefined") {
    const observer = new ResizeObserver(updateScreen);
    observer.observe(reveal);
  }
})();
