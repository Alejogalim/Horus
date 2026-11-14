import { useEffect, useRef } from "react";

/**
 * Backdrop for the unlock screen: a field of short strokes drifting as if
 * weightless. Near the pointer they are pushed out into a ring, turn to follow
 * it and take the accent colour. Decorative only; drawn once and left still
 * when the system asks for reduced motion.
 */
interface Particle {
  homeX: number;
  homeY: number;
  x: number;
  y: number;
  dirX: number;
  dirY: number;
  restX: number;
  restY: number;
  length: number;
  phase: number;
  heat: number;
}

const SPACING = 50;
const REACH = 190;
/** 30 frames per second is enough for a slow drift. */
const FRAME_MS = 1000 / 30;
/** With no pointer movement for this long, the field comes to rest. */
const IDLE_MS = 20_000;

export function ParticleField() {
  const ref = useRef<HTMLCanvasElement>(null);

  useEffect(() => {
    const canvas = ref.current;
    const ctx = canvas?.getContext("2d");
    if (!canvas || !ctx) return;

    const reduce = window.matchMedia("(prefers-reduced-motion: reduce)").matches;
    const pointer = { x: -9999, y: -9999 };
    let particles: Particle[] = [];
    let width = 0;
    let height = 0;
    let frame = 0;
    let running = false;
    let base = "";
    let hot = "";
    let hotCount = 0;
    const hotLines: [number, number, number, number, number][] = [];

    const readColors = () => {
      const style = getComputedStyle(canvas);
      base = style.getPropertyValue("--particle").trim() || "#888";
      hot = style.getPropertyValue("--red").trim() || "#f00";
    };

    const seed = () => {
      particles = [];
      for (let gy = SPACING / 2; gy < height; gy += SPACING) {
        for (let gx = SPACING / 2; gx < width; gx += SPACING) {
          const x = gx + (Math.random() - 0.5) * SPACING * 0.9;
          const y = gy + (Math.random() - 0.5) * SPACING * 0.9;
          const angle = Math.random() * Math.PI;
          const restX = Math.cos(angle);
          const restY = Math.sin(angle);
          particles.push({
            homeX: x,
            homeY: y,
            x,
            y,
            dirX: restX,
            dirY: restY,
            restX,
            restY,
            length: 3 + Math.random() * 4,
            phase: Math.random() * Math.PI * 2,
            heat: 0,
          });
        }
      }
    };

    const resize = () => {
      const ratio = Math.min(window.devicePixelRatio || 1, 1.5);
      width = canvas.clientWidth;
      height = canvas.clientHeight;
      canvas.width = Math.round(width * ratio);
      canvas.height = Math.round(height * ratio);
      ctx.setTransform(ratio, 0, 0, ratio, 0, 0);
      ctx.lineCap = "round";
      ctx.lineWidth = 1.4;
      seed();
    };

    let lastTime = 0;
    const draw = (time: number) => {
      lastTime = time;
      ctx.clearRect(0, 0, width, height);
      // Resting strokes share one path and one stroke call; only the few
      // near the pointer are drawn individually.
      ctx.globalAlpha = 0.3;
      ctx.strokeStyle = base;
      ctx.beginPath();
      hotCount = 0;
      for (const p of particles) {
        const floatX = p.homeX + Math.cos(time * 0.0004 + p.phase) * 7;
        const floatY = p.homeY + Math.sin(time * 0.0005 + p.phase * 1.7) * 9;
        let targetX = floatX;
        let targetY = floatY;
        let targetDirX = p.restX;
        let targetDirY = p.restY;
        let heat = 0;

        const dx = floatX - pointer.x;
        const dy = floatY - pointer.y;
        const distance = Math.hypot(dx, dy);
        if (distance < REACH && distance > 0.01) {
          heat = 1 - distance / REACH;
          const push = heat * heat * 80;
          targetX = floatX + (dx / distance) * push;
          targetY = floatY + (dy / distance) * push;
          // Tangent to the ring around the pointer.
          targetDirX = p.restX + (-dy / distance - p.restX) * heat;
          targetDirY = p.restY + (dx / distance - p.restY) * heat;
        }

        p.x += (targetX - p.x) * 0.08;
        p.y += (targetY - p.y) * 0.08;
        p.dirX += (targetDirX - p.dirX) * 0.1;
        p.dirY += (targetDirY - p.dirY) * 0.1;
        p.heat += (heat - p.heat) * 0.1;

        const norm = Math.hypot(p.dirX, p.dirY) || 1;
        const half = (p.length * (1 + p.heat * 1.4)) / 2;
        const ox = (p.dirX / norm) * half;
        const oy = (p.dirY / norm) * half;
        if (p.heat > 0.04) {
          hotLines[hotCount++] = [p.x - ox, p.y - oy, p.x + ox, p.y + oy, p.heat];
        } else {
          ctx.moveTo(p.x - ox, p.y - oy);
          ctx.lineTo(p.x + ox, p.y + oy);
        }
      }
      ctx.stroke();
      ctx.strokeStyle = hot;
      for (let i = 0; i < hotCount; i++) {
        const line = hotLines[i];
        if (!line) continue;
        ctx.globalAlpha = 0.3 + line[4] * 0.7;
        ctx.beginPath();
        ctx.moveTo(line[0], line[1]);
        ctx.lineTo(line[2], line[3]);
        ctx.stroke();
      }
    };

    // The loop runs at 30 frames per second while the pointer is active, and
    // stops once nothing has moved for 20 seconds: an idle unlock screen
    // should cost nothing.
    let lastMove = performance.now();
    let lastDraw = 0;
    const loop = (time: number) => {
      if (time - lastDraw >= FRAME_MS) {
        draw(time);
        lastDraw = time;
      }
      if (performance.now() - lastMove > IDLE_MS) {
        stop();
        return;
      }
      if (running) frame = requestAnimationFrame(loop);
    };
    const start = () => {
      if (reduce || running || document.hidden) return;
      running = true;
      frame = requestAnimationFrame(loop);
    };
    const stop = () => {
      running = false;
      cancelAnimationFrame(frame);
    };

    const onMove = (event: PointerEvent) => {
      const rect = canvas.getBoundingClientRect();
      pointer.x = event.clientX - rect.left;
      pointer.y = event.clientY - rect.top;
      lastMove = performance.now();
      start();
    };
    const onLeave = () => {
      pointer.x = -9999;
      pointer.y = -9999;
    };
    const onResize = () => {
      resize();
      if (!running) draw(lastTime);
    };
    const onVisibility = () => {
      if (document.hidden) stop();
      else start();
    };
    // Re-read the palette when the theme flips, and repaint once: the loop
    // picks it up from there.
    const themeWatcher = new MutationObserver(() => {
      readColors();
      if (!running) draw(lastTime);
    });

    readColors();
    resize();
    // Reduced motion draws the field once and leaves it still.
    if (reduce) draw(0);
    else start();
    window.addEventListener("pointermove", onMove);
    document.documentElement.addEventListener("pointerleave", onLeave);
    window.addEventListener("resize", onResize);
    document.addEventListener("visibilitychange", onVisibility);
    themeWatcher.observe(document.documentElement, { attributeFilter: ["data-theme"] });

    return () => {
      stop();
      window.removeEventListener("pointermove", onMove);
      document.documentElement.removeEventListener("pointerleave", onLeave);
      window.removeEventListener("resize", onResize);
      document.removeEventListener("visibilitychange", onVisibility);
      themeWatcher.disconnect();
    };
  }, []);

  return <canvas ref={ref} className="particles" aria-hidden="true" />;
}
