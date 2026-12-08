import * as THREE from 'three'
import type { ArmorSlot } from './armor'

export type ArmorGeometryLayer = 'outer' | 'leggings'
export type ArmorBodyPart = 'head' | 'body' | 'rightArm' | 'leftArm' | 'rightLeg' | 'leftLeg'

const MODEL_PIXEL_SIZE = 1
const OUTER_ARMOR_DILATION = MODEL_PIXEL_SIZE
const LEGGINGS_ARMOR_DILATION = MODEL_PIXEL_SIZE / 2
const LEG_DEFORMATION_REDUCTION = MODEL_PIXEL_SIZE / 10
const CLASSIC_ARM_WIDTH = 4.5 * MODEL_PIXEL_SIZE

interface UvBounds {
    minU: number
    maxU: number
    minV: number
    maxV: number
}

const ARMOR_ARM_UV_RECTS: Record<string, UvBounds> = {
    '0,0,-1': { minU: 44, maxU: 48, minV: 20, maxV: 32 },
    '0,0,1': { minU: 52, maxU: 56, minV: 20, maxV: 32 },
    '0,-1,0': { minU: 48, maxU: 52, minV: 16, maxV: 20 },
    '0,1,0': { minU: 44, maxU: 48, minV: 16, maxV: 20 },
    '-1,0,0': { minU: 48, maxU: 52, minV: 20, maxV: 32 },
    '1,0,0': { minU: 40, maxU: 44, minV: 20, maxV: 32 },
}

function armorArmUvRect(normal: string, bodyPart: ArmorBodyPart): UvBounds | undefined {
    if (bodyPart !== 'leftArm') return ARMOR_ARM_UV_RECTS[normal]

    if (normal === '-1,0,0') return ARMOR_ARM_UV_RECTS['1,0,0']
    if (normal === '1,0,0') return ARMOR_ARM_UV_RECTS['-1,0,0']
    return ARMOR_ARM_UV_RECTS[normal]
}

function isArm(bodyPart: ArmorBodyPart): boolean {
    return bodyPart === 'rightArm' || bodyPart === 'leftArm'
}

function isLeg(bodyPart: ArmorBodyPart): boolean {
    return bodyPart === 'rightLeg' || bodyPart === 'leftLeg'
}

function normalKey(normal: THREE.BufferAttribute, index: number): string {
    return `${Math.round(normal.getX(index))},${Math.round(normal.getY(index))},${Math.round(normal.getZ(index))}`
}

function remapArmUv(
    uv: THREE.BufferAttribute,
    normal: THREE.BufferAttribute,
    bodyPart: ArmorBodyPart,
): void {
    const sourceBounds = new Map<string, UvBounds>()
    for (let index = 0; index < uv.count; index++) {
        const key = normalKey(normal, index)
        if (!armorArmUvRect(key, bodyPart)) continue

        const u = uv.getX(index)
        const v = uv.getY(index)
        const bounds = sourceBounds.get(key)
        if (bounds) {
            bounds.minU = Math.min(bounds.minU, u)
            bounds.maxU = Math.max(bounds.maxU, u)
            bounds.minV = Math.min(bounds.minV, v)
            bounds.maxV = Math.max(bounds.maxV, v)
        } else {
            sourceBounds.set(key, { minU: u, maxU: u, minV: v, maxV: v })
        }
    }

    for (let index = 0; index < uv.count; index++) {
        const key = normalKey(normal, index)
        const source = sourceBounds.get(key)
        const target = armorArmUvRect(key, bodyPart)
        if (!source || !target) continue

        const uRange = source.maxU - source.minU
        const vRange = source.maxV - source.minV
        const sourceURatio = uRange > 0 ? (uv.getX(index) - source.minU) / uRange : 0
        const uRatio = bodyPart === 'leftArm' ? 1 - sourceURatio : sourceURatio
        const vRatio = vRange > 0 ? (uv.getY(index) - source.minV) / vRange : 0
        uv.setXY(
            index,
            THREE.MathUtils.lerp(target.minU, target.maxU, uRatio) / 64,
            THREE.MathUtils.lerp(target.minV, target.maxV, vRatio) / 32,
        )
    }
    uv.needsUpdate = true
}

function remapUvByFace(
    uv: THREE.BufferAttribute,
    normal: THREE.BufferAttribute | undefined,
    targetFor: (key: string) => UvBounds | undefined,
    mirror: boolean,
): void {
    const bounds = new Map<string, UvBounds>()
    for (let index = 0; index < uv.count; index++) {
        const key = normal ? normalKey(normal, index) : 'all'
        if (!targetFor(key)) continue
        const u = uv.getX(index)
        const v = uv.getY(index)
        const found = bounds.get(key)
        if (found) {
            found.minU = Math.min(found.minU, u)
            found.maxU = Math.max(found.maxU, u)
            found.minV = Math.min(found.minV, v)
            found.maxV = Math.max(found.maxV, v)
        } else {
            bounds.set(key, { minU: u, maxU: u, minV: v, maxV: v })
        }
    }
    for (let index = 0; index < uv.count; index++) {
        const key = normal ? normalKey(normal, index) : 'all'
        const source = bounds.get(key)
        const target = targetFor(key)
        if (!source || !target) continue
        const uRatio = source.maxU > source.minU ? (uv.getX(index) - source.minU) / (source.maxU - source.minU) : 0
        const vRatio = source.maxV > source.minV ? (uv.getY(index) - source.minV) / (source.maxV - source.minV) : 0
        const finalU = mirror ? 1 - uRatio : uRatio
        uv.setXY(
            index,
            THREE.MathUtils.lerp(target.minU, target.maxU, finalU) / 64,
            THREE.MathUtils.lerp(target.minV, target.maxV, vRatio) / 32,
        )
    }
    uv.needsUpdate = true
}

const HEAD_UV: UvBounds = { minU: 32, maxU: 40, minV: 0, maxV: 16 }
const BODY_UV: UvBounds = { minU: 16, maxU: 24, minV: 16, maxV: 40 }
const LEG_UV: UvBounds = { minU: 4, maxU: 12, minV: 16, maxV: 40 }
const BOOT_UV: UvBounds = { minU: 4, maxU: 12, minV: 0, maxV: 16 }

function remapArmorUv(
    uv: THREE.BufferAttribute,
    normal: THREE.BufferAttribute | undefined,
    bodyPart: ArmorBodyPart,
    slot: ArmorSlot,
): void {
    if (isArm(bodyPart)) {
        remapArmUv(uv, normal!, bodyPart)
        return
    }
    if (bodyPart === 'head') {
        remapUvByFace(uv, normal, () => HEAD_UV, false)
        return
    }
    const target = slot === 'boots' ? BOOT_UV : slot === 'leggings' ? LEG_UV : BODY_UV
    remapUvByFace(uv, normal, () => target, bodyPart === 'leftLeg')
}

export function createArmorGeometry(
    source: THREE.BufferGeometry,
    layer: ArmorGeometryLayer,
    bodyPart: ArmorBodyPart,
    slot: ArmorSlot,
): THREE.BufferGeometry {
    const geometry = source.clone()
    const position = geometry.getAttribute('position') as THREE.BufferAttribute | undefined
    if (!position) throw new Error('Armor source geometry has no position attribute')

    const bounds = new THREE.Box3().setFromBufferAttribute(position)
    const sourceCenter = bounds.getCenter(new THREE.Vector3())
    const targetCenter = sourceCenter.clone()
    const sourceSize = bounds.getSize(new THREE.Vector3())
    let dilation = layer === 'leggings' ? LEGGINGS_ARMOR_DILATION : OUTER_ARMOR_DILATION
    if (isLeg(bodyPart)) dilation -= LEG_DEFORMATION_REDUCTION
    const baseSize = sourceSize.clone()
    if (isArm(bodyPart) && sourceSize.x < CLASSIC_ARM_WIDTH) {
        const missingWidth = CLASSIC_ARM_WIDTH - sourceSize.x
        baseSize.x = CLASSIC_ARM_WIDTH
        targetCenter.x += bodyPart === 'rightArm' ? missingWidth / 2 : -missingWidth / 2
    }

    const targetSize = baseSize.addScalar(dilation * 2)
    const scale = new THREE.Vector3(
        targetSize.x / sourceSize.x,
        targetSize.y / sourceSize.y,
        targetSize.z / sourceSize.z,
    )
    const vertex = new THREE.Vector3()
    for (let index = 0; index < position.count; index++) {
        vertex
            .fromBufferAttribute(position, index)
            .sub(sourceCenter)
            .multiply(scale)
            .add(targetCenter)
        position.setXYZ(index, vertex.x, vertex.y, vertex.z)
    }
    position.needsUpdate = true

    const uv = geometry.getAttribute('uv') as THREE.BufferAttribute | undefined
    const normal = geometry.getAttribute('normal') as THREE.BufferAttribute | undefined
    if (uv) remapArmorUv(uv, normal, bodyPart, slot)

    geometry.computeBoundingBox()
    geometry.computeBoundingSphere()
    return geometry
}
