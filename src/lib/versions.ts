import type { VersionEntry } from "./types";

export const VANILLA_CATEGORIES = [
  { id: "release", label: "正式版" },
  { id: "snapshot", label: "快照版" },
  { id: "aprilFools", label: "愚人节版" },
  { id: "ancient", label: "远古版" },
] as const;

export type VanillaCategory = (typeof VANILLA_CATEGORIES)[number]["id"];

const APRIL_FOOLS_IDS = [
  "15w14a",
  "1.rv-pre1",
  "3d shareware v1.34",
  "20w14infinite",
  "20w14∞",
  "22w13oneblockatatime",
  "23w13a_or_b",
  "24w14potato",
  "25w14craftmine",
  "26w14a",
];

const APRIL_FOOLS_KEYWORDS = [
  "april",
  "shareware",
  "potato",
  "craftmine",
  "oneblockatatime",
  "infinite",
];

function isDottedDigits(value: string): boolean {
  return value.length > 0 && value.split(".").every((seg) => /^\d+$/.test(seg));
}

function isDigits(value: string): boolean {
  return value.length > 0 && /^\d+$/.test(value);
}

function isStandardVersion(id: string): boolean {
  if (isDottedDigits(id)) return true;
  if (/^\d\dw\d\d[a-z]$/.test(id)) return true;
  const cut = id.indexOf("-");
  if (cut <= 0) return false;
  const base = id.slice(0, cut);
  const suffix = id.slice(cut + 1);
  if (!isDottedDigits(base)) return false;
  if (suffix.startsWith("pre") || suffix.startsWith("rc") || isDigits(suffix)) return true;
  return suffix.startsWith("snapshot-") && isDigits(suffix.slice("snapshot-".length));
}

function isAprilFools(id: string, releaseTime: string): boolean {
  const lower = id.trim().toLowerCase();
  if (APRIL_FOOLS_IDS.includes(lower)) return true;
  if (APRIL_FOOLS_KEYWORDS.some((word) => lower.includes(word))) return true;
  const inWindow = releaseTime.includes("-03-31T") || releaseTime.includes("-04-01T");
  return inWindow && !isStandardVersion(lower);
}

export function categoryOf(entry: VersionEntry): VanillaCategory {
  if (isAprilFools(entry.id, entry.releaseTime)) return "aprilFools";
  if (entry.type === "release") return "release";
  if (entry.type === "old_beta" || entry.type === "old_alpha") return "ancient";
  return "snapshot";
}

export function groupVersions(versions: VersionEntry[]): Record<VanillaCategory, VersionEntry[]> {
  const grouped: Record<VanillaCategory, VersionEntry[]> = {
    release: [],
    snapshot: [],
    aprilFools: [],
    ancient: [],
  };
  for (const entry of versions) grouped[categoryOf(entry)].push(entry);
  return grouped;
}
