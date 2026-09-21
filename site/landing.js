(() => {
  "use strict";

  function setupCopy() {
    const button = document.querySelector("[data-copy-install]");
    const command = document.querySelector("#install-command");
    const status = document.querySelector("#copy-status[role='status']");
    if (!button || !command || !status) return;
    if (!window.isSecureContext || !navigator.clipboard?.writeText) return;

    button.hidden = false;
    button.addEventListener("click", async () => {
      try {
        await navigator.clipboard.writeText(command.textContent.trim());
        status.textContent = "Install command copied.";
      } catch {
        status.textContent = "Copy failed. Select the command manually.";
      }
    });
  }

  function setupReveals() {
    const items = [...document.querySelectorAll("[data-reveal]")];
    if (!items.length || !("IntersectionObserver" in window)) return;

    const observer = new IntersectionObserver((entries) => {
      for (const entry of entries) {
        if (!entry.isIntersecting) continue;
        entry.target.classList.add("is-visible");
        observer.unobserve(entry.target);
      }
    }, { rootMargin: "0px 0px -8%", threshold: 0.08 });

    for (const item of items) observer.observe(item);
  }

  function setupHeroField() {
    const canvas = document.querySelector("canvas#hero-field");
    const hero = canvas?.closest(".hero");
    if (!canvas || !hero || !("IntersectionObserver" in window)) return;

    const context = canvas.getContext("2d", { alpha: true });
    if (!context) return;

    const pause = document.querySelector("input#pause-motion");
    const reduced = window.matchMedia("(prefers-reduced-motion: reduce)");
    const forced = window.matchMedia("(forced-colors: active)");
    let themeColors = getComputedStyle(document.documentElement);
    let width = 0;
    let height = 0;
    let visible = true;
    let frameId = 0;
    let timerId = 0;
    let lastFrame = 0;
    let animationTime = 0;
    let particles = [];

    const randomParticle = () => ({
      angle: Math.random() * Math.PI * 2,
      radius: 0.18 + Math.random() * 0.78,
      lift: 0.1 + Math.random() * 0.42,
      phase: Math.random() * Math.PI * 2,
      speed: (0.035 + Math.random() * 0.075) * (Math.random() < 0.5 ? -1 : 1),
      wave: 0.65 + Math.random() * 1.25,
      size: 0.7 + Math.random() * 1.45,
    });

    function clear() {
      context.clearRect(0, 0, width, height);
    }

    function resize() {
      const bounds = canvas.getBoundingClientRect();
      width = Math.max(0, bounds.width);
      height = Math.max(0, bounds.height);
      const dpr = Math.min(window.devicePixelRatio || 1, 1.5);
      const pixelWidth = Math.round(width * dpr);
      const pixelHeight = Math.round(height * dpr);
      if (canvas.width !== pixelWidth || canvas.height !== pixelHeight) {
        canvas.width = pixelWidth;
        canvas.height = pixelHeight;
        context.setTransform(dpr, 0, 0, dpr, 0, 0);
      }
      const count = Math.min(72, Math.max(28, Math.round(width * height / 14500)));
      while (particles.length < count) particles.push(randomParticle());
      particles.length = count;
      if (pause?.checked && !reduced.matches && !forced.matches) draw(animationTime);
    }

    const enabled = () => visible && !document.hidden && !pause?.checked
      && !reduced.matches && !forced.matches && width > 0 && height > 0;

    function project(particle, time) {
      const angle = particle.angle + time * particle.speed;
      const x = Math.cos(angle) * particle.radius;
      const z = Math.sin(angle) * particle.radius;
      const y = Math.sin(angle * particle.wave + particle.phase) * particle.lift;
      const sceneTurn = time * 0.018;
      const rx = x * Math.cos(sceneTurn) - z * Math.sin(sceneTurn);
      const rz = x * Math.sin(sceneTurn) + z * Math.cos(sceneTurn);
      const perspective = 1 / (1.35 + rz * 0.34);
      return {
        x: width * 0.5 + rx * width * 0.54 * perspective,
        y: height * 0.5 + y * height * 0.7 * perspective,
        z: rz,
        size: particle.size * perspective,
      };
    }

    function draw(now) {
      clear();
      const points = particles.map((particle) => project(particle, now / 1000));
      const reach = Math.max(58, Math.min(105, Math.min(width, height) * 0.19));
      const cells = new Map();

      context.lineWidth = 0.65;
      for (let index = 0; index < points.length; index += 1) {
        const point = points[index];
        const cellX = Math.floor(point.x / reach);
        const cellY = Math.floor(point.y / reach);
        for (let x = cellX - 1; x <= cellX + 1; x += 1) {
          for (let y = cellY - 1; y <= cellY + 1; y += 1) {
            const neighbors = cells.get(`${x}:${y}`) || [];
            for (const other of neighbors) {
              const dx = point.x - other.x;
              const dy = point.y - other.y;
              const distance = Math.hypot(dx, dy);
              if (distance >= reach) continue;
              context.globalAlpha = (1 - distance / reach) * 0.16;
              context.strokeStyle = point.z + other.z > 0 ? themeColors.getPropertyValue("--theme-accent-secondary") : themeColors.getPropertyValue("--accent");
              context.beginPath();
              context.moveTo(point.x, point.y);
              context.lineTo(other.x, other.y);
              context.stroke();
            }
          }
        }
        const key = `${cellX}:${cellY}`;
        if (!cells.has(key)) cells.set(key, []);
        cells.get(key).push(point);
      }

      for (const point of points) {
        context.globalAlpha = 0.16 + (point.z + 1) * 0.1;
        context.fillStyle = point.z > 0 ? themeColors.getPropertyValue("--theme-accent-secondary") : themeColors.getPropertyValue("--accent-bright");
        context.beginPath();
        context.arc(point.x, point.y, point.size, 0, Math.PI * 2);
        context.fill();
      }
      context.globalAlpha = 1;
    }

    function stop() {
      if (frameId) cancelAnimationFrame(frameId);
      clearTimeout(timerId);
      frameId = 0;
      timerId = 0;
      lastFrame = 0;
      if (reduced.matches || forced.matches) clear();
    }

    function tick(now) {
      frameId = 0;
      if (!enabled()) return stop();
      if (lastFrame) animationTime += now - lastFrame;
      draw(animationTime);
      lastFrame = now;
      timerId = setTimeout(() => {
        timerId = 0;
        if (enabled()) frameId = requestAnimationFrame(tick);
      }, 1000 / 30);
    }

    function reconcile() {
      if (!enabled()) return stop();
      if (!frameId && !timerId) frameId = requestAnimationFrame(tick);
    }

    resize();
    pause?.addEventListener("change", reconcile);
    window.addEventListener("magi-theme-change", () => {
      themeColors = getComputedStyle(document.documentElement);
      if (!enabled()) draw(animationTime);
    });
    document.addEventListener("visibilitychange", reconcile);
    for (const query of [reduced, forced]) {
      if (query.addEventListener) query.addEventListener("change", reconcile);
      else query.addListener(reconcile);
    }

    if ("ResizeObserver" in window) new ResizeObserver(() => {
      resize();
      reconcile();
    }).observe(canvas);
    else window.addEventListener("resize", () => {
      resize();
      reconcile();
    });

    if ("IntersectionObserver" in window) new IntersectionObserver(([entry]) => {
      visible = Boolean(entry?.isIntersecting);
      reconcile();
    }).observe(canvas);

    reconcile();
  }

  function init() {
    setupCopy();
    setupReveals();
    setupHeroField();
  }

  if (document.readyState === "loading") {
    document.addEventListener("DOMContentLoaded", init, { once: true });
  } else {
    init();
  }
})();
