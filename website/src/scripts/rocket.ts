const canvas = document.querySelector<HTMLCanvasElement>('[data-rocket]');
const still = matchMedia('(prefers-reduced-motion: reduce)');

const W = 168;
const H = 56;
const BASE = 62;
const TIP = 156;
const R = 10;
const CY = H / 2;
const TOP = -14;
const RAINBOW = ['#ff5f6d', '#ffb35c', '#ffe066', '#5ee3a1', '#5cc8ff', '#a78bfa', '#ff5fa2'];
const STRIPES: [number, number, number][] = [
  [52, 214, 198],
  [176, 238, 236],
  [244, 150, 198],
  [190, 172, 248],
];

if (canvas) {
  const ctx = canvas.getContext('2d')!;
  const body = document.createElement('canvas');
  const bctx = body.getContext('2d')!;
  let dpr = 1;
  let image: ImageData;

  let lastY = scrollY;
  let lastT = performance.now();
  let velocity = 0;
  let speed = 0;
  let roll = 0;
  let yaw = 0;
  let yawTarget = 0;
  let pushing = 0;
  let running = false;
  let sparkAt = 0;
  let wave = 0;
  let wavePhase = 0;
  let cw = innerWidth;
  let ox = 0;

  const size = () => {
    dpr = Math.min(devicePixelRatio || 1, 2);
    cw = canvas.clientWidth || innerWidth;
    canvas.width = Math.round(cw * dpr);
    canvas.height = Math.round(H * dpr);
    const bw = Math.ceil((TIP - BASE + 2) * dpr);
    const bh = Math.ceil((R * 2 + 4) * dpr);
    body.width = bw;
    body.height = bh;
    image = bctx.createImageData(bw, bh);
  };

  const paintBody = () => {
    const { width: bw, height: bh, data } = image;
    const len = (TIP - BASE) * dpr;
    const rad = R * dpr;
    const cy = bh / 2;
    const twist = 5.2;
    for (let py = 0; py < bh; py++) {
      const y = py + 0.5 - cy;
      for (let px = 0; px < bw; px++) {
        const i = (py * bw + px) * 4;
        const t = (px + 0.5) / len;
        if (t > 1) {
          data[i + 3] = 0;
          continue;
        }
        const cap = t < 0.06 ? Math.sqrt(1 - Math.pow(1 - t / 0.06, 2)) : 1;
        const r = rad * (1 - t) * (0.82 + 0.18 * cap);
        const cover = Math.min(1, Math.max(0, r - Math.abs(y) + 0.5));
        if (cover <= 0) {
          data[i + 3] = 0;
          continue;
        }
        const s = Math.max(-1, Math.min(1, y / Math.max(r, 0.001)));
        const phi = Math.asin(s);
        const u = (phi + roll - twist * t) / (Math.PI * 2);
        const band = ((Math.floor(u * 8) % 4) + 4) % 4;
        const [cr, cg, cb] = t < 0.035 ? [40, 170, 160] : STRIPES[band];
        const light = Math.cos(phi + 0.65);
        const diffuse = 0.42 + 0.58 * Math.max(0, light);
        const spec = Math.pow(Math.max(0, Math.cos(phi + 0.75)), 24) * 0.85;
        const rim = Math.pow(1 - Math.cos(phi), 3) * 0.35;
        data[i] = Math.min(255, cr * diffuse + 255 * spec + 120 * rim);
        data[i + 1] = Math.min(255, cg * diffuse + 255 * spec + 90 * rim);
        data[i + 2] = Math.min(255, cb * diffuse + 255 * spec + 200 * rim);
        data[i + 3] = 255 * cover;
      }
    }
    bctx.putImageData(image, 0, 0);
  };

  const sparkle = (x: number, y: number, s: number, rot: number) => {
    const k = s * 0.2;
    ctx.save();
    ctx.translate(x, y);
    ctx.rotate(rot);
    ctx.beginPath();
    ctx.moveTo(0, -s);
    ctx.quadraticCurveTo(k, -k, s, 0);
    ctx.quadraticCurveTo(k, k, 0, s);
    ctx.quadraticCurveTo(-k, k, -s, 0);
    ctx.quadraticCurveTo(-k, -k, 0, -s);
    ctx.fill();
    ctx.restore();
  };

  const ribbon = (head: number, t: number) => {
    if (head < 6) return;
    const n = RAINBOW.length;
    const band = 1.45;
    const step = 5;
    const amp = 0.8 + 9 * wave;
    const phase = wavePhase;
    const center = (x: number) => {
      const u = x / head;
      const near = Math.pow(u, 1.3);
      return CY + Math.sin(x * 0.042 - phase) * amp * near + Math.sin(x * 0.013 - phase * 0.45) * (1.2 + 3 * wave) * u;
    };
    const width = (x: number) => 0.3 + 0.7 * Math.pow(x / head, 0.75);
    const xs: number[] = [];
    for (let x = 0; x < head; x += step) xs.push(x);
    xs.push(head);

    ctx.save();
    ctx.lineCap = 'round';
    ctx.lineJoin = 'round';
    ctx.shadowColor = 'rgba(184,150,255,0.95)';
    ctx.shadowBlur = 12 + 14 * speed;
    ctx.strokeStyle = 'rgba(184,150,255,0.28)';
    ctx.lineWidth = band * n * 1.6;
    ctx.beginPath();
    xs.forEach((x, i) => (i ? ctx.lineTo(x, center(x)) : ctx.moveTo(x, center(x))));
    ctx.stroke();
    ctx.shadowBlur = 0;

    for (let k = 0; k < n; k++) {
      const off = (k - (n - 1) / 2) * band;
      ctx.beginPath();
      xs.forEach((x, i) => {
        const y = center(x) + (off - band / 2) * width(x);
        if (i) ctx.lineTo(x, y);
        else ctx.moveTo(x, y);
      });
      for (let i = xs.length - 1; i >= 0; i--) ctx.lineTo(xs[i], center(xs[i]) + (off + band / 2 + 0.35) * width(xs[i]));
      ctx.closePath();
      ctx.fillStyle = RAINBOW[k];
      ctx.fill();
    }

    const sheen = ctx.createLinearGradient(0, 0, head, 0);
    const shift = (((phase * 0.08) % 1) + 1) % 1;
    sheen.addColorStop(0, 'rgba(255,255,255,0)');
    sheen.addColorStop(Math.max(0, shift - 0.04), 'rgba(255,255,255,0)');
    sheen.addColorStop(shift, `rgba(255,255,255,${0.25 + speed * 0.4})`);
    sheen.addColorStop(Math.min(1, shift + 0.04), 'rgba(255,255,255,0)');
    sheen.addColorStop(1, 'rgba(255,255,255,0)');
    ctx.globalCompositeOperation = 'source-atop';
    ctx.fillStyle = sheen;
    ctx.fillRect(0, 0, head, H);

    ctx.globalCompositeOperation = 'destination-in';
    const fade = ctx.createLinearGradient(0, 0, head, 0);
    fade.addColorStop(0, 'rgba(0,0,0,0.25)');
    fade.addColorStop(Math.min(0.9, 260 / head), 'rgba(0,0,0,0.85)');
    fade.addColorStop(1, 'rgba(0,0,0,1)');
    ctx.fillStyle = fade;
    ctx.fillRect(0, 0, cw, H);

    ctx.globalCompositeOperation = 'lighter';
    ctx.fillStyle = '#fff7de';
    for (let x = 40; x < head - 30; x += 110) {
      const tw = 0.5 + 0.5 * Math.sin(t * 3 + x * 0.37);
      ctx.globalAlpha = 0.35 + 0.65 * tw;
      sparkle(x, center(x), 1.6 + 2.2 * tw, x);
    }
    ctx.restore();
  };

  const draw = (now: number) => {
    const t = now / 1000;
    ctx.setTransform(dpr, 0, 0, dpr, 0, 0);
    ctx.clearRect(0, 0, cw, H);

    const facing = Math.cos(yaw);
    const side = Math.abs(facing) < 0.04 ? 0.04 * Math.sign(facing || 1) : facing;
    const pitch = -velocity * 0.06 + Math.sin(t * 2.1) * 0.025;
    const cx = (BASE + TIP) / 2;

    ribbon(ox + cx - (cx - BASE + 4) * side, t);
    ctx.translate(ox, 0);

    ctx.save();
    ctx.translate(cx, CY);
    ctx.rotate(Math.max(-0.28, Math.min(0.28, pitch)) * Math.sign(side));
    ctx.scale(side, 1);
    ctx.translate(-cx, -CY);

    const flicker = 0.85 + 0.15 * Math.sin(t * 38) * Math.sin(t * 23 + 1);
    const flame = (10 + 34 * speed + 8 * pushing) * flicker;
    const fx = BASE + 1;
    ctx.globalCompositeOperation = 'lighter';
    const g = ctx.createLinearGradient(fx, 0, fx - flame, 0);
    g.addColorStop(0, 'rgba(255,255,240,0.95)');
    g.addColorStop(0.25, 'rgba(255,224,102,0.9)');
    g.addColorStop(0.6, 'rgba(255,140,80,0.6)');
    g.addColorStop(1, 'rgba(255,95,162,0)');
    ctx.fillStyle = g;
    const fr = R * 0.72 * (0.9 + 0.1 * flicker);
    ctx.beginPath();
    ctx.moveTo(fx, CY - fr);
    ctx.bezierCurveTo(fx - flame * 0.45, CY - fr * 1.1, fx - flame * 0.8, CY - fr * 0.3, fx - flame, CY);
    ctx.bezierCurveTo(fx - flame * 0.8, CY + fr * 0.3, fx - flame * 0.45, CY + fr * 1.1, fx, CY + fr);
    ctx.closePath();
    ctx.fill();
    const glow = ctx.createRadialGradient(fx, CY, 0, fx, CY, R * 2.2);
    glow.addColorStop(0, `rgba(255,190,120,${0.35 + speed * 0.4})`);
    glow.addColorStop(1, 'rgba(255,95,162,0)');
    ctx.fillStyle = glow;
    ctx.fillRect(fx - R * 2.2, CY - R * 2.2, R * 4.4, R * 4.4);
    ctx.globalCompositeOperation = 'source-over';

    ctx.drawImage(body, BASE, CY - body.height / dpr / 2, body.width / dpr, body.height / dpr);

    if (Math.abs(side) < 0.35) {
      const a = 1 - Math.abs(side) / 0.35;
      ctx.globalAlpha = a;
      ctx.fillStyle = '#28aaa0';
      ctx.beginPath();
      ctx.ellipse(BASE + 1, CY, R * 0.82 * (1 - Math.abs(side)) + 1, R * 0.82, 0, 0, Math.PI * 2);
      ctx.fill();
      ctx.fillStyle = 'rgba(255,224,102,0.9)';
      ctx.beginPath();
      ctx.ellipse(BASE + 1, CY, R * 0.5 * (1 - Math.abs(side)) + 0.5, R * 0.5, 0, 0, Math.PI * 2);
      ctx.fill();
      ctx.globalAlpha = 1;
    }
    ctx.restore();

    const tipX = cx + (TIP - cx) * side;
    ctx.shadowColor = 'rgba(255,247,222,0.9)';
    ctx.shadowBlur = 10;
    ctx.fillStyle = '#fff7de';
    sparkle(tipX + 3 * Math.sign(side), CY + Math.sin(pitch) * (TIP - cx) * 0.6, 5.5 + 1.8 * Math.sin(t * 5), t * 1.6);
    ctx.shadowBlur = 0;
  };

  const place = () => {
    const max = document.documentElement.scrollHeight - innerHeight;
    const p = max > 0 ? Math.min(1, Math.max(0, scrollY / max)) : 0;
    ox = p * (cw - W + 30) - 30;
    return ox;
  };

  const tick = (now: number) => {
    const dt = Math.min(64, Math.max(1, now - lastT));
    lastT = now;
    const dy = scrollY - lastY;
    lastY = scrollY;
    const v = dy / dt;
    velocity += (v - velocity) * Math.min(1, dt / 90);
    speed += (Math.min(1, Math.abs(velocity) / 2.5) - speed) * Math.min(1, dt / 140);
    pushing = Math.max(0, pushing - dt / 400);
    wave = Math.min(1, wave + Math.abs(dy) * 0.0022) * Math.exp(-dt / 1100);
    wavePhase += dt * (0.003 + 0.014 * wave);
    if (velocity > 0.25) yawTarget = 0;
    else if (velocity < -0.25) yawTarget = Math.PI;
    yaw += (yawTarget - yaw) * Math.min(1, dt / 160);
    roll += dt * (0.0012 + speed * 0.022) * (yawTarget === 0 ? 1 : -1);

    const x = place();
    paintBody();
    draw(now);

    if (speed > 0.08 && now - sparkAt > 40 && window.sky) {
      sparkAt = now;
      const dir = Math.cos(yaw) >= 0 ? 1 : -1;
      const bx = x + (dir > 0 ? BASE : W - BASE) - dir * (12 + 20 * speed);
      const colors = ['#ff5f6d', '#ffb35c', '#ffe066', '#5ee3a1', '#5cc8ff', '#a78bfa', '#ff5fa2'];
      window.sky.emit?.(bx, CY + TOP + (Math.random() - 0.5) * 8, -dir * (0.6 + Math.random()), 0.4 + Math.random() * 0.8, colors[Math.floor(Math.random() * colors.length)]);
    }

    const busy = speed > 0.01 || wave > 0.02 || Math.abs(yawTarget - yaw) > 0.01 || pushing > 0;
    if (busy && !document.hidden) requestAnimationFrame(tick);
    else {
      running = false;
      velocity = 0;
      speed = 0;
    }
  };

  const wake = () => {
    if (still.matches) {
      place();
      paintBody();
      draw(performance.now());
      return;
    }
    if (running) return;
    running = true;
    lastT = performance.now();
    requestAnimationFrame(tick);
  };

  size();
  place();
  paintBody();
  draw(performance.now());
  addEventListener('scroll', () => {
    pushing = Math.min(1, pushing + 0.15);
    wake();
  }, { passive: true });
  addEventListener('resize', () => {
    size();
    place();
    paintBody();
    draw(performance.now());
  });
}

export {};
