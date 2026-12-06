import { useEffect, useState } from "react";

const KEY = "mcl.theme";
const EVENT = "mcl:theme-change";

export type ColorTheme = "dark" | "light";

export function readTheme(): ColorTheme {
  try {
    return localStorage.getItem(KEY) === "light" ? "light" : "dark";
  } catch {
    return "dark";
  }
}

export function applyColorTheme(theme: ColorTheme): void {
  document.documentElement.dataset.theme = theme;
}

export function setColorTheme(theme: ColorTheme): void {
  applyColorTheme(theme);
  try {
    localStorage.setItem(KEY, theme);
  } catch {
    // 忽略受限存储环境
  }
  window.dispatchEvent(new CustomEvent<ColorTheme>(EVENT, { detail: theme }));
}

export function useColorTheme(): [ColorTheme, (theme: ColorTheme) => void] {
  const [theme, setTheme] = useState(readTheme);
  useEffect(() => {
    applyColorTheme(theme);
    const sync = (e: Event) => setTheme((e as CustomEvent<ColorTheme>).detail);
    window.addEventListener(EVENT, sync);
    return () => window.removeEventListener(EVENT, sync);
  }, [theme]);
  return [theme, setColorTheme];
}
