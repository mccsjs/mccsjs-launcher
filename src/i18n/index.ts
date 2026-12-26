import zhCN from "./zh-CN.json";

type Leaves2<T> = {
  [K in keyof T & string]: T[K] extends string ? K : never;
}[keyof T & string];

type Leaves1<T> = {
  [K in keyof T & string]: T[K] extends string ? K : `${K}.${Leaves2<T[K]>}`;
}[keyof T & string];

export type MessageKey = {
  [K in keyof typeof zhCN & string]: (typeof zhCN)[K] extends string
    ? K
    : `${K}.${Leaves1<(typeof zhCN)[K]>}`;
}[keyof typeof zhCN & string];

export function t(
  key: MessageKey,
  vars?: Record<string, string | number>,
): string {
  let node: unknown = zhCN;
  for (const part of key.split(".")) {
    if (typeof node !== "object" || node === null) return key;
    node = (node as Record<string, unknown>)[part];
  }
  if (typeof node !== "string") return key;
  return vars
    ? node.replace(/\{(\w+)\}/g, (_, name: string) =>
        String(vars[name] ?? `{${name}}`),
      )
    : node;
}
