// Finds faults that people who build a page want to know about. It only reads the page.
const browaiAudit = ({ walk, clean, short, isShown, isNative, roleOf, nameOf, idOf, labelledBy, labelText, innerLabel, changed }) => {
  const MOST = 40, MOST_ERRORS = 50, MOST_CULPRITS = 5;
  // The least that WCAG 2.2 AA accepts.
  const TARGET = 24, CONTRAST = 4.5, CONTRAST_LARGE = 3;
  const LARGE = 24, LARGE_BOLD = 18.66, BOLD = 700;

  // What went wrong while the page ran, and the pictures that did not arrive.
  const errors = [], lost = new WeakSet();

  function remember(text, source, line) {
    if (errors.length === MOST_ERRORS) return;
    errors.push({ time: Date.now(), text: short(text) || "unknown error", source: clean(source), line: line || 0 });
    changed();
  }
  addEventListener("error", (event) => {
    if (event instanceof ErrorEvent) remember(event.message, event.filename, event.lineno);
    else if (event.target instanceof HTMLImageElement) lost.add(event.target);
  }, true);
  addEventListener("load", ({ target }) => { if (target instanceof HTMLImageElement) lost.delete(target); }, true);
  addEventListener("unhandledrejection", ({ reason }) =>
    remember(`Unhandled promise: ${reason?.message || reason || "rejected"}`, "", 0), true);

  // Where an element is, in the words of a style sheet: at most three steps, from the nearest id.
  function placeOf(element) {
    const steps = [];
        for (let node = element; node instanceof Element && steps.length < 3; node = node.parentElement) {
      if (steps.length && node === document.body) break;
      const classes = [...node.classList].slice(0, 2).map((name) => `.${name}`).join("");
      steps.unshift(node.tagName.toLowerCase() + (node.id ? `#${node.id}` : classes));
      if (node.id) break;
    }
    return clean(steps.join(" > ")).slice(0, 120);
  }

  const colors = new Map();
  let pencil;
  // Any colour of CSS as red, green, blue and opacity.
  function parse(color) {
    if (!colors.has(color)) {
      const plain = color.match(/^rgba?\((\d+), (\d+), (\d+)(?:, ([\d.]+))?\)$/);
      if (plain) {
        colors.set(color, [+plain[1], +plain[2], +plain[3], plain[4] === undefined ? 1 : +plain[4]]);
      } else {
        pencil ||= Object.assign(document.createElement("canvas"), { width: 1, height: 1 })
          .getContext("2d", { willReadFrequently: true });
        pencil.clearRect(0, 0, 1, 1);
        pencil.fillStyle = color;
        pencil.fillRect(0, 0, 1, 1);
        const [red, green, blue, alpha] = pencil.getImageData(0, 0, 1, 1).data;
        colors.set(color, [red, green, blue, alpha / 255]);
      }
    }
    return colors.get(color);
  }

  const over = (below, [red, green, blue, alpha]) =>
    [red, green, blue].map((part, index) => part * alpha + below[index] * (1 - alpha));
  const hex = (color) => "#" + color.map((part) => Math.round(part).toString(16).padStart(2, "0")).join("");

  function brightness(color) {
    const [red, green, blue] = color.map((part) => {
      const share = part / 255;
      return share <= 0.04045 ? share / 12.92 : ((share + 0.055) / 1.055) ** 2.4;
    });
    return 0.2126 * red + 0.7152 * green + 0.0722 * blue;
  }
  function contrast(one, other) {
    const [low, high] = [brightness(one), brightness(other)].sort((a, b) => a - b);
    return (high + 0.05) / (low + 0.05);
  }

  // What lies behind an element, or null when that is a picture or cannot be told.
  function backdrop(element) {
    const layers = [];
    for (let node = element; node; node = node.parentElement || node.getRootNode().host) {
      const style = getComputedStyle(node);
      if (style.backgroundImage !== "none") return null;
      const color = parse(style.backgroundColor);
      if (color[3] > 0) layers.unshift(color);
      if (color[3] === 1) break;
      if (style.position === "absolute" || style.position === "fixed") return null;
    }
    const isDark = matchMedia("(prefers-color-scheme: dark)").matches
      && getComputedStyle(document.documentElement).colorScheme.includes("dark");
    return layers.reduce(over, isDark ? [30, 30, 30] : [255, 255, 255]);
  }

  function opacity(element) {
    let share = 1;
    for (let node = element; node; node = node.parentElement) share *= +getComputedStyle(node).opacity;
    return share;
  }

  // The colour closest to `ink` that can be read on `paper`.
  function better(ink, paper, needed) {
    for (const goal of brightness(paper) > 0.18 ? [0, 255] : [255, 0]) {
      for (let share = 0.05; share <= 1; share += 0.05) {
        const color = ink.map((part) => Math.round(part + (goal - part) * share));
        if (contrast(color, paper) >= needed) return hex(color);
      }
    }
    return "";
  }

  const ownsWords = (element) =>
    [...element.childNodes].some((node) => node.nodeType === Node.TEXT_NODE && clean(node.data));
  const isDisabled = (element) => !!element.closest(":disabled, [aria-disabled='true']");

  function weakContrast(element) {
    const box = element.getBoundingClientRect();
    if (!ownsWords(element) || box.width < 2 || box.height < 2 || isDisabled(element)) return null;
    const style = getComputedStyle(element), size = parseFloat(style.fontSize);
    const paper = backdrop(element);
    if (!paper) return { unknown: true };
    const [red, green, blue, alpha] = parse(style.color);
    const ink = over(paper, [red, green, blue, alpha * opacity(element)]);
    const isLarge = size >= LARGE || size >= LARGE_BOLD && style.fontWeight >= BOLD;
    const needed = isLarge ? CONTRAST_LARGE : CONTRAST, found = contrast(ink, paper);
    if (found >= needed || found < 1.01) return null;
    const idea = better(ink, paper, needed);
    return { group: `${hex(ink)} ${hex(paper)} ${needed}`,
      detail: `${Math.floor(found * 100) / 100}:1, needs ${needed}:1 (${hex(ink)} on ${hex(paper)}${idea ? `, ${idea} would do` : ""})` };
  }

  // The name that people who cannot see the page are told.
  function spokenName(element) {
    const isField = element.matches("input, select, textarea") || element.isContentEditable;
    const isButton = ["submit", "reset", "button"].includes(element.type) && element.tagName === "INPUT";
    return clean(labelledBy(element)) || clean(element.getAttribute("aria-label"))
      || clean([...(element.labels || [])].map(labelText).join(" ")) || clean(element.alt)
      || isButton && (clean(element.value) || element.type !== "button" && element.type)
      || !isField && (clean(element.textContent) || clean(innerLabel(element))) || clean(element.title);
  }

  function missingName(element) {
    if (element.closest("[aria-hidden='true']")) return "";
    if (element.tagName === "IMG") {
      const isDecoration = element.hasAttribute("alt") || /^(none|presentation)$/.test(element.getAttribute("role"));
      // Inside a control the name of the control is what counts.
      const isNamed = isDecoration || clean(element.getAttribute("aria-label")) || element.closest("a, button");
      return isNamed ? "" : "the picture has no alt text";
    }
    const isControl = isNative(element) || element.getAttribute("role") === "button";
    if (!isControl || ["AUDIO", "VIDEO"].includes(element.tagName) || spokenName(element)) return "";
    return clean(element.placeholder) ? "only a placeholder, which goes away while typing" : "nothing says what this is for";
  }

  function brokenPicture(element) {
    if (element.tagName !== "IMG" || !(element.currentSrc || element.src)) return "";
    const isEmpty = element.complete && !element.naturalWidth && !/\.svg|image\/svg/i.test(element.currentSrc);
    return lost.has(element) || isEmpty ? clean(element.currentSrc || element.src).slice(0, 200) : "";
  }

  // Links within a sentence cannot be larger than the line.
  const isInSentence = (element) => getComputedStyle(element).display === "inline" && element.parentElement
    && clean(element.parentElement.textContent).length > clean(element.textContent).length;

  // Controls that are too small and have others so near that a finger may hit those.
  function smallTargets(controls) {
    const boxes = controls.map((element) => [element, ...(element.labels || [])]
      .map((part) => part.getBoundingClientRect()).reduce((a, b) => a.width * a.height >= b.width * b.height ? a : b));
    const isSmall = (box) => box.width < TARGET || box.height < TARGET;
    const nearest = (at, low, high) => Math.max(low, Math.min(at, high));
    return controls.flatMap((element, index) => {
      const box = boxes[index];
      if (!isSmall(box) || box.width < 2 || box.height < 2 || isInSentence(element)) return [];
      const x = box.left + box.width / 2, y = box.top + box.height / 2;
      const isCrowded = boxes.some((other, at) => {
        if (at === index || controls[at].contains(element) || element.contains(controls[at])) return false;
        const away = Math.hypot(x - nearest(x, other.left, other.right), y - nearest(y, other.top, other.bottom));
        const apart = Math.hypot(x - other.left - other.width / 2, y - other.top - other.height / 2);
        return away < TARGET / 2 || isSmall(other) && apart < TARGET;
      });
      const size = `${Math.round(box.width)}x${Math.round(box.height)} px`;
      return isCrowded ? [{ element, detail: `${size}, needs ${TARGET}x${TARGET} or more room around it` }] : [];
    });
  }

  const cutsOff = (element) => /hidden|clip|auto|scroll/.test(getComputedStyle(element).overflowX);

  // What makes the page wider than the window.
  function overflow() {
    const root = document.scrollingElement || document.documentElement, width = document.documentElement.clientWidth;
    const isHeld = [document.documentElement, document.body].some((part) => part && /hidden|clip/.test(getComputedStyle(part).overflowX));
    if (isHeld || root.scrollWidth <= width + 1) return [];
    const found = [];
    (function search(parent) {
      for (const element of parent.children) {
        if (found.length === MOST_CULPRITS) return;
        const box = element.getBoundingClientRect(), out = Math.round(box.right + scrollX - width);
        if (out > 1 && box.width > 0 && isShown(element)) {
          found.push({ element, detail: `sticks out by ${out} px; it is ${Math.round(box.width)} px wide` });
        } else if (!cutsOff(element)) {
          search(element);
        }
      }
    })(document.body);
    return found.length ? found : [{ element: root, detail: `the page is ${root.scrollWidth} px wide` }];
  }

  function pageFaults() {
    const faults = [];
    if (!clean(document.title)) faults.push("the page has no title");
    if (!document.documentElement.lang) faults.push("the page does not say its language (html lang)");
    if (!document.querySelector("meta[name='viewport']")) {
      faults.push("no viewport is set, so phones show the page small, as on a desktop");
    }
    return faults;
  }

  // An element in words, such as: button "Save".
  function describe(element) {
    const text = short(isNative(element) ? nameOf(element) : element.alt || element.innerText);
    const plain = element.tagName === "IMG" ? "picture" : element.tagName.toLowerCase();
    const kind = isNative(element) && element.tagName !== "IMG" ? roleOf(element) : plain;
    return text ? `${kind} "${text}"` : kind;
  }

  // The findings so far. `add` returns the new one, or null when its kind is full.
  function collection() {
    const findings = [];
    const add = (kind, element, detail) => {
      if (findings.filter((known) => known.kind === kind).length === MOST) return null;
      const where = element ? { id: idOf(element), what: describe(element), place: placeOf(element) }
        : { id: null, what: "", place: "" };
      const finding = { kind, detail, count: 1, ...where };
      findings.push(finding);
      return finding;
    };
    return { findings, add };
  }

  // Faint text of one colour on one ground is one finding with a count.
  function contrastCounter(add) {
    const groups = new Map();
    let unknown = 0;
    return {
      unknown: () => unknown,
      count(element) {
        const weak = weakContrast(element);
        if (!weak) return;
        if (weak.unknown) unknown++;
        else if (groups.has(weak.group)) groups.get(weak.group).count++;
        else groups.set(weak.group, add("contrast", element, weak.detail) || { count: 0 });
      },
    };
  }

  function audit({ isTop }) {
    const { findings, add } = collection(), contrasts = contrastCounter(add);
    const shown = [...walk(document.body || document.documentElement)].filter((element) => isShown(element));
    for (const element of shown) {
      const source = brokenPicture(element), missing = missingName(element);
      if (source) add("image", element, source);
      if (missing) add("name", element, missing);
      contrasts.count(element);
    }
    const controls = shown.filter((element) => isNative(element) && !isDisabled(element));
    for (const { element, detail } of smallTargets(controls)) add("target", element, detail);
    if (isTop) {
      for (const { element, detail } of overflow()) add("overflow", element, detail);
      for (const fault of pageFaults()) add("page", null, fault);
    }
    return { findings, unknown: contrasts.unknown() };
  }

  return {
    errorCount: () => errors.length,
    commands: {
      width: () => innerWidth,
      errors: ({ since }) => errors.filter((error) => error.time >= since),
      audit,
    },
  };
};
