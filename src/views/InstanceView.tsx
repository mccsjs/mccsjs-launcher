import { useCallback, useEffect, useRef, useState } from "react";
import {
  ArrowUpCircle,
  Check,
  ClipboardCopy,
  DatabaseBackup,
  HardDriveUpload,
  ChevronDown,
  Compass,
  FileUp,
  Copy,
  FolderOpen,
  Loader2,
  MoreVertical,
  Pin,
  PinOff,
  Settings,
  Package,
  Plus,
  RefreshCw,
  Search,
  SearchX,
  Share,
  Trash2,
  Wrench,
} from "lucide-react";

import { Banner } from "../components/Banner";
import { EditInstanceModal } from "../components/EditInstanceModal";
import { ExportPackModal } from "../components/ExportPackModal";
import { InstallPlanPrompt } from "../components/InstallPlanPrompt";
import { ConfirmDialog } from "../components/ConfirmDialog";
import { SuggestedContent } from "../components/SuggestedContent";
import { ContentItemCard } from "../components/content/ContentItemCard";
import { useCurseforgeDownloads } from "../components/ContentInstaller";
import { Select } from "../components/Select";
import { PlayButton } from "../components/PlayButton";
import { WorldsPanel } from "../components/worlds/WorldsPanel";
import { ScreenshotsPanel } from "../components/captures/ScreenshotsPanel";
import { DatapacksPanel } from "../components/datapacks/DatapacksPanel";
import { UploadModal } from "../components/UploadModal";
import { ContextMenu, useContextMenu, type MenuItem } from "../components/ContextMenu";
import { SnapshotsModal } from "../components/SnapshotsModal";
import { PackUpgrade } from "../components/PackUpgrade";
import { toast } from "sonner";

import { cn } from "../lib/cn";
import { api } from "../lib/api";
import { log } from "../lib/log";
import { notifyRemoved } from "../lib/notify";
import { openFolder } from "../lib/reveal";
import { loaderLabel } from "../lib/loader";
import { localizedNameByKeys } from "../lib/projectNames";
import { logoSrc } from "../lib/media";
import { loaderIconSrc } from "../lib/instanceIcons";
import { formatPlaytime, relativeTime } from "../lib/time";
import type {
  ContentItem,
  ContentKind,
  ContentUpdate,
  InstallPlan,
  ManualDownloadSource,
  ModpackUpgrade,
  ModpackUpgradePlan,
  ProjectSummary,
  RemovalPlan,
  SearchProvider,
} from "../lib/types";
import { useActiveProjectIds, useInstanceTask } from "../lib/useTasks";
import { useStore } from "../store";

type InstanceTab = ContentKind | "worlds" | "screenshots";

const TABS: Array<{ kind: ContentKind; label: string; extensions: string[] }> = [
  { kind: "mods", label: "模组", extensions: ["jar"] },
  { kind: "resourcepacks", label: "资源包", extensions: ["zip"] },
  { kind: "shaderpacks", label: "光影包", extensions: ["zip"] },
];

const SCHEMATICS_TAB = {
  kind: "schematics" as ContentKind,
  label: "建筑图纸",
  extensions: ["litematic", "schem", "schematic", "nbt"],
};

const WORLDS_TAB = {
  kind: "worlds" as const,
  label: "世界",
  extensions: [],
};

const DATAPACKS_TAB = {
  kind: "datapacks" as ContentKind,
  label: "数据包",
  extensions: ["zip"],
};

const SCREENSHOTS_TAB = {
  kind: "screenshots" as const,
  label: "截图",
  extensions: [],
};

const SCHEMATIC_MOD_MARKERS = ["litematica", "worldedit", "schematica", "axiom", "schematic"];

function isContentTab(tab: InstanceTab): tab is ContentKind {
  return tab !== "worlds" && tab !== "screenshots" && tab !== "datapacks";
}

const NO_UPDATES: ContentUpdate[] = [];
const EMPTY_ITEMS: ContentItem[] = [];
const ALL_KINDS = ["mods", "resourcepacks", "shaderpacks", "schematics"];

type Dialog =
  | { kind: "edit" }
  | { kind: "delete" }
  | { kind: "export" }
  | { kind: "snapshots" }
  | { kind: "packUpgrade"; plan: ModpackUpgradePlan; sources: ManualDownloadSource[] }
  | { kind: "worldImport" }
  | { kind: "remove"; item: ContentItem; plan: RemovalPlan; orphans: string[] }
  | {
      kind: "install";
      provider: SearchProvider;
      project: ProjectSummary;
      plan: InstallPlan;
    };

type ContentView = "all" | "enabled" | "disabled" | "updates" | "unlinked";
type ContentSort = "name" | "recent" | "size" | "updates" | "disabled";

const VIEWS: Array<{ id: ContentView; label: string }> = [
  { id: "all", label: "全部" },
  { id: "enabled", label: "已启用" },
  { id: "disabled", label: "已停用" },
  { id: "updates", label: "更新" },
  { id: "unlinked", label: "未关联" },
];

const SORT_LABELS: Record<ContentSort, string> = {
  name: "名称",
  recent: "最近添加",
  size: "Largest",
  updates: "优先更新",
  disabled: "优先禁用",
};

function displayName(item: ContentItem) {
  return (item.source?.title ?? item.file_name).toLowerCase();
}

function byName(a: ContentItem, b: ContentItem) {
  return displayName(a).localeCompare(displayName(b));
}

function sortItems(items: ContentItem[], sort: ContentSort) {
  const list = [...items];
  switch (sort) {
    case "recent":
      return list.sort(
        (a, b) => (b.source?.installed_at ?? 0) - (a.source?.installed_at ?? 0) || byName(a, b),
      );
    case "size":
      return list.sort((a, b) => b.size - a.size || byName(a, b));
    case "updates":
      return list.sort((a, b) => Number(!!b.update) - Number(!!a.update) || byName(a, b));
    case "disabled":
      return list.sort((a, b) => Number(a.enabled) - Number(b.enabled) || byName(a, b));
    default:
      return list.sort(byName);
  }
}


export function InstanceView() {
  const detailId = useStore((s) => s.detailInstanceId);
  const instance = useStore((s) => s.instances.find((i) => i.id === s.detailInstanceId));
  const media = useStore((s) => (detailId ? (s.media[detailId] ?? null) : null));
  const openSearch = useStore((s) => s.openSearch);
  const installContent = useStore((s) => s.installContent);
  const openProject = useStore((s) => s.openProject);
  const refreshContentSources = useStore((s) => s.refreshContentSources);
  const refreshUpdates = useStore((s) => s.refreshUpdates);
  const repairInstance = useStore((s) => s.repairInstance);
  const refreshInstances = useStore((s) => s.refreshInstances);
  const applyUpdate = useStore((s) => s.applyUpdate);
  const beginOptimisticTask = useStore((s) => s.beginOptimisticTask);
  const endOptimisticTask = useStore((s) => s.endOptimisticTask);
  const beginToastBatch = useStore((s) => s.beginToastBatch);
  const endToastBatch = useStore((s) => s.endToastBatch);
  const storedUpdates = useStore((s) => (detailId ? s.updates[detailId] : undefined));
  const gameRunning = useStore((s) =>
    Object.values(s.running).some(
      (running) => running.instance_id === detailId && running.state === "running",
    ),
  );
  const updates = storedUpdates ?? NO_UPDATES;
  const activeProjects = useActiveProjectIds();
  const suggestionsEnabled = useStore((s) => s.settings?.show_suggestions !== false);
  const duplicateInstance = useStore((s) => s.duplicateInstance);
  const openDiscover = useStore((s) => s.openDiscover);
  const deleteInstance = useStore((s) => s.deleteInstance);
  const togglePin = useStore((s) => s.togglePin);
  const pinned = useStore((s) => s.pins.includes(s.detailInstanceId ?? ""));
  const busyWithTask = !!useInstanceTask(instance?.id);
  const { menu, open: openMenu, close: closeMenu } = useContextMenu();

  const [tab, setTab] = useState<InstanceTab>("mods");
  const [dialog, setDialog] = useState<Dialog | null>(null);
  const [worldRefresh, setWorldRefresh] = useState(0);
  const [worldsLoading, setWorldsLoading] = useState(false);
  const [addingFiles, setAddingFiles] = useState(false);
  const [addingBusy, setAddingBusy] = useState(false);
  const [datapackAdd, setDatapackAdd] = useState(0);
  const [addingError, setAddingError] = useState<string | null>(null);
  const [itemsByTab, setItemsByTab] = useState<Record<string, ContentItem[]>>({});
  const [loadingTab, setLoadingTab] = useState<string | null>(null);
  const [launchError, setLaunchError] = useState<string | null>(null);
  const [hasSchematicMod, setHasSchematicMod] = useState(false);
  const [filter, setFilter] = useState("");
  const [listView, setListView] = useState<ContentView>("all");
  const [sort, setSort] = useState<ContentSort>(
    () => (localStorage.getItem("content-sort") as ContentSort) ?? "name",
  );
  const [checkingUpdates, setCheckingUpdates] = useState(false);
  const [updatingAll, setUpdatingAll] = useState(false);
  const [updatingFile, setUpdatingFile] = useState<string | null>(null);
  const [suggestBusy, setSuggestBusy] = useState<string | null>(null);
  const [repairing, setRepairing] = useState(false);
  const [checkingPackUpgrade, setCheckingPackUpgrade] = useState(false);
  const [packUpgrade, setPackUpgrade] = useState<ModpackUpgrade | null>(null);
  const [upgradingPack, setUpgradingPack] = useState(false);
  const installingInstance = useRef<string | null>(null);
  const browserDownloads = useCurseforgeDownloads();

  const close = () => setDialog(null);
  const removal = dialog?.kind === "remove" ? dialog : null;
  const suggestion = dialog?.kind === "install" ? dialog : null;

  const refresh = useCallback(
    async (reconcile = false) => {
      if (!instance || !isContentTab(tab)) return;
      const target = tab;
      setLoadingTab(target);
      try {
        const listed = await api.listInstanceContent(instance.id, target, reconcile);
        setItemsByTab((current) => ({ ...current, [target]: listed }));
        void refreshContentSources(instance.id, target);
      } catch {
        setItemsByTab((current) => ({ ...current, [target]: [] }));
      } finally {
        setLoadingTab((current) => (current === target ? null : current));
      }
    },
    [instance?.id, tab, refreshContentSources],
  );

  const dropEpoch = useStore((s) => s.dropEpoch);

  useEffect(() => {
    if (!instance) return;
    const id = instance.id;
    let live = true;
    setItemsByTab({});
    setLoadingTab("*");
    api
      .listInstanceContentBundle(id, ALL_KINDS, false)
      .then((bundle) => {
        if (!live) return;
        setItemsByTab(bundle);
        for (const kind of ALL_KINDS) void refreshContentSources(id, kind);
        void (async () => {
          for (const kind of ALL_KINDS) {
            try {
              const reconciled = await api.listInstanceContent(id, kind, true);
              if (!live) return;
              setItemsByTab((current) => ({ ...current, [kind]: reconciled }));
            } catch {}
          }
        })();
      })
      .catch(() => {
        if (!live) return;
        setItemsByTab(Object.fromEntries(ALL_KINDS.map((kind) => [kind, []])));
      })
      .finally(() => {
        if (live) setLoadingTab(null);
      });
    return () => {
      live = false;
    };
  }, [instance?.id, refreshContentSources, dropEpoch]);

  useEffect(() => {
    setTab(instance?.loader ? "mods" : "resourcepacks");
  }, [instance?.id]);

  useEffect(() => {
    if (instance) void refreshUpdates(instance.id);
  }, [instance?.id, refreshUpdates]);

  useEffect(() => {
    if (!instance) return;
    if (busyWithTask) {
      installingInstance.current = instance.id;
      return;
    }
    if (installingInstance.current !== instance.id) return;
    installingInstance.current = null;

    let live = true;
    api
      .listInstanceContentBundle(instance.id, ALL_KINDS, false)
      .then((bundle) => {
        if (!live) return;
        setItemsByTab(bundle);
        for (const kind of ALL_KINDS) void refreshContentSources(instance.id, kind);
        void refreshUpdates(instance.id);
      })
      .catch(() => {});
    return () => {
      live = false;
    };
  }, [busyWithTask, instance?.id, refreshContentSources, refreshUpdates]);

  useEffect(() => {
    if (!instance || !busyWithTask || !isContentTab(tab)) return;
    const instanceId = instance.id;
    const kind = tab;
    let live = true;
    let reading = false;

    const refreshVisibleContent = async () => {
      if (reading) return;
      reading = true;
      try {
        const listed = await api.listInstanceContent(instanceId, kind);
        if (live) setItemsByTab((current) => ({ ...current, [kind]: listed }));
      } catch {}
      reading = false;
    };

    void refreshVisibleContent();
    const timer = window.setInterval(() => void refreshVisibleContent(), 1_000);
    return () => {
      live = false;
      window.clearInterval(timer);
    };
  }, [busyWithTask, instance?.id, tab]);

  const modItems = itemsByTab.mods;

  useEffect(() => {
    if (!instance) return;
    if (modItems) {
      setHasSchematicMod(
        modItems.some((m) =>
          SCHEMATIC_MOD_MARKERS.some((marker) =>
            m.file_name.toLowerCase().includes(marker),
          ),
        ),
      );
      return;
    }
    let live = true;
    api
      .listInstanceContent(instance.id, "mods")
      .then((mods) => {
        if (!live) return;
        setHasSchematicMod(
          mods.some((m) =>
            SCHEMATIC_MOD_MARKERS.some((marker) =>
              m.file_name.toLowerCase().includes(marker),
            ),
          ),
        );
      })
      .catch(() => live && setHasSchematicMod(false));
    return () => {
      live = false;
    };
  }, [instance?.id, modItems]);

  if (!instance) {
    return (
      <div className="grid flex-1 place-items-center text-sm text-content-muted">
        找不到该实例。
      </div>
    );
  }

  const baseTabs = instance.loader
    ? TABS
    : TABS.filter((t) => t.kind === "resourcepacks");
  const contentTabs = hasSchematicMod ? [...baseTabs, SCHEMATICS_TAB] : baseTabs;
  const allTabs = [...contentTabs, DATAPACKS_TAB, WORLDS_TAB, SCREENSHOTS_TAB];
  const isContent = tab !== "worlds" && tab !== "screenshots" && tab !== "datapacks";
  const tabMeta = allTabs.find((t) => t.kind === tab) ?? allTabs[0];
  const tabUpdates = isContent ? updates.filter((u) => u.kind === tab) : NO_UPDATES;
  const items = itemsByTab[tab] ?? EMPTY_ITEMS;
  const loading = loadingTab !== null && itemsByTab[tab] === undefined;
  const query = filter.trim().toLowerCase();
  const matching = query
    ? items.filter((i) => {
        const source = i.source;
        const localized = localizedNameByKeys(
          [
            source?.provider === "modrinth" ? source.project_id : null,
            source?.slug,
            source?.mod_id,
            i.file_name.replace(/\.[^.]+$/, ""),
          ],
          "",
        );
        return (
          i.file_name.toLowerCase().includes(query) ||
          (source?.title ?? "").toLowerCase().includes(query) ||
          (source?.mod_id ?? "").toLowerCase().includes(query) ||
          localized.toLowerCase().includes(query)
        );
      })
    : items;
  const shownItems = sortItems(
    matching.filter((i) => {
      if (listView === "enabled") return i.enabled;
      if (listView === "disabled") return !i.enabled;
      if (listView === "updates") return !!i.update;
      if (listView === "unlinked") return !i.source;
      return true;
    }),
    sort,
  );
  const enabledCount = items.filter((i) => i.enabled).length;
  const viewCounts: Record<ContentView, number> = {
    all: items.length,
    enabled: enabledCount,
    disabled: items.length - enabledCount,
    updates: items.filter((i) => !!i.update).length,
    unlinked: items.filter((i) => !i.source).length,
  };

  const addContent = (event: React.MouseEvent) => {
    if (!isContentTab(tab)) return;
    if (tab === "schematics") {
      setAddingFiles(true);
      return;
    }
    openMenu(
      event,
      [
        {
          label: `Browse ${tabMeta.label.toLowerCase()}`,
          icon: Compass,
          onSelect: () => openSearch(tab),
        },
        {
          label: "从磁盘添加文件",
          icon: FileUp,
          onSelect: () => setAddingFiles(true),
        },
      ],
      undefined,
      { below: true },
    );
  };

  const addFiles = async (sources: string[]) => {
    if (!isContentTab(tab)) return;
    setAddingBusy(true);
    setAddingError(null);
    try {
      await api.addInstanceContent(instance.id, tab, sources);
      setAddingFiles(false);
      await refresh();
    } catch (cause) {
      setAddingError(String(cause));
    } finally {
      setAddingBusy(false);
    }
  };

  const toggle = async (item: ContentItem) => {
    if (!isContentTab(tab)) return;
    await api.toggleInstanceContent(instance.id, tab, item.file_name);
    await refresh();
  };

  const askRemove = async (item: ContentItem) => {
    if (!isContentTab(tab)) return;
    const plan = await api
      .planContentRemoval(instance.id, tab, item.file_name)
      .catch(() => ({ dependents: [], from_pack: false, orphans: [] }) as RemovalPlan);
    if (plan.dependents.length === 0 && !plan.from_pack && plan.orphans.length === 0) {
      await remove(item, []);
      return;
    }
    setDialog({
      kind: "remove",
      item,
      plan,
      orphans: plan.orphans.map((o) => o.file_name),
    });
  };

  const remove = async (item: ContentItem, alsoRemove: string[]) => {
    if (!isContentTab(tab)) return;
    close();
    await api.deleteInstanceContent(instance.id, tab, item.file_name);
    let extra = 0;
    for (const fileName of alsoRemove) {
      const dropped = await api
        .deleteInstanceContent(instance.id, tab, fileName)
        .then(() => true)
        .catch(() => false);
      if (dropped) extra += 1;
    }
    notifyRemoved(
      `Removed ${item.source?.title ?? item.file_name}`,
      extra > 0
        ? `以及 ${instance.name} 中 ${extra} 个未使用的依赖`
        : `from ${instance.name}`,
    );
    await refresh();
  };

  const installSuggestion = async (
    provider: SearchProvider,
    project: ProjectSummary,
    withDependencies = true,
    plan?: InstallPlan,
  ) => {
    if (!isContentTab(tab)) return;
    setSuggestBusy(project.id);
    try {
      if (!plan) {
        const resolved = await api.planContentInstall(
          provider,
          project.id,
          instance.id,
          tab,
          instance.version_id,
          tab === "mods" ? instance.loader : null,
        );
        const replaces =
          !!resolved.primary?.replaces || resolved.dependencies.some((f) => !!f.replaces);
        const trivial =
          resolved.dependencies.length === 0 &&
          resolved.skipped.length === 0 &&
          resolved.conflicts.length === 0 &&
          !replaces;
        if (!trivial) {
          setDialog({ kind: "install", provider, project, plan: resolved });
          return;
        }
      }
      await installContent({
        provider,
        projectId: project.id,
        instanceId: instance.id,
        kind: tab,
        gameVersion: instance.version_id,
        loader: tab === "mods" ? instance.loader : null,
        withDependencies,
      });
      close();
      setFilter("");
      await refresh();
    } catch (e) {
      close();
      log.warn("content", `could not install ${project.title}: ${String(e)}`);
    } finally {
      setSuggestBusy(null);
    }
  };

  const checkUpdates = async () => {
    setCheckingUpdates(true);
    try {
      await refreshUpdates(instance.id, true);
      await refresh();
    } finally {
      setCheckingUpdates(false);
    }
  };

  const applyAvailableUpdate = async (update: ContentUpdate) => {
    const requirement = await api.planContentUpdate(
      instance.id,
      update.kind,
      update.file_name,
    );
    let sources = undefined;
    let optimisticTask: string | null = null;
    if (requirement) {
      const downloaded = await browserDownloads.collect([requirement]);
      if (!downloaded) return false;
      sources = downloaded;
      const item = items.find((item) => item.file_name === update.file_name);
      optimisticTask = beginOptimisticTask(
        "content_update",
        item?.source?.title ?? update.latest_name,
        {
          subtitle: `正在更新 ${instance.name}`,
          iconUrl: item?.source?.icon_url ?? null,
          instanceId: instance.id,
          projectId: item?.source?.project_id ?? null,
        },
      );
      toast.info("浏览器下载已验证", {
        description: "正在安装更新。",
      });
    }
    try {
      await applyUpdate(instance.id, update.kind, update.file_name, sources);
      return true;
    } finally {
      if (optimisticTask) endOptimisticTask(optimisticTask);
    }
  };

  const updateAll = async () => {
    setUpdatingAll(true);
    const total = tabUpdates.length;
    let done = 0;
    beginToastBatch();
    try {
      for (const update of tabUpdates) {
        try {
          if (!(await applyAvailableUpdate(update))) break;
          done += 1;
        } catch (e) {
          toast.error(`无法更新 ${update.latest_name}`, { description: String(e) });
        }
      }
      await refresh();
    } finally {
      endToastBatch(
        done > 0 ? `Updated ${done} of ${total} ${total === 1 ? "file" : "files"}` : null,
      );
      setUpdatingAll(false);
    }
  };

  const updateOne = async (item: ContentItem) => {
    if (!isContentTab(tab) || !item.update) return;
    setUpdatingFile(item.file_name);
    try {
      await applyAvailableUpdate(item.update);
    } catch (e) {
      toast.error(`无法更新 ${item.source?.title ?? item.file_name}`, {
        description: String(e),
      });
    } finally {
      setUpdatingFile(null);
      await refresh();
    }
  };

  useEffect(() => {
    if (!instance.pack_project_id) {
      setPackUpgrade(null);
      return;
    }
    let live = true;
    api
      .checkModpackUpgrade(instance.id)
      .then((update) => {
        if (!live) return;
        setPackUpgrade(update);
        if (!update) return;
        const key = `pack-update-seen:${instance.id}`;
        if (localStorage.getItem(key) === update.target_version_id) return;
        localStorage.setItem(key, update.target_version_id);
        toast.info(`整合包更新 ${update.version_number} 已发布`, {
          description: "从实例中打开以查看更改后再应用。",
        });
      })
      .catch(() => live && setPackUpgrade(null));
    return () => {
      live = false;
    };
  }, [instance.id, instance.pack_project_id, instance.pack_version_id]);

  const heroMenu = (): MenuItem[] => [
    ...(instance.pack_project_id
      ? [
          {
            label: packUpgrade
              ? `升级到 ${packUpgrade.version_number}`
              : checkingPackUpgrade
                ? "正在检查整合包更新"
                : "检查整合包更新",
            icon: checkingPackUpgrade ? Loader2 : ArrowUpCircle,
            disabled: checkingPackUpgrade || busyWithTask || gameRunning,
            onSelect: () =>
              packUpgrade
                ? void openPackUpgrade(packUpgrade.target_version_id)
                : void checkPackUpgrade(),
          } satisfies MenuItem,
        ]
      : []),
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
      label: "快照与还原（实验性）",
      icon: DatabaseBackup,
      onSelect: () => setDialog({ kind: "snapshots" }),
    },
    {
      label: "修复并校验",
      icon: Wrench,
      disabled: repairing || busyWithTask || gameRunning,
      onSelect: () => void repair(),
    },
    {
      label: "导出为整合包",
      icon: Share,
      onSelect: () => setDialog({ kind: "export" }),
    },
    {
      label: "复制实例",
      icon: Copy,
      disabled: gameRunning || busyWithTask,
      onSelect: () => {
        duplicateInstance(instance.id).catch((error) =>
          toast.error(`无法复制 ${instance.name}`, { description: String(error) }),
        );
      },
    },
    {
      label: "复制启动命令",
      icon: ClipboardCopy,
      onSelect: () => {
        api
          .getInstanceLaunchCommand(instance.id)
          .then(async (option) => {
            await navigator.clipboard.writeText(option);
            toast.success("已复制启动命令", { description: option });
          })
          .catch((error) =>
            toast.error("无法复制启动命令", { description: String(error) }),
          );
      },
    },
    {
      label: "设置",
      icon: Settings,
      separated: true,
      onSelect: () => setDialog({ kind: "edit" }),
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
      onSelect: () => setDialog({ kind: "delete" }),
    },
  ];

  const openPackUpgrade = async (targetVersionId: string) => {
    setCheckingPackUpgrade(true);
    try {
      let sources: ManualDownloadSource[] = [];
      let plan = await api.planModpackUpgrade(instance.id, targetVersionId);
      while (plan.manual_downloads.length > 0) {
        const downloaded = await browserDownloads.collect(plan.manual_downloads);
        if (!downloaded) return;
        sources = [...sources, ...downloaded];
        plan = await api.planModpackUpgrade(instance.id, targetVersionId, sources);
      }
      setDialog({ kind: "packUpgrade", plan, sources });
    } catch (error) {
      toast.error("无法读取更新", { description: String(error) });
    } finally {
      setCheckingPackUpgrade(false);
    }
  };

  const checkPackUpgrade = async () => {
    setCheckingPackUpgrade(true);
    try {
      const update = await api.checkModpackUpgrade(instance.id);
      setPackUpgrade(update);
      if (!update) {
        toast.success("整合包已是最新", {
          description: "已安装最新的整合包版本。",
        });
        return;
      }
      await openPackUpgrade(update.target_version_id);
    } catch (error) {
      toast.error("无法检查整合包", { description: String(error) });
    } finally {
      setCheckingPackUpgrade(false);
    }
  };

  const confirmPackUpgrade = async (snapshotFirst: boolean) => {
    if (dialog?.kind !== "packUpgrade") return;
    const { plan, sources } = dialog;
    setUpgradingPack(true);
    setDialog(null);
    toast.info(`正在升级到 ${plan.update.version_number}`, {
      description: snapshotFirst
        ? "将先创建快照，再应用整合包。"
        : "将直接应用整合包，不创建快照。",
    });
    const optimistic = beginOptimisticTask("modpack_upgrade", `升级 ${instance.name}`, {
      subtitle: `正在准备 ${plan.update.version_number}`,
      instanceId: instance.id,
      projectId: instance.pack_project_id,
    });
    try {
      await api.upgradeModpack(
        instance.id,
        plan.update.target_version_id,
        sources,
        snapshotFirst,
      );
      toast.success(`Upgraded ${instance.name}`, {
        description: `${plan.update.version_number} 已就绪。之前的状态可在快照中恢复。`,
      });
      setPackUpgrade(null);
      await refreshInstances();
      await refresh();
    } catch (error) {
      if (!/cancelled|已取消/i.test(String(error))) {
        toast.error(`无法升级 ${instance.name}`, {
          description: `${String(error)} 现有实例保持不变。`,
        });
      }
    } finally {
      endOptimisticTask(optimistic);
      setUpgradingPack(false);
    }
  };

  const repair = async () => {
    setRepairing(true);
    try {
      const report = await repairInstance(instance.id);
      if (report.unresolved.length > 0) {
        toast.warning(
          `修复完成，仍有 ${report.unresolved.length} 个未解决的文件`,
          { description: report.unresolved.slice(0, 3).join(" · ") },
        );
      } else {
        toast.success("实例已校验", {
          description:
            report.repaired_content > 0
              ? `已修复 ${report.repaired_content} 个受跟踪的文件。`
              : `游戏文件与 ${report.checked_content} 个受跟踪的内容文件均正常。`,
        });
      }
      await refresh();
    } catch (error) {
      if (!/cancelled|已取消/i.test(String(error))) {
        toast.error(`无法修复 ${instance.name}`, { description: String(error) });
      }
    } finally {
      setRepairing(false);
    }
  };

  return (
    <div className="-mt-9 flex min-h-0 flex-1 flex-col">
      <div className="relative h-68 shrink-0 overflow-hidden">
        {media && !logoSrc(instance.logo) ? (
          <Banner media={media} className="absolute inset-0 h-full w-full" />
        ) : (
          <div className="absolute inset-0 bg-surface-2" />
        )}
        <div className="absolute inset-0 bg-linear-to-t from-void via-void/40 to-transparent" />
        <div className="absolute inset-0 bg-linear-to-r from-black/60 via-transparent to-transparent" />

        <div className="absolute inset-x-0 bottom-0 flex items-end justify-between gap-4 px-6 pb-4">
          <div className="flex min-w-0 items-end gap-4">
            {logoSrc(instance.logo) ? (
              <img
                src={logoSrc(instance.logo)!}
                alt=""
                className="size-16 shrink-0 rounded-2xl border border-white/10 bg-black/40 object-cover shadow-lg backdrop-blur"
                draggable={false}
              />
            ) : (
              <img
                src={loaderIconSrc(instance.loader)}
                alt=""
                className="size-16 shrink-0 rounded-2xl border border-white/10 bg-black/40 object-cover shadow-lg backdrop-blur"
                draggable={false}
              />
            )}
            <div className="min-w-0">
            <h1 className="truncate font-display text-3xl font-bold tracking-tight text-white drop-shadow">
              {instance.name}
            </h1>
            <div className="mt-1.5 flex flex-wrap items-center gap-x-2 gap-y-1 text-[11px] text-white/60">
              <span className="rounded-md bg-black/50 px-2 py-0.5 font-pixel tracking-wider backdrop-blur">
                {instance.version_id}
              </span>
              {instance.loader && (
                <span>
                  {loaderLabel(instance)}
                  {instance.loader_version && ` ${instance.loader_version}`}
                </span>
              )}
              {instance.pack_project_id && <span>整合包</span>}
              {formatPlaytime(instance.playtime_secs) && (
                <span>{formatPlaytime(instance.playtime_secs)}</span>
              )}
              {!formatPlaytime(instance.playtime_secs) &&
                instance.last_played_at && <span>{relativeTime(instance.last_played_at)}游玩</span>}
            </div>
            </div>
          </div>
          <div className="flex shrink-0 items-center gap-2">
            <button
              onClick={(event) => openMenu(event, heroMenu(), instance.name)}
              aria-label="实例操作"
              title="实例操作"
              className="grid size-10 place-items-center rounded-full border border-white/10 bg-black/50 text-white/70 backdrop-blur transition-colors hover:bg-black/70 hover:text-white"
            >
              {repairing ? (
                <Loader2 className="size-4 animate-spin" />
              ) : (
                <MoreVertical className="size-4" />
              )}
            </button>
            {packUpgrade && (
              <button
                onClick={() => void openPackUpgrade(packUpgrade.target_version_id)}
                disabled={checkingPackUpgrade || busyWithTask || gameRunning}
                title={`${packUpgrade.target_name} ${packUpgrade.version_number} 已发布`}
                className="inline-flex h-10 items-center gap-2 rounded-full px-4 text-xs font-semibold text-black shadow-lg shadow-(color:--accent-glow) transition-all hover:opacity-90 disabled:cursor-not-allowed disabled:opacity-50 [background:linear-gradient(to_bottom,var(--accent),var(--accent-deep))]"
              >
                {checkingPackUpgrade ? (
                  <Loader2 className="size-4 animate-spin" />
                ) : (
                  <ArrowUpCircle className="size-4" />
                )}
                更新到 {packUpgrade.version_number}
              </button>
            )}
            <div className="ml-1">
              <PlayButton instance={instance} hero onError={setLaunchError} />
            </div>
          </div>
        </div>
      </div>

      {launchError && (
        <div className="mx-6 mt-3 rounded-xl border border-danger/30 bg-danger/10 px-4 py-2.5 text-sm text-danger">
          {launchError}
        </div>
      )}

      <div className="flex items-center justify-between gap-4 border-b border-border-soft px-6 pt-4">
        <div className="flex gap-1">
          {allTabs.map((t) => {
            const count = updates.filter((u) => u.kind === t.kind).length;
            return (
              <button
                key={t.kind}
                onClick={() => setTab(t.kind)}
                className={cn(
                  "relative rounded-t-lg px-4 py-2.5 text-sm font-medium transition-colors",
                  tab === t.kind
                    ? "text-content"
                    : "text-content-faint hover:text-content-muted",
                )}
              >
                <span className="inline-flex items-center gap-1.5">
                  {t.label}
                  {count > 0 && (
                    <span className="rounded-full bg-warn/20 px-1.5 text-[10px] font-bold text-warn">
                      {count}
                    </span>
                  )}
                </span>
                {tab === t.kind && (
                  <span className="absolute inset-x-2 -bottom-px h-0.5 rounded-full bg-(--accent) transition-colors duration-500" />
                )}
              </button>
            );
          })}
        </div>
        <div className="mb-2 flex items-center gap-2">
          {isContent && (
            <>
              {tabUpdates.length > 0 && (
                <button
                  onClick={updateAll}
                  disabled={updatingAll || busyWithTask}
                  title={busyWithTask ? "请等待当前下载完成" : undefined}
                  className="inline-flex items-center gap-1.5 rounded-lg border border-warn/40 bg-warn/10 px-3 py-2 text-xs font-semibold text-warn transition-colors hover:bg-warn/20 disabled:cursor-not-allowed disabled:opacity-40"
                >
                  {updatingAll ? (
                    <Loader2 className="size-3.5 animate-spin" />
                  ) : (
                    <ArrowUpCircle className="size-3.5" />
                  )}
                  全部更新（{tabUpdates.length}）
                </button>
              )}
            </>
          )}
          {tab !== "screenshots" && (
            <>
              <button
                onClick={() =>
                  isContentTab(tab) ? void checkUpdates() : setWorldRefresh((v) => v + 1)
                }
                disabled={isContentTab(tab) ? checkingUpdates || busyWithTask : worldsLoading}
                title={isContentTab(tab) ? "检查更新" : "刷新"}
                aria-label={isContentTab(tab) ? "检查更新" : "刷新"}
                className="grid size-9 place-items-center rounded-lg border border-border bg-surface-2 text-content-faint transition-colors hover:bg-surface-3 hover:text-content disabled:cursor-not-allowed disabled:opacity-40"
              >
                <RefreshCw
                  className={cn(
                    "size-3.5",
                    (isContentTab(tab) ? checkingUpdates : worldsLoading) && "animate-spin",
                  )}
                />
              </button>
              <button
                onClick={(event) =>
                  tab === "worlds" ? setDialog({ kind: "worldImport" }) : addContent(event)
                }
                disabled={busyWithTask}
                title={busyWithTask ? "请等待当前下载完成" : undefined}
                className="inline-flex items-center gap-1.5 rounded-lg px-3 py-2 text-xs font-semibold text-black shadow-md shadow-(color:--accent-glow) transition-all [background:linear-gradient(to_bottom,var(--accent),var(--accent-deep))] hover:[background:linear-gradient(to_bottom,var(--accent-bright),var(--accent))] disabled:cursor-not-allowed disabled:opacity-40 disabled:shadow-none"
              >
                {tab === "worlds" ? (
                  <HardDriveUpload className="size-3.5" />
                ) : (
                  <Plus className="size-3.5" />
                )}
                {tab === "worlds" ? "导入世界" : "添加内容"}
                {tab !== "worlds" && tab !== "schematics" && (
                  <ChevronDown className="size-3.5 opacity-70" />
                )}
              </button>
            </>
          )}
        </div>
      </div>

      <div className="flex min-h-0 flex-1 flex-col overflow-y-auto">
        {tab === "datapacks" ? (
          <DatapacksPanel
            instance={instance}
            refreshToken={worldRefresh + dropEpoch}
            addFor={datapackAdd}
            onAddHandled={() => setDatapackAdd(0)}
          />
        ) : tab === "screenshots" ? (
          <ScreenshotsPanel instance={instance} />
        ) : tab === "worlds" ? (
          <WorldsPanel
            instance={instance}
            running={gameRunning}
            importOpen={dialog?.kind === "worldImport"}
            onImportOpenChange={(open) => setDialog(open ? { kind: "worldImport" } : null)}
            refreshToken={worldRefresh + dropEpoch}
            onLoadingChange={setWorldsLoading}
          />
        ) : (
          <div className="px-6 py-5">
          {items.length > 0 && (
          <div className="mb-4 flex flex-wrap items-center gap-3">
            <div className="relative w-full max-w-xs">
              <Search className="absolute left-3 top-1/2 size-3.5 -translate-y-1/2 text-content-faint" />
              <input
                value={filter}
                onChange={(e) => setFilter(e.target.value)}
                placeholder={`Filter ${tabMeta.label.toLowerCase()}`}
                className="w-full rounded-lg border border-border bg-void py-2 pl-9 pr-3 text-sm text-content outline-none transition-colors focus:border-(--accent)"
              />
            </div>

            <div
              role="group"
              aria-label="显示"
              className="flex shrink-0 items-center gap-0.5 rounded-lg border border-border-soft bg-surface-2/60 p-0.5"
            >
              {VIEWS.map((option) => {
                const count = viewCounts[option.id];
                if (option.id !== "all" && count === 0) return null;
                return (
                  <button
                    key={option.id}
                    onClick={() => setListView(option.id)}
                    className={cn(
                      "flex items-center gap-1.5 rounded-md px-2.5 py-1 text-xs font-medium transition-colors",
                      listView === option.id
                        ? "bg-surface-3 text-content"
                        : "text-content-faint hover:text-content-muted",
                    )}
                  >
                    {option.label}
                    {option.id !== "all" && (
                      <span
                        className={cn(
                          "tabular-nums text-[10px]",
                          option.id === "updates" ? "text-warn" : "text-content-faint",
                        )}
                      >
                        {count}
                      </span>
                    )}
                  </button>
                );
              })}
            </div>

            <div className="w-44 shrink-0">
              <Select
                compact
                label="排序"
                value={SORT_LABELS[sort]}
                options={Object.values(SORT_LABELS)}
                onChange={(label) => {
                  const next =
                    (Object.keys(SORT_LABELS) as ContentSort[]).find(
                      (key) => SORT_LABELS[key] === label,
                    ) ?? "name";
                  setSort(next);
                  localStorage.setItem("content-sort", next);
                }}
              />
            </div>

            <span className="ml-auto shrink-0 text-xs tabular-nums text-content-faint">
              {shownItems.length === items.length
                ? `${items.length} ${items.length === 1 ? "file" : "files"}`
                : `${shownItems.length} of ${items.length}`}
              {enabledCount < items.length && ` · ${items.length - enabledCount} disabled`}
            </span>
          </div>
        )}

        {loading ? (
          <div className="flex items-center justify-center gap-2 py-12 text-sm text-content-muted">
            <Loader2 className="size-4 animate-spin" />
            加载中
          </div>
        ) : items.length === 0 ? (
          <div className="flex flex-col items-center gap-3 py-20 text-center">
            <div className="grid size-12 place-items-center rounded-2xl border border-border-soft bg-surface-2 text-content-faint">
              <Package className="size-6" />
            </div>
            <div className="text-sm font-medium text-content-muted">
              No {tabMeta.label.toLowerCase()} yet
            </div>
            <p className="max-w-sm text-xs text-content-faint">
              {busyWithTask
                ? "已安装的文件会随着当前任务进度显示在此处。"
                : "使用“添加内容”浏览 Modrinth 和 CurseForge，或直接拖入自己的文件。"}
            </p>
            <button
              onClick={addContent}
              disabled={busyWithTask}
              className="mt-1 inline-flex items-center gap-1.5 rounded-lg px-3 py-2 text-xs font-semibold text-black shadow-md shadow-(color:--accent-glow) transition-all [background:linear-gradient(to_bottom,var(--accent),var(--accent-deep))] hover:[background:linear-gradient(to_bottom,var(--accent-bright),var(--accent))] disabled:cursor-not-allowed disabled:opacity-40 disabled:shadow-none"
            >
              <Plus className="size-3.5" />
              添加内容
            </button>
          </div>
        ) : shownItems.length === 0 ? (
          <>
            {query ? (
              <div className="flex items-center gap-3.5 pb-7 pt-9">
                <div className="grid size-11 shrink-0 place-items-center rounded-xl border border-border-soft bg-surface-2 text-content-faint">
                  <SearchX className="size-5" />
                </div>
                <div className="min-w-0 flex-1">
                  <div className="truncate text-sm font-medium text-content">
                    没有已安装内容匹配“{filter}”
                  </div>
                  <div className="mt-0.5 text-xs text-content-faint">
                    {items.length === 0
                      ? `此实例还没有${tabMeta.label}。`
                      : `Searched ${items.length} installed ${
                          items.length === 1 ? "file" : "files"
                        }${listView === "all" ? "" : ` in ${listView}`}.`}
                  </div>
                </div>
                <button
                  onClick={() => setFilter("")}
                  className="shrink-0 rounded-lg border border-border bg-surface-2 px-3 py-1.5 text-xs font-medium text-content-muted transition-colors hover:bg-surface-3 hover:text-content"
                >
                  清除搜索
                </button>
              </div>
            ) : (
              <div className="py-16 text-center text-sm text-content-faint">
                {`No ${listView === "unlinked" ? "unlinked" : listView} ${tabMeta.label.toLowerCase()}.`}
              </div>
            )}
            {query && suggestionsEnabled && (
              <SuggestedContent
                instance={instance}
                kind={tab}
                query={filter}
                busyId={suggestBusy}
                onInstall={(provider, project) => void installSuggestion(provider, project)}
                onOpen={(provider, project) =>
                  openProject(provider, project.id, tab, project.title)
                }
              />
            )}
          </>
        ) : (
          <div className="flex flex-col gap-1.5">
            {shownItems.map((item) => {
              const source = item.source;
              const busy =
                (!!source?.project_id && activeProjects.has(source.project_id)) ||
                updatingAll ||
                updatingFile !== null;
              return (
                <ContentItemCard
                  key={item.file_name}
                  item={item}
                  busy={busy}
                  disabled={busyWithTask}
                  disabledReason={
                    busyWithTask ? "请等待当前下载完成" : undefined
                  }
                  onOpenProject={(provider, projectId, title) =>
                    openProject(provider, projectId, tab, title)
                  }
                  onUpdate={() => updateOne(item)}
                  onToggle={() => toggle(item)}
                  onRemove={() => askRemove(item)}
                />
              );
            })}
          </div>
          )}
          </div>
        )}
      </div>

      <ConfirmDialog
        open={!!removal}
        nested
        tone={removal && removal.plan.dependents.length > 0 ? "danger" : "warn"}
        title={
          removal
            ? `Remove ${removal.item.source?.title ?? removal.item.file_name}?`
            : ""
        }
        description={
          removal ? (
            removal.plan.dependents.length > 0 ? (
              <>
                <span className="font-medium text-danger">
                  {removal.plan.dependents.join(", ")}
                </span>{" "}
                需要此文件。移除它很可能导致游戏无法启动。
              </>
            ) : removal.plan.from_pack ? (
              "此文件来自整合包。移除它可能破坏整合包。"
            ) : (
              "此文件带入了其他模组。"
            )
          ) : null
        }
        cancelLabel="保留"
        confirmLabel={
          removal && removal.orphans.length > 0
            ? `Remove ${removal.orphans.length + 1} files`
            : removal && removal.plan.dependents.length > 0
              ? "仍要移除"
              : "移除"
        }
        onConfirm={async () => {
          if (removal) await remove(removal.item, removal.orphans);
        }}
        onCancel={close}
      >
        {removal && removal.plan.orphans.length > 0 ? (
          <>
            <div className="text-xs font-medium text-content">
              {removal.plan.orphans.length === 1
                ? "安装了一个没有其他内容需要的依赖"
                : `它安装了 ${removal.plan.orphans.length} 个没有其他内容需要的依赖`}
            </div>
            <div className="mt-2.5 flex flex-col gap-1">
              {removal.plan.orphans.map((orphan) => {
                const checked = removal.orphans.includes(orphan.file_name);
                return (
                  <button
                    key={orphan.file_name}
                    onClick={() =>
                      setDialog({
                        ...removal,
                        orphans: checked
                          ? removal.orphans.filter((f) => f !== orphan.file_name)
                          : [...removal.orphans, orphan.file_name],
                      })
                    }
                    className="flex items-center gap-2.5 rounded-lg px-1.5 py-1.5 text-left transition-colors hover:bg-surface-2"
                  >
                    <span
                      className={cn(
                        "grid size-4 shrink-0 place-items-center rounded border",
                        checked
                          ? "border-danger bg-danger/20 text-danger"
                          : "border-border bg-surface-3",
                      )}
                    >
                      {checked && <Check className="size-3" strokeWidth={3} />}
                    </span>
                    {orphan.icon_url ? (
                      <img
                        src={orphan.icon_url}
                        alt=""
                        className="size-6 shrink-0 rounded bg-surface-3 object-cover"
                        draggable={false}
                      />
                    ) : (
                      <span className="grid size-6 shrink-0 place-items-center rounded bg-surface-3 text-content-faint">
                        <Package className="size-3" />
                      </span>
                    )}
                    <span className="min-w-0 flex-1 truncate text-xs text-content-muted">
                      {orphan.title}
                    </span>
                  </button>
                );
              })}
            </div>
          </>
        ) : null}
      </ConfirmDialog>

      <InstallPlanPrompt
        plan={suggestion?.plan ?? null}
        busy={suggestBusy !== null && suggestion !== null}
        progress={null}
        onConfirm={() =>
          suggestion &&
          void installSuggestion(
            suggestion.provider,
            suggestion.project,
            true,
            suggestion.plan,
          )
        }
        onSkipDependencies={() =>
          suggestion &&
          void installSuggestion(
            suggestion.provider,
            suggestion.project,
            false,
            suggestion.plan,
          )
        }
        onCancel={close}
      />

      <ExportPackModal
        instance={dialog?.kind === "export" ? instance : null}
        onClose={close}
      />
      <EditInstanceModal
        instance={dialog?.kind === "edit" ? instance : null}
        onClose={close}
      />
      <ContextMenu menu={menu} onClose={closeMenu} />

      <ConfirmDialog
        open={dialog?.kind === "delete"}
        title={`删除 ${instance.name}？`}
        description="整个实例文件夹将从磁盘移除，包括世界、模组、配置、截图及其所有快照。此操作无法撤销。"
        confirmLabel="删除实例"
        onConfirm={async () => {
          close();
          await deleteInstance(instance.id);
        }}
        onCancel={close}
      />

      <SnapshotsModal
        instance={instance}
        open={dialog?.kind === "snapshots"}
        running={gameRunning}
        busyWithTask={busyWithTask}
        onClose={close}
        onRestored={refreshInstances}
      />
      <UploadModal
        open={addingFiles}
        onClose={() => {
          setAddingFiles(false);
          setAddingError(null);
        }}
        error={addingError}
        title={`Add ${tabMeta.label.toLowerCase()}`}
        subtitle={`已复制到 ${instance.name}`}
        extensions={tabMeta.extensions}
        filterName={tabMeta.label}
        multiple
        busy={addingBusy}
        onConfirm={(paths) => void addFiles(paths)}
      />

      <PackUpgrade
        instance={instance}
        plan={dialog?.kind === "packUpgrade" ? dialog.plan : null}
        busy={upgradingPack}
        onUpgrade={(snapshotFirst) => void confirmPackUpgrade(snapshotFirst)}
        onPickVersion={(versionId) => void openPackUpgrade(versionId)}
        replanning={checkingPackUpgrade}
        onClose={close}
      />
      {browserDownloads.modal}
    </div>
  );
}
