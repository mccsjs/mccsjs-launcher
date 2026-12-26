import { useEffect, useMemo, useRef, useState, type CSSProperties } from "react";
import { toast } from "sonner";
import {
  Boxes,
  ChartNoAxesColumn,
  CircleStop,
  Compass,
  Copy,
  Download,
  FolderOpen,
  Pin,
  PinOff,
  Play,
  Plus,
  Settings,
  Share,
  SquareChartGantt,
  Trash2,
  Users,
  Wrench,
} from "lucide-react";

import { cn } from "../lib/cn";
import { logoSrc, mediaSrc } from "../lib/media";
import { loaderIconSrc } from "../lib/instanceIcons";
import { openFolder } from "../lib/reveal";
import type { Instance, VersionMedia, View } from "../lib/types";
import { PlayerHead } from "./Avatar";
import { ConfirmDialog } from "./ConfirmDialog";
import { ContextMenu, useContextMenu, type MenuItem } from "./ContextMenu";
import { EditInstanceModal } from "./EditInstanceModal";
import { ExportPackModal } from "./ExportPackModal";
import { useStore } from "../store";

const MAX_TILES = 8;
const TILE_SIZE = 62;
const TILE_GAP = 5;
const DOCK_HEADING = 12;

const NAV: Array<{ id: View; label: string; icon: typeof Play }> = [
  { id: "home", label: "开始游戏", icon: Play },
  { id: "instances", label: "实例", icon: Boxes },
  { id: "discover", label: "发现", icon: Compass },
];

function RailButton({
  label,
  active,
  onClick,
  disabled,
  children,
}: {
  label: string;
  active?: boolean;
  onClick?: () => void;
  disabled?: boolean;
  children: React.ReactNode;
}) {
  return (
    <button
      onClick={onClick}
      disabled={disabled}
      aria-label={label}
      aria-current={active ? "page" : undefined}
      className={cn(
        "group flex h-[62px] w-[57px] shrink-0 flex-col items-center justify-center gap-[3px] rounded-[17px] p-1 text-[12px] font-medium outline-none transition-colors duration-150 focus-visible:ring-2 focus-visible:ring-(--accent)",
        disabled
          ? "cursor-not-allowed text-content-faint/40"
          : active
            ? "bg-[#b5eaff38] text-white shadow-[inset_0_1px_#ffffff33]"
            : "text-[#e4eeff] hover:bg-white/15 hover:text-white",
      )}
    >
      {children}
      <span className="max-w-full truncate leading-none">{label}</span>
    </button>
  );
}

function RecentTile({
  instance,
  media,
  active,
  running,
  onClick,
  onContextMenu,
}: {
  instance: Instance;
  media: VersionMedia | null;
  active: boolean;
  running: boolean;
  onClick: () => void;
  onContextMenu: (e: React.MouseEvent) => void;
}) {
  const [broken, setBroken] = useState<string[]>([]);
  const logo = logoSrc(instance.logo);
  const banner = media ? mediaSrc(media) : null;
  const loaderIcon = !logo && !banner ? loaderIconSrc(instance.loader) : null;
  const src = [logo, banner].find((c): c is string => !!c && !broken.includes(c)) ?? loaderIcon;

  useEffect(() => setBroken([]), [instance.logo, media?.image_url]);

  return (
    <button
      onClick={onClick}
      onContextMenu={onContextMenu}
      aria-label={instance.name}
      aria-current={active ? "page" : undefined}
      className={cn(
        "group flex h-[62px] w-[57px] shrink-0 flex-col items-center justify-center gap-[3px] rounded-[17px] p-1 outline-none transition-colors duration-150 focus-visible:ring-2 focus-visible:ring-(--accent)",
        active ? "bg-[#b5eaff38] shadow-[inset_0_1px_#ffffff33]" : "hover:bg-white/15",
      )}
    >
      <span
        className={cn(
          "relative grid size-9 place-items-center overflow-hidden rounded-[11px]",
          src === logo || src === loaderIcon ? "bg-white/10" : "bg-surface-2",
          active ? "ring-2 ring-[#b5eaff]" : running ? "ring-2 ring-ok" : "ring-1 ring-white/20",
        )}
      >
        {src ? (
          <img
            src={src}
            onError={() => setBroken((b) => (b.includes(src) ? b : [...b, src]))}
            alt=""
            draggable={false}
            className={cn(
              "size-full",
              src === logo || src === loaderIcon ? "object-contain" : "object-cover",
              src === banner && media && !media.local && "[image-rendering:pixelated]",
            )}
          />
        ) : (
          <span className="font-display text-[13px] font-semibold text-content-muted">
            {instance.name.slice(0, 1).toUpperCase()}
          </span>
        )}
      </span>
      <span className="max-w-full truncate text-[11px] leading-none font-medium text-[#e4eeff]">
        {instance.name}
      </span>
    </button>
  );
}

export function Sidebar() {
  const view = useStore((s) => s.view);
  const setView = useStore((s) => s.setView);
  const activeAccount = useStore((s) => s.accounts.find((a) => a.active));
  const running = useStore((s) => s.running);
  const openConsole = useStore((s) => s.openConsole);
  const instances = useStore((s) => s.instances);
  const mediaMap = useStore((s) => s.media);
  const detailInstanceId = useStore((s) => s.detailInstanceId);
  const openInstance = useStore((s) => s.openInstance);
  const loadMedia = useStore((s) => s.loadMedia);
  const installedIds = useStore((s) => s.installedIds);
  const installInstance = useStore((s) => s.installInstance);
  const launchInstance = useStore((s) => s.launchInstance);
  const openDiscover = useStore((s) => s.openDiscover);
  const killInstance = useStore((s) => s.killInstance);
  const deleteInstance = useStore((s) => s.deleteInstance);
  const duplicateInstance = useStore((s) => s.duplicateInstance);
  const repairInstance = useStore((s) => s.repairInstance);
  const startInstanceCreate = useStore((s) => s.startInstanceCreate);

  const { menu, open: openMenu, close: closeMenu } = useContextMenu();
  const dockRef = useRef<HTMLDivElement>(null);
  const [capacity, setCapacity] = useState(MAX_TILES);

  useEffect(() => {
    const node = dockRef.current;
    if (!node) return;
    const measure = () => {
      const room = node.clientHeight - DOCK_HEADING;
      const slots = Math.floor((room + TILE_GAP) / (TILE_SIZE + TILE_GAP));
      setCapacity(Math.max(0, slots - 1));
    };
    measure();
    const observer = new ResizeObserver(measure);
    observer.observe(node);
    return () => observer.disconnect();
  }, []);
  const pins = useStore((s) => s.pins);
  const togglePin = useStore((s) => s.togglePin);
  const [editing, setEditing] = useState<Instance | null>(null);
  const [exporting, setExporting] = useState<Instance | null>(null);
  const [removing, setRemoving] = useState<Instance | null>(null);

  const anyRunning = Object.values(running).some((r) => r.state === "running");
  const liveRuns = Object.values(running).filter((r) => r.state === "running");
  const runningIds = new Set(liveRuns.map((r) => r.instance_id));

  const dock = useMemo(() => {
    const byId = new Map(instances.map((i) => [i.id, i]));
    const pinned = pins.map((id) => byId.get(id)).filter((i): i is Instance => !!i);
    const pinnedIds = new Set(pinned.map((i) => i.id));
    const recents = instances
      .filter((i) => i.last_played_at && !pinnedIds.has(i.id))
      .sort((a, b) => (b.last_played_at ?? 0) - (a.last_played_at ?? 0))
      .slice(0, Math.max(0, MAX_TILES - pinned.length));
    return { pinned, recents };
  }, [instances, pins]);

  const tiles = [...dock.pinned, ...dock.recents];
  const shownTiles = tiles.slice(0, capacity);

  useEffect(() => {
    tiles.forEach((i) => void loadMedia(i.id));
  }, [instances, pins, loadMedia]);

  const tileMenu = (instance: Instance): MenuItem[] => {
    const isRunning = runningIds.has(instance.id);
    const run = liveRuns.find((r) => r.instance_id === instance.id);
    const installed = installedIds.includes(instance.id);
    const pinned = pins.includes(instance.id);

    return [
      installed
        ? {
            label: isRunning ? "运行中" : "启动",
            icon: Play,
            disabled: isRunning,
            onSelect: () => {
              void launchInstance(instance.id);
            },
          }
        : {
            label: "安装",
            icon: Download,
            onSelect: () => {
              installInstance(instance.id).catch((e) =>
                toast.error(`无法安装 ${instance.name}`, { description: String(e) }),
              );
            },
          },
      ...(run
        ? [
            {
              label: "停止",
              icon: CircleStop,
              onSelect: () => {
                killInstance(run.running_id).catch((e) =>
                  toast.error(`无法停止 ${instance.name}`, { description: String(e) }),
                );
              },
            },
            {
              label: "实时日志",
              icon: SquareChartGantt,
              onSelect: () => openConsole(run.running_id),
            },
          ]
        : []),
      {
        label: "打开实例",
        icon: Boxes,
        separated: true,
        onSelect: () => openInstance(instance.id),
      },
      {
        label: instance.loader ? "查找模组" : "查找模组（需要加载器）",
        icon: Compass,
        disabled: !instance.loader,
        onSelect: () => openDiscover("mods", instance.id),
      },
      {
        label: "打开文件夹",
        icon: FolderOpen,
        onSelect: () => openFolder(instance.dir),
      },
      {
        label: "修复并校验",
        icon: Wrench,
        disabled: isRunning,
        onSelect: () => {
          repairInstance(instance.id)
            .then((report) => {
              if (report.unresolved.length > 0) {
                toast.warning(
                  `修复完成，仍有 ${report.unresolved.length} 个未解决的${report.unresolved.length === 1 ? "文件" : "文件"}`,
                  { description: report.unresolved.slice(0, 3).join(" · ") },
                );
              } else {
                toast.success(`${instance.name} 状态正常`, {
                  description:
                    report.repaired_content > 0
                      ? `已修复 ${report.repaired_content} 个受跟踪文件。`
                      : "游戏与受跟踪内容文件校验通过。",
                });
              }
            })
            .catch((error) => {
              if (!/cancelled|已取消/i.test(String(error))) {
                toast.error(`无法修复 ${instance.name}`, {
                  description: String(error),
                });
              }
            });
        },
      },
      {
        label: "导出为整合包",
        icon: Share,
        onSelect: () => setExporting(instance),
      },
      {
        label: "复制实例",
        icon: Copy,
        disabled: isRunning,
        onSelect: () => {
          duplicateInstance(instance.id).catch((error) =>
            toast.error(`无法复制 ${instance.name}`, {
              description: String(error),
            }),
          );
        },
      },
      {
        label: "设置",
        icon: Settings,
        separated: true,
        onSelect: () => setEditing(instance),
      },
      {
        label: pinned ? "从侧栏取消固定" : "固定到侧栏",
        icon: pinned ? PinOff : Pin,
        onSelect: () => togglePin(instance.id),
      },
      {
        label: "删除实例",
        icon: Trash2,
        danger: true,
        separated: true,
        onSelect: () => setRemoving(instance),
      },
    ];
  };

  return (
    <aside
      style={
        {
          "--pane": "linear-gradient(128deg,rgba(31,58,83,.68),rgba(14,32,58,.66))",
          "--color-content": "#e4eeff",
          "--color-content-muted": "#bfd3e6",
          "--color-content-faint": "rgba(228,238,255,.7)",
          "--color-border": "rgba(255,255,255,.2)",
          "--color-border-soft": "rgba(255,255,255,.12)",
          "--color-surface-2": "rgba(255,255,255,.12)",
          "--color-surface-3": "rgba(255,255,255,.18)",
        } as CSSProperties
      }
      className="[background:var(--pane)] absolute left-6 top-[95px] z-30 flex max-h-[calc(100%-120px)] w-[71px] shrink-0 flex-col items-center gap-[5px] overflow-y-auto rounded-[24px] border border-white/20 p-[7px] shadow-[inset_0_1px_0_#ffffff2b,0_10px_34px_#030b2428] backdrop-blur-[25px] backdrop-saturate-120"
    >
      <button
        onClick={() => setView("accounts")}
        aria-label="mccsjs"
        className="group relative size-9 shrink-0 overflow-hidden rounded-xl transition-transform hover:scale-105 active:scale-95"
      >
        {activeAccount ? (
          <PlayerHead
            uuid={activeAccount.id}
            name={activeAccount.name}
            accountType={activeAccount.account_type}
            size={40}
            className="size-full rounded-xl"
          />
        ) : (
          <img
            src="/icon.webp"
            alt="mccsjs"
            className="size-full object-contain"
            draggable={false}
          />
        )}
      </button>

      <div className="my-0.5 h-px w-8 shrink-0 bg-white/10" />

      <nav className="flex w-full flex-col items-center gap-[5px]">
        {NAV.map(({ id, label, icon: Icon }) => (
          <RailButton
            key={id}
            label={label}
            active={view === id}
            onClick={() => (id === "discover" ? openDiscover("vanilla", null) : setView(id))}
          >
            <Icon className="size-5" />
          </RailButton>
        ))}
      </nav>

      <div ref={dockRef} className="flex min-h-0 w-full flex-1 flex-col items-center overflow-hidden">
        <div className="my-0.5 h-px w-8 shrink-0 bg-white/10" />
        <div className="flex w-full flex-col items-center gap-[5px]">
          {shownTiles.map((instance) => (
            <RecentTile
              key={instance.id}
              instance={instance}
              media={mediaMap[instance.id] ?? null}
              active={view === "instance" && detailInstanceId === instance.id}
              running={runningIds.has(instance.id)}
              onClick={() => openInstance(instance.id)}
              onContextMenu={(e) =>
                openMenu(e, tileMenu(instance), instance.name, { fromElement: true })
              }
            />
          ))}
          <button
            onClick={startInstanceCreate}
            aria-label="新建实例"
            className="group flex h-[62px] w-[57px] shrink-0 flex-col items-center justify-center gap-[3px] rounded-[17px] p-1 text-[#e4eeff] outline-none transition-colors hover:bg-white/15 hover:text-white focus-visible:ring-2 focus-visible:ring-(--accent)"
          >
            <span className="grid size-9 place-items-center rounded-[11px] border border-dashed border-white/30 bg-white/10 transition-colors group-hover:border-white/50">
              <Plus className="size-4.5" />
            </span>
            <span className="max-w-full truncate text-[12px] leading-none font-medium">新建</span>
          </button>
        </div>
      </div>

      <div className="my-0.5 h-px w-8 shrink-0 bg-white/10" />

      <div className="flex w-full flex-col items-center gap-[5px]">
        <RailButton
          label={anyRunning ? "日志（运行中）" : "日志"}
          active={view === "logs"}
          onClick={() => setView("logs")}
        >
          <span className="relative">
            <SquareChartGantt className="size-5" />
            {anyRunning && view !== "logs" && (
              <span className="absolute -right-1 -top-1 size-2 rounded-full bg-ok ring-2 ring-void" />
            )}
          </span>
        </RailButton>

        <RailButton
          label="统计"
          active={view === "stats"}
          onClick={() => setView("stats")}
        >
          <ChartNoAxesColumn className="size-5" />
        </RailButton>

        <RailButton
          label="下载"
          active={view === "download"}
          onClick={() => setView("download")}
        >
          <Download className="size-5" />
        </RailButton>

        <RailButton
          label="联机"
          active={view === "multiplayer"}
          onClick={() => setView("multiplayer")}
        >
          <Users className="size-5" />
        </RailButton>

        <RailButton
          label="设置"
          active={view === "settings"}
          onClick={() => setView("settings")}
        >
          <Settings className="size-5" />
        </RailButton>
      </div>

      <ContextMenu menu={menu} onClose={closeMenu} />

      <EditInstanceModal instance={editing} onClose={() => setEditing(null)} />
      <ExportPackModal instance={exporting} onClose={() => setExporting(null)} />

      <ConfirmDialog
        open={!!removing}
        title={removing ? `删除 ${removing.name}？` : ""}
        description="整个实例文件夹将从磁盘移除，包括世界、模组、配置和截图。此操作无法撤销。"
        confirmLabel="删除实例"
        onConfirm={async () => {
          if (removing) await deleteInstance(removing.id);
          setRemoving(null);
        }}
        onCancel={() => setRemoving(null)}
      />
    </aside>
  );
}
