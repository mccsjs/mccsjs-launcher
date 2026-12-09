const ICONS: Record<string, string> = {
  vanilla: "/icons/grass-block.webp",
  fabric: "/icons/loaders/Fabric.webp",
  quilt: "/icons/loaders/Quilt.webp",
  forge: "/icons/loaders/anvil.webp",
  neoforge: "/icons/loaders/NeoForge.webp",
  optifine: "/icons/loaders/OptiFine.webp",
  cleanroom: "/icons/loaders/Cleanroom.webp",
  liteloader: "/icons/loaders/LiteLoader.webp",
};

const FALLBACK = "/icons/stone.webp";

export function loaderIconSrc(loader: string | null | undefined): string {
  if (!loader) return ICONS.vanilla;
  return ICONS[loader] ?? FALLBACK;
}
