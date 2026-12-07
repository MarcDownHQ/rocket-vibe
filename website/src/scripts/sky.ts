type Star = { x: number; y: number; r: number; depth: number; phase: number; speed: number };
type Sparkle = { x: number; y: number; size: number; depth: number; phase: number; color: number };
type Particle = { x: number; y: number; vx: number; vy: number; life: number; max: number; size: number; color: string };
type Comet = { x0: number; y0: number; x1: number; y1: number; t: number; dur: number; color: string; done?: () => void };

export type SkyApi = {
  comet(from: { x: number; y: number }, to: { x: number; y: number }, color: string, done?: () => void): void;
  burst(x: number, y: number, count?: number): void;
  dim(amount: number): void;
};

declare global {
  interface Window {
    sky?: SkyApi;
  }
}

const canvas = document.querySelector<HTMLCanvasElement>('[data-sky]');
const trail = document.querySelector<HTMLElement>('[data-trail]');
const trailRocket = document.querySelector<HTMLElement>('[data-trail-rocket]');
const still = matchMedia('(prefers-reduced-motion: reduce)');

if (canvas) {
  const ctx = canvas.getContext('2d')!;
  let w = 0;
  let h = 0;
  let dpr = 1;
  let stars: Star[] = [];
  let sparkles: Sparkle[] = [];
  const particles: Particle[] = [];
  const comets: Comet[] = [];
  let palette: string[] = [];
  let starColor = '255,247,222';
  let dimTarget = 0;
  let dim = 0;
  let running = false;
  let last = performance.now();

  const read = () => {
    const css = getComputedStyle(document.documentElement);
    palette = ['--pink', '--lilac', '--lagoon', '--sky', '--gold'].map((v) => css.getPropertyValue(v).trim());
    starColor = css.getPropertyValue('--star-rgb').trim() || starColor;
  };

  const rand = (a: number, b: number) => a + Math.random() * (b - a);

  const layout = () => {
    dpr = Math.min(devicePixelRatio || 1, 2);
    w = innerWidth;
    h = innerHeight;
    canvas.width = Math.round(w * dpr);
    canvas.height = Math.round(h * dpr);
    const n = Math.round(Math.min(420, (w * h) / 2400));
    stars = Array.from({ length: n }, () => {
      const depth = [0.08, 0.2, 0.4][Math.floor(Math.random() * 3)];
      return { x: Math.random() * w, y: Math.random() * h, r: rand(0.35, 1.1) * (0.6 + depth), depth, phase: rand(0, 6.28), speed: rand(0.6, 2.2) };
    });
    const m = Math.round(Math.min(16, (w * h) / 90000)) + 4;
    sparkles = Array.from({ length: m }, () => ({ x: Math.random() * w, y: Math.random() * h, size: rand(4, 11), depth: rand(0.25, 0.6), phase: rand(0, 6.28), color: Math.floor(Math.random() * 5) }));
  };

  const sparklePath = (x: number, y: number, s: number) => {
    const k = s * 0.22;
    ctx.beginPath();
    ctx.moveTo(x, y - s);
    ctx.quadraticCurveTo(x + k, y - k, x + s, y);
    ctx.quadraticCurveTo(x + k, y + k, x, y + s);
    ctx.quadraticCurveTo(x - k, y + k, x - s, y);
    ctx.quadraticCurveTo(x - k, y - k, x, y - s);
    ctx.closePath();
  };

  const wrap = (v: number, size: number) => ((v % size) + size) % size;

  const draw = (now: number) => {
    const dt = Math.min(64, now - last);
    last = now;
    dim += (dimTarget - dim) * Math.min(1, dt / 220);
    const t = now / 1000;
    const scroll = scrollY;
    const moving = !still.matches;
    const fade = 1 - dim * 0.9;
    ctx.setTransform(dpr, 0, 0, dpr, 0, 0);
    ctx.clearRect(0, 0, w, h);

    for (const s of stars) {
      const y = wrap(s.y - scroll * s.depth, h);
      const tw = moving ? 0.55 + 0.45 * Math.sin(t * s.speed + s.phase) : 0.8;
      ctx.fillStyle = `rgba(${starColor},${(0.25 + s.depth) * tw * fade})`;
      ctx.beginPath();
      ctx.arc(s.x, y, s.r, 0, 6.283);
      ctx.fill();
    }

    for (const s of sparkles) {
      const y = wrap(s.y - scroll * s.depth, h + 40) - 20;
      const pulse = moving ? 0.75 + 0.25 * Math.sin(t * 1.3 + s.phase) : 1;
      ctx.globalAlpha = 0.75 * pulse * fade;
      ctx.fillStyle = palette[s.color] || '#fff';
      sparklePath(s.x, y, s.size * pulse);
      ctx.fill();
    }
    ctx.globalAlpha = 1;

    for (let i = comets.length - 1; i >= 0; i--) {
      const c = comets[i];
      c.t += dt / c.dur;
      const e = (p: number) => 1 - Math.pow(1 - Math.min(1, Math.max(0, p)), 3);
      const head = e(c.t);
      const tail = e(c.t - 0.22);
      const bend = (p: number) => ({
        x: c.x0 + (c.x1 - c.x0) * p,
        y: c.y0 + (c.y1 - c.y0) * p - Math.sin(p * Math.PI) * 60,
      });
      const a = bend(tail);
      const b = bend(head);
      const grad = ctx.createLinearGradient(a.x, a.y, b.x, b.y);
      grad.addColorStop(0, 'rgba(0,0,0,0)');
      grad.addColorStop(1, c.color);
      ctx.strokeStyle = grad;
      ctx.lineWidth = 2.5;
      ctx.lineCap = 'round';
      ctx.beginPath();
      const steps = 14;
      for (let k = 0; k <= steps; k++) {
        const p = bend(tail + ((head - tail) * k) / steps);
        if (k === 0) ctx.moveTo(p.x, p.y);
        else ctx.lineTo(p.x, p.y);
      }
      ctx.stroke();
      ctx.fillStyle = c.color;
      ctx.shadowColor = c.color;
      ctx.shadowBlur = 14;
      sparklePath(b.x, b.y, 7);
      ctx.fill();
      ctx.shadowBlur = 0;
      if (c.t >= 1) {
        comets.splice(i, 1);
        burst(c.x1, c.y1, 10, c.color);
        c.done?.();
      }
    }

    for (let i = particles.length - 1; i >= 0; i--) {
      const p = particles[i];
      p.life += dt;
      if (p.life >= p.max) {
        particles.splice(i, 1);
        continue;
      }
      p.x += (p.vx * dt) / 16;
      p.y += (p.vy * dt) / 16;
      p.vy += 0.02 * (dt / 16);
      p.vx *= 0.985;
      const k = 1 - p.life / p.max;
      ctx.globalAlpha = k;
      ctx.fillStyle = p.color;
      sparklePath(p.x, p.y, p.size * (0.4 + k * 0.6));
      ctx.fill();
    }
    ctx.globalAlpha = 1;
  };

  const loop = (now: number) => {
    draw(now);
    const busy = comets.length > 0 || particles.length > 0 || Math.abs(dimTarget - dim) > 0.01;
    if (!document.hidden && (!still.matches || busy)) requestAnimationFrame(loop);
    else running = false;
  };

  const wake = () => {
    if (running) return;
    running = true;
    last = performance.now();
    requestAnimationFrame(loop);
  };

  function burst(x: number, y: number, count = 18, color?: string) {
    if (still.matches) return;
    for (let i = 0; i < count; i++) {
      const a = rand(0, 6.283);
      const v = rand(1.2, 4.2);
      particles.push({ x, y, vx: Math.cos(a) * v, vy: Math.sin(a) * v - 1, life: 0, max: rand(500, 1100), size: rand(3, 7), color: color ?? palette[i % palette.length] });
    }
    wake();
  }

  window.sky = {
    comet(from, to, color, done) {
      if (still.matches) {
        done?.();
        return;
      }
      comets.push({ x0: from.x, y0: from.y, x1: to.x, y1: to.y, t: 0, dur: 900, color, done });
      wake();
    },
    burst: (x, y, count) => burst(x, y, count),
    dim(amount) {
      dimTarget = Math.max(0, Math.min(1, amount));
      wake();
    },
  };

  read();
  layout();
  new MutationObserver(() => {
    read();
    if (!running) draw(performance.now());
  }).observe(document.documentElement, { attributes: true, attributeFilter: ['data-theme'] });
  matchMedia('(prefers-color-scheme: dark)').addEventListener('change', () => {
    read();
    if (!running) draw(performance.now());
  });
  let resizing = 0;
  addEventListener('resize', () => {
    cancelAnimationFrame(resizing);
    resizing = requestAnimationFrame(() => {
      if (Math.abs(innerWidth - w) < 2 && Math.abs(innerHeight - h) < 120) return;
      layout();
      if (!running) draw(performance.now());
    });
  });
  addEventListener('scroll', () => {
    if (!running) requestAnimationFrame((now) => draw(now));
  }, { passive: true });
  document.addEventListener('visibilitychange', () => {
    if (!document.hidden) wake();
  });
  still.addEventListener('change', wake);
  draw(performance.now());
  wake();
}

if (trail && trailRocket) {
  let queued = false;
  const update = () => {
    queued = false;
    const max = document.documentElement.scrollHeight - innerHeight;
    const p = max > 0 ? Math.min(1, Math.max(0, scrollY / max)) : 0;
    trail.style.transform = `scaleX(${p})`;
    trailRocket.style.transform = `translateX(${p * (innerWidth - trailRocket.offsetWidth)}px)`;
  };
  addEventListener('scroll', () => {
    if (!queued) {
      queued = true;
      requestAnimationFrame(update);
    }
  }, { passive: true });
  addEventListener('resize', update);
  update();
}
