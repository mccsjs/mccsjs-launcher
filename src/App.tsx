import { lazy, Suspense, useEffect, useState } from "react";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { listen } from "@tauri-apps/api/event";
import { Loader2 } from "lucide-react";
import { AnimatePresence, motion } from "motion/react";

import { applyTheme, themeVars } from "./lib/accent";
import { useColorTheme } from "./lib/theme";
import { cn } from "./lib/cn";
import { api } from "./lib/api";
import { Sidebar } from "./components/Sidebar";
import { RecoveryBanner } from "./components/RecoveryBanner";
import { TitleBar } from "./components/TitleBar";
import { WindowFrame } from "./components/WindowFrame";
import { ContentInstallerProvider } from "./components/ContentInstaller";
import { DropHost } from "./components/DropHost";
import { UpdateModal, loadIgnoredUpdateVersion } from "./components/UpdateModal";
import { LaunchFailureModal } from "./components/LaunchFailureModal";
import { Toaster } from "sonner";
import { HomeView } from "./views/HomeView";
import { HeroArt } from "./components/HeroArt";
import { useStore } from "./store";
import type { View } from "./lib/types";

const StatsView = lazy(() =>
  import("./views/StatsView").then((module) => ({ default: module.StatsView })),
);
const AccountsView = lazy(() =>
  import("./views/AccountsView").then((module) => ({ default: module.AccountsView })),
);
const InstanceView = lazy(() =>
  import("./views/InstanceView").then((module) => ({ default: module.InstanceView })),
);
const InstancesView = lazy(() =>
  import("./views/InstancesView").then((module) => ({ default: module.InstancesView })),
);
const DiscoverView = lazy(() =>
  import("./views/DiscoverView").then((module) => ({ default: module.DiscoverView })),
);
const LogsView = lazy(() =>
  import("./views/LogsView").then((module) => ({ default: module.LogsView })),
);
const ProjectView = lazy(() =>
  import("./views/ProjectView").then((module) => ({ default: module.ProjectView })),
);
const SettingsView = lazy(() =>
  import("./views/SettingsView").then((module) => ({ default: module.SettingsView })),
);
const DownloadView = lazy(() =>
  import("./views/DownloadView").then((module) => ({ default: module.DownloadView })),
);
const MultiplayerView = lazy(() =>
  import("./views/MultiplayerView").then((module) => ({ default: module.MultiplayerView })),
);

const VIEWS: Record<View, React.ComponentType> = {
  home: HomeView,
  instances: InstancesView,
  accounts: AccountsView,
  settings: SettingsView,
  instance: InstanceView,
  discover: DiscoverView,
  project: ProjectView,
  stats: StatsView,
  logs: LogsView,
  download: DownloadView,
  multiplayer: MultiplayerView,
};

function App() {
  const view = useStore((s) => s.view);
  const ready = useStore((s) => s.ready);
  const error = useStore((s) => s.error);
  const init = useStore((s) => s.init);
  const banner = useStore((s) =>
    s.selectedInstanceId ? (s.media[s.selectedInstanceId]?.accent ?? null) : null,
  );
  const settings = useStore((s) => s.settings);
  const selectedInstanceId = useStore((s) => s.selectedInstanceId);
  const media = useStore((s) => s.media[selectedInstanceId ?? ""] ?? null);

  const [maximized, setMaximized] = useState(false);
  const [colorTheme] = useColorTheme();

  useEffect(() => {
    init();
  }, [init]);

  useEffect(() => {
    if (import.meta.env.DEV) return;
    const handler = (e: MouseEvent) => e.preventDefault();
    document.addEventListener("contextmenu", handler);
    return () => document.removeEventListener("contextmenu", handler);
  }, []);

  useEffect(() => {
    if (!ready) return;
    const channel = useStore.getState().appInfo?.build_channel ?? "release";
    void api
      .checkAppUpdate(channel)
      .then((info) => {
        const ignored = loadIgnoredUpdateVersion();
        if (info && info.version !== ignored) {
          useStore.setState({ pendingUpdate: info });
        }
      })
      .catch(() => {});
    const unlisten = listen<{ downloaded: number; total: number }>(
      "update:progress",
      (event) => {
        useStore.setState({ updateProgress: event.payload });
      },
    );
    return () => {
      unlisten.then((fn) => fn());
    };
  }, [ready]);

  useEffect(() => {
    const win = getCurrentWindow();
    const sync = () => win.isMaximized().then(setMaximized);
    sync();
    const unlisten = win.onResized(sync);
    return () => {
      unlisten.then((fn) => fn());
    };
  }, []);

  useEffect(() => {
    applyTheme(themeVars(settings, banner));
  }, [settings, banner]);

  const Current = VIEWS[view];
  const immersive = view === "instance" || view === "project";

  return (
    <ContentInstallerProvider>
    <div
      className={cn(
        "relative flex h-full w-full overflow-hidden bg-void text-content",
        !maximized && "rounded-xl border border-border-soft",
      )}
    >
      <WindowFrame enabled={!maximized} />
      {ready && view === "home" && (
        <div className="pointer-events-none absolute inset-0 z-0">
          <HeroArt media={media} instanceId={selectedInstanceId ?? ""} />
        </div>
      )}
      <Toaster
        theme={colorTheme}
        position="bottom-left"
        offset={16}
        gap={8}
        visibleToasts={4}
        toastOptions={{
          classNames: {
            toast:
              "!bg-surface !border !border-border !text-content !rounded-xl !shadow-2xl !font-sans",
            title: "!text-[13px] !font-medium !text-content",
            description: "!text-[11px] !text-content-muted",
            success: "!border-ok/40",
            error: "!border-danger/40",
            closeButton: "!bg-surface-2 !border-border !text-content-faint",
          },
        }}
      />
      <DropHost />
      {!ready ? (
        <div className="relative flex min-h-0 min-w-0 flex-1 flex-col">
          <TitleBar />
          <div className="grid flex-1 place-items-center pt-9">
            <img
              src="/icon.webp"
              alt=""
              draggable={false}
              className="size-12 animate-pulse object-contain opacity-60"
            />
          </div>
        </div>
      ) : (
        <>
      <Sidebar />
      <div className="relative flex min-h-0 min-w-0 flex-1 flex-col">
        <TitleBar immersive={immersive || view === "home"} />
        <main className="relative z-10 flex min-h-0 min-w-0 flex-1 flex-col pt-9">
        <RecoveryBanner />
        <UpdateModal />
        <LaunchFailureModal />
        {error ? (
          <div className="grid flex-1 place-items-center px-8 text-center">
            <div>
              <div className="font-display text-lg font-semibold text-danger">
                启动失败
              </div>
              <p className="mt-1 max-w-md text-sm text-content-muted">{error}</p>
            </div>
          </div>
        ) : (
          <AnimatePresence mode="wait">
            <motion.div
              key={view}
              initial={{ opacity: 0 }}
              animate={{ opacity: 1 }}
              exit={{ opacity: 0 }}
              transition={{ duration: 0.15 }}
              className="flex min-h-0 flex-1 flex-col"
            >
              <Suspense fallback={<div className="flex flex-1 items-center justify-center"><Loader2 className="size-6 animate-spin text-content-faint" /></div>}>
                <Current />
              </Suspense>
            </motion.div>
          </AnimatePresence>
        )}
        </main>
      </div>
        </>
      )}

    </div>
    </ContentInstallerProvider>
  );
}

export default App;
