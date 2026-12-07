import { useEffect, useState } from "react";

import { api } from "./api";
import { useStore } from "../store";

const cache = new Map<string, string>();

export function translatedDescription(text: string | undefined): string | undefined {
  if (!text) return text;
  return cache.get(text);
}

export function useTranslatedDescriptions(texts: string[]): Record<string, string> {
  const enabled = useStore((s) => s.settings?.translate_descriptions ?? false);
  const [ready, setReady] = useState<Record<string, string>>({});

  useEffect(() => {
    if (!enabled) return;
    let active = true;
    const pending = texts.filter((text) => text && !cache.has(text));
    if (pending.length === 0) return;

    void Promise.all(
      pending.map(async (text) => {
        try {
          const result = await api.translateText(text, "zh-CN");
          cache.set(text, result);
          return [text, result] as const;
        } catch {
          return null;
        }
      }),
    ).then((results) => {
      if (!active) return;
      const next: Record<string, string> = {};
      for (const result of results) {
        if (result) next[result[0]] = result[1];
      }
      if (Object.keys(next).length > 0) setReady((current) => ({ ...current, ...next }));
    });

    return () => {
      active = false;
    };
  }, [enabled, texts.join("\n")]);

  return enabled ? ready : {};
}
