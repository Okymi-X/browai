(address, why) => {
  const style = document.createElement('style');
  style.textContent = `
    :root { color-scheme: light dark; }
    body { margin: 0; min-height: 100vh; display: grid; place-items: center; background: light-dark(#fff, #2f313d);
      color: light-dark(#191a23, #f1f1f6); font: 16px/1.5 "Segoe UI", system-ui, sans-serif; }
    main { max-width: 32rem; padding: 2rem; }
    h1 { margin: 0 0 .5rem; font-size: 1.35rem; }
    p { margin: 0; color: light-dark(#535a66, #a9aebb); overflow-wrap: anywhere; }`;
  const main = document.createElement('main');
  const name = document.createElement('h1');
  const about = document.createElement('p');
  name.textContent = 'This page did not load';
  about.textContent = `${address}: ${why}.`;
  main.append(name, about);
  document.head.replaceChildren(style);
  document.body.replaceChildren(main);
  document.title = name.textContent;
}
