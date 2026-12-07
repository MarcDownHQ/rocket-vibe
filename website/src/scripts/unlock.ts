const root = document.documentElement;
const banner = document.querySelector<HTMLElement>('[data-unlock-banner]');
const flyby = document.querySelector<HTMLElement>('[data-flyby]');
const still = matchMedia('(prefers-reduced-motion: reduce)');
const KEY = 'experimental';

const store = (on: boolean) => {
  try {
    if (on) localStorage.setItem(KEY, '1');
    else localStorage.removeItem(KEY);
  } catch {}
};

const unlock = () => {
  if (root.hasAttribute('data-unlocked')) return;
  root.setAttribute('data-unlocked', '');
  store(true);
  if (banner) banner.hidden = false;
  if (flyby && !still.matches) {
    flyby.classList.remove('go');
    void flyby.offsetWidth;
    flyby.classList.add('go');
    for (let i = 0; i < 6; i++) {
      setTimeout(() => window.sky?.burst(innerWidth * (0.1 + i * 0.16), innerHeight * 0.42 + Math.sin(i) * 30, 14), 180 + i * 150);
    }
  }
  dispatchEvent(new CustomEvent('rv:unlock'));
};

const relock = () => {
  root.removeAttribute('data-unlocked');
  store(false);
  if (banner) banner.hidden = true;
};

document.querySelector('[data-relock]')?.addEventListener('click', relock);
document.querySelector('[data-unlock-close]')?.addEventListener('click', () => {
  if (banner) banner.hidden = true;
});

const code = ['up', 'up', 'down', 'down', 'left', 'right', 'left', 'right', 'b', 'a'];
let seq: string[] = [];
const feed = (step: string) => {
  seq = [...seq, step].slice(-code.length);
  if (seq.length === code.length && seq.every((s, i) => s === code[i])) {
    seq = [];
    unlock();
  }
};

addEventListener('keydown', (e) => {
  if (e.metaKey || e.ctrlKey || e.altKey) return;
  const key = { ArrowUp: 'up', ArrowDown: 'down', ArrowLeft: 'left', ArrowRight: 'right' }[e.key] ?? e.key.toLowerCase();
  feed(key);
});

let start: { x: number; y: number; t: number } | null = null;
addEventListener(
  'touchstart',
  (e) => {
    const p = e.touches[0];
    start = e.touches.length === 1 ? { x: p.clientX, y: p.clientY, t: Date.now() } : null;
  },
  { passive: true },
);
addEventListener(
  'touchend',
  (e) => {
    if (!start) return;
    const p = e.changedTouches[0];
    const dx = p.clientX - start.x;
    const dy = p.clientY - start.y;
    start = null;
    if (Math.max(Math.abs(dx), Math.abs(dy)) < 40) {
      const ends = (n: number) => seq.length >= n && seq.slice(-n).every((s, i) => s === code[i]);
      feed(ends(9) ? 'a' : ends(8) ? 'b' : 'tap');
      return;
    }
    if (Math.abs(dx) > Math.abs(dy)) feed(dx > 0 ? 'right' : 'left');
    else feed(dy > 0 ? 'down' : 'up');
  },
  { passive: true },
);

const brand = document.querySelector<HTMLAnchorElement>('.brand');
let taps = 0;
let lastTap = 0;
brand?.addEventListener('click', (e) => {
  const here = new URL(brand.href, location.href);
  if (here.pathname !== location.pathname) return;
  e.preventDefault();
  const now = Date.now();
  taps = now - lastTap <= 2000 ? taps + 1 : 1;
  lastTap = now;
  const r = brand.querySelector('img')?.getBoundingClientRect();
  if (r && taps > 1) window.sky?.burst(r.left + r.width / 2, r.top + r.height / 2, taps);
  if (taps >= 9) {
    taps = 0;
    unlock();
  } else if (taps === 1) {
    scrollTo({ top: 0, behavior: still.matches ? 'auto' : 'smooth' });
  }
});

export {};
