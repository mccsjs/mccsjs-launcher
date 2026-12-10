// 常用资源中文名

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

const NORMALIZED_NAMES = new Map<string, string>();
for (const [slug, name] of Object.entries(PROJECT_NAMES)) {
  const key = normalizeKey(slug);
  if (!NORMALIZED_NAMES.has(key)) {
    NORMALIZED_NAMES.set(key, name);
  }
}

function lookup(key: string | null | undefined): string | undefined {
  if (!key) return undefined;
  return PROJECT_NAMES[key.toLowerCase()] ?? NORMALIZED_NAMES.get(normalizeKey(key));
}

export function localizedName(slug: string | null | undefined, fallback: string): string {
  return lookup(slug) ?? fallback;
}

export function localizedNameByKeys(
  keys: (string | null | undefined)[],
  fallback: string,
): string {
  for (const key of keys) {
    const hit = lookup(key);
    if (hit) return hit;
  }
  return fallback;
}

export function resolveSearchQuery(query: string): string {
  const trimmed = query.trim();
  if (!trimmed || /[\x00-\x7F]/.test(trimmed)) return query;
  for (const [slug, name] of Object.entries(PROJECT_NAMES)) {
    const chinese = name.replace(/\s*\([^)]*\)\s*/g, "").trim();
    if (chinese === trimmed || chinese.includes(trimmed) || trimmed.includes(chinese)) {
      return slug;
    }
  }
  return query;
}
