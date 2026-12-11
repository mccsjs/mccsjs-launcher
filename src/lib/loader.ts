import type { Instance, LoaderKind } from "./types";

export const LOADERS: Array<{ id: LoaderKind; label: string }> = [
  { id: "fabric", label: "Fabric" },
  { id: "quilt", label: "Quilt" },
  { id: "neoforge", label: "NeoForge" },
  { id: "forge", label: "Forge" },
  { id: "legacyfabric", label: "Legacy Fabric" },
  { id: "babric", label: "Babric" },
  { id: "cleanroom", label: "Cleanroom" },
  { id: "liteloader", label: "LiteLoader" },
  { id: "optifine", label: "OptiFine" },
];

export function loaderLabel(instance: Instance): string {
  if (!instance.loader) return "Vanilla";
  return LOADERS.find((l) => l.id === instance.loader)?.label ?? instance.loader;
}

export function isInstanceInstalled(
  instance: Instance,
  installedVersions: string[],
): boolean {
  if (instance.launch_version_id) {
    return installedVersions.includes(instance.launch_version_id);
  }
  if (instance.loader) {
    return false;
  }
  return installedVersions.includes(instance.version_id);
}

function parseRelease(version: string): [number, number, number] | null {
  if (!/^\d+\.\d+(?:\.\d+)?$/.test(version)) return null;
  const [major, minor, patch = "0"] = version.split(".");
  return [Number(major), Number(minor), Number(patch)];
}

function isModernSnapshotForFabric(version: string): boolean {
  const weekly = /^(\d{2})w(\d{2})/.exec(version);
  if (weekly) {
    const year = Number(weekly[1]);
    const week = Number(weekly[2]);
    return year > 18 || (year === 18 && week >= 43);
  }
  const cut = version.search(/[-_]/);
  if (cut > 0) {
    const base = parseRelease(version.slice(0, cut));
    if (base) return (base[0] === 1 && base[1] >= 14) || base[0] >= 26;
  }
  return false;
}

export function isLoaderCompatible(loader: LoaderKind, version: string): boolean {
  if (!version) return false;
  if (loader === "babric") return version === "b1.7.3";
  if (loader === "cleanroom") return version === "1.12.2";
  const rel = parseRelease(version);
  if (loader === "liteloader") {
    return rel !== null && rel[0] === 1 && rel[1] >= 4 && rel[1] <= 12;
  }
  if (loader === "optifine") {
    return rel !== null && rel[0] === 1 && rel[1] >= 8 && rel[1] <= 21;
  }
  if (loader === "neoforge") {
    return (
      rel !== null &&
      ((rel[0] === 1 && ((rel[1] === 20 && rel[2] >= 1) || rel[1] >= 21)) || rel[0] >= 26)
    );
  }
  if (loader === "forge") {
    return (
      rel !== null &&
      ((rel[0] === 1 && ((rel[1] === 5 && rel[2] >= 2) || rel[1] >= 6)) || rel[0] >= 26)
    );
  }
  if (loader === "fabric" || loader === "quilt") {
    return (
      (rel !== null && ((rel[0] === 1 && rel[1] >= 14) || rel[0] >= 26)) ||
      isModernSnapshotForFabric(version)
    );
  }
  if (loader === "legacyfabric") {
    return rel !== null && rel[0] === 1 && rel[1] >= 3 && rel[1] <= 13;
  }
  return false;
}
