import { useEffect, useState } from "react";
import { Loader2, Package, TriangleAlert } from "lucide-react";

import { cn } from "../lib/cn";
import { localizedName } from "../lib/projectNames";
import { api } from "../lib/api";
import type {
  Changelog,
  ContentKind,
  ProjectDetails,
  ProjectSummary,
  ProjectVersion,
} from "../lib/types";
import { useContentInstaller } from "../components/ContentInstaller";
import { TargetPicker } from "../components/TargetPicker";
import { Markdown } from "../components/project/Markdown";
import { ProjectGallery } from "../components/project/ProjectGallery";
import { ProjectHero } from "../components/project/ProjectHero";
import { ProjectSidebar } from "../components/project/ProjectSidebar";
import { VersionBrowser } from "../components/project/VersionBrowser";
import { useActiveProjectIds } from "../lib/useTasks";
import type { InstallTarget } from "../lib/target";
import { useStore } from "../store";

interface PendingInstall {
  key: string;
  projectId: string;
  versionId: string | null;
}

type Tab = "description" | "versions" | "gallery";

export function ProjectView() {
  const projectRef = useStore((s) => s.projectRef);
  const storeKind = useStore((s) => s.searchKind);
  const kind: ContentKind = storeKind ?? "mods";
  const instance = useStore((s) =>
    s.instances.find((i) => i.id === (s.detailInstanceId ?? s.discoverTargetId)),
  );
  const instances = useStore((s) => s.instances);
  const setDiscoverTarget = useStore((s) => s.setDiscoverTarget);
  const destination: InstallTarget | null = instance
      ? {
          id: instance.id,
          name: instance.name,
          version_id: instance.version_id,
          loader: instance.loader,
          }
      : null;
  const activeProjects = useActiveProjectIds();
  const openProject = useStore((s) => s.openProject);
  const openInstance = useStore((s) => s.openInstance);
  const packInstance = useStore((s) =>
    s.searchKind === "modpacks" && s.projectRef
      ? (s.instances.find((i) => i.pack_project_id === s.projectRef?.id) ?? null)
      : null,
  );
  const sourcesMap = useStore(
    (s) => s.contentSources[`${instance?.id}:${s.searchKind}`],
  );
  const refreshContentSources = useStore((s) => s.refreshContentSources);

  const [tab, setTab] = useState<Tab>("description");
  const [details, setDetails] = useState<ProjectDetails | null>(null);
  const [versions, setVersions] = useState<ProjectVersion[] | null>(null);
  const [loading, setLoading] = useState(true);
  const [error, setError] = useState<string | null>(null);
  const [notice, setNotice] = useState<string | null>(null);
  const [installing, setInstalling] = useState<string | null>(null);
  const [installed, setInstalled] = useState<Set<string>>(new Set());
  const [expandedId, setExpandedId] = useState<string | null>(null);
  const [changelogs, setChangelogs] = useState<Record<string, Changelog | "loading">>({});
  const [resolvedProjects, setResolvedProjects] = useState<
    Record<string, ProjectSummary | null>
  >({});
  const [needsTarget, setNeedsTarget] = useState<PendingInstall | null>(null);
  const [pickingTarget, setPickingTarget] = useState(false);

  const isPack = kind === "modpacks";
  const loader = kind === "mods" ? (destination?.loader ?? null) : null;
  const contentInstaller = useContentInstaller();

  useEffect(() => {
    if (instance && storeKind) void refreshContentSources(instance.id, storeKind);
  }, [instance?.id, storeKind, refreshContentSources]);

  useEffect(() => {
    if (!projectRef) return;
    let live = true;
    setLoading(true);
    setDetails(null);
    setVersions(null);
    setInstalled(new Set());
    setTab("description");
    setError(null);
    setNotice(null);
    setExpandedId(null);
    setChangelogs({});
    setResolvedProjects({});
    api
      .getProjectDetails(projectRef.provider, projectRef.id)
      .then((d) => live && setDetails(d))
      .catch((e) => live && setError(String(e)))
      .finally(() => live && setLoading(false));
    return () => {
      live = false;
    };
  }, [projectRef?.provider, projectRef?.id]);

  useEffect(() => {
    setVersions(null);
  }, [destination?.id, destination?.version_id, loader]);

  useEffect(() => {
    if (versions !== null || !projectRef) return;
    let live = true;
    api
      .listProjectVersions(
        projectRef.provider,
        projectRef.id,
        kind,
        destination?.version_id ?? "",
        loader,
      )
      .then((v) => live && setVersions(v))
      .catch((e) => {
        if (live) {
          setVersions([]);
          setError(String(e));
        }
      });
    return () => {
      live = false;
    };
  }, [
    versions,
    projectRef?.provider,
    projectRef?.id,
    destination?.id,
    destination?.version_id,
    kind,
    loader,
  ]);

  if (!projectRef) {
    return (
      <div className="flex flex-1 flex-col items-center justify-center gap-2 text-sm text-content-muted">
        <Package className="size-6 text-content-faint" />
        未选择项目。
      </div>
    );
  }

  const busyProject = installing !== null || activeProjects.has(projectRef.id);

  const installedEntry = busyProject
    ? null
    : isPack
      ? packInstance
        ? { file_name: packInstance.name, version_id: packInstance.pack_version_id }
        : null
      : (sourcesMap?.[projectRef.id] ?? null);

  const installPack = async (versionId: string | null) => {
    setInstalling(versionId ?? "latest");
    setError(null);
    setNotice(null);
    try {
      let vid = versionId;
      if (!vid) {
        const created = await contentInstaller.installLatestPack(
          projectRef.provider,
          projectRef.id,
          details ? localizedName(details.slug, details.title) : projectRef.title ?? "Modpack",
          details?.icon_url ?? null,
        );
        if (created) setNotice(`已创建实例 ${created.name}`);
        return;
      }
      const created = await contentInstaller.installPack(
        projectRef.provider,
        projectRef.id,
        vid,
        details ? localizedName(details.slug, details.title) : projectRef.title ?? "Modpack",
        details?.icon_url ?? null,
      );
      if (created) setNotice(`已创建实例 ${created.name}`);
    } catch (e) {
      setError(String(e));
    } finally {
      setInstalling(null);
    }
  };

  const doInstall = async (target: PendingInstall, into: InstallTarget) => {
    setInstalling(target.key);
    setError(null);
    setNotice(null);
    try {
      const files = await contentInstaller.installContent({
        provider: projectRef.provider,
        projectId: target.projectId,
        instanceId: into.id,
        kind,
        gameVersion: into.version_id,
        loader: kind === "mods" ? into.loader : null,
        versionId: target.versionId,
        title: details ? localizedName(details.slug, details.title) : projectRef.title ?? "内容",
        iconUrl: details?.icon_url ?? null,
      });
      if (!files) return;
      setInstalled((prev) => new Set(prev).add(target.key));
      setNotice(
        files.length > 1
          ? `已将 ${files[0]?.title ?? "文件"} 等 ${files.length - 1} 个文件安装到 ${into.name}`
          : `已将 ${files[0]?.title ?? "文件"} 安装到 ${into.name}`,
      );
    } catch (e) {
      setError(String(e));
    } finally {
      setInstalling(null);
    }
  };

  const beginInstall = async (
    target: PendingInstall,
    into: InstallTarget | null = destination,
  ) => {
    if (isPack) {
      await installPack(target.versionId);
      return;
    }
    if (!into) {
      setNeedsTarget(target);
      return;
    }
    await doInstall(target, into);
  };

  const install = (versionId: string | null) =>
    beginInstall({ key: versionId ?? "latest", projectId: projectRef.id, versionId });

  const joinServer = async () => {
    if (!details?.server_address) return;
    if (!destination) {
      setNeedsTarget({ key: "server", projectId: projectRef.id, versionId: null });
      return;
    }
    setInstalling("server");
    setError(null);
    setNotice(null);
    try {
      const contentVersion = details.server_content_version ?? null;
      const gameVersion =
        details.recommended_game_version ||
        destination.version_id ||
        details.game_versions[0] ||
        "";
      const files = await contentInstaller.installContent({
        provider: projectRef.provider,
        projectId: projectRef.id,
        instanceId: destination.id,
        kind,
        gameVersion,
        loader: null,
        versionId: contentVersion,
        title: details.title,
        iconUrl: details.icon_url ?? null,
      });
      if (!files) return;
      setNotice(
        `已安装服务器内容，在游戏里连接 ${details.server_address} 游玩`,
      );
    } catch (e) {
      setError(String(e));
    } finally {
      setInstalling(null);
    }
  };

  const toggleExpand = async (v: ProjectVersion) => {
    if (expandedId === v.id) {
      setExpandedId(null);
      return;
    }
    setExpandedId(v.id);

    const unresolved = v.dependencies
      .map((d) => d.project_id)
      .filter((id) => !(id in resolvedProjects));
    if (unresolved.length > 0) {
      setResolvedProjects((prev) => {
        const next = { ...prev };
        unresolved.forEach((id) => (next[id] = null));
        return next;
      });
      api
        .resolveProjects(projectRef.provider, unresolved)
        .then((results) =>
          setResolvedProjects((prev) => {
            const next = { ...prev };
            results.forEach((r) => (next[r.id] = r));
            return next;
          }),
        )
        .catch(() => {});
    }

    if (changelogs[v.id]) return;
    if (v.changelog) {
      setChangelogs((prev) => ({ ...prev, [v.id]: { body: v.changelog!, format: "markdown" } }));
      return;
    }
    setChangelogs((prev) => ({ ...prev, [v.id]: "loading" }));
    try {
      const changelog = await api.getVersionChangelog(projectRef.provider, projectRef.id, v.id);
      setChangelogs((prev) => ({ ...prev, [v.id]: changelog }));
    } catch {
      setChangelogs((prev) => ({ ...prev, [v.id]: { body: "", format: "markdown" } }));
    }
  };

  const gallery = details?.gallery ?? [];
  const tabs: Array<{ id: Tab; label: string }> = [
    { id: "description", label: "简介" },
    { id: "versions", label: "版本" },
    ...(gallery.length > 0 ? [{ id: "gallery" as Tab, label: "图库" }] : []),
  ];

  return (
    <div className="m-3 flex min-h-0 flex-1 flex-col overflow-hidden rounded-[24px]">
      <ProjectHero
        details={details}
        provider={projectRef.provider}
        loading={loading}
        isPack={isPack}
        installedLabel={installedEntry && !isPack ? "已安装" : null}
        installedNote={
          isPack && packInstance && !busyProject ? `已安装为 ${packInstance.name}` : null
        }
        installing={busyProject}
        instances={instances}
        target={instance ?? null}
        onSelectTarget={(picked) => setDiscoverTarget(picked?.id ?? null)}
        showTargetPicker={!isPack}
        onInstall={() => install(null)}
        kind={kind}
        onJoinGame={kind === "servers" ? () => void joinServer() : undefined}
        onOpenInstalled={() =>
          isPack && packInstance ? openInstance(packInstance.id) : setTab("versions")
        }
      />

      <div className="glass-modal flex min-h-0 flex-1 flex-col overflow-hidden">
      <div className="flex gap-1 border-b border-border-soft px-6">
        {tabs.map((t) => (
          <button
            key={t.id}
            onClick={() => setTab(t.id)}
            className={cn(
              "relative px-4 py-2.5 text-sm font-medium transition-colors",
              tab === t.id ? "text-content" : "text-content-faint hover:text-content-muted",
            )}
          >
            {t.label}
            {tab === t.id && (
              <span className="absolute inset-x-2 -bottom-px h-0.5 rounded-full bg-(--accent) transition-colors duration-500" />
            )}
          </button>
        ))}
      </div>

      {error && (
        <div className="mx-6 mt-3 flex items-start gap-2 rounded-lg border border-warn/30 bg-warn/10 px-3 py-2 text-xs text-(--warn-ink)">
          <TriangleAlert className="mt-0.5 size-3.5 shrink-0" />
          <span className="wrap-break-word">{error}</span>
        </div>
      )}
      {notice && (
        <div className="mx-6 mt-3 rounded-lg border border-ok/30 bg-ok/10 px-3 py-2 text-xs text-(--ok-ink)">
          {notice}
        </div>
      )}

      <div className="min-h-0 flex-1 overflow-y-auto">
        {loading ? (
          <div className="flex items-center justify-center gap-2 py-16 text-sm text-content-muted">
            <Loader2 className="size-4 animate-spin" />
            正在加载项目
          </div>
        ) : tab === "description" && details ? (
          <div className="mx-auto flex max-w-5xl items-start gap-6 px-6 py-6">
            <div className="min-w-0 flex-1">
              {details.body.trim() ? (
                <Markdown body={details.body} format={details.body_format} />
              ) : (
                <p className="text-sm text-content-faint">
                  此项目没有简介。
                </p>
              )}
            </div>
            <ProjectSidebar
              details={details}
              instanceVersion={destination?.version_id ?? null}
              instanceLoader={loader}
              kind={kind}
            />
          </div>
        ) : tab === "versions" ? (
          <div className="mx-auto max-w-4xl px-6 py-4">
            {versions === null ? (
              <div className="flex items-center justify-center gap-2 py-12 text-sm text-content-muted">
                <Loader2 className="size-4 animate-spin" />
                正在加载版本
              </div>
            ) : (
              <VersionBrowser
                versions={versions}
                kind={kind}
                isPack={isPack}
                instanceVersion={destination?.version_id ?? null}
                instanceLoader={loader}
                hasInstance={!!destination}
                installedVersionId={installedEntry?.version_id ?? null}
                installingKey={installing ?? contentInstaller.installingVersionId}
                installedKeys={installed}
                resolvedProjects={resolvedProjects}
                changelogs={changelogs}
                websiteUrl={details?.website_url ?? null}
                provider={projectRef.provider}
                expandedId={expandedId}
                onExpand={toggleExpand}
                onInstall={(versionId) => install(versionId)}
                onInstallDependency={(dep) =>
                  beginInstall({ key: `dep:${dep.id}`, projectId: dep.id, versionId: null })
                }
                onOpenProject={(projectId) =>
                  openProject(projectRef.provider, projectId, kind)
                }
                onChooseInstance={() => setPickingTarget(true)}
              />
            )}
          </div>
        ) : tab === "gallery" ? (
          <ProjectGallery images={gallery} />
        ) : null}
      </div>
      </div>

      {(needsTarget || pickingTarget) && (
        <TargetPicker
          instances={instances}
          selected={null}
          modalFor={details?.title ?? "this project"}
          onSelect={(picked) => {
            const target = needsTarget;
            setNeedsTarget(null);
            setPickingTarget(false);
            if (picked) {
              setDiscoverTarget(picked.id);
              if (target) {
                void beginInstall(target, {
                  id: picked.id,
                  name: picked.name,
                  version_id: picked.version_id,
                  loader: picked.loader,
                          });
              }
            }
          }}
        />
      )}
    </div>
  );
}
