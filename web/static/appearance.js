// Apply before the stylesheet and first paint, including when storage is unavailable.
(() => {
  "use strict";
  const read = (key, values, fallback) => {
    try { const value = localStorage.getItem(key); return values.includes(value) ? value : fallback; }
    catch { return fallback; }
  };
  const media = window.matchMedia("(prefers-color-scheme: light)");
  let theme = read("theme", ["system", "dark", "light"], "system");
  let accent = read("accent", ["blue", "purple", "rose"], "blue");
  const apply = () => {
    document.documentElement.dataset.theme = theme === "system" ? (media.matches ? "light" : "dark") : theme;
    document.documentElement.dataset.accent = accent;
    window.dispatchEvent(new Event("appearancechange"));
  };
  window.playScopeAppearance = {
    get theme() { return theme; },
    get accent() { return accent; },
    set(key, value) {
      if (key === "theme" && ["system", "dark", "light"].includes(value)) theme = value;
      else if (key === "accent" && ["blue", "purple", "rose"].includes(value)) accent = value;
      else return;
      try { localStorage.setItem(key, value); } catch { /* private mode */ }
      apply();
    },
  };
  media.addEventListener("change", () => { if (theme === "system") apply(); });
  apply();
})();
