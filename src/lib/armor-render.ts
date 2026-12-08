import * as THREE from "three";
import { createArmorGeometry, type ArmorBodyPart } from "./armor-geometry";

import {
  type ArmorConfig,
  type ArmorLayer,
  type ArmorSlot,
  type ArmorTrimMaterial,
  armorTextureUrl,
  leatherOverlayUrl,
  trimPaletteUrl,
  trimPatternUrl,
  TRIM_SOURCE_PALETTE,
} from "./armor";

const MARKER = "armorPreview";
const LEATHER_COLOR = 0xa06540;

const SLOT_PARTS: Record<ArmorSlot, Array<{ part: string; layer: ArmorLayer }>> = {
  helmet: [{ part: "head", layer: "humanoid" }],
  chestplate: [
    { part: "body", layer: "humanoid" },
    { part: "rightArm", layer: "humanoid" },
    { part: "leftArm", layer: "humanoid" },
  ],
  leggings: [
    { part: "body", layer: "leggings" },
    { part: "rightLeg", layer: "leggings" },
    { part: "leftLeg", layer: "leggings" },
  ],
  boots: [
    { part: "rightLeg", layer: "humanoid" },
    { part: "leftLeg", layer: "humanoid" },
  ],
};

const textureCache = new Map<string, Promise<THREE.Texture>>();
const imageCache = new Map<string, Promise<HTMLImageElement>>();
const trimCache = new Map<string, Promise<THREE.Texture>>();

function loadTexture(url: string): Promise<THREE.Texture> {
  const cached = textureCache.get(url);
  if (cached) return cached;
  const promise = new THREE.TextureLoader().loadAsync(url).then((texture) => {
    texture.colorSpace = THREE.SRGBColorSpace;
    texture.flipY = false;
    texture.magFilter = THREE.NearestFilter;
    texture.minFilter = THREE.NearestFilter;
    texture.generateMipmaps = false;
    return texture;
  });
  textureCache.set(url, promise);
  return promise;
}

function loadImage(url: string): Promise<HTMLImageElement> {
  const cached = imageCache.get(url);
  if (cached) return cached;
  const promise = new Promise<HTMLImageElement>((resolve, reject) => {
    const image = new Image();
    image.crossOrigin = "anonymous";
    image.onload = () => resolve(image);
    image.onerror = () => reject(new Error(`无法加载盔甲预览资源：${url}`));
    image.src = url;
  });
  imageCache.set(url, promise);
  return promise;
}

function pixels(image: CanvasImageSource, width: number, height: number): ImageData {
  const canvas = document.createElement("canvas");
  canvas.width = width;
  canvas.height = height;
  const context = canvas.getContext("2d", { willReadFrequently: true });
  if (!context) throw new Error("无法读取盔甲纹理");
  context.drawImage(image, 0, 0, width, height);
  return context.getImageData(0, 0, width, height);
}

function closestPaletteIndex(r: number, g: number, b: number, palette: Uint8ClampedArray): number {
  let closest = 0;
  let distance = Number.POSITIVE_INFINITY;
  for (let i = 0; i < palette.length; i += 4) {
    const dr = r - palette[i];
    const dg = g - palette[i + 1];
    const db = b - palette[i + 2];
    const d = dr * dr + dg * dg + db * db;
    if (d < distance) {
      distance = d;
      closest = i;
    }
  }
  return closest;
}

async function createTrimTexture(patternUrl: string, paletteUrl: string): Promise<THREE.Texture> {
  const key = `${patternUrl}|${paletteUrl}`;
  const cached = trimCache.get(key);
  if (cached) return cached;

  const promise = Promise.all([
    loadImage(patternUrl),
    loadImage(TRIM_SOURCE_PALETTE),
    loadImage(paletteUrl),
  ]).then(([patternImage, sourceImage, targetImage]) => {
    const width = patternImage.naturalWidth;
    const height = patternImage.naturalHeight;
    const pattern = pixels(patternImage, width, height);
    const source = pixels(
      sourceImage,
      sourceImage.naturalWidth,
      sourceImage.naturalHeight,
    ).data;
    const target = pixels(
      targetImage,
      targetImage.naturalWidth,
      targetImage.naturalHeight,
    ).data;

    for (let i = 0; i < pattern.data.length; i += 4) {
      if (pattern.data[i + 3] === 0) continue;
      const index = closestPaletteIndex(
        pattern.data[i],
        pattern.data[i + 1],
        pattern.data[i + 2],
        source,
      );
      pattern.data[i] = target[index];
      pattern.data[i + 1] = target[index + 1];
      pattern.data[i + 2] = target[index + 2];
    }

    const canvas = document.createElement("canvas");
    canvas.width = width;
    canvas.height = height;
    canvas.getContext("2d")?.putImageData(pattern, 0, 0);
    const texture = new THREE.CanvasTexture(canvas);
    texture.colorSpace = THREE.SRGBColorSpace;
    texture.flipY = false;
    texture.magFilter = THREE.NearestFilter;
    texture.minFilter = THREE.NearestFilter;
    texture.generateMipmaps = false;
    texture.needsUpdate = true;
    return texture;
  });
  trimCache.set(key, promise);
  return promise;
}

function darkerTrim(material: string, trim: ArmorTrimMaterial): boolean {
  return (
    material !== "leather" &&
    material !== "chainmail" &&
    material !== "turtle" &&
    material === trim
  );
}

interface Prepared {
  base: THREE.Texture;
  overlay?: THREE.Texture;
  trim?: THREE.Texture;
  color?: number;
}

async function prepare(slot: ArmorSlot, config: ArmorConfig): Promise<Prepared | undefined> {
  const piece = config[slot];
  if (!piece.material) return undefined;
  const layer = SLOT_PARTS[slot][0].layer;
  const tasks: Array<Promise<THREE.Texture | undefined>> = [
    loadTexture(armorTextureUrl(piece.material, layer)),
    piece.material === "leather"
      ? loadTexture(leatherOverlayUrl(layer))
      : Promise.resolve(undefined),
    piece.trimPattern
      ? createTrimTexture(
          trimPatternUrl(piece.trimPattern, layer),
          trimPaletteUrl(piece.trimMaterial, darkerTrim(piece.material, piece.trimMaterial)),
        )
      : Promise.resolve(undefined),
  ];
  const [base, overlay, trim] = await Promise.all(tasks);
  return {
    base: base!,
    overlay,
    trim,
    color: piece.material === "leather" ? LEATHER_COLOR : undefined,
  };
}

function material(texture: THREE.Texture, color?: number, offset?: number): THREE.MeshStandardMaterial {
  const result = new THREE.MeshStandardMaterial({
    map: texture,
    alphaTest: 0.1,
    color: color ?? 0xffffff,
    flatShading: true,
    metalness: 0,
    roughness: 1,
    side: THREE.FrontSide,
    toneMapped: false,
  });
  if (offset !== undefined) {
    result.polygonOffset = true;
    result.polygonOffsetFactor = offset;
    result.polygonOffsetUnits = offset;
  }
  result.userData[MARKER] = true;
  return result;
}

function attach(source: THREE.Mesh, geometry: THREE.BufferGeometry, texture: THREE.Texture, color: number | undefined, offset?: number) {
  const mesh = new THREE.Mesh(geometry, material(texture, color, offset));
  mesh.position.copy(source.position);
  mesh.quaternion.copy(source.quaternion);
  mesh.userData[MARKER] = true;
  source.parent?.add(mesh);
}

export function removeArmor(root: THREE.Object3D): void {
  const owned: THREE.Mesh[] = [];
  root.traverse((object) => {
    const mesh = object as THREE.Mesh;
    if (mesh.isMesh && mesh.userData[MARKER]) owned.push(mesh);
  });
  for (const mesh of owned) {
    mesh.parent?.remove(mesh);
    mesh.geometry.dispose();
    (Array.isArray(mesh.material) ? mesh.material : [mesh.material]).forEach((m) => m.dispose());
  }
}

let version = 0;

export async function applyArmor(root: THREE.Object3D, config: ArmorConfig): Promise<void> {
  const current = ++version;
  removeArmor(root);
  const entries = await Promise.all(
    (Object.keys(SLOT_PARTS) as ArmorSlot[]).map(async (slot) => [slot, await prepare(slot, config)] as const),
  );
  if (current !== version) return;

  for (const [slot, prepared] of entries) {
    if (!prepared) continue;
    for (const { part, layer } of SLOT_PARTS[slot]) {
      const bodyPart = root.getObjectByName(part);
      if (!bodyPart) continue;
      const outer = bodyPart.getObjectByName("outer") as THREE.Mesh | undefined;
      if (!outer?.isMesh || !outer.parent) continue;
      const baked = outer.geometry.clone().scale(outer.scale.x, outer.scale.y, outer.scale.z);
      const geometry = createArmorGeometry(
        baked,
        layer === "leggings" ? "leggings" : "outer",
        part as ArmorBodyPart,
        slot,
      );
      attach(outer, geometry, prepared.base, prepared.color);
      if (prepared.overlay) attach(outer, geometry.clone(), prepared.overlay, undefined, -1);
      if (prepared.trim) attach(outer, geometry.clone(), prepared.trim, undefined, -2);
    }
  }
}
