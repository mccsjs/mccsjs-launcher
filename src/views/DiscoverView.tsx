import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { AnimatePresence, motion } from "motion/react";
import {
  Check,
  ChevronDown,
  ChevronLeft,
  ChevronsLeft,
  ChevronsRight,
  ChevronRight,
  Download,
  Loader2,
  Package,
  Search,
  SlidersHorizontal,
  TriangleAlert,
} from "lucide-react";

import { syncGlassBackgrounds } from "../lib/accent";
import { cn } from "../lib/cn";
import { CONTENT_KIND_LABELS } from "../lib/contentKinds";
import { resolveSearchQuery } from "../lib/projectNames";
import { api } from "../lib/api";
import { LOADERS, isLoaderCompatible } from "../lib/loader";
import { loaderIconSrc } from "../lib/instanceIcons";
import { VANILLA_CATEGORIES, groupVersions, type VanillaCategory } from "../lib/versions";
import type {
  BrowseSource,
  Instance,
  ContentKind,
  FilterTaxonomy,
  LoaderKind,
  ProjectSummary,
  SearchPage,
  SearchProvider,
  SortOrder,
  VersionEntry,
  WorldSummary,
} from "../lib/types";
import {
  ContentResults,
  ResultViewToggle,
  useResultView,
} from "../components/ContentResults";
import {
  countActive,
  emptyFilters,
  FilterRail,
  type FilterState,
} from "../components/FilterRail";
import { useContentInstaller } from "../components/ContentInstaller";
import { Modal, ModalHeader } from "../components/Modal";
import { WorldTargetPicker } from "../components/WorldTargetPicker";
import { TargetPicker } from "../components/TargetPicker";
import { Select } from "../components/Select";
import {
  stageLabel,
  taskFraction,
  useActiveProjectIds,
  useActiveTasksByProject,
} from "../lib/useTasks";
import type { InstallTarget } from "../lib/target";
import { useStore } from "../store";

const KINDS: Array<{ id: ContentKind; label: string }> = [
  { id: "vanilla", label: CONTENT_KIND_LABELS.vanilla },
  { id: "mods", label: CONTENT_KIND_LABELS.mods },
  { id: "modpacks", label: CONTENT_KIND_LABELS.modpacks },
  { id: "resourcepacks", label: CONTENT_KIND_LABELS.resourcepacks },
  { id: "shaderpacks", label: CONTENT_KIND_LABELS.shaderpacks },
  { id: "datapacks", label: CONTENT_KIND_LABELS.datapacks },
  { id: "worlds", label: CONTENT_KIND_LABELS.worlds },
  { id: "servers", label: CONTENT_KIND_LABELS.servers },
];

const PROVIDERS_FOR: Partial<Record<ContentKind, SearchProvider>> = {
  worlds: "curseforge",
  servers: "modrinth",
};

const SOURCES: Array<{ id: BrowseSource; label: string }> = [
  { id: "all", label: "全部来源" },
  { id: "modrinth", label: "Modrinth" },
  { id: "curseforge", label: "CurseForge" },
];

const projectProvider = (project: ProjectSummary): SearchProvider =>
  project.source === "curseforge" ? "curseforge" : "modrinth";

function SourceDrawer({
  value,
  disabledCf,
  onChange,
}: {
  value: BrowseSource;
  disabledCf: boolean;
  onChange: (value: BrowseSource) => void;
}) {
  const [open, setOpen] = useState(false);
  const ref = useRef<HTMLDivElement>(null);
  const buttonRef = useRef<HTMLButtonElement>(null);

  useEffect(() => {
    if (!open) return;
    const close = (e: PointerEvent) => {
      if (!ref.current?.contains(e.target as Node)) setOpen(false);
    };
    const keys = (e: KeyboardEvent) => {
      if (e.key !== "Escape") return;
      setOpen(false);
      buttonRef.current?.focus();
    };
    window.addEventListener("pointerdown", close);
    window.addEventListener("keydown", keys);
    return () => {
      window.removeEventListener("pointerdown", close);
      window.removeEventListener("keydown", keys);
    };
  }, [open]);

  const label = SOURCES.find((item) => item.id === value)?.label ?? value;
  return (
    <div ref={ref} className="relative shrink-0">
      <button
        ref={buttonRef}
        type="button"
        onClick={() => setOpen((v) => !v)}
        aria-haspopup="listbox"
        aria-expanded={open}
        className="flex items-center gap-1.5 rounded-lg border border-border bg-surface-2 px-3 py-1.5 text-xs font-medium text-content transition-colors hover:bg-surface-3"
      >
        {label}
        <ChevronDown className={cn("size-3.5 text-content-faint transition-transform", open && "rotate-180")} />
      </button>
      {open && (
        <div
          role="listbox"
          aria-label="选择来源"
          className="menu-popover absolute right-0 top-full z-50 mt-1 flex w-36 flex-col gap-0.5 rounded-lg p-1"
        >
          {SOURCES.map((item) => {
            const disabled = item.id === "curseforge" && disabledCf;
            return (
              <button
                key={item.id}
                type="button"
                role="option"
                aria-selected={value === item.id}
                disabled={disabled}
                title={disabled ? "请在设置中添加 CurseForge API 密钥" : undefined}
                onClick={() => {
                  onChange(item.id);
                  setOpen(false);
                }}
                className={cn(
                  "flex items-center justify-between rounded-md px-2.5 py-1.5 text-left text-xs transition-colors",
                  value === item.id
                    ? "bg-(--menu-active) font-medium text-(--menu-text)"
                    : "text-(--menu-muted) hover:bg-(--menu-hover) hover:text-(--menu-text)",
                  disabled && "cursor-not-allowed opacity-40",
                )}
              >
                {item.label}
                {value === item.id && <Check className="size-3.5 shrink-0 text-(--accent-ink)" />}
              </button>
            );
          })}
        </div>
      )}
    </div>
  );
}

const SORTS: Array<{ id: SortOrder; label: string }> = [
  { id: "relevance", label: "相关度" },
  { id: "downloads", label: "下载" },
  { id: "follows", label: "关注数" },
  { id: "newest", label: "最新发布" },
  { id: "updated", label: "最近更新" },
];

const PAGE_SIZE = 40;

export function DiscoverView() {
  const kind = useStore((s) => s.discoverKind);
  const setKind = useStore((s) => s.setDiscoverKind);
  const targetId = useStore((s) => s.discoverTargetId);
  const setTarget = useStore((s) => s.setDiscoverTarget);
  const instances = useStore((s) => s.instances);

  const target = useMemo<InstallTarget | null>(() => {
    const instance = instances.find((entry) => entry.id === targetId);
    return instance
      ? {
          id: instance.id,
          name: instance.name,
          version_id: instance.version_id,
          loader: instance.loader,
        }
      : null;
  }, [instances, targetId]);
  const openProject = useStore((s) => s.openProject);
  const openInstance = useStore((s) => s.openInstance);
  const createInstance = useStore((s) => s.createInstance);
  const activeProjects = useActiveProjectIds();
  const activeTasks = useActiveTasksByProject();
  const allSources = useStore((s) => s.contentSources);
  const sources = allSources[`${targetId}:${kind}`];
  const refreshContentSources = useStore((s) => s.refreshContentSources);
  const hasCfKey = useStore((s) => !!s.settings?.curseforge_api_key || s.bundledCurseforgeKey);

  const browse = useStore((s) => s.discoverBrowse);
  const setBrowse = useStore((s) => s.setDiscoverBrowse);
  const resetBrowse = useStore((s) => s.resetDiscoverBrowse);

  const { provider, query, sort, filters, offset, showFilters, page } = browse;
  const setProvider = (next: BrowseSource) => setBrowse({ provider: next });
  const setQuery = (next: string) => setBrowse({ query: next });
  const setSort = (next: SortOrder) => setBrowse({ sort: next });
  const setFilters = (next: FilterState | ((current: FilterState) => FilterState)) =>
    setBrowse({
      filters: typeof next === "function" ? next(browse.filters) : next,
    });
  const setPage = (next: SearchPage | null) => setBrowse({ page: next });
  const setOffset = (next: number) => setBrowse({ offset: next });
  const setShowFilters = (next: boolean | ((current: boolean) => boolean)) =>
    setBrowse({
      showFilters: typeof next === "function" ? next(browse.showFilters) : next,
    });

  const [taxonomy, setTaxonomy] = useState<FilterTaxonomy | null>(null);
  const [searching, setSearching] = useState(browse.page === null);
  const [error, setError] = useState<string | null>(null);
  const [notice, setNotice] = useState<string | null>(null);
  const [resultView, setResultView] = useResultView("discover-view");
  const [planning, setPlanning] = useState<string | null>(null);
  const [pickingWorld, setPickingWorld] = useState<{
    project: ProjectSummary;
    destination: InstallTarget;
    worlds: WorldSummary[];
  } | null>(null);
  const [worldFilter, setWorldFilter] = useState("");
  const pinnedWorld = useStore((s) => s.discoverWorld);
  const setPinnedWorld = useStore((s) => s.setDiscoverWorld);
  const [targetWorlds, setTargetWorlds] = useState<WorldSummary[]>([]);
  const [installingPack, setInstallingPack] = useState<string | null>(null);
  const [needsTarget, setNeedsTarget] = useState<ProjectSummary | null>(null);
  const contentInstaller = useContentInstaller();

  const [vanillaVersions, setVanillaVersions] = useState<VersionEntry[]>([]);
  const [vanillaLoading, setVanillaLoading] = useState(false);
  const [vanillaBusy, setVanillaBusy] = useState(false);
  const [vanillaCategory, setVanillaCategory] = useState<VanillaCategory>("release");
  const [vanillaVersion, setVanillaVersion] = useState<string | null>(null);
  const [vanillaName, setVanillaName] = useState<string | null>(null);
  const [vanillaLoader, setVanillaLoader] = useState<LoaderKind | null>(null);
  const [vanillaLoaderVersions, setVanillaLoaderVersions] = useState<string[]>([]);
  const [vanillaLoaderVersion, setVanillaLoaderVersion] = useState<string | null>(null);
  const [vanillaLoaderLoading, setVanillaLoaderLoading] = useState(false);
  const [loaderVersionsCache, setLoaderVersionsCache] = useState<Record<string, string[]>>(() => {
    try {
      const raw = localStorage.getItem("loaderVersionsCache");
      return raw ? JSON.parse(raw) : {};
    } catch {
      return {};
    }
  });

  const debounceRef = useRef<ReturnType<typeof setTimeout> | undefined>(undefined);
  const requestRef = useRef(0);
  const scrollRef = useRef<HTMLDivElement>(null);
  const lastKind = useRef(kind);

  const isPack = kind === "modpacks";
  const usesLoaders = kind === "mods" || kind === "modpacks";
  const modsBlocked = kind === "mods" && !!target && !target.loader;

  useEffect(() => {
    if (provider === "curseforge" && !hasCfKey) setProvider("modrinth");
  }, [provider, hasCfKey]);

  useEffect(() => {
    if (kind === "vanilla") return;
    let live = true;
    setTaxonomy(null);
    api
      .getFilterTaxonomy(provider, kind)
      .then((t) => live && setTaxonomy(t))
      .catch(() => live && setTaxonomy(null));
    return () => {
      live = false;
    };
  }, [provider, kind]);

  const scope = `${provider}:${kind}`;

  useEffect(() => {
    if (browse.scope === scope) return;
    const kindChanged = lastKind.current !== kind;
    lastKind.current = kind;
    if (browse.scope === null || kindChanged) {
      resetBrowse({ provider, scope });
      return;
    }
    // 换来源保留搜索
    setBrowse({
      provider,
      scope,
      offset: 0,
      page: null,
      scrollTop: 0,
      filters: { ...browse.filters, categories: [] },
      seededFor: `${scope}:${targetId ?? ""}`,
    });
  }, [scope, browse.scope, provider, kind, targetId, resetBrowse, setBrowse]);

  const seedKey = `${scope}:${targetId ?? ""}`;

  useEffect(() => {
    if (browse.seededFor === seedKey) return;
    if (isPack) {
      setBrowse({ seededFor: seedKey });
      return;
    }
    setBrowse({
      seededFor: seedKey,
      offset: 0,
      filters: target
        ? {
            ...emptyFilters,
            gameVersions: [target.version_id],
            loaders: usesLoaders && target.loader ? [target.loader] : [],
          }
        : emptyFilters,
    });
  }, [seedKey, browse.seededFor, target, isPack, usesLoaders]);

  const lastParams = useRef(JSON.stringify({ query, sort, filters }));

  useEffect(() => {
    const params = JSON.stringify({ query, sort, filters });
    if (lastParams.current === params) return;
    lastParams.current = params;
    setOffset(0);
  }, [query, sort, filters]);

  const vanillaByCategory = useMemo(
    () => groupVersions(vanillaVersions),
    [vanillaVersions],
  );

  const vanillaCategoryVersions = vanillaByCategory[vanillaCategory];

  const vanillaGameVersion =
    vanillaVersion && vanillaCategoryVersions.some((v) => v.id === vanillaVersion)
      ? vanillaVersion
      : (vanillaCategoryVersions[0]?.id ?? "");

  const vanillaLoaderActive =
    vanillaLoader && vanillaGameVersion && isLoaderCompatible(vanillaLoader, vanillaGameVersion)
      ? vanillaLoader
      : null;

  const vanillaVersionLabels = useMemo(() => {
    const labels: Record<string, string> = {};
    const latestRelease = vanillaByCategory.release[0]?.id;
    const latestSnapshot = vanillaByCategory.snapshot[0]?.id;
    if (latestRelease) labels[latestRelease] = `${latestRelease} · 最新`;
    if (latestSnapshot) labels[latestSnapshot] = `${latestSnapshot} · 最新`;
    return labels;
  }, [vanillaByCategory]);

  const vanillaAutoName = useMemo(() => {
    const label = vanillaLoaderActive
      ? (LOADERS.find((l) => l.id === vanillaLoaderActive)?.label ?? vanillaLoaderActive)
      : "";
    if (!vanillaGameVersion) return "";
    return label
      ? `${vanillaGameVersion}-${label}${vanillaLoaderVersion ? ` ${vanillaLoaderVersion}` : ""}`
      : vanillaGameVersion;
  }, [vanillaGameVersion, vanillaLoaderActive, vanillaLoaderVersion]);

  const vanillaFinalName = (vanillaName ?? vanillaAutoName).trim();

  useEffect(() => {
    try {
      localStorage.setItem("loaderVersionsCache", JSON.stringify(loaderVersionsCache));
    } catch {
      // ignore
    }
  }, [loaderVersionsCache]);

  useEffect(() => {
    setVanillaLoaderVersions([]);
    setVanillaLoaderVersion(null);
    if (!vanillaLoaderActive || !vanillaGameVersion) return;
    const cacheKey = `${vanillaLoaderActive}:${vanillaGameVersion}`;
    const cached = loaderVersionsCache[cacheKey];
    if (cached) {
      setVanillaLoaderVersions(cached);
      setVanillaLoaderVersion(cached[0] ?? null);
      return;
    }
    let live = true;
    setVanillaLoaderLoading(true);
    api
      .listLoaderVersions(vanillaLoaderActive, vanillaGameVersion)
      .then((list) => {
        if (!live) return;
        setVanillaLoaderVersions(list);
        setVanillaLoaderVersion(list[0] ?? null);
        setLoaderVersionsCache((prev) => ({ ...prev, [cacheKey]: list }));
      })
      .catch(() => live && setVanillaLoaderVersions([]))
      .finally(() => live && setVanillaLoaderLoading(false));
    return () => {
      live = false;
    };
  }, [vanillaLoaderActive, loaderVersionsCache, vanillaGameVersion]);

  useEffect(() => {
    if (kind === "vanilla") {
      setVanillaLoading(true);
      api.listVersions(true).then((v) => {
        setVanillaVersions(v);
        const latest = v.find((entry) => entry.type === "release")?.id;
        if (latest) {
          LOADERS.filter((l) => isLoaderCompatible(l.id, latest)).forEach((l) => {
            api.listLoaderVersions(l.id, latest).then((versions) => {
              setLoaderVersionsCache((prev) => ({ ...prev, [`${l.id}:${latest}`]: versions }));
            }).catch(() => {
              setLoaderVersionsCache((prev) => ({ ...prev, [`${l.id}:${latest}`]: [] }));
            });
          });
        }
      }).finally(() => setVanillaLoading(false));
      return;
    }
    if (kind === "modpacks") return;
    if (target) {
      void refreshContentSources(target.id, kind);
      return;
    }
    for (const instance of instances) void refreshContentSources(instance.id, kind);
  }, [
    target?.id,
    kind,
    instances,
    refreshContentSources,
  ]);

  const installedIn = useCallback(
    (projectId: string) =>
      instances.filter((instance) => !!allSources[`${instance.id}:${kind}`]?.[projectId]),
    [instances, allSources, kind],
  );

  const signature = JSON.stringify({ provider, kind, query, sort, filters, offset });
  const firstRun = useRef(true);

  useEffect(() => {
    if (kind === "vanilla") return;
    const restored = firstRun.current && browse.page !== null && browse.signature === signature;
    firstRun.current = false;
    if (restored) {
      setSearching(false);
      return;
    }

    const ticket = ++requestRef.current;
    setSearching(true);
    clearTimeout(debounceRef.current);
    debounceRef.current = setTimeout(async () => {
      try {
        const result = await api.searchContent(provider, kind, {
          query: resolveSearchQuery(query, provider),
          game_versions: filters.gameVersions,
          loaders: filters.loaders,
          categories: filters.categories,
          environment: filters.environment,
          open_source_only: filters.openSourceOnly,
          sort,
          offset,
          limit: PAGE_SIZE,
        });
        if (ticket !== requestRef.current) return;
        setBrowse({ page: result, signature });
        setError(null);
      } catch (e) {
        if (ticket !== requestRef.current) return;
        setPage(null);
        setError(String(e));
      } finally {
        if (ticket === requestRef.current) setSearching(false);
      }
    }, 300);
    return () => clearTimeout(debounceRef.current);
  }, [provider, kind, query, sort, filters, offset]);

  useEffect(() => {
    const node = scrollRef.current;
    if (!node) return;
    node.scrollTop = browse.scrollTop;
    return () => {
      setBrowse({ scrollTop: node.scrollTop });
    };
  }, []);

  const goToOffset = useCallback((next: number) => {
    setOffset(next);
    scrollRef.current?.scrollTo({ top: 0, behavior: "smooth" });
  }, []);

  const isCompatible = useCallback(
    (instance: Instance, project: ProjectSummary) => {
      const versionOk =
        project.game_versions.length === 0 ||
        project.game_versions.includes(instance.version_id);
      if (kind !== "mods") return versionOk;
      if (!instance.loader) return false;
      const accepted =
        instance.loader === "quilt" ? ["quilt", "fabric"] : [instance.loader];
      return versionOk && project.loaders.some((l) => accepted.includes(l));
    },
    [kind],
  );

  const beginInstall = async (project: ProjectSummary, into?: Instance) => {
    if (isPack) {
      setInstallingPack(project.id);
      setError(null);
      setNotice(null);
      try {
        const created = await contentInstaller.installLatestPack(
          projectProvider(project),
          project.id,
          project.title,
          project.icon_url,
        );
        if (created) setNotice(`Created instance ${created.name}`);
      } catch (e) {
        setError(String(e));
      } finally {
        setInstallingPack(null);
      }
      return;
    }

    const destination: InstallTarget | null = into
      ? {
          id: into.id,
          name: into.name,
          version_id: into.version_id,
          loader: into.loader,
        }
      : target;
    if (!destination) {
      setNeedsTarget(project);
      return;
    }

    if (kind === "datapacks") {
      if (pinnedWorld) {
        setError(null);
        try {
          await api.installDatapack(projectProvider(project), project.id, destination.id, pinnedWorld);
          setNotice(`已将 ${project.title} 安装到 ${pinnedWorld}`);
        } catch (e) {
          setError(String(e));
        }
        return;
      }
      setPlanning(project.id);
      try {
        const worlds = await api.listInstanceWorlds(destination.id);
        if (worlds.length === 0) {
          setError(`${destination.name} has no worlds yet, so a datapack has nowhere to go.`);
          return;
        }
        setWorldFilter("");
        setPickingWorld({ project, destination, worlds });
      } catch (e) {
        setError(String(e));
      } finally {
        setPlanning(null);
      }
      return;
    }

    setError(null);
    setNotice(null);
    try {
      const files = await contentInstaller.installContent({
        provider: projectProvider(project),
        projectId: project.id,
        instanceId: destination.id,
        kind,
        gameVersion: destination.version_id,
        loader: kind === "mods" ? destination.loader : null,
        title: project.title,
        iconUrl: project.icon_url,
      });
      if (!files) return;
      setNotice(
        files.length > 1
          ? `已将 ${project.title} 等 ${files.length - 1} 个文件安装到 ${destination.name}`
          : `已将 ${project.title} 安装到 ${destination.name}`,
      );
    } catch (e) {
      setError(String(e));
    }
  };

  useEffect(() => {
    if (kind !== "datapacks" || !target) {
      setTargetWorlds([]);
      return;
    }
    let live = true;
    api
      .listInstanceWorlds(target.id)
      .then((worlds) => live && setTargetWorlds(worlds))
      .catch(() => live && setTargetWorlds([]));
    return () => {
      live = false;
    };
  }, [kind, target]);

  const matchingWorlds = useMemo(() => {
    const needle = worldFilter.trim().toLowerCase();
    const worlds = pickingWorld?.worlds ?? [];
    if (!needle) return worlds;
    return worlds.filter(
      (world) =>
        world.name.toLowerCase().includes(needle) ||
        world.folder_name.toLowerCase().includes(needle),
    );
  }, [pickingWorld, worldFilter]);

  const installIntoWorld = async (world: string) => {
    const request = pickingWorld;
    if (!request) return;
    setPickingWorld(null);
    setError(null);
    try {
      await api.installDatapack(projectProvider(request.project), request.project.id, request.destination.id, world);
      setNotice(`已将 ${request.project.title} 安装到 ${world}`);
    } catch (e) {
      setError(String(e));
    }
  };

  const hits = page?.hits ?? [];
  const total = page?.total ?? 0;
  const activeFilters = countActive(filters);
  const pageIndex = Math.floor(offset / PAGE_SIZE);
  const lastPage = Math.max(0, Math.ceil(total / PAGE_SIZE) - 1);
  const hasMore = page?.has_more ?? false;
  const failedSources = page?.failed_sources ?? [];
  const pageCountUnknown = provider === "all" && hasMore;
  const canGoNext = provider === "all" ? hasMore : pageIndex < lastPage;
  const paginate = total > PAGE_SIZE || offset > 0 || hasMore;

  const createVanillaInstance = async () => {
    if (!vanillaGameVersion || !vanillaFinalName) return;
    setVanillaBusy(true);
    try {
      const instance = await createInstance(
        vanillaFinalName,
        vanillaGameVersion,
        vanillaLoaderActive,
        vanillaLoaderActive ? vanillaLoaderVersion : null,
      );
      openInstance(instance.id);
      setVanillaName(null);
      setVanillaLoader(null);
    } catch (e) {
      setError(String(e));
    } finally {
      setVanillaBusy(false);
    }
  };

  const vanillaReady =
    !!vanillaGameVersion &&
    vanillaFinalName !== "" &&
    (vanillaLoaderActive === null || !!vanillaLoaderVersion);

  return (
    <div className="flex min-h-0 flex-1 flex-col">
      <div className="flex items-center gap-3 px-6 pt-5">
        <div className="glass-modal flex items-center gap-[5px] overflow-hidden rounded-[24px] border border-white/45 px-[7px] py-[6px] shadow-[0_8px_28px_rgba(16,29,49,.14),inset_0_1px_0_#ffffff99]">
          {KINDS.map((k) => {
            const needsCf = PROVIDERS_FOR[k.id] === "curseforge";
            const disabled =
              (k.id === "mods" && !!target && !target.loader) ||
              (needsCf && !hasCfKey);
            const tip =
              k.id === "mods" && !!target && !target.loader
                ? "请先为此实例添加模组加载器"
                : needsCf && !hasCfKey
                  ? "请在设置中添加 CurseForge API 密钥"
                  : undefined;
            return (
              <button
                key={k.id}
                onClick={() => {
                  setKind(k.id);
                  const preferred = PROVIDERS_FOR[k.id];
                  if (preferred) setProvider(preferred);
                }}
                disabled={disabled}
                title={tip}
                className={cn(
                  "flex h-[38px] shrink-0 items-center justify-center rounded-[17px] px-3.5 text-[12px] font-medium transition-colors",
                  kind === k.id
                    ? "bg-[#ffffffae] text-[#101d31] shadow-[inset_0_1px_#ffffff]"
                    : "text-[#08162c] hover:bg-white/50",
                  disabled && "cursor-not-allowed opacity-35 hover:bg-transparent",
                )}
              >
                {k.label}
              </button>
            );
          })}
        </div>
        <div className="ml-auto flex items-center gap-2 pb-2">
          {kind === "vanilla" ? null : (
            <>
          {kind === "datapacks" && target && (
            <WorldTargetPicker
              worlds={targetWorlds}
              selected={pinnedWorld}
              onSelect={setPinnedWorld}
            />
          )}
          {!isPack && (
            <TargetPicker
              instances={
                kind === "mods" ? instances.filter((instance) => !!instance.loader) : instances
              }
              selected={instances.find((instance) => instance.id === targetId) ?? null}
              onSelect={(instance) => setTarget(instance?.id ?? null)}
            />
          )}
            </>
          )}
        </div>
      </div>

      <AnimatePresence mode="wait" initial={false}>
        <motion.div
          key={kind}
          initial={{ opacity: 0, y: 10, scale: 0.995 }}
          animate={{ opacity: 1, y: 0, scale: 1 }}
          exit={{ opacity: 0, y: -6, scale: 0.995 }}
          transition={{ duration: 0.18, ease: [0.22, 1, 0.36, 1] }}
          onAnimationStart={syncGlassBackgrounds}
          onAnimationComplete={syncGlassBackgrounds}
          style={{ willChange: "opacity, transform" }}
          className={cn("flex min-h-0 flex-1", kind !== "vanilla" && "mt-2 gap-3 px-3 pb-3")}
        >
      {showFilters && kind !== "vanilla" && (
        <FilterRail
          taxonomy={taxonomy}
          filters={filters}
          onChange={setFilters}
          showLoaders={usesLoaders}
          showEnvironment={provider === "modrinth" && kind === "mods"}
        />
      )}
      <div className={cn("flex min-h-0 flex-1 flex-col", kind !== "vanilla" && "glass-modal overflow-hidden rounded-[24px]")}>
      <div className={cn("flex items-center gap-2 px-6 py-3", kind === "vanilla" && "hidden")}>
        {kind !== "vanilla" && (
          <>
        <button
          onClick={() => setShowFilters((v) => !v)}
          aria-label="切换筛选"
          className={cn(
            "relative grid size-9 shrink-0 place-items-center rounded-lg border transition-colors",
            showFilters
              ? "border-border bg-surface-3 text-content"
              : "border-border bg-surface-2 text-content-faint hover:text-content",
          )}
        >
          <SlidersHorizontal className="size-4" />
          {activeFilters > 0 && (
            <span className="absolute -right-1 -top-1 grid size-4 place-items-center rounded-full bg-(--accent) text-[9px] font-bold text-black">
              {activeFilters}
            </span>
          )}
        </button>

        {!PROVIDERS_FOR[kind] && (
          <SourceDrawer
            value={provider}
            disabledCf={!hasCfKey}
            onChange={(next) => setProvider(next)}
          />
        )}
          </>
        )}

        {kind !== "vanilla" && (
          <>
        <div className="relative flex-1">
          <Search className="absolute left-3 top-1/2 size-4 -translate-y-1/2 text-content-faint" />
          <input
            value={query}
            onChange={(e) => setQuery(e.target.value)}
            placeholder={`搜索${KINDS.find((k) => k.id === kind)?.label ?? ""}`}
            autoFocus
            className="w-full rounded-lg border border-border bg-void py-2 pl-9 pr-3 text-sm text-content outline-none transition-colors focus:border-(--accent)"
          />
        </div>

        <div className="w-44 shrink-0">
          <Select
            value={SORTS.find((s) => s.id === sort)?.label ?? "相关度"}
            options={SORTS.map((s) => s.label)}
            onChange={(label) =>
              setSort(SORTS.find((s) => s.label === label)?.id ?? "relevance")
            }
          />
        </div>

        <ResultViewToggle view={resultView} onChange={setResultView} />
          </>
        )}
      </div>

      {error && (
        <div className="mx-6 mb-2 flex items-start gap-2 rounded-lg border border-warn/30 bg-warn/10 px-3 py-2 text-xs text-(--warn-ink)">
          <TriangleAlert className="mt-0.5 size-3.5 shrink-0" />
          <span className="wrap-break-word">{error}</span>
        </div>
      )}
      {notice && (
        <div className="mx-6 mb-2 rounded-lg border border-ok/30 bg-ok/10 px-3 py-2 text-xs text-(--ok-ink)">
          {notice}
        </div>
      )}
      {failedSources.length > 0 && (
        <div className="mx-6 mb-2 flex items-start gap-2 rounded-lg border border-warn/30 bg-warn/10 px-3 py-2 text-xs text-(--warn-ink)">
          <TriangleAlert className="mt-0.5 size-3.5 shrink-0" />
          <span>
            {failedSources
              .map((source) => (source === "curseforge" ? "CurseForge" : "Modrinth"))
              .join("、")}{" "}
            搜索失败，当前只显示其余来源的结果。
          </span>
        </div>
      )}

        <div ref={scrollRef} onScroll={syncGlassBackgrounds} className={cn("min-h-0 flex-1 overflow-y-auto px-4 pb-6", kind === "vanilla" && "flex flex-col")}>
          {kind === "vanilla" ? (
            <div className="glass-modal mx-auto my-auto flex w-full max-w-3xl flex-col gap-5 rounded-[24px] p-7">
              <div className="flex flex-col gap-2">
                <span className="text-sm font-medium text-content">实例名</span>
                <input
                  value={vanillaName ?? ""}
                  onChange={(e) => setVanillaName(e.target.value)}
                  onBlur={() => {
                    if (vanillaName?.trim() === "") setVanillaName(null);
                  }}
                  placeholder={vanillaAutoName || "实例名"}
                  maxLength={48}
                  className="w-full rounded-lg border border-border bg-void px-3 py-2.5 text-sm text-content outline-none transition-colors placeholder:text-content-faint focus:border-(--accent)"
                />
                <span className="text-[11px] leading-relaxed text-content-faint">
                  名称便于以后识别。不改的话会跟着游戏版本和加载器版本自动起名。
                </span>
              </div>

              <div className="flex flex-col gap-2">
                <span className="text-sm font-medium text-content">游戏版本</span>
                <div className="flex flex-wrap gap-1.5">
                  {VANILLA_CATEGORIES.map((item) => {
                    const count = vanillaByCategory[item.id].length;
                    const selected = vanillaCategory === item.id;
                    return (
                      <button
                        key={item.id}
                        onClick={() => {
                          setVanillaCategory(item.id);
                          setVanillaVersion(null);
                        }}
                        className={cn(
                          "relative inline-flex h-8 shrink-0 items-center gap-2 overflow-hidden rounded-lg border pr-2.5 pl-3 text-xs transition-colors",
                          selected
                            ? "border-lava/40 bg-lava/10 font-medium text-(--accent-ink)"
                            : "border-border bg-surface-2 text-content-muted hover:text-content",
                        )}
                      >
                        {selected && (
                          <span className="absolute left-0 top-1.5 bottom-1.5 w-[3px] rounded-r-full bg-lava" />
                        )}
                        <span className="truncate">{item.label}</span>
                        {count > 0 && (
                          <span className="shrink-0 text-[10px] tabular-nums text-content-faint">
                            {count}
                          </span>
                        )}
                      </button>
                    );
                  })}
                </div>
                <Select
                  value={vanillaGameVersion || null}
                  options={vanillaCategoryVersions.map((v) => v.id)}
                  onChange={setVanillaVersion}
                  searchable
                  searchPlaceholder="搜索版本，例如 1.21.1"
                  emptyText="没有匹配的版本"
                  labels={vanillaVersionLabels}
                  placeholder={vanillaLoading ? "正在加载版本" : "选择游戏版本"}
                />
              </div>

              <div className="flex flex-col gap-2">
                <span className="text-sm font-medium text-content">模组加载器</span>
                <div className="flex flex-wrap gap-1.5">
                  {[{ id: null as LoaderKind | null, label: "原版" }, ...LOADERS].map((l) => {
                    const selected = (vanillaLoaderActive ?? null) === l.id;
                    const compatible =
                      l.id === null ||
                      !vanillaGameVersion ||
                      isLoaderCompatible(l.id, vanillaGameVersion);
                    return (
                      <button
                        key={l.id ?? "vanilla"}
                        onClick={() => compatible && setVanillaLoader(l.id)}
                        disabled={!compatible}
                        title={compatible ? undefined : "此加载器不支持所选的游戏版本"}
                        className={cn(
                          "relative inline-flex h-8 shrink-0 items-center gap-2 overflow-hidden rounded-lg border px-3 text-xs transition-colors",
                          selected
                            ? "border-lava/40 bg-lava/10 font-medium text-(--accent-ink)"
                            : "border-border bg-surface-2 text-content-muted hover:text-content",
                          !compatible && "cursor-not-allowed opacity-40 hover:text-content-muted",
                        )}
                      >
                        {selected && (
                          <span className="absolute left-0 top-1.5 bottom-1.5 w-[3px] rounded-r-full bg-lava" />
                        )}
                        <img
                          src={loaderIconSrc(l.id)}
                          alt=""
                          draggable={false}
                          className="size-4 shrink-0 rounded-[3px] object-contain"
                        />
                        <span className="truncate">{l.label}</span>
                      </button>
                    );
                  })}
                </div>
              </div>

              {vanillaLoaderActive && (
                <div className="flex flex-col gap-2">
                  <span className="text-sm font-medium text-content">加载器版本</span>
                  <Select
                    value={vanillaLoaderVersion}
                    options={vanillaLoaderVersions.slice(0, 300)}
                    onChange={setVanillaLoaderVersion}
                    searchable={vanillaLoaderVersions.length > 8}
                    searchPlaceholder="搜索加载器版本"
                    emptyText="没有匹配的版本"
                    placeholder={vanillaLoaderLoading ? "正在加载加载器版本" : "选择加载器版本"}
                  />
                  <span className="text-[11px] text-content-faint">
                    {vanillaLoaderLoading
                      ? "正在加载加载器版本"
                      : vanillaLoaderVersions.length === 0
                        ? "所选游戏版本没有可用的加载器版本。"
                        : "默认优先选正式版。"}
                  </span>
                </div>
              )}

              <div className="flex items-center justify-end gap-2 border-t border-border-soft pt-4">
                <button
                  onClick={() => setKind("mods")}
                  className="rounded-lg border border-border bg-surface-2 px-4 py-2 text-sm font-medium text-content transition-colors hover:bg-surface-3"
                >
                  取消
                </button>
                <button
                  onClick={() => void createVanillaInstance()}
                  disabled={!vanillaReady || vanillaBusy}
                  className="inline-flex items-center gap-2 rounded-lg bg-linear-to-b from-lava to-lava-deep px-4 py-2 text-sm font-semibold text-black shadow-lg shadow-lava/20 transition-all hover:from-lava-bright hover:to-lava disabled:cursor-not-allowed disabled:opacity-50"
                >
                  {vanillaBusy && <Loader2 className="size-4 animate-spin" />}
                  创建实例
                </button>
              </div>
            </div>
          ) : modsBlocked ? (
            <div className="flex flex-col items-center gap-3 py-20 text-center">
              <div className="grid size-12 place-items-center rounded-2xl border border-warn/30 bg-warn/10 text-(--warn-ink)">
                <TriangleAlert className="size-6" />
              </div>
              <div className="text-sm font-medium text-content">
                原版实例无法使用模组
              </div>
              <p className="max-w-sm text-xs text-content-faint">
                请先为 {target?.name ?? "此实例"} 添加 Fabric、Forge、NeoForge 或 Quilt，
                然后再浏览或安装模组。
              </p>
            </div>
          ) : searching && hits.length === 0 ? (
            <div className="flex items-center justify-center gap-2 py-16 text-sm text-content-muted">
              <Loader2 className="size-4 animate-spin" />
              搜索中
            </div>
          ) : hits.length === 0 ? (
            <div className="flex flex-col items-center gap-2 py-16 text-center text-sm text-content-faint">
              <Package className="size-6" />
              没找到
              {activeFilters > 0 && (
                <button
                  onClick={() => setFilters(emptyFilters)}
                  className="text-xs font-medium text-(--accent-ink) hover:underline"
                >
                  清除 {activeFilters} 个筛选
                </button>
              )}
            </div>
          ) : (
            <>
              <div
                className={cn(
                  "flex items-center justify-between px-2 py-2 text-xs text-content-muted",
                  searching && "opacity-60",
                )}
              >
                <span className="flex items-center gap-2">
                  <span>
                    <span className="font-medium text-content">
                      {total.toLocaleString()}
                    </span>{" "}
                    {pageCountUnknown ? "个已加载结果" : "个结果"}
                  </span>
                  {total > PAGE_SIZE && (
                    <span>
                      · 第
                      <span className="font-medium tabular-nums text-content">
                        {pageIndex + 1}
                      </span>
                      {!pageCountUnknown && (
                        <>
                          {" "}
                          / <span className="tabular-nums">{lastPage + 1}</span> 页
                        </>
                      )}{" "}
                      {pageCountUnknown && "页"}
                    </span>
                  )}
                  {searching && <Loader2 className="size-3 animate-spin" />}
                </span>

                {paginate && (
                  <div className="flex items-center gap-1">
                    <button
                      onClick={() => goToOffset(0)}
                      disabled={pageIndex === 0}
                      title="首页"
                      aria-label="首页"
                      className="grid size-7 place-items-center rounded-md text-content-muted transition-colors hover:bg-surface-3 hover:text-content disabled:opacity-30 disabled:hover:bg-transparent"
                    >
                      <ChevronsLeft className="size-4" />
                    </button>
                    <button
                      onClick={() => goToOffset(Math.max(0, offset - PAGE_SIZE))}
                      disabled={pageIndex === 0}
                      title="上一页"
                      aria-label="上一页"
                      className="grid size-7 place-items-center rounded-md text-content-muted transition-colors hover:bg-surface-3 hover:text-content disabled:opacity-30 disabled:hover:bg-transparent"
                    >
                      <ChevronLeft className="size-4" />
                    </button>
                    <button
                      onClick={() => goToOffset(offset + PAGE_SIZE)}
                      disabled={!canGoNext}
                      title="下一页"
                      aria-label="下一页"
                      className="grid size-7 place-items-center rounded-md text-content-muted transition-colors hover:bg-surface-3 hover:text-content disabled:opacity-30 disabled:hover:bg-transparent"
                    >
                      <ChevronRight className="size-4" />
                    </button>
                    {provider !== "all" && (
                      <button
                        onClick={() => goToOffset(lastPage * PAGE_SIZE)}
                        disabled={pageIndex >= lastPage}
                        title="末页"
                        aria-label="末页"
                        className="grid size-7 place-items-center rounded-md text-content-muted transition-colors hover:bg-surface-3 hover:text-content disabled:opacity-30 disabled:hover:bg-transparent"
                      >
                        <ChevronsRight className="size-4" />
                      </button>
                    )}
                  </div>
                )}
              </div>

              <ContentResults
                view={resultView}
                showSource={provider === "all"}
                rows={hits.map((project) => {
                  const packInstance = instances.find(
                    (i) => i.pack_project_id === project.id,
                  );
                  const installedFile = sources?.[project.id]?.file_name;
                  const alsoIn = target ? [] : installedIn(project.id);
                  const busy =
                    planning === project.id ||
                    installingPack === project.id ||
                    activeProjects.has(project.id);
                  const done = !busy && !isPack && !!installedFile;
                  const liveTask = activeTasks.get(project.id);

                  return {
                    project,
                    subline: busy
                      ? liveTask
                        ? `${stageLabel(liveTask.stage)}${
                            liveTask.total > 0
                              ? ` · ${liveTask.completed}/${liveTask.total}`
                              : ""
                          }`
                        : "准备中"
                      : isPack
                        ? packInstance
                          ? `已安装为 ${packInstance.name}`
                          : undefined
                        : installedFile
                          ? `已安装 · ${installedFile}`
                          : alsoIn.length > 0
                            ? `已安装到 ${alsoIn.map((i) => i.name).join("、")}`
                            : undefined,
                    onOpen: () => openProject(projectProvider(project), project.id, kind, project.title),
                    action: done ? (
                      <button
                        onClick={(e) => {
                          e.stopPropagation();
                          if (isPack && packInstance) openInstance(packInstance.id);
                          else if (target) openInstance(target.id);
                        }}
                        className="inline-flex h-8 shrink-0 items-center gap-1.5 rounded-lg bg-ok/15 px-3 text-xs font-semibold text-(--ok-ink) transition-colors hover:bg-ok/25"
                      >
                        <Check className="size-3.5" />
                        已安装
                      </button>
                    ) : (
                      <button
                        onClick={(e) => {
                          e.stopPropagation();
                          void beginInstall(project);
                        }}
                        disabled={busy}
                        className="inline-flex h-8 shrink-0 items-center gap-1.5 rounded-lg px-3 text-xs font-semibold text-black shadow-md shadow-(color:--accent-glow) transition-all [background:linear-gradient(to_bottom,var(--accent),var(--accent-deep))] hover:[background:linear-gradient(to_bottom,var(--accent-bright),var(--accent))] disabled:opacity-60"
                      >
                        {busy ? (
                          <>
                            <Loader2 className="size-3.5 animate-spin" />
                            {liveTask && taskFraction(liveTask) != null
                              ? `${Math.round((taskFraction(liveTask) ?? 0) * 100)}%`
                              : "安装中"}
                          </>
                        ) : (
                          <>
                            <Download className="size-3.5" />
                            安装
                          </>
                        )}
                      </button>
                    ),
                  };
                })}
              />

              {paginate && (
                <div className="mt-4 flex items-center justify-center gap-2">
                  <button
                    onClick={() => goToOffset(Math.max(0, offset - PAGE_SIZE))}
                    disabled={pageIndex === 0}
                    className="inline-flex items-center gap-1 rounded-lg border border-border bg-surface-2 px-3 py-2 text-xs font-medium text-content-muted transition-colors hover:bg-surface-3 hover:text-content disabled:opacity-30"
                  >
                    <ChevronLeft className="size-3.5" />
                    上一步
                  </button>
                  <span className="px-2 text-xs tabular-nums text-content-faint">
                    {pageIndex + 1}
                    {!pageCountUnknown && ` / ${lastPage + 1}`}
                  </span>
                  <button
                    onClick={() => goToOffset(offset + PAGE_SIZE)}
                    disabled={!canGoNext}
                    className="inline-flex items-center gap-1 rounded-lg border border-border bg-surface-2 px-3 py-2 text-xs font-medium text-content-muted transition-colors hover:bg-surface-3 hover:text-content disabled:opacity-30"
                  >
                    下一页
                    <ChevronRight className="size-3.5" />
                  </button>
                </div>
              )}
            </>
          )}
        </div>
      </div>
        </motion.div>
      </AnimatePresence>

      {needsTarget && (
        <TargetPicker
          instances={instances}
          selected={null}
          modalFor={needsTarget.title}
          isCompatible={(instance) => isCompatible(instance, needsTarget)}
          isInstalled={(instance) =>
            !!allSources[`${instance.id}:${kind}`]?.[needsTarget.id]
          }
          onCancel={() => setNeedsTarget(null)}
          onSelect={(instance) => {
            const project = needsTarget;
            setNeedsTarget(null);
            if (instance) void beginInstall(project, instance);
          }}
        />
      )}
      {pickingWorld && (
        <Modal
          open
          onClose={() => setPickingWorld(null)}
          size="md"
          className="h-[min(560px,calc(100vh-48px))]"
          labelledBy="datapack-world-title"
        >
          <ModalHeader
            id="datapack-world-title"
            title="选择哪个世界？"
            subtitle={`${pickingWorld.project.title} goes into one world, not the whole instance`}
            onClose={() => setPickingWorld(null)}
          />
          {pickingWorld.worlds.length > 6 && (
            <div className="shrink-0 border-b border-border-soft px-5 py-3">
              <div className="relative">
                <Search className="pointer-events-none absolute left-3 top-1/2 size-3.5 -translate-y-1/2 text-content-faint" />
                <input
                  autoFocus
                  value={worldFilter}
                  onChange={(event) => setWorldFilter(event.target.value)}
                  placeholder="筛选世界"
                  className="h-9 w-full rounded-lg border border-border bg-void pl-9 pr-3 text-sm text-content outline-none transition-colors placeholder:text-content-faint focus:border-(--accent)"
                />
              </div>
            </div>
          )}
          <div className="flex min-h-0 flex-1 flex-col gap-2 overflow-y-auto px-5 py-4">
            {matchingWorlds.length === 0 && (
              <p className="py-6 text-sm text-content-faint">没有匹配项。</p>
            )}
            {matchingWorlds.map((world) => (
              <button
                key={world.folder_name}
                onClick={() => void installIntoWorld(world.folder_name)}
                className="flex items-center gap-3 rounded-xl border border-border-soft bg-surface-2/50 px-3.5 py-3 text-left transition-colors hover:border-border hover:bg-surface-2"
              >
                <span className="min-w-0 flex-1">
                  <span className="block truncate text-sm font-medium text-content">
                    {world.name}
                  </span>
                  <span className="block truncate font-mono text-[11px] text-content-faint">
                    {world.folder_name}
                  </span>
                </span>
              </button>
            ))}
          </div>
        </Modal>
      )}
    </div>
  );
}
