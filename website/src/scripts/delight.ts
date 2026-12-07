const still = matchMedia('(prefers-reduced-motion: reduce)');
const fine = matchMedia('(pointer: fine)');

const hero = document.querySelector<HTMLElement>('.hero');
const win = document.querySelector<HTMLElement>('[data-window]');
if (hero && win) {
  let frame = 0;
  hero.addEventListener('pointermove', (e) => {
    if (still.matches || !fine.matches) return;
    cancelAnimationFrame(frame);
    frame = requestAnimationFrame(() => {
      const r = hero.getBoundingClientRect();
      const x = (e.clientX - r.left) / r.width - 0.5;
      const y = (e.clientY - r.top) / r.height - 0.5;
      win.style.setProperty('--ry', `${x * 10}deg`);
      win.style.setProperty('--rx', `${-y * 6}deg`);
    });
  });
  hero.addEventListener('pointerleave', () => {
    win.style.setProperty('--ry', '0deg');
    win.style.setProperty('--rx', '0deg');
  });
}

document.addEventListener('click', (e) => {
  const target = e.target as Element;
  const r = target.closest('.btn');
  if (r) {
    const b = r.getBoundingClientRect();
    window.sky?.burst(b.left + b.width / 2, b.top + b.height / 2, 22);
    return;
  }
  if (target.closest('a, button, input, label, pre, code, img, .chat, .toasts, .unlocked-banner')) return;
  if (getSelection()?.toString()) return;
  window.sky?.burst(e.clientX, e.clientY, 12);
});

export {};
