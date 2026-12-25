// What the engine on Linux gives the scripts of the browser by itself: a way to send a message
// that is answered later, the styles of the person, and lists of options for the AI.
(() => {
  const send = globalThis.__browaiSend, waiting = new Map();
  let last = 0;
  // After a turn of the wheel the page glides on for a moment. Whoever looks waits for that.
  let wheeled = -Infinity, moved = -Infinity;
  addEventListener('wheel', () => { wheeled = moved = performance.now(); }, { capture: true, passive: true });
  addEventListener('scroll', () => { moved = performance.now(); }, { capture: true, passive: true });
  const still = async () => {
    while (performance.now() - wheeled < 1000 && performance.now() - moved < 60) {
      await new Promise((later) => setTimeout(later, 15));
    }
  };
  globalThis.__browaiAnswer = async (turn, text) => {
    await still();
    waiting.get(turn)?.(text);
    waiting.delete(turn);
  };
  const postMessage = (text) => new Promise((done) => {
    waiting.set(++last, done);
    send(JSON.stringify([last, text]));
  });
  globalThis.webkit = { messageHandlers: { browai: { postMessage } } };

  // The engine keeps the errors of a page from other worlds, so the browser brings them here.
  // Events made in this world stay in it.
  globalThis.__browaiFault = (message, filename, lineno, isPromise) => dispatchEvent(isPromise
    ? new PromiseRejectionEvent('unhandledrejection', { promise: Promise.resolve(), reason: message })
    : new ErrorEvent('error', { message, filename, lineno }));

  let sheet;
  globalThis.__browaiDress = (text) => {
    sheet ??= new CSSStyleSheet();
    sheet.replaceSync(text);
    if (!document.adoptedStyleSheets.includes(sheet)) document.adoptedStyleSheets.push(sheet);
  };

  // The engine draws an open list outside of the page, where no picture of the page has it.
  // While the AI drives it gets the list to choose from instead.
  let open;
  globalThis.__browaiAlone ??= false;
  const offer = (event) => {
    const list = event.composedPath()[0]?.closest?.('select');
    const drops = list && !list.disabled && !list.multiple && list.size < 2;
    if (!event.isTrusted || !globalThis.__browaiAlone || !drops) return;
    event.preventDefault();
    list.focus();
    open = list;
    const isOff = (option) => option.disabled || !!option.closest('optgroup')?.disabled;
    send(JSON.stringify({ options: [...list.options].map((o) => [o.label, isOff(o)]) }));
  };
  addEventListener('mousedown', offer, true);
  addEventListener('keydown', (event) => {
    const opens = event.key === ' ' || event.key === 'F4' || (event.altKey && /^Arrow(Up|Down)$/.test(event.key));
    if (opens) offer(event);
  }, true);
  // The engine has no word for a link that is to open behind the page, only for new windows.
  const behind = (event) => {
    const isWanted = event.type === 'auxclick' ? event.button === 1 : event.ctrlKey;
    const link = isWanted && event.isTrusted && event.composedPath().find((part) => part.matches?.('a[href], area[href]'));
    if (!link || event.defaultPrevented || !/^https?:/.test(link.href)) return;
    event.preventDefault();
    send(JSON.stringify({ behind: link.href }));
  };
  addEventListener('auxclick', behind);
  addEventListener('click', behind);

  // A page that sleeps begins again where it was.
  let told;
  if (window === top) {
    addEventListener('scroll', () => {
      clearTimeout(told);
      told = setTimeout(() => send(JSON.stringify({ scroll: [scrollX, scrollY] })), 60);
    }, { capture: true, passive: true });
  }

  globalThis.__browaiChoose = (index) => {
    if (!open || open.selectedIndex === index) return;
    open.selectedIndex = index;
    for (const kind of ['input', 'change']) open.dispatchEvent(new Event(kind, { bubbles: true, composed: kind === 'input' }));
  };
})();
