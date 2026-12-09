const ICONS: Record<string, string> = {
  optifine: "/icons/OptiFine.webp",
  cleanroom: "/icons/Cleanroom.webp",
};

const FALLBACK = "/icons/stone.webp";
const VANILLA = "/icons/grass-block.webp";

export function loaderIconSrc(loader: string | null | undefined): string {
  if (!loader) return VANILLA;
  return ICONS[loader] ?? FALLBACK;
}
