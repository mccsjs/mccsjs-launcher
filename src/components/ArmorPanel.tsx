import { useState } from "react";

import { cn } from "../lib/cn";
import {
  ARMOR_SLOTS,
  ARMOR_TRIM_MATERIALS,
  ARMOR_TRIM_PATTERNS,
  type ArmorConfig,
  type ArmorSlot,
  armorItemIcon,
  armorMaterialsForSlot,
  defaultArmorConfig,
  slotIcon,
  trimMaterialIcon,
  trimPatternIcon,
} from "../lib/armor";

const SLOT_LABELS: Record<ArmorSlot, string> = {
  helmet: "头盔",
  chestplate: "胸甲",
  leggings: "护腿",
  boots: "靴子",
};

const MATERIAL_LABELS: Record<string, string> = {
  leather: "皮革", chainmail: "锁链", copper: "铜", gold: "金", iron: "铁",
  diamond: "钻石", netherite: "下界合金", turtle: "龟壳",
};

const PATTERN_LABELS: Record<string, string> = {
  bolt: "螺栓", coast: "海岸", dune: "沙丘", eye: "之眼", flow: "涡流",
  host: "宿主", raiser: "抬起", rib: "肋纹", sentry: "哨兵", shaper: "塑形",
  silence: "寂静", snout: "吻部", spire: "尖塔", tide: "潮汐", vex: "恼鬼",
  ward: "守卫", wayfinder: "探路者", wild: "荒野",
};

const TRIM_LABELS: Record<string, string> = {
  amethyst: "紫水晶", copper: "铜", diamond: "钻石", emerald: "绿宝石",
  gold: "金", iron: "铁", lapis: "青金石", netherite: "下界合金",
  quartz: "石英", redstone: "红石", resin: "树脂",
};

export function ArmorPanel({
  config,
  onChange,
}: {
  config: ArmorConfig;
  onChange: (config: ArmorConfig) => void;
}) {
  const [slot, setSlot] = useState<ArmorSlot>("helmet");
  const [expanded, setExpanded] = useState(false);
  const piece = config[slot];

  const update = (patch: Partial<(typeof config)[ArmorSlot]>) => {
    onChange({ ...config, [slot]: { ...piece, ...patch } });
  };

  const reset = () => onChange(defaultArmorConfig());

  return (
    <div className="border-t border-border-soft">
      <button
        onClick={() => setExpanded((v) => !v)}
        className="flex w-full items-center justify-between px-4 py-2.5 text-xs font-medium text-content-muted transition-colors hover:text-content"
      >
        <span>盔甲与纹饰</span>
        <span className="text-content-faint">{expanded ? "收起" : "展开"}</span>
      </button>

      {expanded && (
        <div className="flex flex-col gap-3 px-4 pb-3">
          <div className="flex flex-wrap gap-1.5">
            {ARMOR_SLOTS.map((item) => (
              <button
                key={item}
                onClick={() => setSlot(item)}
                title={SLOT_LABELS[item]}
                className={cn(
                  "grid size-9 place-items-center rounded-lg border transition-colors",
                  slot === item
                    ? "border-(--accent)/50 bg-(--accent-glow)/20"
                    : "border-border-soft bg-surface-2/60 hover:border-border",
                )}
              >
                <img
                  src={
                    config[item].material
                      ? armorItemIcon(config[item].material!, item)
                      : slotIcon(item)
                  }
                  alt={SLOT_LABELS[item]}
                  className="size-6 object-contain"
                />
              </button>
            ))}
          </div>

          <div className="flex flex-col gap-1.5">
            <span className="text-[11px] text-content-faint">盔甲材质</span>
            <div className="flex flex-wrap gap-1">
              <button
                onClick={() => update({ material: null })}
                className={cn(
                  "rounded-md border px-2 py-1 text-[11px]",
                  piece.material === null
                    ? "border-(--accent)/50 bg-(--accent-glow)/20 text-content"
                    : "border-border-soft bg-surface-2/60 text-content-muted",
                )}
              >
                无
              </button>
              {armorMaterialsForSlot(slot).map((material) => (
                <button
                  key={material}
                  onClick={() => update({ material })}
                  className={cn(
                    "rounded-md border px-2 py-1 text-[11px]",
                    piece.material === material
                      ? "border-(--accent)/50 bg-(--accent-glow)/20 text-content"
                      : "border-border-soft bg-surface-2/60 text-content-muted hover:text-content",
                  )}
                >
                  {MATERIAL_LABELS[material]}
                </button>
              ))}
            </div>
          </div>

          <div className="flex flex-col gap-1.5">
            <span className="text-[11px] text-content-faint">纹饰图案</span>
            <div className="flex flex-wrap gap-1">
              <button
                onClick={() => update({ trimPattern: null })}
                title="无纹饰"
                className={cn(
                  "grid size-8 place-items-center rounded-md border text-[10px]",
                  piece.trimPattern === null
                    ? "border-(--accent)/50 bg-(--accent-glow)/20"
                    : "border-border-soft bg-surface-2/60",
                )}
              >
                无
              </button>
              {ARMOR_TRIM_PATTERNS.map((pattern) => (
                <button
                  key={pattern}
                  onClick={() => update({ trimPattern: pattern })}
                  title={PATTERN_LABELS[pattern]}
                  className={cn(
                    "grid size-8 place-items-center rounded-md border",
                    piece.trimPattern === pattern
                      ? "border-(--accent)/50 bg-(--accent-glow)/20"
                      : "border-border-soft bg-surface-2/60 hover:border-border",
                  )}
                >
                  <img
                    src={trimPatternIcon(pattern)}
                    alt={PATTERN_LABELS[pattern]}
                    className="size-6 object-contain"
                  />
                </button>
              ))}
            </div>
          </div>

          <div className="flex flex-col gap-1.5">
            <span className="text-[11px] text-content-faint">纹饰材料</span>
            <div className="flex flex-wrap gap-1">
              {ARMOR_TRIM_MATERIALS.map((material) => (
                <button
                  key={material}
                  onClick={() => update({ trimMaterial: material })}
                  title={TRIM_LABELS[material]}
                  className={cn(
                    "grid size-8 place-items-center rounded-md border",
                    piece.trimMaterial === material
                      ? "border-(--accent)/50 bg-(--accent-glow)/20"
                      : "border-border-soft bg-surface-2/60 hover:border-border",
                  )}
                >
                  <img
                    src={trimMaterialIcon(material)}
                    alt={TRIM_LABELS[material]}
                    className="size-6 object-contain"
                  />
                </button>
              ))}
            </div>
          </div>

          <button
            onClick={reset}
            className="self-start text-[11px] text-content-faint transition-colors hover:text-content"
          >
            清除全部盔甲
          </button>
        </div>
      )}
    </div>
  );
}
