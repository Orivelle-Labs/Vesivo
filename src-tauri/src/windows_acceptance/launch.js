// This script runs at document start in the offline acceptance build only.
// Observe the packaged app's own clock, canvas and DOM. Never send page data.
(() => {
  if (location.origin !== 'http://tauri.localhost' ||
      !['/', '/index.html'].includes(location.pathname)) return;
  const cold = !location.hash || location.hash === '#/';
  const media = matchMedia('(prefers-reduced-motion: reduce)');
  const reduced = media.matches;
  const events = new AbortController();
  let mounted = false, visible = false, interrupted = false, busy = false;
  let blocked = false, pixels = false, flight = false, handoff = false, staged = false;
  let initialDistance = 0, lastFrame = 0, frame = 0;
  const interrupt = () => { interrupted = true; };
  for (const name of ['blur', 'resize', 'visibilitychange']) {
    window.addEventListener(name, interrupt, {capture:true, signal:events.signal});
  }
  function tick(now) {
    // Occluded windows may stop receiving frames until the product timeout.
    if (now - lastFrame > 350) interrupted = true;
    lastFrame = now;
    frame = requestAnimationFrame(tick);
  }
  const cards = () => [...document.querySelectorAll('#vs-content.vo-content .panels > .card')];
  const opacity = el => Number(getComputedStyle(el).opacity);
  const observer = new MutationObserver(records => {
    const root = document.querySelector('#vesivo-ui');
    const shell = root?.querySelector('.vs-window');
    if (!shell) return;
    if (!mounted) {
      mounted = true;
      visible = !document.hidden;
      lastFrame = performance.now();
      frame = requestAnimationFrame(tick);
    }
    const mark = root.querySelector('canvas.vs-launch-mark');
    const running = !!mark || shell.hasAttribute('inert') || root.classList.contains('vs-launching');
    // Also catch a canvas removed in the same task or a transient inert state.
    busy ||= running || records.some(record =>
      record.attributeName === 'inert' && record.target === shell ||
      [...record.removedNodes].some(node => node.matches?.('.vs-launch-mark')));
    if (!running) {
      if (performance.now() - lastFrame > 350) interrupted = true;
      cancelAnimationFrame(frame);
      observer.disconnect();
      events.abort();
      return;
    }
    if (!mark || !shell.inert || !root.classList.contains('vs-launching')) return;
    const logo = shell.querySelector('.vs-brand-symbol');
    if (!logo) return;
    const target = logo.getBoundingClientRect();
    if (mark.hidden) {
      handoff ||= flight && logo.complete && logo.naturalWidth > 0 &&
        getComputedStyle(logo).visibility === 'visible' && target.width > 0;
      const values = cards().map(opacity);
      staged ||= handoff && values.length === 4 && values[0] > values[3] &&
        values.some(v => v > 0 && v < 1) && values.every((v,i) => !i || v <= values[i-1]);
      return;
    }
    const box = mark.getBoundingClientRect();
    if (!box.width || !box.height || opacity(mark) <= 0 ||
        getComputedStyle(logo).visibility !== 'hidden') return;
    blocked = true;
    const distance = Math.hypot(
      box.x + box.width/2 - target.x - target.width/2,
      box.y + box.height/2 - target.y - target.height/2);
    if (!mark.classList.contains('formed')) {
      initialDistance ||= distance;
      if (!pixels && mark.width === 336 && mark.height === 336) {
        const data = mark.getContext('2d').getImageData(0, 0, mark.width, mark.height).data;
        let ink = 0;
        for (let i = 0; i < data.length; i += 4) {
          if (data[i+3] > 127 && data[i+2] > data[i]) ink++;
        }
        pixels = ink > 150;
      }
    } else if (pixels && getComputedStyle(mark).backgroundImage !== 'none') {
      // Compare against the actual sidebar, independent of screen size or DPI.
      flight ||= distance < initialDistance * .55 && box.width < 130;
    }
  });
  observer.observe(document, {
    subtree:true, childList:true, attributes:true,
    attributeFilter:['class', 'hidden', 'inert', 'style'],
  });

  Object.defineProperty(window, '__vesivoLaunch', {value: expected => {
    if (!mounted) return -1;
    if (!cold) return -2;
    if (reduced !== expected || media.matches !== expected) return -3;
    if (reduced && busy) return -4;
    const root = document.querySelector('#vesivo-ui');
    const shell = root?.querySelector('.vs-window');
    const logo = shell?.querySelector('.vs-brand-symbol');
    const page = shell?.querySelector('#vs-content.vo-content .vo');
    const nav = shell?.querySelector('.vs-nav [aria-current="page"]');
    if (!page || shell.inert || shell.hasAttribute('inert') || root.classList.contains('vs-launching') ||
        root.querySelector('.vs-launch-mark') || root.style.cssText.includes('--launch-') ||
        !logo?.complete || !logo.naturalWidth || getComputedStyle(logo).visibility !== 'visible' ||
        cards().length !== 4 || !cards().every(el => opacity(el) === 1) ||
        page.querySelectorAll('.scene svg path').length !== 3) return -5;
    if (!nav) return -6;
    const box = nav.getBoundingClientRect();
    const hit = document.elementFromPoint(box.x + box.width/2, box.y + box.height/2);
    nav.focus({preventScroll:true});
    if (!nav.contains(hit) || document.activeElement !== nav) return -6;
    // A hidden initial document would take the same shortcut as reduced motion.
    // Request a visible replay in that case, even when no mark was observed.
    if (!visible || document.hidden) return 0;
    if (reduced) return getComputedStyle(page).animationName === 'none' ? 1 : -4;
    if (interrupted && !(blocked && pixels && flight && handoff && staged)) return 0;
    if (!blocked) return -7;
    if (!pixels) return -8;
    if (!flight || !handoff) return -9;
    if (!staged) return -10;
    return getComputedStyle(page).animationName === 'none' ? 1 : -5;
  }});
})();
