import type { AccentMode, LauncherSettings } from "./types";

export const LAVA = "#ffa347";

export const DEFAULTS = {
  accent: LAVA,
  ok: "#46c08a",
  warn: "#e9b949",
  danger: "#e5484d",
};

export const ACCENT_PRESETS = [
  "#ffa347",
  "#f2545b",
  "#e8a33d",
  "#46c08a",
  "#3aa5d9",
  "#7c6cf0",
  "#c86bd8",
  "#9aa1b0",
];

export function isHex(value: string | null | undefined): boolean {
  return /^#[0-9a-fA-F]{6}$/.test((value ?? "").trim());
}

function hexToRgb(hex: string): [number, number, number] {
  const value = hex.replace("#", "");
  return [
    parseInt(value.slice(0, 2), 16),
    parseInt(value.slice(2, 4), 16),
    parseInt(value.slice(4, 6), 16),
  ];
}

function scale(rgb: [number, number, number], factor: number): string {
  const [r, g, b] = rgb.map((c) => Math.round(Math.min(255, Math.max(0, c * factor))));
  return `rgb(${r}, ${g}, ${b})`;
}

export function accentVars(accent: string | null | undefined): Record<string, string> {
  const hex = isHex(accent) ? (accent as string) : LAVA;
  const rgb = hexToRgb(hex);
  return {
    "--accent": hex,
    "--accent-bright": scale(rgb, 1.18),
    "--accent-deep": scale(rgb, 0.72),
    "--accent-glow": `rgba(${rgb[0]}, ${rgb[1]}, ${rgb[2]}, 0.28)`,
  };
}

export function resolveAccent(
  mode: AccentMode | undefined,
  custom: string | undefined,
  banner: string | null,
): string {
  if (mode === "default") return LAVA;
  if (mode === "custom") return isHex(custom) ? (custom as string) : LAVA;
  return banner ?? LAVA;
}

export function themeVars(
  settings: LauncherSettings | null,
  banner: string | null,
): Record<string, string> {
  return {
    ...accentVars(resolveAccent(settings?.accent_mode, settings?.accent_color, banner)),
    "--color-ok": isHex(settings?.ok_color) ? settings!.ok_color : DEFAULTS.ok,
    "--color-warn": isHex(settings?.warn_color) ? settings!.warn_color : DEFAULTS.warn,
    "--color-danger": isHex(settings?.danger_color) ? settings!.danger_color : DEFAULTS.danger,
  };
}

export function applyTheme(vars: Record<string, string>) {
  const root = document.documentElement;
  for (const [name, value] of Object.entries(vars)) {
    root.style.setProperty(name, value);
  }
}

export function accentFromPixels(data: Uint8ClampedArray | Uint8Array): string | null {
  const buckets = Array.from({ length: 36 }, () => ({ weight: 0, r: 0, g: 0, b: 0 }));
  for (let i = 0; i + 3 < data.length; i += 4) {
    const r = data[i] / 255;
    const g = data[i + 1] / 255;
    const b = data[i + 2] / 255;
    const max = Math.max(r, g, b);
    const min = Math.min(r, g, b);
    const delta = max - min;
    if (max < 0.15 || delta < 0.12) continue;
    const sat = delta / max;
    if (sat < 0.25) continue;
    let hue =
      max === r
        ? 60 * (((g - b) / delta) % 6)
        : max === g
          ? 60 * ((b - r) / delta + 2)
          : 60 * ((r - g) / delta + 4);
    if (hue < 0) hue += 360;
    const weight = sat * max;
    const bucket = buckets[Math.min(35, Math.floor(hue / 10))];
    bucket.weight += weight;
    bucket.r += r * weight;
    bucket.g += g * weight;
    bucket.b += b * weight;
  }
  const best = buckets.reduce((a, b) => (b.weight > a.weight ? b : a));
  if (best.weight <= 1) return null;
  const r = best.r / best.weight;
  const g = best.g / best.weight;
  const b = best.b / best.weight;
  const max = Math.max(r, g, b);
  const boost = max > 0 ? Math.min(1.8, Math.max(1, 0.82 / max)) : 1;
  const byte = (v: number) => Math.round(Math.min(1, v * boost) * 255).toString(16).padStart(2, "0");
  return `#${byte(r)}${byte(g)}${byte(b)}`;
}

export function blurredBackdrop(url: string): Promise<string | null> {
  return new Promise((resolve) => {
    const img = new Image();
    img.onload = () => {
      try {
        const width = 1280;
        const height = 720;
        const canvas = document.createElement("canvas");
        canvas.width = width;
        canvas.height = height;
        const ctx = canvas.getContext("2d");
        if (!ctx) return resolve(null);
        const scale = Math.max(width / img.naturalWidth, height / img.naturalHeight) * 1.06;
        const dw = img.naturalWidth * scale;
        const dh = img.naturalHeight * scale;
        ctx.filter = "blur(6px) saturate(108%)";
        ctx.drawImage(img, (width - dw) / 2, (height - dh) / 2, dw, dh);
        resolve(canvas.toDataURL("image/jpeg", 0.72));
      } catch {
        resolve(null);
      }
    };
    img.onerror = () => resolve(null);
    img.src = url;
  });
}

export function syncGlassBackgrounds() {
  const vw = window.innerWidth;
  const vh = window.innerHeight;
  const scale = Math.max(vw / 1280, vh / 720);
  const bgW = 1280 * scale;
  const bgH = 720 * scale;
  const baseX = (vw - bgW) / 2;
  const baseY = (vh - bgH) / 2;
  for (const el of document.querySelectorAll<HTMLElement>(".glass-modal")) {
    const rect = el.getBoundingClientRect();
    const factor = el.offsetWidth > 0 ? rect.width / el.offsetWidth : 1;
    const w = bgW / factor;
    const h = bgH / factor;
    const x = (baseX - rect.left) / factor;
    const y = (baseY - rect.top) / factor;
    el.style.setProperty("--glass-bg-size", `${w}px ${h}px`);
    el.style.setProperty("--glass-bg-pos", `${x}px ${y}px`);
  }
}

export function accentFromImage(url: string): Promise<string | null> {
  return new Promise((resolve) => {
    const img = new Image();
    img.onload = () => {
      try {
        const canvas = document.createElement("canvas");
        canvas.width = 64;
        canvas.height = 64;
        const ctx = canvas.getContext("2d", { willReadFrequently: true });
        if (!ctx) return resolve(null);
        ctx.drawImage(img, 0, 0, 64, 64);
        resolve(accentFromPixels(ctx.getImageData(0, 0, 64, 64).data));
      } catch {
        resolve(null);
      }
    };
    img.onerror = () => resolve(null);
    img.src = url;
  });
}
