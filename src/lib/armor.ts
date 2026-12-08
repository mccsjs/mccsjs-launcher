export const ARMOR_SLOTS = ["helmet", "chestplate", "leggings", "boots"] as const;
export type ArmorSlot = (typeof ARMOR_SLOTS)[number];

export const ARMOR_MATERIALS = [
  "leather",
  "chainmail",
  "copper",
  "gold",
  "iron",
  "diamond",
  "netherite",
  "turtle",
] as const;
export type ArmorMaterial = (typeof ARMOR_MATERIALS)[number];

export const ARMOR_TRIM_PATTERNS = [
  "bolt", "coast", "dune", "eye", "flow", "host", "raiser", "rib", "sentry",
  "shaper", "silence", "snout", "spire", "tide", "vex", "ward", "wayfinder", "wild",
] as const;
export type ArmorTrimPattern = (typeof ARMOR_TRIM_PATTERNS)[number];

export const ARMOR_TRIM_MATERIALS = [
  "amethyst", "copper", "diamond", "emerald", "gold", "iron",
  "lapis", "netherite", "quartz", "redstone", "resin",
] as const;
export type ArmorTrimMaterial = (typeof ARMOR_TRIM_MATERIALS)[number];

export interface ArmorPiece {
  material: ArmorMaterial | null;
  trimPattern: ArmorTrimPattern | null;
  trimMaterial: ArmorTrimMaterial;
}

export type ArmorConfig = Record<ArmorSlot, ArmorPiece>;

export function defaultArmorConfig(): ArmorConfig {
  return Object.fromEntries(
    ARMOR_SLOTS.map((slot) => [slot, { material: null, trimPattern: null, trimMaterial: "iron" }]),
  ) as ArmorConfig;
}

export function armorMaterialsForSlot(slot: ArmorSlot): readonly ArmorMaterial[] {
  return slot === "helmet" ? ARMOR_MATERIALS : ARMOR_MATERIALS.filter((m) => m !== "turtle");
}

const ARMOR_TEXTURE_NAME: Record<ArmorMaterial, string> = {
  leather: "leather", chainmail: "chainmail", copper: "copper", gold: "gold",
  iron: "iron", diamond: "diamond", netherite: "netherite", turtle: "turtle_scute",
};

const ARMOR_ITEM_NAME: Record<ArmorMaterial, string> = {
  leather: "leather_default", chainmail: "chainmail", copper: "copper", gold: "golden",
  iron: "iron", diamond: "diamond", netherite: "netherite", turtle: "turtle",
};

const TRIM_INGREDIENT: Record<ArmorTrimMaterial, string> = {
  amethyst: "amethyst_shard", copper: "copper_ingot", diamond: "diamond",
  emerald: "emerald", gold: "gold_ingot", iron: "iron_ingot", lapis: "lapis_lazuli",
  netherite: "netherite_ingot", quartz: "quartz", redstone: "redstone", resin: "resin_brick",
};

const DARKER_TRIM = new Set<ArmorTrimMaterial>(["copper", "diamond", "gold", "iron", "netherite"]);

const ASSETS = import.meta.glob<string>("../assets/armor/**/*.png", {
  eager: true,
  query: "?url",
  import: "default",
});

function asset(path: string): string {
  const url = ASSETS[`../assets/armor/${path}.png`];
  if (!url) throw new Error(`缺少盔甲预览资源：${path}`);
  return url;
}

export type ArmorLayer = "humanoid" | "leggings";

export function armorTextureUrl(material: ArmorMaterial, layer: ArmorLayer): string {
  return asset(`entity/${layer}/${ARMOR_TEXTURE_NAME[material]}`);
}

export function leatherOverlayUrl(layer: ArmorLayer): string {
  return asset(`entity/${layer}/leather_overlay`);
}

export function trimPatternUrl(pattern: ArmorTrimPattern, layer: ArmorLayer): string {
  return asset(`trim/${layer}/${pattern}`);
}

export function trimPaletteUrl(material: ArmorTrimMaterial, darker: boolean): string {
  const suffix = darker && DARKER_TRIM.has(material) ? "_darker" : "";
  return asset(`trim/palettes/${material}${suffix}`);
}

export const TRIM_SOURCE_PALETTE = asset("trim/palettes/trim_palette");

export function armorItemIcon(material: ArmorMaterial, slot: ArmorSlot): string {
  if (material === "turtle") return asset("item/turtle_helmet");
  return asset(`item/${ARMOR_ITEM_NAME[material]}_${slot}`);
}

export function slotIcon(slot: ArmorSlot): string {
  return asset(`slot/${slot}`);
}

export function trimPatternIcon(pattern: ArmorTrimPattern): string {
  return asset(`item/${pattern}_armor_trim_smithing_template`);
}

export function trimMaterialIcon(material: ArmorTrimMaterial): string {
  return asset(`item/${TRIM_INGREDIENT[material]}`);
}
