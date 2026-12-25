// Runs in an isolated world in every frame. The page cannot see it, and it only reads
// the page unless a command says otherwise. It asks the browser for a command, runs it,
// and sends the result with the next request.
(() => {
  const REF_OPEN = "\uE000", REF_CLOSE = "\uE001", FRAME_OPEN = "\uE002";
  const MARKERS = /[\uE000-\uE002]/g;
  const MAX_NAME = 90;
  const ROLES = new Set(["button", "link", "checkbox", "radio", "switch", "tab", "menuitem",
    "menuitemcheckbox", "menuitemradio", "option", "combobox", "textbox", "searchbox",
    "slider", "spinbutton", "treeitem", "gridcell"]);
  const SKIPPED = new Set(["SCRIPT", "STYLE", "NOSCRIPT", "TEMPLATE", "HEAD", "SVG"]);
  const INPUT_ROLES = { checkbox: "checkbox", radio: "radio", range: "slider", button: "button",
    submit: "button", reset: "button", image: "button", file: "file input", color: "color input",
    number: "spinbutton", search: "searchbox" };
  const TOGGLES = new Set(["checkbox", "radio", "file"]);
  const PICKED_BY_VALUE = new Set(["date", "time", "month", "week", "datetime-local", "color", "range"]);

    // Services that tell people from programs: what they show, and the hidden field that is
  // filled once a visitor passed. Only recognised, so that a person can be asked.
  const CHECKS = [
    { by: "Cloudflare", whole: "#challenge-form, #challenge-running, script[src*='/orchestrate/chl_page']" },
    { by: "Cloudflare Turnstile", area: ".cf-turnstile, iframe[src*='challenges.cloudflare.com']",
      answer: "[name='cf-turnstile-response']" },
    { by: "reCAPTCHA", area: "iframe[src*='/recaptcha/'][src*='/anchor']:not([src*='size=invisible']), "
      + "iframe[src*='/recaptcha/'][src*='/bframe']", answer: "[name='g-recaptcha-response']" },
    { by: "hCaptcha", area: "iframe[src*='hcaptcha.com']", answer: "[name='h-captcha-response']" },
    { by: "Arkose Labs", area: "iframe[src*='arkoselabs.com'], iframe[src*='funcaptcha.com']" },
    { by: "DataDome", area: "iframe[src*='captcha-delivery.com']" },
    { by: "HUMAN", area: "#px-captcha" },
    { by: "AWS WAF", area: "awswaf-captcha" },
    { by: "GeeTest", area: ".geetest_captcha, .geetest_box" },
  ];

  // randomUUID exists only on secure pages; this works on plain http as well.
  const token = [...crypto.getRandomValues(new Uint32Array(4))].map((part) => part.toString(36)).join("-");
  const ids = new WeakMap();
  const elements = new Map();
  let lastId = 0;
  let edited = false;

  function idOf(element) {
    let id = ids.get(element);
    if (!id) {
      id = ++lastId;
      ids.set(element, id);
      elements.set(id, new WeakRef(element));
    }
    return id;
  }

  function elementOf(id) {
    const element = elements.get(id)?.deref();
    if (!element?.isConnected) {
      elements.delete(id);
      throw new Error("gone");
    }
    return element;
  }

  // Position of this frame: the index in its parent, up to the top page.
  function path() {
    const steps = [];
    for (let here = window; here !== here.parent; here = here.parent) {
      const siblings = here.parent.frames;
      let index = 0;
      while (index < siblings.length && siblings[index] !== here) index++;
      steps.unshift(index);
    }
    return steps;
  }

  function* walk(root) {
    for (const element of root.querySelectorAll("*")) {
      yield element;
      if (element.shadowRoot) yield* walk(element.shadowRoot);
    }
  }

  const clean = (text) => (text || "").replace(MARKERS, "").replace(/\s+/g, " ").trim();
  const short = (text) => {
    const line = clean(text);
    return line.length > MAX_NAME ? line.slice(0, MAX_NAME - 3) + "..." : line;
  };
  // Sites lay transparent inputs over controls they draw themselves, and those work.
  const isShown = (element) =>
    element.checkVisibility({ visibilityProperty: true, opacityProperty: element.tagName !== "INPUT" });

  function isNative(element) {
    switch (element.tagName) {
      case "A": case "AREA": return element.hasAttribute("href");
      case "INPUT": return element.type !== "hidden";
      case "BUTTON": case "SELECT": case "TEXTAREA": case "SUMMARY": return true;
      case "AUDIO": case "VIDEO": return element.controls;
      default: return false;
    }
  }

  function isInteractive(element) {
    // The field a label belongs to stands for both.
    if (element.tagName === "LABEL" && element.control && isShown(element.control)) return false;
    if (isNative(element) || ROLES.has(element.getAttribute("role"))) return true;
    if (element.isContentEditable) return !element.parentElement?.isContentEditable;
    if (element.hasAttribute("onclick") || element.draggable && element.tagName !== "IMG") return true;
    if (element.tabIndex >= 0 && element.hasAttribute("tabindex")) return true;
    const pointer = (node) => node && getComputedStyle(node).cursor === "pointer";
    return pointer(element) && !pointer(element.parentElement);
  }

  function plainRole(element) {
    if (element.isContentEditable) return "textbox";
    if (isInteractive(element)) return "clickable";
    return /^H[1-6]$/.test(element.tagName) ? "heading" : "text";
  }

  function roleOf(element) {
    const role = element.getAttribute("role");
    if (role) return short(role);
    switch (element.tagName) {
      case "A": case "AREA": return "link";
      case "BUTTON": case "SUMMARY": return "button";
      case "SELECT": return element.multiple ? "listbox" : "select";
      case "TEXTAREA": return "textbox";
      case "INPUT": return INPUT_ROLES[element.type] || (element.type === "text" ? "textbox" : `${element.type} input`);
      case "AUDIO": case "VIDEO": return element.tagName.toLowerCase();
      default: return plainRole(element);
    }
  }

  function labelledBy(element) {
    const list = element.getAttribute("aria-labelledby");
    if (!list) return "";
    const root = element.getRootNode();
    return list.split(/\s+/).map((id) => root.getElementById?.(id)?.textContent || "").join(" ");
  }

  // The words of a label without the content of the field inside it.
  const labelText = (label) => [...label.childNodes]
    .filter((node) => !(node instanceof Element && node.matches("select, textarea, input, script, style")))
    .map((node) => node.textContent).join(" ");

  // Labels inside an element that has no text of its own, such as an icon button.
  function innerLabel(element) {
        for (const inner of element.querySelectorAll("img[alt], svg title, [aria-label], [title]")) {
      const words = clean(inner.alt || inner.getAttribute("aria-label") || inner.getAttribute("title")
        || inner.tagName === "title" && inner.textContent);
      if (words) return words;
    }
    return "";
  }

  const hasValue = (element) => "value" in element && element.tagName !== "BUTTON" && element.tagName !== "LI";

  function nameOf(element) {
    const isField = hasValue(element) || element.isContentEditable;
    const isButton = element.tagName === "INPUT" && INPUT_ROLES[element.type] === "button";
    const candidates = [
      () => labelledBy(element),
      () => element.getAttribute("aria-label"),
      () => [...(element.labels || [])].map(labelText).join(" "),
      () => element.alt,
      () => isButton && element.value,
      () => !isField && element.innerText,
      () => element.placeholder || element.getAttribute("data-placeholder"),
      () => element.title,
      () => innerLabel(element),
      () => element.name,
    ];
    for (const candidate of candidates) {
      const text = short(candidate() || "");
      if (text) return text;
    }
    return "";
  }

  function valueState(element) {
    if (element.type === "password") return element.value ? ["filled"] : ["empty"];
    if (element.tagName === "SELECT") {
      const options = [...element.options];
      const chosen = options.filter((option) => option.selected).map((option) => short(option.label));
      const listed = options.slice(0, 12).map((option) => short(option.label)).join(" / ");
      const more = options.length > 12 ? ` / ${options.length - 12} more` : "";
      return [`value "${chosen.join(", ")}"`, `options: ${listed}${more}`];
    }
    if (element.type === "checkbox" || element.type === "radio") {
      return [element.checked ? "checked" : "not checked"];
    }
    if (INPUT_ROLES[element.type] === "button") return [];
    const value = element.isContentEditable ? element.innerText : element.value;
    const isText = element.isContentEditable || hasValue(element);
    return isText && typeof value === "string" && value ? [`value "${short(value)}"`] : [];
  }

  function stateOf(element) {
    const states = valueState(element);
    if (element.disabled || element.getAttribute("aria-disabled") === "true") states.push("disabled");
    if (element.readOnly) states.push("read-only");
    if (element.required) states.push("required");
    if (element.validity && !element.validity.valid && element.value) states.push(`invalid: ${short(element.validationMessage)}`);
    for (const flag of ["expanded", "selected", "checked", "pressed", "current"]) {
      const value = element.getAttribute(`aria-${flag}`);
      if (value && value !== "false") states.push(value === "true" ? flag : `${flag} ${short(value)}`);
      else if (value && flag === "expanded") states.push("collapsed");
    }
    return states.join(", ");
  }

  // Where a link without words goes, or what the makers of the page call a control.
  function hintOf(element) {
    if (element.tagName === "A" && element.href) {
      const { host, pathname, hash } = element;
      return short(`to ${host === location.host ? "" : host}${pathname}${hash}`);
    }
    const inner = element.dataset?.testid || element.id;
    return /^[a-z][\w-]{2,40}$/i.test(inner || "") ? `called ${inner}` : "";
  }

  const describe = (element) => ({
    id: idOf(element), role: roleOf(element), name: nameOf(element) || hintOf(element), state: stateOf(element),
  });

  function topAt(x, y) {
    let element = document.elementFromPoint(x, y);
    while (element?.shadowRoot) {
      const inner = element.shadowRoot.elementFromPoint(x, y);
      if (!inner || inner === element) break;
      element = inner;
    }
    return element;
  }

  function contains(outer, inner) {
    for (let node = inner; node; node = node.parentNode || node.host) {
      if (node === outer) return true;
    }
    return false;
  }

  function reaches(element, x, y) {
    const top = topAt(x, y);
    return !!top && (contains(element, top) || [...(element.labels || [])].some((label) => contains(label, top)));
  }

  // A checkbox shrunk to nothing by the site is still used through its label.
  function clickBoxes(element) {
    const labels = TOGGLES.has(element.type) ? [...(element.labels || [])] : [];
    return [element, ...labels].flatMap((part) => [...part.getClientRects()]);
  }

  // The visible box of an element and a point where a click really lands on it.
  function target(element) {
    for (const box of clickBoxes(element)) {
      const left = Math.max(box.left, 0), top = Math.max(box.top, 0);
      const width = Math.min(box.right, innerWidth) - left, height = Math.min(box.bottom, innerHeight) - top;
      if (width < 3 || height < 3) continue;
      for (const [across, down] of [[.5, .5], [.2, .5], [.8, .5], [.5, .2], [.5, .8], [.05, .1], [.95, .9]]) {
        const x = left + width * across, y = top + height * down;
        if (reaches(element, x, y)) return { rect: [left, top, width, height], point: [x, y] };
      }
    }
    return null;
  }

  function contentBox(frame) {
    const box = frame.getBoundingClientRect(), style = getComputedStyle(frame);
    const left = frame.clientLeft + parseFloat(style.paddingLeft);
    const top = frame.clientTop + parseFloat(style.paddingTop);
    return [box.left + left, box.top + top,
      frame.clientWidth - parseFloat(style.paddingLeft) - parseFloat(style.paddingRight),
      frame.clientHeight - parseFloat(style.paddingTop) - parseFloat(style.paddingBottom)];
  }

  function frameIndex(element) {
    for (let index = 0; index < window.length; index++) {
      if (window[index] === element.contentWindow) return index;
    }
    return -1;
  }

  const isFrame = (element) => element.tagName === "IFRAME" || element.tagName === "FRAME";

  // What tells a control from others with the same words: the card or the row it stands in.
  function cardOf(element, twins) {
    const isShared = (part) => twins.some((twin) => twin !== element && part.contains(twin));
    let card = element;
    while (card.parentElement && card.parentElement !== document.body && !isShared(card.parentElement)) card = card.parentElement;
    if (card === element) return "";
    const own = nameOf(element), heading = card.querySelector("h1, h2, h3, h4, h5, h6");
    const words = [heading?.innerText || "", ...card.innerText.split("\n")].map(short);
    return words.find((line) => /\p{L}/u.test(line) && !own.includes(line)) || "";
  }

  function tellTwinsApart(marked) {
    const groups = Map.groupBy(marked, ([, mark]) => `${mark.role} ${mark.name}`);
    for (const twins of groups.values()) {
      if (twins.length < 2) continue;
      const elements = twins.map(([element]) => element);
      for (const [element, mark] of twins) {
        const card = cardOf(element, elements);
        if (card) mark.state = [`for "${card}"`, mark.state].filter(Boolean).join(", ");
      }
    }
  }

  function markAround(element, marked) {
    for (let node = element.parentElement; node; node = node.parentElement) {
      if (marked.has(node)) return marked.get(node);
    }
    return null;
  }

  function addMark(element, marked) {
    const around = markAround(element, marked), isControl = isNative(element) || ROLES.has(element.getAttribute("role"));
    const place = around && !isControl ? null : target(element);
    if (!place) return;
    const mark = { ...describe(element), ...place };
    if (around && around.name === mark.name) {
      // One thing in two layers. The one that says what it is stands for both.
      if (around.role === "clickable") around.isDouble = true;
      else if (!isNative(element)) return;
    }
    marked.set(element, mark);
  }

  function focusedPart() {
    let focus = document.activeElement;
    while (focus?.shadowRoot?.activeElement) focus = focus.shadowRoot.activeElement;
    return focus;
  }

  function announce(element) {
    edited = true;
    for (const type of ["input", "change"]) element.dispatchEvent(new Event(type, { bubbles: true, composed: true }));
  }

  // For comparing words: whether large or small, and with which apostrophe, makes no difference.
  const plain = (text) => clean(text).replace(/[\u2018\u2019]/g, "'").toLowerCase();
  const holdsText = (node, wanted) => plain(node.textContent).includes(wanted);

  // Whether this element, and not one inside it, is where the wanted text is.
  function ownsText(element, wanted) {
    return [...element.childNodes].some((node) => node.nodeType === Node.TEXT_NODE && clean(node.data))
      && holdsText(element, wanted)
      && ![...element.children].some((child) => holdsText(child, wanted));
  }

  // The element to report for a match on `element`, if it matches.
  const KINDS = {
    any: () => true,
    field: (element) => hasValue(element) || element.isContentEditable,
    list: (element) => element.tagName === "SELECT",
  };

  function nameRank(element, wanted) {
    const name = plain(nameOf(element));
    return name === wanted ? 0 : name.includes(wanted) ? 1 : -1;
  }

  function matchFor(element, wanted) {
    if (SKIPPED.has(element.tagName.toUpperCase()) || !isShown(element)) return null;
    if (isInteractive(element) && plain(nameOf(element)).includes(wanted)) return element;
    return ownsText(element, wanted) ? closestInteractive(element) || element : null;
  }

  const hidesPage = ([, , width, height]) =>
    Math.min(width, innerWidth) * Math.min(height, innerHeight) > 0.8 * innerWidth * innerHeight;

  // Services park unused challenges far outside the page or shrink them to nothing.
  function checkBoxes(selector) {
    return [...document.querySelectorAll(selector)].filter(isShown).map((element) => element.getBoundingClientRect())
      .filter((box) => box.width > 30 && box.height > 30 && box.right > 0 && box.bottom + scrollY > 0)
      .map((box) => [box.left, box.top, box.width, box.height]);
  }

    const news = browaiNews({ walk, clean, short, isShown, isInteractive, describe, roleOf, nameOf, stateOf, skipped: SKIPPED });

    const signIn = browaiSignIn({ walk, isShown, announce, notify: (message) => notify(message) });
  const passkeys = browaiPasskeys({ notify: (message) => notify(message) });

  // The browser is told how many errors there are whenever that changes.
  const faults = browaiAudit({ walk, clean, short, isShown, isNative, roleOf, nameOf, idOf, labelledBy, labelText,
    innerLabel, changed: () => notify({}) });

  const commands = {
    ...news,
    ...faults.commands,
    ...signIn,
    ...passkeys,
    // The human check that is still open here. What was answered is never reported.
    check() {
      for (const { by, whole, area, answer } of CHECKS) {
        if (whole && document.querySelector(whole)) return { by, whole: true, boxes: [] };
        const boxes = area ? checkBoxes(area) : [];
        const passed = answer && [...document.querySelectorAll(answer)].some((field) => field.value);
        if (boxes.length && !passed) return { by, whole: boxes.some(hidesPage), boxes };
      }
      return null;
    },
    collect({ limit }) {
      const frames = [], marked = new Map();
      for (const element of walk(document)) {
        if (isFrame(element)) {
          if (isShown(element)) frames.push({ index: frameIndex(element), box: contentBox(element) });
          continue;
        }
        if (isInteractive(element) && isShown(element)) addMark(element, marked);
      }
      for (const [element, mark] of marked) if (mark.isDouble) marked.delete(element);
      tellTwinsApart(marked);
      const all = [...marked.values()], marks = all.slice(0, limit);
      const hidden = all.length - marks.length;
      const focus = focusedPart();
      const focused = focus && focus !== document.body && !isFrame(focus) ? describe(focus) : null;
      const page = document.scrollingElement || document.documentElement;
      return { marks, frames, hidden, focused,
        scroll: { y: Math.round(scrollY), x: Math.round(scrollX), height: page.scrollHeight, width: page.scrollWidth,
          viewHeight: innerHeight, viewWidth: innerWidth } };
    },

    outline() {
      const out = [];
      outlineChildren(document.body || document.documentElement, out);
      return { text: out.join("").replace(/[ \t]+\n/g, "\n").replace(/\n{3,}/g, "\n\n").trim() };
    },

    find({ text, limit }) {
      const wanted = plain(text), matches = new Set();
      for (const element of walk(document)) {
        const match = matchFor(element, wanted);
        if (match) matches.add(match);
        if (matches.size >= limit) break;
      }
      const found = [...matches].map((element) => ({ ...describe(element),
        text: short(element.innerText || (element.type === "password" ? "" : element.value)), onScreen: !!target(element) }));
      return { found };
    },

    // Things by the words a person has for them: the whole name goes before a part of it, and
    // a control before mere text.
    named({ text, kind, limit }) {
      const wanted = plain(text), ranks = [[], [], []];
      for (const element of walk(document)) {
        if (isFrame(element) || SKIPPED.has(element.tagName.toUpperCase()) || !isShown(element)) continue;
        const rank = isInteractive(element) && KINDS[kind](element) ? nameRank(element, wanted) : -1;
        if (rank >= 0) ranks[rank].push(element);
        else if (kind === "any" && ownsText(element, wanted)) ranks[2].push(closestInteractive(element) || element);
      }
      const rank = ranks.findIndex((all) => all.length), all = [...new Set(ranks[rank])];
      // Of a thing in a thing, the inner one is meant.
      const inner = all.filter((one) => !all.some((other) => other !== one && contains(one, other)));
      const marked = new Map(inner.slice(0, limit).map((element) => [element, describe(element)]));
      tellTwinsApart(marked);
      return { rank, found: [...marked].map(([element, about]) => ({ ...about, text: "", onScreen: !!target(element) })) };
    },

    reveal({ id }) {
      const element = elementOf(id);
      if (!target(element)) element.scrollIntoView({ block: "center", inline: "center", behavior: "instant" });
      const { left, top, width, height } = element.getBoundingClientRect();
      return { place: target(element), area: [left, top, width, height], tag: element.tagName, type: element.type || "", draggable: element.draggable,
        byValue: element.tagName === "INPUT" && PICKED_BY_VALUE.has(element.type), ...describe(element) };
    },

    // Goes to a height of the page, or only tells where it is.
    scrollTo({ top }) {
      const root = document.scrollingElement || document.documentElement;
      if (top >= 0) root.scrollTo({ top, behavior: "instant" });
      return { top: root.scrollTop, height: root.scrollHeight, view: root.clientHeight };
    },

    revealFrame({ index }) {
      const frame = [...walk(document)].find((element) => isFrame(element) && frameIndex(element) === index);
      if (!frame) throw new Error("gone");
      const box = frame.getBoundingClientRect();
      if (box.bottom < 20 || box.right < 20 || box.top > innerHeight - 20 || box.left > innerWidth - 20) {
        frame.scrollIntoView({ block: "center", inline: "center", behavior: "instant" });
      }
      return { box: contentBox(frame) };
    },

    frameBox({ index }) {
      const frame = [...walk(document)].find((element) => isFrame(element) && frameIndex(element) === index);
      return frame && isShown(frame) ? { box: contentBox(frame) } : null;
    },

    // Picks entries of a select element by label or value, as its own list would.
    choose({ id, options }) {
      const element = elementOf(id);
      if (element.tagName !== "SELECT") throw new Error("this is not a select element; click it instead");
      const picked = options.map((wanted) => [...element.options].find((option) =>
        !option.disabled && (clean(option.label) === clean(wanted) || option.value === wanted)));
      const missing = options.filter((_, index) => !picked[index]);
      if (missing.length) throw new Error(`no option ${missing.map((name) => `"${name}"`).join(", ")}; ${stateOf(element)}`);
      if (picked.length > 1 && !element.multiple) throw new Error("only one option can be chosen here");
      for (const option of element.options) option.selected = picked.includes(option);
      announce(element);
      return describe(element);
    },

    setValue({ id, value }) {
      const element = elementOf(id);
      element.value = value;
      if (element.value !== value) throw new Error(`"${value}" is not valid for a ${element.type} field`);
      announce(element);
      return describe(element);
    },

    // Native drag and drop belongs to the desktop, so for draggable elements the same
    // sequence of drag events is sent to the page instead.
    dragDrop({ from, to }) {
      const source = topAt(...from)?.closest('[draggable="true"]');
      if (!source) return { done: false };
      const dataTransfer = new DataTransfer();
      const fire = (element, type, [clientX, clientY]) => element.dispatchEvent(new DragEvent(type,
        { bubbles: true, cancelable: true, composed: true, dataTransfer, clientX, clientY }));
      fire(source, "dragstart", from);
      const goal = topAt(...to) || document.body;
      fire(goal, "dragenter", to);
      const accepted = !fire(goal, "dragover", to);
      if (accepted) fire(goal, "drop", to);
      fire(source, "dragend", to);
      return { done: true, accepted };
    },

    // Whether the person or the AI changed a field that was not sent yet.
    edited: () => edited,

    // Whether keys reach anything but the page itself, as far as this frame can tell.
    hasFocus() {
      const focus = focusedPart();
      return !!focus && focus !== document.body && focus !== document.documentElement || document.designMode === "on";
    },

    contains({ text }) {
      return { found: plain(document.body?.innerText).includes(plain(text)) };
    },
  };

  const BLOCKS = /^(ADDRESS|ARTICLE|ASIDE|BLOCKQUOTE|DD|DETAILS|DIALOG|DIV|DL|DT|FIELDSET|FIGCAPTION|FIGURE|FOOTER|FORM|HEADER|HR|LI|MAIN|NAV|OL|P|PRE|SECTION|TABLE|TR|UL|H[1-6])$/;

  function closestInteractive(element) {
    for (let node = element; node; node = node.parentElement) {
      if (isInteractive(node)) return node;
    }
    return null;
  }

  function outlineChildren(parent, out) {
    for (const node of (parent.shadowRoot || parent).childNodes) {
      if (node.nodeType === Node.TEXT_NODE) {
        const text = node.data.replace(MARKERS, "").replace(/\s+/g, " ");
        if (text.trim() || (text && !/\s$/.test(out.at(-1) || "\n"))) out.push(text);
      } else if (node.nodeType === Node.ELEMENT_NODE) {
        outlineElement(node, out);
      }
    }
    if (parent.tagName === "SLOT") for (const node of parent.assignedElements()) outlineElement(node, out);
  }

  // Elements written as one piece. Returns null for elements that are containers.
  function outlineLeaf(element, tag) {
    if (isFrame(element)) return `\n${FRAME_OPEN}${frameIndex(element)}${REF_CLOSE}\n`;
    if (tag === "BR") return "\n";
    if (tag === "IMG") return clean(element.alt) ? ` (image: ${short(element.alt)}) ` : "";
    const holdsControls = !isNative(element) && element.querySelector("a, button, input, select, textarea");
    return isInteractive(element) && !holdsControls ? outlineControl(element) : null;
  }

  function outlinePrefix(tag) {
    if (tag === "LI") return "- ";
    return /^H[1-6]$/.test(tag) ? "#".repeat(Number(tag[1])) + " " : "";
  }

  function isOutlined(element, tag) {
    return !SKIPPED.has(tag) && (element.checkVisibility({ visibilityProperty: true })
      || getComputedStyle(element).display === "contents");
  }

  function outlineElement(element, out) {
    const tag = element.tagName.toUpperCase();
    if (!isOutlined(element, tag)) return;
    const leaf = outlineLeaf(element, tag);
    if (leaf !== null) { out.push(leaf); return; }
    const edge = BLOCKS.test(tag) ? "\n" : "";
    out.push(edge + outlinePrefix(tag));
    outlineChildren(element, out);
    out.push((tag === "TD" || tag === "TH" ? " | " : "") + edge);
  }

  function outlineControl(element) {
    const { id, role, name, state } = describe(element);
    const address = element.tagName === "A" && /^https?:/.test(element.href) ? ` (${element.href.replace(MARKERS, "")})` : "";
    return ` ${REF_OPEN}${id}${REF_CLOSE} ${role} "${name}"${state ? ` (${state})` : ""}${address} `;
  }

  const send = (message) => window.webkit.messageHandlers.browai.postMessage(JSON.stringify(
    { token, path: path(), url: location.href, hidden: document.hidden, errors: faults.errorCount(), ...message }));

  // News that needs no reply; the browser never answers it.
  const notify = (message) => { send({ ...message, notice: true }).catch(() => {}); };

  let isLeft = false;

  async function serve() {
    let message = {};
    for (;;) {
      const reply = await send(message);
      // The browser drops the request when it no longer needs this document. One that is being
      // left stays silent: its answer would come after the next one and be taken for it.
      if (!reply || isLeft) return;
      const { id, command, args } = JSON.parse(reply);
      message = { id };
      try {
        message.result = commands[command](args);
      } catch (error) {
        message.error = String(error?.message || error);
      }
    }
  }

  addEventListener("pagehide", () => {
    isLeft = true;
    notify({ closed: true });
  });
  addEventListener("input", (event) => { edited ||= event.isTrusted; }, true);
  addEventListener("submit", () => { edited = false; }, true);
  // Tabs opened by a page share its channel, so each frame says whether it is in front.
  document.addEventListener("visibilitychange", () => notify({}), true);
  serve();
})();
