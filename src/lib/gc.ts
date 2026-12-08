export const GC_MARKER = "@mccsjs:gc:auto";

export interface GcPreset {
  id: string;
  title: string;
  description: string;
  args: string[];
  link: string;
}

const G1GC_MOJANG = [
  "-XX:+UseG1GC",
  "-XX:+ParallelRefProcEnabled",
  "-XX:MaxGCPauseMillis=200",
  "-XX:+UnlockExperimentalVMOptions",
  "-XX:+DisableExplicitGC",
  "-XX:+AlwaysPreTouch",
  "-XX:G1NewSizePercent=30",
  "-XX:G1MaxNewSizePercent=40",
  "-XX:G1HeapRegionSize=8M",
  "-XX:G1ReservePercent=15",
  "-XX:G1HeapWastePercent=5",
  "-XX:G1MixedGCCountTarget=4",
  "-XX:InitiatingHeapOccupancyPercent=15",
  "-XX:G1MixedGCLiveThresholdPercent=90",
  "-XX:G1RSetUpdatingPauseTimePercent=5",
  "-XX:SurvivorRatio=8",
];

const PCL = [
  "-XX:+UseShenandoahGC",
  "-XX:ShenandoahGCHeuristics=adaptive",
  "-XX:+AlwaysPreTouch",
  "-XX:+DisableExplicitGC",
];

const SHENANDOAH = [
  "-XX:+UseShenandoahGC",
  "-XX:ShenandoahGCHeuristics=adaptive",
  "-XX:+AlwaysPreTouch",
  "-XX:+UseLargePages",
  "-XX:+DisableExplicitGC",
];

const ZGC = [
  "-XX:+UseZGC",
  "-XX:+AlwaysPreTouch",
  "-XX:-ZUncommit",
];

export const GC_PRESETS: GcPreset[] = [
  {
    id: "auto",
    title: "自动",
    description: "根据 Java 版本、分配内存、CPU 和模组数量自动选择",
    args: [GC_MARKER],
    link: "https://docs.oracle.com/en/java/javase/21/gctuning/introduction.html",
  },
  {
    id: "g1gc-mojang",
    title: "Mojang G1GC",
    description: "官方 Minecraft 启动器的 G1GC 调优",
    args: G1GC_MOJANG,
    link: "https://docs.oracle.com/en/java/javase/21/gctuning/garbage-collector-implementation.html",
  },
  {
    id: "pcl",
    title: "PCL",
    description: "PCL 启动器使用的 Shenandoah（adaptive）调优",
    args: PCL,
    link: "https://wiki.openjdk.org/display/shenandoah/Main",
  },
  {
    id: "shenandoah",
    title: "Shenandoah",
    description: "自适应低停顿 Shenandoah，启用大页内存（如支持）",
    args: SHENANDOAH,
    link: "https://wiki.openjdk.org/display/shenandoah/Main",
  },
  {
    id: "zgc",
    title: "ZGC",
    description: "面向高端系统的超低延迟 GC（Java 15+，Java 21+ 启用分代）",
    args: ZGC,
    link: "https://wiki.openjdk.org/display/zgc/Main",
  },
];

const PRESET_TOKENS = new Set(GC_PRESETS.flatMap((preset) => preset.args));

function tokenize(value: string): string[] {
  return value.trim().split(/\s+/).filter(Boolean);
}

function hasAll(tokens: Set<string>, preset: GcPreset): boolean {
  return preset.args.every((arg) => tokens.has(arg));
}

export function findGcPreset(id: string | null | undefined): GcPreset | null {
  if (!id) return null;
  return GC_PRESETS.find((preset) => preset.id === id) ?? null;
}

export function detectGcPreset(value: string): GcPreset | null {
  const tokens = new Set(tokenize(value));
  if (tokens.has(GC_MARKER)) return findGcPreset("auto");

  const shenandoah = findGcPreset("shenandoah");
  if (shenandoah && hasAll(tokens, shenandoah)) return shenandoah;

  const pcl = findGcPreset("pcl");
  if (pcl && hasAll(tokens, pcl) && !tokens.has("-XX:+UseLargePages")) return pcl;

  const g1 = findGcPreset("g1gc-mojang");
  if (g1 && hasAll(tokens, g1)) return g1;

  const zgc = findGcPreset("zgc");
  if (zgc && hasAll(tokens, zgc)) return zgc;
  return null;
}

export function splitGcPreset(value: string): { preset: GcPreset | null; rest: string } {
  const preset = detectGcPreset(value);
  if (!preset) return { preset: null, rest: value.trim() };
  const remove = new Set(preset.args);
  const rest = tokenize(value)
    .filter((token) => !remove.has(token))
    .join(" ");
  return { preset, rest };
}

export function applyGcPreset(value: string, id: string | null): string {
  const rest = tokenize(value)
    .filter((token) => !PRESET_TOKENS.has(token))
    .join(" ");
  const preset = findGcPreset(id);
  return [...(preset?.args ?? []), rest].filter(Boolean).join(" ").trim();
}

export function presetTitle(id: string | null | undefined): string {
  if (id === "jvm-default") return "JVM 默认";
  return findGcPreset(id)?.title ?? id ?? "JVM 默认";
}
