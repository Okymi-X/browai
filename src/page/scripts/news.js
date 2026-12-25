// Notices what changes in a document and says it in words: what, where on the page, and
// when. Runs before agent.js in the same isolated world and gets its helpers from there.
// Values of fields are never part of the news.
const browaiNews = ({ walk, clean, short, isShown, isInteractive, describe, roleOf, nameOf, stateOf, skipped }) => {
  const KEPT = 300, TOLD = 10, FEW = 3, DEEP = 10;
  const STATES = ["aria-expanded", "aria-selected", "aria-checked", "aria-pressed", "aria-invalid", "aria-busy",
    "aria-disabled", "disabled", "open"];
  const LOOKS = ["class", "style", "hidden", "aria-hidden"];
  const LOUD = new Set(["dialog", "alertdialog", "alert", "status", "video", "audio"]);
  const PLAIN = { IMG: "image", VIDEO: "video", AUDIO: "audio", CANVAS: "canvas", IFRAME: "frame", DIALOG: "dialog",
    FORM: "form", TABLE: "table", UL: "list", OL: "list", LI: "entry", TR: "row", NAV: "navigation" };

  // Null until the first question about this document: everything is new before that.
  let records = null;
  let restyled = new Map();
  let concealed = [];
  let stale = true;
  let lost = 0;

  const isElement = (node) => node.nodeType === Node.ELEMENT_NODE;
  const isSkipped = (element) => skipped.has(element.tagName.toUpperCase());
  const isThere = (element) => isShown(element) || getComputedStyle(element).display === "contents";

    const isMedia = (element) => element.tagName === "VIDEO" || element.tagName === "AUDIO";
  // Live pictures have no end; some players say so with a length of centuries.
  const clock = (seconds) => seconds < 1e7
    ? `${Math.floor(seconds / 60)}:${String(Math.floor(seconds % 60)).padStart(2, "0")}` : "an open end";
  function playState(media) {
    const run = media.error ? "broken" : media.ended ? "ended" : media.paused ? "paused" : media.readyState < 3 ? "waiting for data" : "playing";
    return `${run}, ${clock(media.currentTime)} of ${clock(media.duration)}${media.muted || !media.volume ? ", muted" : ""}`;
  }

  function keep(record) {
    if (records.length < KEPT) records.push(record);
    else lost++;
  }

  function noteChildren({ target, addedNodes, removedNodes }, at) {
    const words = (nodes) => clean([...nodes].filter((node) => !isElement(node)).map((node) => node.data || "").join(" "));
    for (const node of addedNodes) if (isElement(node) && !isSkipped(node)) keep({ at, what: "appeared", element: node });
    const parts = [...removedNodes].filter((node) => isElement(node) && !isSkipped(node));
    for (const node of parts) {
      const text = short(node.textContent);
      if (text) keep({ at, what: "went", element: target, text });
    }
    if (words(addedNodes) || words(removedNodes)) keep({ at, what: "text", element: target, was: short(words(removedNodes)) });
  }

  function note(record, at) {
    const { type, target, attributeName, oldValue } = record;
    if (type === "childList") noteChildren(record, at);
    else if (type === "characterData") {
      if (target.parentElement) keep({ at, what: "text", element: target.parentElement, was: short(oldValue) });
    } else if (LOOKS.includes(attributeName)) {
      if (restyled.size < KEPT) restyled.set(target, at);
    } else if (oldValue !== target.getAttribute(attributeName)) keep({ at, what: "state", element: target });
  }

  const observer = new MutationObserver((found) => {
    stale = true;
    if (!records) return;
    const at = Date.now();
    for (const record of found) note(record, at);
  });
    for (const happening of ["play", "pause", "ended", "volumechange", "error"]) {
    document.addEventListener(happening, ({ target }) => {
      if (records && target.nodeType === Node.ELEMENT_NODE && isMedia(target)) keep({ at: Date.now(), what: "state", element: target });
    }, { capture: true, passive: true });
  }
  let scrolled = 0;
  document.addEventListener("scroll", () => { scrolled = Date.now(); }, { capture: true, passive: true });

  const watched = new WeakSet();
  function watch(root) {
    if (watched.has(root)) return;
    watched.add(root);
    observer.observe(root, { subtree: true, childList: true, characterData: true, characterDataOldValue: true,
      attributes: true, attributeOldValue: true, attributeFilter: [...STATES, ...LOOKS] });
  }

  // The outermost parts that exist but cannot be seen, so that showing them is news.
  function findConcealed() {
    const found = [], open = document.body ? [document.body] : [];
    while (open.length) {
      const element = open.pop();
      if (isSkipped(element)) continue;
      if (!isThere(element)) { found.push(new WeakRef(element)); continue; }
      if (element.shadowRoot) { watch(element.shadowRoot); open.push(...element.shadowRoot.children); }
      open.push(...element.children);
    }
    return found;
  }

  function kindOf(element) {
    if (element.getAttribute("role") || isInteractive(element)) return roleOf(element);
    return PLAIN[element.tagName] || (/^H[1-6]$/.test(element.tagName) ? "heading" : "text");
  }

  const labelOf = (element) => clean(element.getAttribute("aria-label") || "")
    || clean(element.querySelector("h1, h2, h3, h4, h5, h6, legend, caption")?.innerText);

  // The named part of the page something is in, such as a dialog or a section.
  function partOf(element) {
    let node = element.parentElement;
    for (let step = 0; node && node !== document.body && step < DEEP; step++, node = node.parentElement) {
      if (!node.matches("dialog, [role=dialog], section, article, aside, nav, form, fieldset, header, footer, main, [role=region], [aria-label]")) continue;
      const label = labelOf(node);
      if (label) return short(label);
    }
    return "";
  }

  const boxOf = (element) => {
    const { left, top, width, height } = element.getBoundingClientRect();
    return [left, top, width, height];
  };

  function tell({ at, what, element, was, text }) {
    const isPart = what !== "went";
    return { at, what, kind: isPart ? kindOf(element) : "", was: was || "", inside: partOf(element), area: boxOf(element),
      id: isPart && isInteractive(element) ? describe(element).id : null,
      text: text ?? (isInteractive(element) ? nameOf(element) : short(element.innerText || element.alt || labelOf(element))),
      state: what !== "state" ? "" : isMedia(element) ? playState(element) : stateOf(element) || "back to normal" };
  }

  // Showing and hiding by style leaves no trace in the document itself.
  function byStyle() {
    const latest = Math.max(0, ...restyled.values()), before = concealed.map((part) => part.deref()).filter(Boolean);
    const were = new Set(before), found = [];
    if (!latest) return found;
    for (const element of before) {
      if (element.isConnected && isThere(element)) found.push({ at: latest, what: "appeared", element });
    }
    const wasHidden = (element) => {
      for (let node = element; node; node = node.parentElement) if (were.has(node)) return true;
      return false;
    };
    for (const [element, at] of restyled) {
      if (element.isConnected && !isThere(element) && !wasHidden(element)) {
        const text = short(element.textContent);
        if (text) found.push({ at, what: "went", element, text });
      }
    }
    return found;
  }

  const isWorthTelling = ({ what, element }) => what === "went" || (what === "state" && isMedia(element)) || (element.isConnected && isShown(element)
    && !isSkipped(element) && (clean(element.innerText) || PLAIN[element.tagName] || isInteractive(element)
      || element.querySelector("img, video, canvas, iframe")));

  // One entry for each thing that changed, however many steps it took.
  function merge(all) {
    const appeared = new Set(all.filter(({ what }) => what === "appeared").map(({ element }) => element));
    const newPart = (element) => {
      let outermost = null;
      for (let node = element; node; node = node.parentElement) if (appeared.has(node)) outermost = node;
      return outermost;
    };
    const told = new Map();
    for (const record of all) {
      const whole = newPart(record.element), isGone = record.what === "went";
      // What fills a new part belongs to it, so its time is when it was last filled.
      if (isGone && whole) continue;
      const key = isGone ? record.text : whole || record.element;
      const known = told.get(key);
      if (known) known.at = record.at;
      else told.set(key, whole ? { at: record.at, what: "appeared", element: whole } : { ...record });
    }
    return [...told.values()];
  }

  // The news that matter most, with room for what is out of view or gone.
  function choose(list) {
    const isSeen = ({ area: [x, y, width, height] }) => y < innerHeight && y + height > 0 && x < innerWidth && x + width > 0;
    const weight = ({ kind, area: [, , width, height] }) => (LOUD.has(kind) ? 1e9 : 0) + Math.min(width * height, 1e7);
    const heaviest = (items, limit) => items.sort((one, other) => weight(other) - weight(one)).slice(0, limit);
    const gone = list.filter(({ what }) => what === "went"), rest = list.filter(({ what }) => what !== "went");
    return new Set([...heaviest(rest.filter(isSeen), TOLD), ...heaviest(rest.filter((item) => !isSeen(item)), FEW),
      ...heaviest(gone, FEW)]);
  }

  function gather(since) {
    const all = [...records, ...byStyle()].filter((record) => record.at >= since && isWorthTelling(record));
    const list = merge(all).map(tell)
      .filter((item) => (item.what !== "text" || item.was !== item.text) && (item.kind !== "text" || item.text));
    const chosen = choose(list);
    return { changes: list.filter((item) => chosen.has(item)), more: list.length - chosen.size + lost };
  }

  watch(document);
  return {
    // What changed since the last question. The first one only starts the watch.
    changes({ since }) {
      const news = records ? gather(since) : { changes: [], more: 0 };
      if (stale) concealed = findConcealed();
      [records, restyled, stale, lost] = [[], new Map(), false, 0];
      return news;
    },

    // Where one is: the dialog in front and the section under the top of the view.
    where() {
      const shown = (selector) => [...walk(document)].filter((element) => element.matches(selector) && isShown(element));
      const dialog = shown("dialog[open], [role=dialog], [role=alertdialog], [aria-modal=true]").at(-1);
      const passed = shown("h1, h2, h3, h4").filter((heading) => heading.getBoundingClientRect().top < innerHeight * 0.4);
      return { dialog: dialog ? labelOf(dialog) || short(dialog.innerText) || "without a name" : "",
        section: short(passed.at(-1)?.innerText) };
    },

        // Videos and sounds that play or can be seen, and how far they are.
    media() {
      const all = [...document.querySelectorAll("video, audio")];
      return { media: all.filter((one) => !one.paused || (isShown(one) && one.readyState > 0)).slice(0, 3)
        .map((one) => `${PLAIN[one.tagName]} ${playState(one)}`) };
    },

    // Whether the page is still sliding or fading into place.
    busy() {
      const isShort = (animation) => animation.playState === "running" && animation.effect?.getComputedTiming().endTime <= 2000;
      return { busy: Date.now() - scrolled < 120 || document.getAnimations().some(isShort) };
    },

    // What is drawn at a point, to name a moving picture.
    drawn({ x, y }) {
      const element = document.elementsFromPoint(x, y).find((part) => /^(VIDEO|CANVAS|IMG|IFRAME)$/.test(part.tagName));
      if (!element) return null;
      return { kind: PLAIN[element.tagName], area: boxOf(element),
        text: isMedia(element) ? playState(element) : short(element.alt || element.title || "") };
    },
  };
};
