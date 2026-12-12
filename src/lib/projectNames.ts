// 常用资源中文名
import { WIKI_CURSEFORGE_NAMES, WIKI_MODRINTH_NAMES } from "./wikiNames";

export const PROJECT_NAMES: Record<string, string> = {
  "sodium": "钠 (Sodium)",
  "sodium-extra": "钠 · 扩展 (Sodium Extra)",
  "iris": " Iris 光影 (Iris Shaders)",
  "fabric-api": "Fabric API",
  "forge": "Forge",
  "neoforge": "NeoForge",
  "quilt": "Quilt",
  "architectury-api": "Architectury API",
  "cloth-config": "布料配置 (Cloth Config)",
  "geckolib": "GeckoLib",
  "placeholder-api": "文本占位符 API (Placeholder API)",
  "yacl": "YACL 配置库 (Yet Another Config Lib)",
  "simple-voice-chat": "简单语音聊天 (Simple Voice Chat)",
  "not-enough-animations": "更多动画 (Not Enough Animations)",
  "mouse-tweaks": "鼠标手势 (Mouse Tweaks)",
  "reeses-sodium-options": "Reese 的钠视频界面 (Reese's Sodium Options)",
  "3dskinlayers": "3D 皮肤层 (Skin Layers 3D)",
  "appleskin": "苹果皮 (AppleSkin)",
  "dynamic-fps": "动态 FPS (Dynamic FPS)",
  "entity-model-features": "实体模型特性 (Entity Model Features)",
  "entityculling": "实体渲染机制优化 (Entity Culling)",
  "entitytexturefeatures": "实体纹理特性 (Entity Texture Features)",
  "ferrite-core": "铁氧体磁芯 (FerriteCore)",
  "immediatelyfast": "即时优化 (ImmediatelyFast)",
  "lithium": "锂 (Lithium)",
  "modernfix": "现代化修复 (ModernFix)",
  "modmenu": "模组菜单 (Mod Menu)",
  "moreculling": "更多剔除优化 (MoreCulling)",
  "fancymenu": "精美菜单 (FancyMenu)",
  "collective": "集体 (Collective)",
  "balm": "Balm API",
  "continuity": "连续性 (Continuity)",
  "terralith": "泰拉岩 (Terralith)",
  "tectonic": "构造 (Tectonic)",
  "towns-and-towers": "城镇与塔楼 (Towns and Towers)",
  "geophilic": "亲地 (Geophilic)",
  "incendium": "炽燃 (Incendium)",
  "puzzles-lib": "Puzzles Lib",
  "konkrete": "Konkrete",
  "veinminer-client": "连锁挖掘 (VeinMiner)",
  "xaeros-minimap": "Xaero 的小地图 (Xaero's Minimap)",
  "xaeros-world-map": "Xaero 的世界地图 (Xaero's World Map)",
  "zoomify": "缩放 (Zoomify)",
  "language-reload": "语言重载 (Language Reload)",
  "no-chat-reports": "无聊天举报 (No Chat Reports)",
  "authme": "AuthMe 皮肤加载",
  "skinrestorer": "皮肤恢复 (Skin Restorer)",
  "inventory-hud-pro": "物品栏 HUD Pro",
  "waila": "WAILA 信息显示",
  "the-one-probe": "One Probe 信息显示",
  "journeymap": "旅行地图 (JourneyMap)",
  "twilightforest": "暮色森林 (Twilight Forest)",
  "biomes-o-plenty": "群系丰富 (Biomes O' Plenty)",
  "thermal": "热力系列 (Thermal)",
  "mekanism": "通用机械 (Mekanism)",
  "appliedenergistics2": "应用能源 2 (Applied Energistics 2)",
  "refinedstorage": "精致存储 (Refined Storage)",
  "botania": "植物魔法 (Botania)",
  "astral-sorcery": "星辉魔法 (Astral Sorcery)",
  "bloodmagic": "血魔法 (Blood Magic)",
  "thaumcraft": "神秘时代 (Thaumcraft)",
  "tinkers-construct": "匠魂 (Tinkers' Construct)",
  "creativeapi": "创造 API",
  "create": "机械动力 (Create)",
  "vivecraft": "ViveCraft",
  "iron-chests": "铁箱子 (Iron Chests)",
  "travelersbackpack": "旅行者背包 (Traveler's Backpack)",
  "waystones": "路标 (Waystones)",
  "gods-eye": "神之眼",
  "spark": "Spark 性能分析",
  "luckperms": "LuckPerms 权限管理",
  "essential": "Essential 基础模组",
  "fabric-language-kotlin": "Fabric Kotlin 语言支持",
  "forge-config-api-port": "Forge 配置 API",
  "architectury": "Architectury",
  "obsidian": "黑曜石 (Obsidian)",
  "jade": "玉 🔍 (Jade 🔍)",
  "jei": "JEI物品管理器 (Just Enough Items)",
};

function normalizeKey(key: string): string {
  return key.toLowerCase().replace(/[-_]/g, "");
}

function normalizeEnglish(key: string): string {
  return key.toLowerCase().replace(/[^a-z0-9]/g, "");
}

function buildNormalized(source: Record<string, string>): Map<string, string> {
  const map = new Map<string, string>();
  for (const [key, name] of Object.entries(source)) {
    const normalized = normalizeKey(key);
    if (!map.has(normalized)) {
      map.set(normalized, name);
    }
  }
  return map;
}

type WikiTable = Record<string, [string, number]>;

/// 词表省略了可从 key 推导的英文原名，这里补回
const DERIVED_MARK = "\u200b";

function displayName(key: string, name: string): string {
  if (!name.endsWith(DERIVED_MARK)) return name;
  const base = name.slice(0, -DERIVED_MARK.length);
  const english = key.replace(/[-_]/g, " ").trim();
  return english ? `${base} (${english})` : base;
}

function buildWikiNormalized(source: WikiTable): Map<string, string> {
  const map = new Map<string, string>();
  for (const [key, [name]] of Object.entries(source)) {
    const normalized = normalizeKey(key);
    if (!map.has(normalized)) {
      map.set(normalized, displayName(key, name));
    }
  }
  return map;
}

const NORMALIZED_NAMES = buildNormalized(PROJECT_NAMES);
const WIKI_CURSEFORGE = buildWikiNormalized(WIKI_CURSEFORGE_NAMES);
const WIKI_MODRINTH = buildWikiNormalized(WIKI_MODRINTH_NAMES);
const WIKI_ENGLISH = new Map<string, string>();
for (const source of [WIKI_CURSEFORGE_NAMES, WIKI_MODRINTH_NAMES]) {
  for (const [key, [rawName]] of Object.entries(source)) {
    const name = displayName(key, rawName);
    for (const match of name.matchAll(/\(([^)]+)\)/g)) {
      const englishKey = normalizeEnglish(match[1]);
      if (englishKey && !WIKI_ENGLISH.has(englishKey)) {
        WIKI_ENGLISH.set(englishKey, name);
      }
    }
  }
}

function lookup(key: string | null | undefined): string | undefined {
  if (!key) return undefined;
  return PROJECT_NAMES[key.toLowerCase()] ?? NORMALIZED_NAMES.get(normalizeKey(key));
}

function lookupWiki(
  map: Map<string, string>,
  key: string | null | undefined,
): string | undefined {
  if (!key) return undefined;
  return map.get(normalizeKey(key));
}

export function localizedName(slug: string | null | undefined, fallback: string): string {
  return (
    lookup(slug) ??
    lookupWiki(WIKI_MODRINTH, slug) ??
    lookupWiki(WIKI_CURSEFORGE, slug) ??
    fallback
  );
}

export interface NameSource {
  provider?: string | null;
  slug?: string | null;
  title?: string | null;
  mod_id?: string | null;
}

export function localizedNameBySource(
  source: NameSource | null | undefined,
  fileName: string,
  fallback: string,
): string {
  const slug = source?.slug ?? null;
  const modId = source?.mod_id ?? null;
  const base = fileName.replace(/\.[^.]+$/, "");

  const manual = lookup(slug) ?? lookup(modId) ?? lookup(base);
  if (manual) return manual;

  const platform =
    source?.provider === "curseforge"
      ? WIKI_CURSEFORGE
      : source?.provider === "modrinth"
        ? WIKI_MODRINTH
        : null;
  const bySlug = platform
    ? lookupWiki(platform, slug)
    : (lookupWiki(WIKI_MODRINTH, slug) ?? lookupWiki(WIKI_CURSEFORGE, slug));
  if (bySlug) return bySlug;

  const byTitle = source?.title
    ? WIKI_ENGLISH.get(normalizeEnglish(source.title))
    : undefined;
  if (byTitle) return byTitle;

  return (
    lookupWiki(WIKI_CURSEFORGE, modId) ??
    lookupWiki(WIKI_MODRINTH, modId) ??
    lookupWiki(WIKI_CURSEFORGE, base) ??
    lookupWiki(WIKI_MODRINTH, base) ??
    fallback
  );
}

function chinesePart(name: string): string {
  return name.replace(/\s*\([^)]*\)\s*/g, "").trim();
}

function englishPart(name: string): string | null {
  const match = name.match(/\(([^)]+)\)/);
  return match ? match[1].trim() : null;
}

function matchRank(name: string, query: string, allowReverse: boolean): number {
  const chinese = chinesePart(name);
  if (!chinese) return -1;
  if (chinese === query) return 0;
  if (chinese.includes(query)) return 1;
  if (allowReverse && query.includes(chinese)) return 2;
  return -1;
}

function resolveFrom(
  tables: Record<string, string>[],
  query: string,
  preferEnglish: boolean,
  allowReverse: boolean,
): string | undefined {
  let best: { slug: string; name: string; rank: number; length: number } | undefined;
  for (const table of tables) {
    for (const slug in table) {
      const name = table[slug];
      const rank = matchRank(name, query, allowReverse);
      if (rank < 0) continue;
      const length = chinesePart(name).length;
      if (!best || rank < best.rank || (rank === best.rank && length < best.length)) {
        best = { slug, name, rank, length };
      }
    }
  }
  if (!best) return undefined;
  return (preferEnglish && englishPart(best.name)) || best.slug;
}

interface WikiHit {
  platform: "curseforge" | "modrinth";
  slug: string;
  name: string;
  rank: number;
  popularity: number;
}

function bestWikiHit(
  query: string,
  searched: "curseforge" | "modrinth",
): WikiHit | undefined {
  let best: WikiHit | undefined;
  for (const [platform, table] of [
    ["curseforge", WIKI_CURSEFORGE_NAMES],
    ["modrinth", WIKI_MODRINTH_NAMES],
  ] as const) {
    for (const slug in table) {
      const [rawName, popularity] = table[slug];
      const name = displayName(slug, rawName);
      const rank = matchRank(name, query, false);
      if (rank < 0) continue;
      if (
        !best ||
        rank < best.rank ||
        (rank === best.rank &&
          (popularity > best.popularity ||
            (popularity === best.popularity &&
              platform === searched &&
              best.platform !== searched)))
      ) {
        best = { platform, slug, name, rank, popularity };
      }
    }
  }
  return best;
}

export function resolveSearchQuery(query: string, provider?: string | null): string {
  const trimmed = query.trim();
  // 只改写含中文且不含拉丁字母的查询
  if (!trimmed || !/[\u4e00-\u9fff]/.test(trimmed) || /[A-Za-z]/.test(trimmed)) return query;
  const searched = provider === "curseforge" ? "curseforge" : "modrinth";
  const hit = bestWikiHit(trimmed, searched);
  if (hit) {
    if (hit.platform === searched) return hit.slug;
    // 跨平台时用英文名
    return englishPart(hit.name) ?? hit.slug;
  }
  return resolveFrom([PROJECT_NAMES], trimmed, false, true) ?? query;
}
