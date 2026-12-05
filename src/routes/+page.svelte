<script lang="ts">
  import { onMount } from 'svelte';
  import { invoke } from '@tauri-apps/api/core';
  import Icon from '../lib/Icon.svelte';
  import PlayerAvatar from '../lib/PlayerAvatar.svelte';
  import { openUrl } from '@tauri-apps/plugin-opener';
  import { getCurrentWindow } from '@tauri-apps/api/window';
  import ResourcePanel from '../lib/ResourcePanel.svelte';
  import InstancesPanel from '../lib/InstancesPanel.svelte';
  import { fade, fly } from 'svelte/transition';
  import { tick } from 'svelte';

  type Instance = {
    id: string;
    name: string;
    version: string;
    loader: string;
    loaderVersion: string | null;
    color: string;
    createdAt: number;
    gameDirectory: string;
    installed: boolean;
    lastPlayed: number | null;
    pinned: boolean;
    group: string | null;
  };

  type AccountKind = 'microsoft' | 'offline' | 'thirdparty';
  type AccountStatus = 'ready' | 'expired' | 'needslogin';

  type Account = {
    id: string;
    kind: AccountKind;
    name: string;
    uuid: string;
    provider: string | null;
    ownsJava: boolean;
    addedAt: number;
    status: AccountStatus;
  };

  type JavaRuntime = {
    path: string;
    major: number;
    version: string;
    architecture: string;
    vendor: string;
    manual: boolean;
  };

  type DownloadSources = {
    metadata: string;
    files: string;
    modrinth: string;
    curseforge: string;
  };

  type AppSnapshot = {
    dataDirectory: string;
    gameDirectory: string;
    selectedInstanceId: string | null;
    instances: Instance[];
    accounts: Account[];
    selectedAccountId: string | null;
    microsoftClientId: string;
    microsoftLoginReady: boolean;
    instanceGroups: { id: string; name: string; color: string }[];
    downloadSources: DownloadSources;
    javaDefaults: Record<string, string>;
    javaArguments: string[];
    autoMemory: boolean;
    memoryMb: number;
  };

  type VersionSummary = {
    id: string;
    kind: string;
    url: string;
    time: string;
    releaseTime: string;
  };

  type InstallProgress = {
    stage: string;
    done: number;
    total: number;
    message: string;
  };

  type AuthTab = 'microsoft' | 'offline' | 'thirdparty';

  type BeginLogin = {
    mode: 'browser' | 'device';
    sessionId: string;
    authUrl: string | null;
    userCode: string | null;
    verificationUri: string | null;
    expiresIn: number | null;
    interval: number | null;
  };

  type PollLogin = {
    state: 'pending' | 'slow' | 'done' | 'failed';
    message: string | null;
    snapshot: AppSnapshot | null;
  };

  let instances = $state<Instance[]>([]);
  let selectedId = $state<string | null>(null);
  let gameDirectory = $state('');
  let dataDirectory = $state('');
  let accounts = $state<Account[]>([]);
  let selectedAccountId = $state<string | null>(null);
  let microsoftClientId = $state('');
  let microsoftLoginReady = $state(false);
  let loaded = $state(false);
  let snapshotGroups = $state<{ id: string; name: string; color: string }[]>([]);
  let view = $state<'home' | 'resources' | 'instances'>('home');
  let chooserOpen = $state(false);
  let createOpen = $state(false);
  let settingsOpen = $state(false);
  let settingsTab = $state<'general' | 'download' | 'java' | 'about'>('general');
  const settingSections = [
    { key: 'general', label: '常规', hint: '存储位置' },
    { key: 'download', label: '下载', hint: '下载源' },
    { key: 'java', label: 'Java', hint: '运行时' },
    { key: 'about', label: '关于', hint: '版本信息' },
  ] as const;
  let javas = $state<JavaRuntime[]>([]);
  let javaScanning = $state(false);
  let javaPath = $state('');
  let javaDefaults = $state<Record<string, string>>({});
  let javaArguments = $state<string[]>([]);
  let autoMemory = $state(true);
  let memoryMb = $state(0);
  let argsDraft = $state('');
  let detectionOpen = $state(false);
  let detectionList = $state<JavaRuntime[]>([]);
  let detectionTarget = $state(25);
  let detectionBusy = $state(false);
  let accountOpen = $state(false);
  let accountPage = $state<'switch' | 'add'>('switch');
  let deleteTarget = $state<Instance | null>(null);
  let newName = $state('');
  let newVersion = $state('1.21.4');
  let newLoader = $state('原版');
  let newLoaderVersion = $state('');
  let nameTouched = $state(false);
  let versionTab = $state<'release' | 'snapshot' | 'ancient'>('release');
  let versionQuery = $state('');
  let nextGameDirectory = $state('');
  let sources = $state<DownloadSources>({ metadata: 'auto', files: 'auto', modrinth: 'auto', curseforge: 'auto' });
  let busy = $state(false);
  let notice = $state('');
  let noticeTimer: ReturnType<typeof setTimeout>;
  let versions = $state<VersionSummary[]>([]);
  let installProgress = $state<Record<string, InstallProgress>>({});
  let installTimer: ReturnType<typeof setInterval> | undefined;

  // 账户面板
  let authTab = $state<AuthTab>('microsoft');
  let clientIdDraft = $state('');
  let editingClientId = $state(false);
  let msPhase = $state<'idle' | 'prompt' | 'error'>('idle');
  let msPrompt = $state<BeginLogin | null>(null);
  let msSession = $state<string | null>(null);
  let msInterval = $state(5);
  let pollTimer: ReturnType<typeof setTimeout> | undefined;
  let offlineName = $state('');
  let tpServer = $state('');
  let tpUser = $state('');
  let tpPassword = $state('');
  let authError = $state('');
  let authBusy = $state(false);

  const selected = $derived(instances.find((instance) => instance.id === selectedId));
  const currentAccount = $derived(accounts.find((account) => account.id === selectedAccountId) ?? null);
  const releaseVersions = $derived(versions.filter((version) => version.kind === 'release').slice(0, 14));
  const snapshotVersions = $derived(versions.filter((version) => version.kind === 'snapshot').slice(0, 14));
  const ancientVersions = $derived(versions.filter((version) => version.kind === 'old_beta' || version.kind === 'old_alpha').slice(0, 14));
  const createVersions = $derived(
    versionTab === 'release' ? releaseVersions : versionTab === 'snapshot' ? snapshotVersions : ancientVersions
  );
  const filteredVersions = $derived(
    versionQuery.trim()
      ? createVersions.filter((version) => version.id.toLowerCase().includes(versionQuery.trim().toLowerCase()))
      : createVersions
  );
  const loaders = ['原版', 'Fabric', 'Forge', 'NeoForge', 'Quilt'];

  function loaderSupported(loader: string, version: string) {
    if (loader === '原版') return true;
    if (!/^\d+\.\d+/.test(version)) return false;
    const parts = version.split('.').map(Number);
    const minor = parts[1] ?? 0;
    const patch = parts[2] ?? 0;
    if (loader === 'Fabric' || loader === 'Quilt') return minor >= 14;
    if (loader === 'NeoForge') return minor > 20 || (minor === 20 && patch >= 2) || (minor === 1 && parts[0] === 47);
    return minor <= 21;
  }

  const autoName = $derived(
    newLoader === '原版' ? newVersion : `${newVersion} ${newLoader}${newLoaderVersion ? ` ${newLoaderVersion}` : ''}`
  );
  const selectedInstall = $derived(selectedId ? installProgress[selectedId] : undefined);

  function applySnapshot(snapshot: AppSnapshot) {
    instances = snapshot.instances;
    selectedId = snapshot.selectedInstanceId;
    gameDirectory = snapshot.gameDirectory;
    nextGameDirectory = snapshot.gameDirectory;
    dataDirectory = snapshot.dataDirectory;
    accounts = snapshot.accounts;
    selectedAccountId = snapshot.selectedAccountId;
    microsoftClientId = snapshot.microsoftClientId;
    microsoftLoginReady = snapshot.microsoftLoginReady;
    clientIdDraft = snapshot.microsoftClientId;
    snapshotGroups = snapshot.instanceGroups ?? [];
    sources = snapshot.downloadSources ?? sources;
    javaDefaults = snapshot.javaDefaults ?? {};
    javaArguments = snapshot.javaArguments ?? [];
    autoMemory = snapshot.autoMemory ?? true;
    memoryMb = snapshot.memoryMb ?? 0;
    argsDraft = javaArguments.join(' ');
    loaded = true;
  }

  onMount(async () => {
    try {
      applySnapshot(await invoke<AppSnapshot>('get_app_state'));
      versions = await invoke<VersionSummary[]>('list_versions');
    } catch (error) {
      showNotice(`无法读取启动器数据：${String(error)}`);
    }
  });

  function showNotice(message: string) {
    notice = message;
    clearTimeout(noticeTimer);
    noticeTimer = setTimeout(() => (notice = ''), 2600);
  }

  async function chooseInstance(id: string) {
    try {
      applySnapshot(await invoke<AppSnapshot>('select_instance', { id }));
      chooserOpen = false;
    } catch (error) {
      showNotice(String(error));
    }
  }

  async function createInstance(event: SubmitEvent) {
    event.preventDefault();
    const name = newName.trim();
    if (!name) return;
    busy = true;
    try {
      const snapshot = await invoke<AppSnapshot>('create_instance', {
        name,
        version: newVersion,
        loader: newLoader,
        loaderVersion: newLoader === '原版' ? null : newLoaderVersion
      });
      applySnapshot(snapshot);
      newName = '';
      newLoaderVersion = '';
      nameTouched = false;
      createOpen = false;
      if (snapshot.selectedInstanceId) startInstall(snapshot.selectedInstanceId);
      else showNotice('实例已保存到本机');
    } catch (error) {
      showNotice(String(error));
    } finally {
      busy = false;
    }
  }

  async function deleteInstance() {
    if (!deleteTarget) return;
    busy = true;
    try {
      applySnapshot(await invoke<AppSnapshot>('delete_instance', { id: deleteTarget.id }));
      showNotice('实例记录已删除；游戏文件已保留');
      deleteTarget = null;
    } catch (error) {
      showNotice(String(error));
    } finally {
      busy = false;
    }
  }

  async function saveJavaSettings() {
    try {
      const parsed = argsDraft.split(/\s+/).filter(Boolean);
      applySnapshot(
        await invoke<AppSnapshot>('save_java_settings', {
          javaArguments: parsed,
          autoMemory,
          memoryMb
        })
      );
      showNotice('Java 设置已保存');
    } catch (error) {
      showNotice(String(error));
    }
  }

  async function openDetection(major: number) {
    detectionTarget = major;
    detectionOpen = true;
    detectionBusy = true;
    detectionList = [];
    try {
      detectionList = await invoke<JavaRuntime[]>('discover_java', { deep: false });
    } catch (error) {
      showNotice(String(error));
    } finally {
      detectionBusy = false;
    }
  }

  async function pickDetected(runtime: JavaRuntime) {
    await setJavaDefault(detectionTarget, runtime.path);
    await checkJavaPath(detectionTarget);
    detectionOpen = false;
  }

  async function browseForJava(major: number) {
    const input = document.createElement('input');
    input.type = 'file';
    input.accept = '.exe,java';
    input.onchange = async () => {
      const file = input.files?.[0];
      if (!file) return;
      const path = (file as File & { path?: string }).path ?? file.name;
      await setJavaDefault(major, path);
      await checkJavaPath(major);
    };
    input.click();
  }

  async function scanJava(deep = false) {
    if (javaScanning) return;
    javaScanning = true;
    try {
      const found = await invoke<JavaRuntime[]>('discover_java', { deep });
      javas = found;
      for (const major of javaSlots) {
        const path = javaDefaults[String(major)] ?? found.find((item) => item.major === major)?.path;
        if (!path) continue;
        const detected = await invoke<number>('validate_java', { path });
        javaValid[major] = detected === major;
      }
    } catch (error) {
      showNotice(String(error));
    } finally {
      javaScanning = false;
    }
  }

  async function addManualJava() {
    if (!javaPath.trim()) return;
    try {
      const runtime = await invoke<JavaRuntime>('add_java', { path: javaPath.trim() });
      javas = [runtime, ...javas.filter((item) => item.path !== runtime.path)];
      javaPath = '';
      showNotice(`已添加 Java ${runtime.major}`);
    } catch (error) {
      showNotice(String(error));
    }
  }

  async function setJavaDefault(major: number, path: string) {
    try {
      applySnapshot(await invoke<AppSnapshot>('set_java_default', { major, path }));
      showNotice(`Java ${major} 已设为默认`);
    } catch (error) {
      showNotice(String(error));
    }
  }

  const javaSlots = [25, 21, 17, 8];
  const javaValid = $state<Record<number, boolean>>({});

  function javaPathFor(major: number): string {
    const chosen = javaDefaults[String(major)];
    if (chosen) return chosen;
    return javas.find((item) => item.major === major)?.path ?? '';
  }

  async function checkJavaPath(major: number) {
    const path = javaPathFor(major);
    if (!path.trim()) return;
    try {
      const found = await invoke<number>('validate_java', { path });
      javaValid[major] = found === major;
      if (found !== major) showNotice(`这个路径是 Java ${found}，不是 Java ${major}`);
    } catch (error) {
      javaValid[major] = false;
      showNotice(String(error));
    }
  }

  async function saveJavaSlot(major: number, event: Event) {
    const path = (event.target as HTMLInputElement).value.trim();
    if (!path) {
      try {
        applySnapshot(await invoke<AppSnapshot>('clear_java_default', { major }));
        javaValid[major] = false;
      } catch (error) {
        showNotice(String(error));
      }
      return;
    }
    await setJavaDefault(major, path);
    await checkJavaPath(major);
  }


  async function saveSources() {
    try {
      applySnapshot(await invoke<AppSnapshot>('set_download_sources', {
        metadata: sources.metadata,
        files: sources.files,
        modrinth: sources.modrinth,
        curseforge: sources.curseforge
      }));
      showNotice('下载源已保存');
    } catch (error) {
      showNotice(String(error));
    }
  }

  async function saveGameDirectory(event: SubmitEvent) {
    event.preventDefault();
    busy = true;
    try {
      applySnapshot(await invoke<AppSnapshot>('set_game_directory', { path: nextGameDirectory }));
      settingsOpen = false;
      showNotice('游戏目录已保存');
    } catch (error) {
      showNotice(String(error));
    } finally {
      busy = false;
    }
  }

  function watchInstall(id: string) {
    clearInterval(installTimer);
    installTimer = setInterval(async () => {
      try {
        const result = await invoke<InstallProgress | null>('get_install_progress', { id });
        if (!result) {
          clearInterval(installTimer);
          return;
        }
        installProgress = { ...installProgress, [id]: result };
        if (result.stage === 'done' || result.stage === 'failed') {
          clearInterval(installTimer);
          if (result.stage === 'done') {
            applySnapshot(await invoke<AppSnapshot>('get_app_state'));
            showNotice('游戏安装完成');
          } else {
            showNotice(result.message || '安装失败');
          }
        }
      } catch (error) {
        clearInterval(installTimer);
        showNotice(String(error));
      }
    }, 700);
  }

  async function startInstall(id: string) {
    try {
      const progress = await invoke<InstallProgress>('start_install', { id });
      installProgress = { ...installProgress, [id]: progress };
      watchInstall(id);
      showNotice('开始安装游戏');
    } catch (error) {
      showNotice(String(error));
    }
  }

  async function cancelInstall() {
    if (!selectedId) return;
    try {
      await invoke('cancel_install', { id: selectedId });
      showNotice('已请求取消安装');
    } catch (error) {
      showNotice(String(error));
    }
  }

  async function startGame() {
    if (!selected) {
      createOpen = true;
      return;
    }
    if (!currentAccount) {
      openAccounts();
      showNotice('先登录一个账户再启动游戏');
      return;
    }
    showNotice('实例已就绪；版本安装与启动流程留待下一阶段接入');
    if (selectedId) {
      try { await invoke('mark_instance_played', { id: selectedId }); applySnapshot(await invoke<AppSnapshot>('get_app_state')); } catch {}
    }
  }

  // 账户

  const kindLabel: Record<AccountKind, string> = {
    microsoft: '微软正版',
    offline: '离线档案',
    thirdparty: '第三方认证'
  };

  function statusLabel(account: Account) {
    if (account.status === 'expired') return '需要刷新';
    if (account.status === 'needslogin') return '需要重新登录';
    return account.kind === 'microsoft' ? '正版可用' : '可用';
  }




  function shortUuid(account: Account) {
    return `${account.uuid.slice(0, 8)}…${account.uuid.slice(-4)}`;
  }

  function openAccounts() {
    authError = '';
    accountPage = 'switch';
    accountOpen = true;
  }

  function openAddAccount() {
    authError = '';
    accountPage = 'add';
  }

  function openLibrary() {
    goView('instances');
  }

  function goView(next: 'home' | 'resources' | 'instances') {
    if (view === next) return;
    view = next;
  }

  let navCenter: HTMLElement | null = $state(null);
  let navIndicator = $state({ left: 0, width: 0 });
  let navReady = $state(false);

  function syncNavIndicator() {
    if (!navCenter) return;
    const active = navCenter.querySelector<HTMLElement>('.nav-pill.active');
    if (!active) return;
    navIndicator = { left: active.offsetLeft, width: active.offsetWidth };
  }

  $effect(() => {
    view;
    void tick().then(() => {
      syncNavIndicator();
      requestAnimationFrame(() => (navReady = true));
    });
    const onResize = () => syncNavIndicator();
    window.addEventListener('resize', onResize);
    return () => window.removeEventListener('resize', onResize);
  });

  function startWindowDrag(event: MouseEvent) {
    if (event.button !== 0) return;
    const target = event.target as HTMLElement | null;
    if (target?.closest('button, a, input, textarea, select, [role="button"]')) return;
    void getCurrentWindow().startDragging();
  }

  function windowDrag(node: HTMLElement) {
    node.addEventListener('mousedown', startWindowDrag);
    return {
      destroy() {
        node.removeEventListener('mousedown', startWindowDrag);
      }
    };
  }

  function closeAccounts() {
    accountOpen = false;
    accountPage = 'switch';
    cancelMicrosoft();
    authError = '';
  }

  function setTab(tab: AuthTab) {
    authTab = tab;
    authError = '';
  }

  async function chooseAccount(id: string) {
    try {
      applySnapshot(await invoke<AppSnapshot>('select_account', { id }));
      showNotice('已切换账户');
    } catch (error) {
      showNotice(String(error));
    }
  }

  async function removeAccount(account: Account) {
    try {
      applySnapshot(await invoke<AppSnapshot>('remove_account', { id: account.id }));
      showNotice(`已移除 ${account.name} 的登录记录`);
    } catch (error) {
      showNotice(String(error));
    }
  }

  async function saveClientId(event: SubmitEvent) {
    event.preventDefault();
    authBusy = true;
    authError = '';
    try {
      applySnapshot(await invoke<AppSnapshot>('set_microsoft_client_id', { clientId: clientIdDraft }));
      showNotice('应用 ID 已保存');
    } catch (error) {
      authError = String(error);
    } finally {
      authBusy = false;
    }
  }

  function cancelMicrosoft() {
    if (msSession) {
      invoke('cancel_microsoft_login', { sessionId: msSession }).catch(() => {});
    }
    clearTimeout(pollTimer);
    pollTimer = undefined;
    msSession = null;
    msPrompt = null;
    msPhase = 'idle';
  }

  async function startMicrosoft(prefer: 'browser' | 'device' = 'browser') {
    authBusy = true;
    authError = '';
    cancelMicrosoft();
    try {
      const prompt = await invoke<BeginLogin>('begin_microsoft_login', { prefer });
      msPrompt = prompt;
      msSession = prompt.sessionId;
      msInterval = prompt.interval ?? 2;
      msPhase = 'prompt';
      if (prompt.mode === 'browser' && prompt.authUrl) {
        await openUrl(prompt.authUrl).catch(() => {});
      }
      schedulePoll();
    } catch (error) {
      authError = String(error);
    } finally {
      authBusy = false;
    }
  }

  function schedulePoll() {
    clearTimeout(pollTimer);
    pollTimer = setTimeout(pollOnce, msInterval * 1000);
  }

  async function pollOnce() {
    if (!msSession) return;
    try {
      const result = await invoke<PollLogin>('poll_microsoft_login', { sessionId: msSession });
      if (result.state === 'pending') {
        schedulePoll();
        return;
      }
      if (result.state === 'slow') {
        msInterval += 5;
        schedulePoll();
        return;
      }
      if (result.state === 'done' && result.snapshot) {
        applySnapshot(result.snapshot);
        cancelMicrosoft();
        accountPage = 'switch';
        showNotice('微软账户已登录');
        return;
      }
      cancelMicrosoft();
      msPhase = 'error';
      authError = result.message ?? '登录没有完成，请重试';
    } catch (error) {
      cancelMicrosoft();
      msPhase = 'error';
      authError = String(error);
    }
  }

  async function copyCode() {
    if (!msPrompt?.userCode) return;
    try {
      await navigator.clipboard.writeText(msPrompt.userCode);
      showNotice('登录码已复制');
    } catch {
      showNotice('复制失败，请手动选中');
    }
  }

  async function openVerify() {
    const target = msPrompt?.authUrl ?? msPrompt?.verificationUri;
    if (!target) return;
    try {
      await openUrl(target);
    } catch (error) {
      showNotice(`无法打开浏览器：${String(error)}`);
    }
  }

  async function loginOffline(event: SubmitEvent) {
    event.preventDefault();
    authBusy = true;
    authError = '';
    try {
      applySnapshot(await invoke<AppSnapshot>('login_offline', { name: offlineName }));
      accountPage = 'switch';
      offlineName = '';
      showNotice('离线档案已创建');
    } catch (error) {
      authError = String(error);
    } finally {
      authBusy = false;
    }
  }

  async function loginThirdParty(event: SubmitEvent) {
    event.preventDefault();
    authBusy = true;
    authError = '';
    try {
      applySnapshot(
        await invoke<AppSnapshot>('login_third_party', {
          server: tpServer,
          username: tpUser,
          password: tpPassword
        })
      );
      tpPassword = '';
      accountPage = 'switch';
      showNotice('第三方账户已登录');
    } catch (error) {
      authError = String(error);
    } finally {
      authBusy = false;
    }
  }

  async function refreshAccount(account: Account) {
    authBusy = true;
    authError = '';
    try {
      applySnapshot(await invoke<AppSnapshot>('refresh_account', { id: account.id }));
      showNotice('登录状态已更新');
    } catch (error) {
      authError = String(error);
    } finally {
      authBusy = false;
    }
  }
</script>

<svelte:head>
  <title>mccsjs Launcher</title>
  <meta name="description" content="管理 Minecraft 游戏实例，继续你的世界。" />
</svelte:head>

<main class="launcher-shell">
  <header class="nav-shell" use:windowDrag>
    <div class="nav-segments">
      <div class="nav-seg nav-seg--left">
        <a class="nav-brand" href="#home" aria-label="mccsjs Launcher 主页" onclick={() => goView('home')}>
          <span class="brand-mark" aria-hidden="true"><i></i><i></i><i></i><i></i></span>
          <span class="nav-brand-name">MCL</span>
        </a>
      </div>

      <nav class="nav-seg nav-seg--center" aria-label="主导航" bind:this={navCenter}>
        <span class="nav-indicator" class:ready={navReady} style:left={`${navIndicator.left}px`} style:width={`${navIndicator.width}px`} aria-hidden="true"></span>
        <button class="nav-pill" class:active={view === 'home'} onclick={() => goView('home')}>
          <Icon name="house" />
          <span>主页</span>
        </button>
        <button class="nav-pill" class:active={view === 'instances'} onclick={openLibrary}>
          <Icon name="grid-3x3" />
          <span>实例库</span>
        </button>
        <button class="nav-pill" class:active={view === 'resources'} onclick={() => goView('resources')}>
          <Icon name="list" />
          <span>资源</span>
        </button>
      </nav>

      <div class="nav-seg nav-seg--right">
        <button class="nav-icon-button" aria-label="设置" title="设置" onclick={() => { nextGameDirectory = gameDirectory; settingsOpen = true; }}>
          <Icon name="settings" />
        </button>
        <button class="nav-profile" onclick={openAccounts} aria-haspopup="dialog" aria-label="账户与登录">
          {#if currentAccount}<PlayerAvatar accountId={currentAccount.id} name={currentAccount.name} size={26} />{:else}<span class="nav-avatar">M</span>{/if}
          <span class="nav-profile-copy">
            <b>{currentAccount?.name ?? '未登录'}</b>
            <small>{currentAccount ? kindLabel[currentAccount.kind] : '添加账户'}</small>
          </span>
        </button>
        <div class="window-controls">
          <button class="window-control" aria-label="最小化" onclick={() => getCurrentWindow().minimize()}>
            <svg viewBox="0 0 12 12" aria-hidden="true"><path d="M2.5 6h7"/></svg>
          </button>
          <button class="window-control" aria-label="最大化" onclick={() => getCurrentWindow().toggleMaximize()}>
            <svg viewBox="0 0 12 12" aria-hidden="true"><rect x="2.6" y="2.6" width="6.8" height="6.8" rx="1.2"/></svg>
          </button>
          <button class="window-control close" aria-label="关闭" onclick={() => getCurrentWindow().close()}>
            <svg viewBox="0 0 12 12" aria-hidden="true"><path d="m3.2 3.2 5.6 5.6M8.8 3.2 3.2 8.8"/></svg>
          </button>
        </div>
      </div>
    </div>
  </header>

  <section class="main-panel" id="home">

    {#if view === 'resources'}
      <div class="content-scroll resource-scroll" in:fly|local={{ y: 12, duration: 220 }}>
        <ResourcePanel instances={instances} instanceId={selectedId} />
      </div>
    {:else if view === 'instances'}
      <div class="content-scroll" in:fly|local={{ y: 12, duration: 220 }}>
        <InstancesPanel
          instances={instances}
          groups={snapshotGroups}
          selectedId={selectedId}
          onSelect={(id) => chooseInstance(id)}
          onCreate={() => { view = 'home'; createOpen = true; }}
          onSnapshot={(snapshot) => applySnapshot(snapshot as AppSnapshot)}
          onBack={() => (view = 'home')}
        />
      </div>
    {:else}
    <div class="content-scroll" in:fly|local={{ y: 12, duration: 220 }}>
      <section class="welcome-row" aria-label="欢迎信息">
        <div>
          <p class="eyebrow"><span class="eyebrow-line"></span>你的方块世界</p>
          <h1>世界，<em>等你回来。</em></h1>
          <p class="welcome-copy">从上次离开的地方继续，或者整理好行囊，开启新的旅程。</p>
        </div>
        <div class="date-note"><Icon name="sun" class="sun-icon" /><span>每个世界<br /><b>都有下一章</b></span></div>
      </section>

      <section class="world-stage" aria-label="当前实例预览">
        <div class="stage-copy">
          <div class="stage-tag"><span class="tiny-square"></span>{selected ? (selected.installed ? '实例已安装' : '待安装游戏') : '还没有实例'}</div>
          <p class="stage-version">{selected ? `${selected.version}  /  ${selected.loader}` : '准备好开始新世界'}</p>
          <h2>{selected?.name ?? '尚无实例'}</h2>
          <p class="stage-caption">{selected ? (selected.installed ? '游戏文件已就绪，可以启动。' : '实例已保存到本机，游戏文件尚未安装。') : '创建第一个实例，选择游戏版本与加载器。'}</p>
          {#if selectedInstall && selectedInstall.stage !== 'done' && selectedInstall.stage !== 'failed'}
            <p class="stage-progress">
              {selectedInstall.stage}{#if selectedInstall.total > 0} · {selectedInstall.done}/{selectedInstall.total}{/if}
            </p>
            <div class="install-bar"><span style={`--fill:${selectedInstall.total ? Math.min(100, Math.round(selectedInstall.done / selectedInstall.total * 100)) : 6}%`}></span></div>
            <button class="inline-action" onclick={cancelInstall}>取消安装</button>
          {/if}
        </div>
        <div class="map-art" aria-hidden="true">
          <svg class="contours" viewBox="0 0 560 330" preserveAspectRatio="xMidYMid slice">
            <path d="M-30 264c67-16 87-75 160-76 77-1 85 61 164 37 65-20 72-109 171-99 54 6 80 45 118 37" />
            <path d="M-27 282c76-16 100-86 165-85 67 1 90 64 172 39 74-22 83-116 183-105 48 5 73 38 116 33" />
            <path d="M-22 303c88-20 106-91 173-93 61-2 99 66 177 40 78-26 90-122 191-110 43 5 70 34 108 29" />
            <path d="M-8 324c78-29 98-106 168-112 73-6 105 67 191 42 88-26 94-129 198-117 42 5 67 33 102 29" />
            <path d="M55 0c5 52 46 69 29 124-18 58-93 60-84 131" />
            <path d="M82-9c5 50 43 76 28 128-16 53-85 62-78 125" />
            <path d="M455-15c-8 60-70 74-54 133 14 51 74 60 63 114" />
            <path d="M481-5c-7 53-59 74-45 128 14 51 69 61 58 111" />
          </svg>
          <div class="map-grid"></div>
          <div class="terrain terrain-one"></div><div class="terrain terrain-two"></div><div class="terrain terrain-three"></div>
          <div class="lake"></div>
          <div class="map-marker"><span></span></div>
          <div class="map-label label-north">白桦林</div>
          <div class="map-label label-east">河谷营地</div>
          <div class="map-coordinates">X 248 <i>·</i> Z 031</div>
          <div class="map-compass"><span>N</span><svg viewBox="0 0 20 20"><path d="m10 2 2.2 6.1L18 10l-5.8 1.9L10 18l-2.2-6.1L2 10l5.8-1.9z"/><circle cx="10" cy="10" r="1.2"/></svg></div>
          <div class="map-scale"><span></span><small>250 m</small></div>
        </div>
        <div class="stage-footer"><span class="footer-pin"><svg viewBox="0 0 24 24" aria-hidden="true"><path d="M16 3 8 5v6l-3 3v2h14v-2l-3-3z"/><path d="m12 16-1 5"/></svg></span><span>实例目录</span><b>{selected?.gameDirectory ?? gameDirectory}</b></div>
      </section>

      <section class="quick-row">
          <div class="section-heading"><div><h3>旅程概览</h3><p>最近的世界与准备状态</p></div><button class="text-button" onclick={() => goView('instances')}>查看实例库 <span aria-hidden="true">↗</span></button></div>
        <div class="quick-stats">
          <div class="stat-block"><span class="stat-icon green"><svg viewBox="0 0 24 24" aria-hidden="true"><path d="M4 19.5V7l8-4 8 4v12.5l-8 4z"/><path d="m4 7 8 4 8-4M12 11v12"/></svg></span><span><small>已准备实例</small><b>{instances.length}<i> 个</i></b></span></div>
          <div class="stat-divider"></div>
          <div class="stat-block"><span class="stat-icon blue"><svg viewBox="0 0 24 24" aria-hidden="true"><path d="M12 3v18M3 12h18M5.6 5.6l12.8 12.8m0-12.8L5.6 18.4"/><circle cx="12" cy="12" r="3"/></svg></span><span><small>当前版本</small><b>{selected?.version ?? '—'}<i> Java 版</i></b></span></div>
          <div class="stat-divider"></div>
          <div class="stat-block"><span class="stat-icon amber"><svg viewBox="0 0 24 24" aria-hidden="true"><path d="M12 3v18M3 12h18"/><path d="m5 5 14 14m0-14L5 19"/></svg></span><span><small>磁盘存储</small><b>本地 JSON<i> · 无云同步</i></b></span></div>
        </div>
      </section>
    </div>
    {/if}

    {#if view === 'home'}
    <footer class="launch-dock" in:fly|local={{ y: 24, duration: 240 }} out:fade|local={{ duration: 120 }}>
      <div class="active-world">
        <div class="world-swatch" style={`--swatch:${selected?.color ?? '#adb0b3'}`} aria-hidden="true"><span></span><i></i></div>
        <div class="world-meta"><small>当前实例</small><b>{selected?.name ?? '未选择实例'}</b></div>
        {#if instances.length > 0}
          <div class="switcher-wrap">
            <button class:open={chooserOpen} class="switcher-button" aria-label="切换实例" aria-haspopup="listbox" aria-expanded={chooserOpen} onclick={() => (chooserOpen = !chooserOpen)}>
              <Icon name="chevron-down" />
            </button>
            {#if chooserOpen}
              <div class="instance-menu" role="listbox" aria-label="选择实例">
                <div class="menu-heading"><span>选择实例</span><small>{instances.length} 个</small></div>
                {#each instances as instance (instance.id)}
                  <div class="instance-row">
                    <button class:chosen={instance.id === selectedId} class="instance-option" role="option" aria-selected={instance.id === selectedId} onclick={() => chooseInstance(instance.id)}>
                      <span class="option-swatch" style={`--swatch:${instance.color}`}><i></i></span>
                      <span class="option-copy"><b>{instance.name}</b><small>{instance.version} · {instance.loader} · {installProgress[instance.id]?.stage ?? (instance.installed ? '已安装' : '待安装')}</small></span>
                      {#if instance.id === selectedId}<Icon name="check" class="check-icon" />{/if}
                    </button>
                    {#if !instance.installed && !installProgress[instance.id]}
                      <button class="install-mini" aria-label={`安装 ${instance.name}`} title="安装游戏" onclick={() => { chooserOpen = false; startInstall(instance.id); }}>↓</button>
                    {/if}
                    <button class="delete-instance" aria-label={`删除${instance.name}`} onclick={() => { deleteTarget = instance; chooserOpen = false; }}>×</button>
                  </div>
                {/each}
                <div class="menu-divider"></div>
                <button class="new-instance-link" onclick={() => { chooserOpen = false; createOpen = true; }}><span class="plus-icon" aria-hidden="true"></span>创建新实例</button>
              </div>
            {/if}
          </div>
        {/if}
      </div>

      <div class="dock-separator"></div>
      <div class="launch-actions">
        <button class="launch-button" disabled={!loaded || busy} onclick={instances.length ? startGame : () => (createOpen = true)}>
          <span class="play-symbol" aria-hidden="true"><Icon name="play" /></span>
          <span class="launch-label">{instances.length ? (selectedInstall && selectedInstall.stage !== 'done' && selectedInstall.stage !== 'failed' ? '安装中' : selected?.installed ? '开始游戏' : '游戏未安装') : '创建实例'}<small>{instances.length ? (selected?.installed ? '启动所选世界' : '待接入版本安装') : '准备你的第一个世界'}</small></span>
          <span class="launch-key">↵</span>
        </button>
      </div>
    </footer>
    {/if}
  </section>

  {#if createOpen}
    <div class="modal-backdrop" role="presentation" onclick={(event) => { if (event.target === event.currentTarget) createOpen = false; }} onkeydown={(event) => { if (event.key === 'Escape') createOpen = false; }}>
      <div class="create-dialog create-wizard" role="dialog" aria-modal="true" aria-labelledby="create-title" tabindex="-1">
        <button class="dialog-close" aria-label="关闭" onclick={() => (createOpen = false)}>×</button>
        <p class="eyebrow">新建旅程</p>
        <h2 id="create-title">创建实例</h2>
        <p class="dialog-copy">选择游戏版本和加载器，实例会立即下载原版与加载器</p>

        <form onsubmit={createInstance}>
          <div class="wizard-section">
            <div class="wizard-label">游戏版本</div>
            <div class="version-tabs" role="tablist">
              <button type="button" class:active={versionTab === 'release'} onclick={() => { versionTab = 'release'; versionQuery = ''; newVersion = releaseVersions[0]?.id ?? newVersion; }}>正式版 <span>{versions.filter((v) => v.kind === 'release').length}</span></button>
              <button type="button" class:active={versionTab === 'snapshot'} onclick={() => { versionTab = 'snapshot'; versionQuery = ''; newVersion = snapshotVersions[0]?.id ?? newVersion; }}>快照 <span>{versions.filter((v) => v.kind === 'snapshot').length}</span></button>
              <button type="button" class:active={versionTab === 'ancient'} onclick={() => { versionTab = 'ancient'; versionQuery = ''; newVersion = ancientVersions[0]?.id ?? newVersion; }}>远古版 <span>{ancientVersions.length}</span></button>
            </div>
            <input class="version-search" bind:value={versionQuery} placeholder="搜索版本号" aria-label="搜索版本" spellcheck="false" />
            <div class="version-list" role="listbox" aria-label="版本列表">
              {#each filteredVersions as version (version.id)}
                <button type="button" class:active={newVersion === version.id} onclick={() => (newVersion = version.id)}>{version.id}</button>
              {/each}
              {#if filteredVersions.length === 0}<span class="version-none">没有匹配的版本</span>{/if}
            </div>
          </div>

          <div class="wizard-section">
            <div class="wizard-label">模组加载器</div>
            <div class="loader-grid">
              {#each loaders as loader}
                <button
                  type="button"
                  class:active={newLoader === loader}
                  disabled={!loaderSupported(loader, newVersion)}
                  title={loaderSupported(loader, newVersion) ? '' : '这个版本不支持该加载器'}
                  onclick={() => { newLoader = loader; if (loader === '原版') newLoaderVersion = ''; }}
                >{loader}</button>
              {/each}
            </div>
            {#if newLoader !== '原版'}
              <label for="loader-version" class="sub-label">加载器版本（留空自动选择）</label>
              <input id="loader-version" bind:value={newLoaderVersion} placeholder="例如：0.16.10" spellcheck="false" />
            {/if}
          </div>

          <div class="wizard-section">
            <label for="instance-name">实例名称（可留空自动生成）</label>
            <input id="instance-name" bind:value={newName} maxlength="48" placeholder={autoName} oninput={() => (nameTouched = true)} />
            <p class="wizard-hint">Java 运行时与内存会自动选择，后续可在实例设置里调整</p>
          </div>

          <button class="dialog-submit" type="submit" disabled={!newVersion || !loaderSupported(newLoader, newVersion) || busy}>
            {busy ? '正在创建…' : '创建并安装'} <span>→</span>
          </button>
        </form>
      </div>
    </div>
  {/if}

  {#if settingsOpen}
    <div class="modal-backdrop" role="presentation" onclick={(event) => { if (event.target === event.currentTarget) settingsOpen = false; }}>
      <div class="settings-shell" role="dialog" aria-modal="true" aria-labelledby="settings-title" tabindex="-1">
        <aside class="settings-side">
          <div class="settings-side-title">设置</div>
          <div class="settings-nav" role="list">
            {#each settingSections as item (item.key)}
              <button class:active={settingsTab === item.key} onclick={() => { settingsTab = item.key; if (item.key === 'java' && javas.length === 0) scanJava(); }}>
                <b>{item.label}</b><small>{item.hint}</small>
              </button>
            {/each}
          </div>
          <div class="settings-side-foot">改动即时保存</div>
        </aside>
        <div class="settings-main">
          <header class="settings-head">
            <div><span>本机设置</span><h2 id="settings-title">{settingSections.find((item) => item.key === settingsTab)?.label}</h2></div>
            <button class="dialog-close" aria-label="关闭" onclick={() => (settingsOpen = false)}>×</button>
          </header>
          <div class="settings-body">
            {#if settingsTab === 'general'}
              <section class="settings-panel">
                <h3>存储位置</h3>
                <p>新建实例会放在此目录的 instances 子目录中。已有实例不会被移动。</p>
                <form class="settings-form" onsubmit={saveGameDirectory}>
                  <label for="game-directory">游戏目录</label>
                  <input id="game-directory" bind:value={nextGameDirectory} spellcheck="false" />
                  <p class="directory-note">启动器配置：{dataDirectory}</p>
                  <button class="dialog-submit" type="submit" disabled={!nextGameDirectory.trim() || busy}>{busy ? '正在保存…' : '保存目录'} <span>→</span></button>
                </form>
              </section>
            {:else if settingsTab === 'download'}
              <section class="settings-panel">
                <h3>下载源</h3>
                <p>自动模式在中文环境下优先使用社区镜像，其他环境走官方源</p>
                <div class="source-settings">
                  {#each [{ key: 'metadata', label: '元数据' }, { key: 'files', label: '游戏文件' }, { key: 'modrinth', label: 'Modrinth' }, { key: 'curseforge', label: 'CurseForge' }] as item}
                    <div class="source-row">
                      <label for={`source-${item.key}`}>{item.label}</label>
                      <select
                        id={`source-${item.key}`}
                        value={sources[item.key as keyof DownloadSources]}
                        onchange={(event) => { sources = { ...sources, [item.key]: (event.target as HTMLSelectElement).value }; saveSources(); }}
                      >
                        <option value="auto">自动</option>
                        <option value="official_preferred">优先官方</option>
                        <option value="mirror_preferred">优先镜像</option>
                        <option value="official_only">仅官方源</option>
                      </select>
                    </div>
                  {/each}
                </div>
              </section>
            {:else if settingsTab === 'java'}
              <section class="settings-panel java-panel">
                <h3>Java 与性能</h3>
                {#each javaSlots as major (major)}
                  {@const path = javaPathFor(major)}
                  <div class="java-slot">
                    <h4>Java {major} 位置</h4>
                    <div class="java-slot-row">
                      <input
                        value={path}
                        placeholder={`/path/to/java${major}`}
                        spellcheck="false"
                        onchange={(event) => saveJavaSlot(major, event)}
                      />
                      <span class="java-state" class:ok={javaValid[major]} class:bad={path && javaValid[major] === false} title={javaValid[major] === false ? '检测未通过' : ''}>
                        {javaValid[major] === true ? '✓' : javaValid[major] === false ? '×' : ''}
                      </span>
                    </div>
                    <div class="java-slot-actions">
                      <button disabled onclick={() => showNotice('Java 自动安装还没接入')}>↓ 安装推荐版本</button>
                      <button onclick={() => openDetection(major)}>⌕ 检测</button>
                      <button onclick={() => browseForJava(major)}>▢ 浏览</button>
                    </div>
                  </div>
                {/each}

                <div class="java-toolbar">
                  <button onclick={() => scanJava(false)} disabled={javaScanning}>⌕ 查找 Java</button>
                  <button onclick={() => scanJava(true)} disabled={javaScanning}>◎ 强力查找</button>
                  <button onclick={() => document.getElementById('java-manual')?.focus()}>＋ 手动添加</button>
                  <button disabled onclick={() => showNotice('Java 下载还没接入')}>↓ 下载 Java</button>
                  <button disabled onclick={() => showNotice('已安装列表还没接入')}>▤ 查看已安装</button>
                </div>
                <div class="java-manual-add">
                  <input id="java-manual" bind:value={javaPath} placeholder="手动填写 Java 可执行文件路径" spellcheck="false" />
                  <button onclick={addManualJava} disabled={!javaPath.trim()}>添加</button>
                </div>

                <div class="java-perf">
                  <h4>内存分配</h4>
                  <label class="java-check"><input type="checkbox" bind:checked={autoMemory} /> 启动器自动分配内存</label>
                  {#if !autoMemory}
                    <div class="java-slider">
                      <input type="range" min="512" max="16384" step="64" bind:value={memoryMb} />
                      <span>{memoryMb || 1024} MB</span>
                    </div>
                  {/if}
                  <p>自动模式按本机内存和模组数量分配，最少保留 512 MB 给系统</p>
                </div>

                <div class="java-perf">
                  <h4>Java 参数</h4>
                  <input bind:value={argsDraft} placeholder="-Xmx2G -Dfile.encoding=UTF-8" spellcheck="false" />
                  <div class="java-presets">
                    <button onclick={() => { argsDraft = '-XX:+UseG1GC -XX:+ParallelRefProcEnabled'; saveJavaSettings(); }}>G1GC</button>
                    <button onclick={() => { argsDraft = '-XX:+UseZGC'; saveJavaSettings(); }}>ZGC</button>
                    <button onclick={() => { argsDraft = ''; saveJavaSettings(); }}>清空</button>
                  </div>
                  <button class="java-save" onclick={saveJavaSettings}>保存设置</button>
                </div>
              </section>
            {:else}
              <section class="settings-panel">
                <h3>mccsjs Launcher</h3>
                <p>轻量、开源、数据全部留在本地的 Minecraft Java 版启动器</p>
                <div class="about-row"><span>版本</span><b>0.1.0</b></div>
                <div class="about-row"><span>技术栈</span><b>Tauri 2 · Rust · Svelte 5</b></div>
                <div class="about-row"><span>许可</span><b>GPL-3.0-only</b></div>
                <div class="about-row"><span>配置目录</span><b>{dataDirectory}</b></div>
              </section>
            {/if}
          </div>
        </div>
      </div>
    </div>
  {/if}

  {#if deleteTarget}
    <div class="modal-backdrop" role="presentation" onclick={(event) => { if (event.target === event.currentTarget) deleteTarget = null; }}>
      <div class="create-dialog delete-dialog" role="alertdialog" aria-modal="true" aria-labelledby="delete-title" aria-describedby="delete-description" tabindex="-1">
        <button class="dialog-close" aria-label="取消删除" onclick={() => (deleteTarget = null)}>×</button>
        <p class="eyebrow">删除实例记录</p>
        <h2 id="delete-title">删除「{deleteTarget.name}」？</h2>
        <p class="dialog-copy" id="delete-description">只会移除启动器里的实例记录。游戏文件、模组和存档都会保留在磁盘上。</p>
        <div class="dialog-actions"><button class="cancel-button" onclick={() => (deleteTarget = null)}>取消</button><button class="danger-button" disabled={busy} onclick={deleteInstance}>{busy ? '正在删除…' : '删除记录'}</button></div>
      </div>
    </div>
  {/if}

  {#if accountOpen}
    <div class="modal-backdrop" role="presentation" onclick={(event) => { if (event.target === event.currentTarget) closeAccounts(); }}>
      <div class="create-dialog account-dialog" role="dialog" aria-modal="true" aria-labelledby="account-title" tabindex="-1">
        <button class="dialog-close" aria-label="关闭" onclick={closeAccounts}>×</button>
        <p class="eyebrow">账户</p>
        <h2 id="account-title">{accountPage === 'switch' ? '切换账户' : '添加账户'}</h2>

        {#if accountPage === 'switch'}
        {#if currentAccount}
          <div class="current-account">
            <PlayerAvatar accountId={currentAccount.id} name={currentAccount.name} large />
            <div class="account-id">
              <b>{currentAccount.name}</b>
              <small>{kindLabel[currentAccount.kind]}{currentAccount.provider ? ` · ${currentAccount.provider}` : ` · ${shortUuid(currentAccount)}`}</small>
            </div>
            <span class="account-state" class:weak={currentAccount.status !== 'ready'}>{statusLabel(currentAccount)}</span>
          </div>
          {#if currentAccount.status !== 'ready' && currentAccount.kind !== 'offline'}
            <button class="inline-action" onclick={() => refreshAccount(currentAccount!)} disabled={authBusy}>{authBusy ? '正在刷新…' : '刷新登录状态'}</button>
          {/if}
        {:else}
          <p class="dialog-copy">还没有登录，选一种方式添加身份，之后主页左下角会显示当前账户</p>
        {/if}

        <div class="account-list" role="list">
            {#each accounts as account (account.id)}
              <div class="account-row" role="listitem">
                <button class:chosen={account.id === selectedAccountId} class="account-option" onclick={() => chooseAccount(account.id)}>
                  <PlayerAvatar accountId={account.id} name={account.name} />
                  <span class="account-id"><b>{account.name}</b><small>{kindLabel[account.kind]}</small></span>
                  {#if account.id === selectedAccountId}<Icon name="check" class="check-icon" />{/if}
                </button>
                <button class="account-remove" aria-label={`移除 ${account.name}`} onclick={() => removeAccount(account)}>×</button>
              </div>
            {/each}
        </div>

        <div class="account-foot">
          <button class="dialog-submit wide" onclick={openAddAccount}>添加账号 <span>→</span></button>
        </div>
        {:else}
        <button class="link-button account-back" onclick={() => { authError = ''; accountPage = 'switch'; }}>← 返回账户列表</button>
        <div class="auth-tabs" role="tablist" aria-label="登录方式">
          <button role="tab" aria-selected={authTab === 'microsoft'} class:active={authTab === 'microsoft'} onclick={() => setTab('microsoft')}>微软正版</button>
          <button role="tab" aria-selected={authTab === 'offline'} class:active={authTab === 'offline'} onclick={() => setTab('offline')}>离线档案</button>
          <button role="tab" aria-selected={authTab === 'thirdparty'} class:active={authTab === 'thirdparty'} onclick={() => setTab('thirdparty')}>第三方认证</button>
        </div>

        {#if authTab === 'microsoft'}
          {#if !microsoftLoginReady || editingClientId}
            <p class="auth-note">先在 Azure 门户注册一个应用，平台选移动和桌面应用，允许公共客户端流，再把应用 ID 填在这里</p>
            <form class="auth-form" onsubmit={saveClientId}>
              <label for="client-id">应用 ID</label>
              <input id="client-id" bind:value={clientIdDraft} spellcheck="false" placeholder="00000000-0000-0000-0000-000000000000" />
              <button class="dialog-submit" type="submit" disabled={authBusy}>{authBusy ? '正在保存…' : '保存'} <span>→</span></button>
            </form>
            {#if microsoftLoginReady}
              <button class="link-button" onclick={() => { editingClientId = false; clientIdDraft = microsoftClientId; }}>取消修改</button>
            {/if}
          {:else if msPhase === 'prompt' && msPrompt}
            {#if msPrompt.mode === 'browser'}
              <p class="auth-note">已在浏览器打开微软授权页，完成登录后会自动回到启动器</p>
              <div class="device-actions">
                <button class="ghost-button" onclick={openVerify}>重新打开授权页</button>
                <span class="waiting"><span class="spinner" aria-hidden="true"></span>等待授权…</span>
              </div>
              <button class="link-button" onclick={() => startMicrosoft('device')}>浏览器没反应？改用登录码</button>
            {:else}
              <p class="auth-note">在浏览器里打开下面的地址，输入这串登录码完成授权</p>
              <div class="code-box">
                <b>{msPrompt.userCode}</b>
                <button onclick={copyCode}>复制</button>
              </div>
              <div class="device-actions">
                <button class="ghost-button" onclick={openVerify}>打开授权页面</button>
                <span class="waiting"><span class="spinner" aria-hidden="true"></span>等待授权…</span>
              </div>
            {/if}
            <button class="link-button" onclick={() => { cancelMicrosoft(); authError = ''; }}>取消登录</button>
          {:else}
            <p class="auth-note">登录会依次经过 Xbox Live 与 Minecraft 服务，确认拥有 Java 版才标记为可用</p>
            <button class="dialog-submit wide" onclick={() => startMicrosoft()} disabled={authBusy}>
              {authBusy ? '正在申请登录码…' : '使用微软账户登录'} <span>→</span>
            </button>
            {#if microsoftClientId}
              <button class="link-button" onclick={() => { editingClientId = true; clientIdDraft = microsoftClientId; }}>使用自己的应用 ID</button>
            {/if}
          {/if}
        {:else if authTab === 'offline'}
          <p class="auth-note">离线档案只在本机生成身份，能进单机与离线服务器，不能进需要正版验证的服务器</p>
          <form class="auth-form" onsubmit={loginOffline}>
            <label for="offline-name">游戏名</label>
            <input id="offline-name" bind:value={offlineName} maxlength="16" spellcheck="false" placeholder="3–16 位字母、数字或下划线" />
            <button class="dialog-submit" type="submit" disabled={authBusy || offlineName.trim().length < 3}>{authBusy ? '正在创建…' : '创建离线档案'} <span>→</span></button>
          </form>
        {:else}
          <p class="auth-note">填写兼容 Authlib-Injector 的认证服务器地址，密码只用于这一次请求，不会保存</p>
          <form class="auth-form" onsubmit={loginThirdParty}>
            <label for="tp-server">认证服务器</label>
            <input id="tp-server" bind:value={tpServer} spellcheck="false" placeholder="https://example.com/api/yggdrasil" />
            <label for="tp-user">账号</label>
            <input id="tp-user" bind:value={tpUser} spellcheck="false" autocomplete="username" />
            <label for="tp-pass">密码</label>
            <input id="tp-pass" type="password" bind:value={tpPassword} autocomplete="current-password" />
            <button class="dialog-submit" type="submit" disabled={authBusy || !tpServer.trim() || !tpUser.trim() || !tpPassword}>{authBusy ? '正在登录…' : '登录'} <span>→</span></button>
          </form>
        {/if}

        {#if authError}<p class="auth-error" role="alert">{authError}</p>{/if}
        {/if}
      </div>
    </div>
  {/if}

  {#if detectionOpen}
    <div class="modal-backdrop" role="presentation" onclick={(event) => { if (event.target === event.currentTarget) detectionOpen = false; }}>
      <div class="create-dialog detection-dialog" role="dialog" aria-modal="true" aria-labelledby="detection-title" tabindex="-1">
        <button class="dialog-close" aria-label="关闭" onclick={() => (detectionOpen = false)}>×</button>
        <p class="eyebrow">Java {detectionTarget}</p>
        <h2 id="detection-title">检测结果</h2>
        {#if detectionBusy}
          <p class="dialog-copy">正在扫描本机 Java…</p>
        {:else if detectionList.length === 0}
          <p class="dialog-copy">没有找到 Java {detectionTarget}，可以手动添加</p>
        {:else}
          <div class="detection-list" role="list">
            {#each detectionList.filter((item) => item.major === detectionTarget) as runtime (runtime.path)}
              <button class="detection-row" onclick={() => pickDetected(runtime)}>
                <span><b>{runtime.vendor}</b> {runtime.version}</span>
                <small>{runtime.path}</small>
              </button>
            {/each}
          </div>
        {/if}
      </div>
    </div>
  {/if}

  {#if notice}<div class="toast" role="status"><span class="toast-dot"></span>{notice}</div>{/if}
</main>

<style>
  :global(*) { box-sizing: border-box; }
  :global(html) { min-width: 360px; height: 100%; overflow: hidden; background: #ebebeb; }
  :global(body) { margin: 0; min-width: 360px; height: 100%; overflow: hidden; color: #2c2e31; font-family: Inter, "Segoe UI", "Microsoft YaHei UI", sans-serif; font-size: 14px; -webkit-font-smoothing: antialiased; }
  :global(button), :global(input) { font: inherit; }
  :global(button:focus-visible), :global(a:focus-visible), :global(input:focus-visible) { outline: 3px solid #e08325; outline-offset: 3px; }
  .launcher-shell { --ink: #2c2e31; --muted: #686a72; --line: #dddddd; --accent: #e08325; width: 100%; height: 100vh; overflow: hidden; background: #ebebeb; }
  .nav-shell { position: fixed; z-index: 30; top: 0; right: 0; left: 0; padding: 14px 24px 0; }
  .nav-segments { position: relative; display: flex; align-items: center; justify-content: center; width: 100%; max-width: 1180px; min-height: 44px; margin: 0 auto; }
  .nav-seg { position: absolute; top: 50%; display: flex; height: 44px; align-items: center; gap: 2px; padding: 4px; border: 1px solid rgba(26, 32, 44, .08); border-radius: 999px; background: rgba(248, 248, 248, .92); box-shadow: 0 2px 10px rgba(26, 32, 44, .06); backdrop-filter: blur(14px) saturate(1.25); transform: translateY(-50%); pointer-events: auto; }
  .nav-seg--left { left: 0; padding: 4px 14px 4px 8px; }
  .nav-seg--center { left: 50%; transform: translate(-50%, -50%); }
  .nav-seg--right { right: 0; padding: 4px 4px 4px 6px; }
  .nav-indicator { position: absolute; z-index: 0; top: 4px; bottom: 4px; left: 0; width: 0; border-radius: 999px; background: #fdf1e5; opacity: 0; pointer-events: none; }
  .nav-indicator.ready { opacity: 1; transition: left .15s cubic-bezier(.4, 0, .2, 1), width .15s cubic-bezier(.4, 0, .2, 1), opacity .18s ease; }
  .nav-brand { display: flex; align-items: center; gap: 10px; padding: 2px 4px; color: var(--ink); border-radius: 999px; text-decoration: none; }
  .brand-mark { display: grid; grid-template-columns: repeat(2, 7px); grid-template-rows: repeat(2, 7px); gap: 3px; transform: rotate(-8deg); }
  .brand-mark i { display: block; background: #e08325; border-radius: 2px; }
  .brand-mark i:nth-child(2) { opacity: .72; transform: translateY(2px); }
  .brand-mark i:nth-child(3) { opacity: .52; transform: translateX(2px); }
  .brand-mark i:nth-child(4) { opacity: .85; }
  .nav-brand-name { color: #1a202c; font-size: 12px; font-weight: 750; letter-spacing: .14em; line-height: 1; text-transform: uppercase; }
  .nav-pill { position: relative; z-index: 1; display: inline-flex; align-items: center; height: 36px; gap: 7px; padding: 0 14px; color: #686a72; background: transparent; border: 0; border-radius: 999px; font-size: 12px; cursor: pointer; transition: color .16s ease, background-color .16s ease, transform .125s ease-out; }
  .nav-pill:hover { color: #c66019; background: #f5f5f5; }
  .nav-pill.active { color: #c66019; background: transparent; font-weight: 650; }
  .nav-pill.active:hover { background: transparent; }
  .nav-icon-button { display: grid; width: 36px; height: 36px; place-items: center; color: #686a72; background: transparent; border: 0; border-radius: 50%; cursor: pointer; transition: color .15s ease, background .15s ease; }
  .nav-icon-button:hover { color: #c66019; background: #f5f5f5; }
  .nav-profile { display: flex; align-items: center; height: 36px; gap: 8px; padding: 0 10px 0 4px; color: inherit; background: transparent; border: 0; border-radius: 999px; cursor: pointer; transition: background .15s ease; }
  .nav-profile:hover { background: #f5f5f5; }
  .nav-avatar { display: grid; width: 28px; height: 28px; flex: 0 0 auto; place-items: center; color: var(--avatar-ink, #2c2e31); background: var(--avatar, #fdf1e5); border-radius: 50%; font-size: 12px; font-weight: 700; }
  .nav-profile-copy { display: grid; gap: 1px; min-width: 0; text-align: left; }
  .nav-profile-copy b { max-width: 96px; overflow: hidden; color: #2c2e31; font-size: 11px; font-weight: 650; text-overflow: ellipsis; white-space: nowrap; }
  .nav-profile-copy small { color: #83868d; font-size: 9px; }
  .window-controls { display: flex; align-items: center; gap: 1px; margin-left: 2px; padding-left: 6px; border-left: 1px solid #dddddd; }
  .window-control { display: grid; width: 30px; height: 32px; place-items: center; color: #686a72; background: transparent; border: 0; border-radius: 999px; cursor: pointer; transition: color .14s ease, background .14s ease; }
  .window-control svg { width: 12px; height: 12px; fill: none; stroke: currentColor; stroke-width: 1.25; stroke-linecap: round; }
  .window-control:hover { color: #c66019; background: #f5f5f5; }
  .window-control.close:hover { color: #ffffff; background: #cb2245; }
  .toast-dot { width: 7px; height: 7px; border-radius: 50%; background: #e08325; box-shadow: 0 0 0 3px #f9eacc; }
  .switcher-button :global(svg) { width: 18px; height: 18px; fill: none; stroke: currentColor; stroke-width: 1.7; flex: 0 0 auto; }
  .main-panel { display: flex; flex-direction: column; height: 100vh; overflow: hidden; }
  .content-scroll { width: min(100%, 1180px); flex: 1 1 auto; min-height: 0; margin: 0 auto; padding: 92px 42px 126px; overflow-y: auto; overscroll-behavior: contain; scrollbar-width: none; -ms-overflow-style: none; }
  .content-scroll::-webkit-scrollbar { display: none; }
  .content-scroll.resource-scroll { display: block; padding: 0; overflow: hidden; }
  .resource-scroll { padding-bottom: 64px; }
  .welcome-row { display: flex; align-items: end; justify-content: space-between; margin-bottom: 22px; }
  .eyebrow { display: flex; align-items: center; gap: 8px; margin: 0 0 11px; color: #484d54; font-size: 11px; font-weight: 650; }
  .eyebrow-line { width: 17px; height: 1px; background: #e08325; }
  h1 { margin: 0; color: #1a202c; font-size: clamp(27px, 3vw, 38px); font-weight: 680; letter-spacing: -.055em; line-height: 1.18; }
  h1 em { color: #e08325; font-style: normal; font-weight: 480; }
  .welcome-copy { margin: 10px 0 0; color: #686a72; font-size: 13px; line-height: 1.7; }
  .date-note { display: flex; align-items: center; gap: 10px; margin-bottom: 4px; color: #83868d; font-size: 11px; line-height: 1.55; }
  .date-note b { color: #484d54; font-weight: 620; }
  :global(.sun-icon) { width: 21px; height: 21px; fill: none; stroke: #c66019; stroke-width: 1.4; stroke-linecap: round; }
  .world-stage { position: relative; min-height: 286px; overflow: hidden; border: 1px solid #dddddd; border-radius: 13px; background: #f0f0f0; }
  .stage-copy { position: relative; z-index: 2; width: 44%; min-height: 232px; padding: 26px 31px; background: linear-gradient(90deg, #f5f5f5 65%, rgba(245, 245, 245,0)); }
  .stage-tag { display: inline-flex; align-items: center; gap: 7px; padding: 6px 9px; color: #484d54; border: 1px solid rgba(0, 0, 0,.24); border-radius: 5px; background: rgba(255,255,255,.48); font-size: 10px; }
  .tiny-square { width: 6px; height: 6px; background: #e08325; border-radius: 1px; }
  .stage-version { margin: 31px 0 7px; color: #686a72; font-size: 11px; }
  .stage-copy h2 { margin: 0; color: #1a202c; font-size: clamp(27px, 3vw, 37px); font-weight: 690; letter-spacing: -.06em; }
  .stage-caption { margin: 8px 0 0; color: #686a72; font-size: 12px; }
  .stage-progress { margin: 12px 0 0; color: #484d54; font-size: 11px; font-weight: 620; }
  .install-bar { width: 180px; height: 4px; margin-top: 7px; overflow: hidden; border-radius: 4px; background: #dddddd; }
  .install-bar span { display: block; width: var(--fill, 6%); height: 100%; border-radius: inherit; background: #e08325; transition: width .25s ease; }
  .map-art { position: absolute; inset: 0 0 0 28%; overflow: hidden; background: linear-gradient(122deg,#f5f5f5,#ebebeb 57%,#e5e5e8); }
  .map-grid { position: absolute; inset: 0; opacity: .3; background-image: linear-gradient(90deg,rgba(255,255,255,.33) 1px,transparent 1px),linear-gradient(rgba(255,255,255,.33) 1px,transparent 1px); background-size: 42px 42px; mask-image: linear-gradient(90deg,transparent,#1a202c 22%); }
  .contours { position: absolute; inset: -9% -4%; width: 108%; height: 118%; opacity: .47; fill: none; stroke: #83868d; stroke-width: 1; }
  .terrain { position: absolute; filter: drop-shadow(0 10px 12px rgba(26, 32, 44,.08)); }
  .terrain-one { width: 44%; height: 49%; top: 16%; left: 38%; background: #f9eacc; clip-path: polygon(14% 5%,76% 0,100% 43%,76% 93%,25% 100%,0 56%); }
  .terrain-two { width: 35%; height: 37%; right: -2%; top: 6%; background: #f9eacc; clip-path: polygon(5% 25%,59% 0,100% 20%,91% 82%,45% 100%,0 75%); }
  .terrain-three { width: 37%; height: 31%; top: 63%; left: 45%; background: #f9eacc; clip-path: polygon(8% 15%,71% 0,100% 42%,71% 100%,22% 83%,0 47%); }
  .lake { position: absolute; width: 20%; height: 17%; top: 43%; left: 63%; background: #c3d9f4; border: 1px solid rgba(31, 104, 192,.24); border-radius: 54% 46% 59% 41% / 43% 38% 62% 57%; transform: rotate(-16deg); }
  .map-marker { position: absolute; top: 44%; left: 54%; display: grid; width: 29px; height: 29px; place-items: center; background: #ffffff; border: 1px solid #83868d; border-radius: 50%; box-shadow: 0 4px 13px rgba(26, 32, 44,.13); }
  .map-marker span { width: 9px; height: 9px; background: #e08325; border-radius: 50%; box-shadow: 0 0 0 4px #f9eacc; }
  .map-label { position: absolute; color: #83868d; font-size: 9px; letter-spacing: .06em; }
  .label-north { top: 24%; left: 59%; }
  .label-east { top: 69%; right: 12%; }
  .map-coordinates { position: absolute; right: 25px; bottom: 18px; color: #83868d; font-family: ui-monospace, Consolas, monospace; font-size: 9px; letter-spacing: .06em; }
  .map-coordinates i { padding: 0 4px; color: #adb0b3; font-style: normal; }
  .map-compass { position: absolute; top: 20px; right: 23px; display: grid; justify-items: center; gap: 1px; color: #83868d; }
  .map-compass span { font-size: 8px; }
  .map-compass svg { width: 17px; height: 17px; fill: rgba(224,131,37,.32); stroke: #686a72; stroke-width: .8; }
  .map-scale { position: absolute; right: 27px; bottom: 43px; display: flex; align-items: center; gap: 6px; color: #83868d; }
  .map-scale span { width: 30px; height: 4px; border: 1px solid #83868d; border-top: 0; }
  .map-scale small { font-size: 8px; }
  .stage-footer { position: relative; z-index: 2; display: flex; align-items: center; gap: 8px; height: 48px; padding: 0 23px; color: #686a72; border-top: 1px solid rgba(0, 0, 0,.24); background: rgba(255, 255, 255,.68); font-size: 10px; }
  .stage-footer b { margin-left: auto; color: #686a72; font-size: 10px; font-weight: 560; }
  .footer-pin svg { display: block; width: 14px; height: 14px; fill: none; stroke: #686a72; stroke-width: 1.6; stroke-linecap: round; stroke-linejoin: round; }
  .quick-row { margin-top: 26px; }
  .section-heading { display: flex; align-items: end; justify-content: space-between; margin-bottom: 13px; }
  .section-heading h3 { margin: 0; color: #2c2e31; font-size: 15px; font-weight: 660; letter-spacing: -.02em; }
  .section-heading p { margin: 4px 0 0; color: #83868d; font-size: 11px; }
  .text-button { padding: 5px 0; color: #686a72; background: transparent; border: 0; font-size: 11px; cursor: pointer; }
  .text-button:hover { color: #c66019; }
  .text-button span { padding-left: 4px; }
  .quick-stats { display: flex; align-items: center; min-height: 81px; padding: 13px 19px; border: 1px solid #dddddd; border-radius: 9px; background: #ffffff; }
  .stat-block { display: flex; align-items: center; gap: 11px; flex: 1; min-width: 0; }
  .stat-icon { display: grid; width: 34px; height: 34px; flex: 0 0 auto; place-items: center; border-radius: 8px; }
  .stat-icon svg { width: 16px; height: 16px; }
  .stat-icon.green { color: #e08325; background: #f5f5f5; }
  .stat-icon.blue { color: #1f68c0; background: #e4ecfa; }
  .stat-icon.amber { color: #c66019; background: #f9eacc; }
  .stat-block > span:last-child { display: grid; gap: 3px; min-width: 0; }
  .stat-block small { overflow: hidden; color: #83868d; font-size: 10px; text-overflow: ellipsis; white-space: nowrap; }
  .stat-block b { color: #2c2e31; font-size: 13px; font-weight: 650; white-space: nowrap; }
  .stat-block i { color: #83868d; font-size: 10px; font-style: normal; font-weight: 450; }
  .stat-divider { width: 1px; height: 34px; margin: 0 18px; background: #e5e5e8; }
  .launch-dock { position: fixed; z-index: 5; right: 0; bottom: 0; left: 0; display: flex; align-items: center; justify-content: space-between; min-height: 95px; padding: 16px max(42px, calc((100vw - 1180px) / 2 + 42px)); border-top: 1px solid #dddddd; background: rgba(248, 248, 248,.96); box-shadow: 0 -8px 24px rgba(26, 32, 44,.035); backdrop-filter: blur(16px); }
  .active-world { display: flex; align-items: center; gap: 12px; }
  .world-swatch, .option-swatch { position: relative; display: block; overflow: hidden; background: var(--swatch); }
  .world-swatch { width: 47px; height: 47px; border: 3px solid #ffffff; border-radius: 8px; box-shadow: 0 0 0 1px #dddddd; }
  .world-swatch::before, .option-swatch::before { position: absolute; top: 23%; left: 20%; width: 42%; height: 26%; content: ""; background: rgba(255, 255, 255,.68); clip-path: polygon(45% 0,100% 100%,0 100%); }
  .world-swatch::after, .option-swatch::after { position: absolute; right: 0; bottom: 0; left: 0; height: 34%; content: ""; background: rgba(224,131,37,.21); }
  .world-swatch span { position: absolute; right: 19%; bottom: 19%; width: 11px; height: 12px; background: rgba(255, 255, 255,.76); clip-path: polygon(25% 0,75% 0,100% 30%,75% 100%,25% 100%,0 30%); }
  .world-swatch i { position: absolute; z-index: 1; right: 16%; bottom: 17%; width: 4px; height: 6px; background: #c66019; }
  .world-meta { display: grid; gap: 4px; min-width: 112px; }
  .world-meta small { color: #83868d; font-size: 10px; }
  .world-meta b { color: #2c2e31; font-size: 14px; font-weight: 650; }
  .switcher-wrap { position: relative; }
  .switcher-button { display: grid; width: 34px; height: 34px; place-items: center; color: #686a72; border: 1px solid #dddddd; border-radius: 7px; background: #ffffff; cursor: pointer; transition: background .15s ease, border-color .15s ease, transform .15s ease; }
  .switcher-button:hover, .switcher-button.open { color: #c66019; border-color: #dddddd; background: #f5f5f5; }
  .switcher-button.open :global(svg) { transform: rotate(180deg); }
  .switcher-button :global(svg) { width: 16px; height: 16px; transition: transform .16s ease; }
  .dock-separator { width: 1px; height: 43px; margin: 0 auto 0 28px; background: #e5e5e8; }
  .launch-actions { display: flex; align-items: center; }
  .launch-button { display: flex; align-items: center; gap: 13px; min-width: 190px; min-height: 55px; padding: 8px 15px; color: #ffffff; text-align: left; border: 1px solid #e08325; border-radius: 8px; background: #e08325; box-shadow: 0 4px 12px rgba(26, 32, 44,.13); cursor: pointer; transition: background .15s ease, transform .15s ease, box-shadow .15s ease; }
  .launch-button:hover { background: #c66019; box-shadow: 0 7px 15px rgba(26, 32, 44,.18); transform: translateY(-1px); }
  .launch-button:active { transform: translateY(0) scale(.98); }
  .play-symbol { display: grid; width: 32px; height: 32px; flex: 0 0 auto; place-items: center; color: #e08325; border-radius: 6px; background: #fdf1e5; }
  .play-symbol :global(svg) { width: 16px; height: 16px; fill: currentColor; stroke: none; }
  .launch-label { display: grid; gap: 2px; font-size: 13px; font-weight: 680; }
  .launch-label small { color: rgba(255, 255, 255,.72); font-size: 9px; font-weight: 450; }
  .launch-key { display: grid; width: 21px; height: 21px; margin-left: auto; place-items: center; color: rgba(255,255,255,.8); border: 1px solid rgba(255,255,255,.3); border-radius: 4px; font-size: 12px; }
  .instance-menu { position: absolute; z-index: 9; bottom: 51px; left: -78px; width: 264px; padding: 9px; border: 1px solid #dddddd; border-radius: 10px; background: #ffffff; box-shadow: 0 17px 45px rgba(26, 32, 44,.15); animation: menu-in .16s cubic-bezier(.2,.75,.25,1) both; transform-origin: bottom left; }
  @keyframes menu-in { from { opacity: 0; transform: translateY(6px) scale(.96); } to { opacity: 1; transform: translateY(0) scale(1); } }
  @keyframes overlay-in { from { opacity: 0; } to { opacity: 1; } }
  .menu-heading { display: flex; align-items: center; justify-content: space-between; padding: 7px 8px 9px; color: #484d54; font-size: 11px; font-weight: 650; }
  .menu-heading small { color: #83868d; font-size: 10px; font-weight: 500; }
  .instance-option { display: flex; align-items: center; width: 100%; gap: 10px; padding: 8px; color: #484d54; border: 0; border-radius: 7px; background: #ffffff; text-align: left; cursor: pointer; }
  .instance-option:hover { background: #f5f5f5; }
  .instance-option.chosen { background: #f5f5f5; }
  .instance-row { display: flex; align-items: center; gap: 2px; }
  .instance-row .instance-option { flex: 1; min-width: 0; }
  .delete-instance { display: grid; width: 25px; height: 25px; flex: 0 0 auto; place-items: center; color: #cb2245; border: 0; border-radius: 5px; background: transparent; font-size: 17px; cursor: pointer; }
  .delete-instance:hover { color: #cb2245; background: #fee5e7; }
  .install-mini { display: grid; width: 25px; height: 25px; flex: 0 0 auto; place-items: center; color: #e08325; background: #f5f5f5; border: 0; border-radius: 5px; font-size: 14px; cursor: pointer; }
  .install-mini:hover { color: #c66019; background: #fdf1e5; }
  .option-swatch { width: 31px; height: 31px; flex: 0 0 auto; border-radius: 6px; }
  .option-swatch i { position: absolute; z-index: 1; right: 22%; bottom: 17%; width: 4px; height: 6px; background: #f9eacc; }
  .option-copy { display: grid; gap: 3px; min-width: 0; }
  .option-copy b { overflow: hidden; color: #2c2e31; font-size: 11px; font-weight: 620; text-overflow: ellipsis; white-space: nowrap; }
  .option-copy small { color: #83868d; font-size: 9px; }
  :global(.check-icon) { width: 15px; height: 15px; margin-left: auto; color: #e08325; }
  .menu-divider { height: 1px; margin: 6px 4px; background: #e5e5e8; }
  .new-instance-link { display: flex; align-items: center; width: 100%; gap: 7px; padding: 8px; color: #e08325; border: 0; border-radius: 6px; background: #ffffff; text-align: left; font-size: 10px; cursor: pointer; }
  .new-instance-link:hover { background: #f5f5f5; }
  .plus-icon { position: relative; display: inline-block; width: 12px; height: 12px; }
  .plus-icon::before, .plus-icon::after { position: absolute; top: 5px; left: 2px; width: 8px; height: 1.5px; content: ""; background: currentColor; }
  .plus-icon::after { transform: rotate(90deg); }
  .modal-backdrop { position: fixed; z-index: 20; inset: 0; display: grid; place-items: center; padding: 24px; background: rgba(26, 32, 44,.25); backdrop-filter: blur(3px); animation: overlay-in .16s ease-out both; }
  .modal-backdrop > [role="dialog"] { animation: menu-in .2s cubic-bezier(0, 0, .2, 1) both; }
  .create-dialog { position: relative; width: min(100%, 420px); padding: 31px; border: 1px solid #dddddd; border-radius: 13px; background: #ffffff; box-shadow: 0 25px 80px rgba(26, 32, 44,.2); animation: menu-in .2s cubic-bezier(0, 0, .2, 1) both; }
  .dialog-close { position: absolute; top: 15px; right: 17px; width: 30px; height: 30px; color: #686a72; border: 0; border-radius: 6px; background: transparent; font-size: 21px; cursor: pointer; }
  .dialog-close:hover { background: #f5f5f5; }
  .create-dialog .eyebrow { margin-bottom: 8px; font-size: 10px; }
  .create-dialog h2 { margin: 0; color: #1a202c; font-size: 22px; font-weight: 680; letter-spacing: -.045em; }
  .dialog-copy { margin: 9px 0 24px; color: #686a72; font-size: 12px; line-height: 1.65; }
  .create-dialog form { display: grid; gap: 9px; }
  .create-dialog label { color: #484d54; font-size: 11px; font-weight: 600; }
.create-dialog input, select { width: 100%; height: 43px; padding: 0 12px; color: #2c2e31; border: 1px solid #dddddd; border-radius: 6px; background: #ffffff; }
  select { cursor: pointer; }
  .create-dialog input::placeholder { color: #adb0b3; }
  .create-wizard { max-width: 560px; }
  .create-wizard form { display: grid; gap: 18px; }
  .wizard-section { display: grid; gap: 8px; padding-bottom: 16px; border-bottom: 1px solid #eef1ed; }
  .wizard-label { color: #3e5043; font-size: 12px; font-weight: 650; }
  .sub-label { margin-top: 4px; color: #7f8f84; font-size: 11px; }
  .wizard-hint { margin: 2px 0 0; color: #9aa79f; font-size: 10px; }
  .version-tabs { display: flex; gap: 6px; }
  .version-tabs button { padding: 6px 11px; color: #7c8b82; border: 1px solid #dfe6df; border-radius: 14px; background: #fff; font-size: 11px; cursor: pointer; }
  .version-tabs button span { margin-left: 3px; color: #a3aea6; font-size: 9px; }
  .version-tabs button.active { color: #3d604b; border-color: #9dc0a5; background: #f2f7f1; font-weight: 620; }
  .version-search { width: 100%; height: 32px; padding: 0 10px; color: #334339; border: 1px solid #dfe6df; border-radius: 6px; background: #fff; font-size: 11px; }
  .version-list { display: grid; grid-template-columns: repeat(4, 1fr); gap: 5px; max-height: 128px; overflow-y: auto; }
  .version-list button { padding: 6px 4px; color: #6e7f74; border: 1px solid #e3e9e3; border-radius: 6px; background: #fafcf9; font-size: 10px; cursor: pointer; }
  .version-list button.active { color: #3d604b; border-color: #9dc0a5; background: #eff6ef; font-weight: 620; }
  .version-none { grid-column: 1 / -1; padding: 10px; color: #9aa79f; font-size: 11px; text-align: center; }
  .loader-grid { display: grid; grid-template-columns: repeat(5, 1fr); gap: 6px; }
  .loader-grid button { height: 32px; color: #6e7f74; border: 1px solid #dfe6df; border-radius: 6px; background: #fff; font-size: 11px; cursor: pointer; }
  .loader-grid button.active { color: #3d604b; border-color: #9dc0a5; background: #f2f7f1; font-weight: 620; }
  .loader-grid button:disabled { color: #c2cac4; background: #f6f8f5; cursor: not-allowed; }
  .dialog-submit { display: flex; align-items: center; justify-content: space-between; height: 43px; margin-top: 6px; padding: 0 13px; color: white; border: 1px solid #e08325; border-radius: 6px; background: #e08325; font-size: 12px; font-weight: 620; cursor: pointer; }
  .dialog-submit:hover:enabled { background: #c66019; }
  .dialog-submit:disabled { color: #adb0b3; border-color: #dddddd; background: #e5e5e8; cursor: not-allowed; }
  .dialog-submit span { font-size: 16px; }
  .settings-shell { display: flex; width: min(920px, calc(100vw - 48px)); height: min(640px, calc(100vh - 64px)); overflow: hidden; border: 1px solid #dbe3da; border-radius: 14px; background: #fff; box-shadow: 0 24px 70px rgba(37, 54, 42, .2); }
  .settings-side { display: flex; flex: 0 0 216px; flex-direction: column; padding: 20px 14px 16px; background: #f5f8f3; border-right: 1px solid #e3eae1; }
  .settings-side-title { margin: 0 10px 16px; color: #43584a; font-size: 16px; font-weight: 680; }
  .settings-nav { display: grid; gap: 4px; }
  .settings-nav button { display: grid; gap: 2px; padding: 10px 12px; color: #6b7c71; text-align: left; border: 1px solid transparent; border-radius: 8px; background: transparent; cursor: pointer; }
  .settings-nav button b { font-size: 12px; font-weight: 620; }
  .settings-nav button small { color: #9aa79f; font-size: 10px; }
  .settings-nav button.active { color: #3d604b; border-color: #c9dcc9; background: #fff; }
  .settings-nav button.active small { color: #7a9a83; }
  .settings-side-foot { margin-top: auto; padding: 0 12px; color: #a3aea6; font-size: 10px; }
  .settings-main { display: flex; flex: 1; min-width: 0; flex-direction: column; }
  .settings-head { display: flex; flex: 0 0 auto; align-items: center; justify-content: space-between; padding: 18px 24px 14px; border-bottom: 1px solid #eef1ed; }
  .settings-head span { color: #9aa79f; font-size: 10px; }
  .settings-head h2 { margin: 2px 0 0; color: #334339; font-size: 18px; font-weight: 680; }
  .settings-head .dialog-close { position: static; }
  .settings-body { flex: 1; min-height: 0; padding: 20px 24px 26px; overflow-y: auto; }
  .settings-panel { display: grid; align-content: start; gap: 10px; }
  .settings-panel h3 { margin: 0; color: #43584a; font-size: 13px; font-weight: 660; }
  .settings-panel h4 { margin: 0 0 8px; color: #43584a; font-size: 12px; }
  .settings-panel > p { margin: 0 0 6px; color: #7f8f84; font-size: 11px; line-height: 1.6; }
  .settings-form { display: grid; gap: 8px; padding: 14px; border: 1px solid #e4eae4; border-radius: 9px; background: #fafcf9; }
  .settings-form .dialog-submit { justify-self: start; }
  .about-row { display: flex; justify-content: space-between; gap: 16px; padding: 11px 0; border-bottom: 1px solid #eef1ed; }
  .about-row span { color: #8b9990; font-size: 11px; }
  .about-row b { color: #43584a; font-size: 11px; font-weight: 600; text-align: right; }
  .account-foot { margin-top: 14px; }
  .account-back { margin-bottom: 10px; }
  .java-panel { gap: 14px; }
  .java-slot { padding: 12px 14px; border: 1px solid #e4eae4; border-radius: 9px; background: #fafcf9; }
  .java-slot h4 { margin: 0 0 8px; color: #43584a; font-size: 12px; font-weight: 660; }
  .java-slot-row { display: flex; align-items: center; gap: 8px; }
  .java-slot-row input { flex: 1; min-width: 0; height: 32px; padding: 0 10px; color: #334339; border: 1px solid #dfe6df; border-radius: 6px; background: #fff; font-size: 11px; }
  .java-state { display: grid; width: 20px; height: 20px; flex: 0 0 auto; place-items: center; border-radius: 50%; font-size: 11px; }
  .java-state.ok { color: #2f7d4f; border: 1px solid #9dc8a8; background: #eff8f1; }
  .java-state.bad { color: #b4472f; border: 1px solid #dca79b; background: #fdf2ef; }
  .java-slot-actions { display: flex; flex-wrap: wrap; gap: 7px; margin-top: 9px; }
  .java-slot-actions button, .java-toolbar button, .java-manual-add button { height: 28px; padding: 0 10px; color: #4d6e58; border: 1px solid #cfddd0; border-radius: 6px; background: #fff; font-size: 10px; cursor: pointer; }
  .java-slot-actions button:disabled, .java-toolbar button:disabled { color: #b3bdb5; cursor: not-allowed; }
  .java-toolbar { display: flex; flex-wrap: wrap; gap: 7px; }
  .java-manual-add { display: flex; gap: 8px; }
  .java-manual-add input { flex: 1; min-width: 0; height: 30px; padding: 0 10px; color: #334339; border: 1px solid #dfe6df; border-radius: 6px; font-size: 11px; }
  .java-perf { padding: 12px 14px; border: 1px solid #e4eae4; border-radius: 9px; background: #fafcf9; }
  .java-perf h4 { margin: 0 0 9px; color: #43584a; font-size: 12px; font-weight: 660; }
  .java-perf > input { width: 100%; height: 32px; padding: 0 10px; color: #334339; border: 1px solid #dfe6df; border-radius: 6px; background: #fff; font-size: 11px; }
  .java-perf p { margin: 8px 0 0; color: #9aa79f; font-size: 10px; line-height: 1.6; }
  .java-check { display: flex; align-items: center; gap: 7px; color: #5c6f62; font-size: 11px; cursor: pointer; }
  .java-slider { display: flex; align-items: center; gap: 10px; margin-top: 10px; }
  .java-slider input { flex: 1; }
  .java-slider span { min-width: 62px; color: #4d6e58; font-size: 11px; text-align: right; }
  .java-presets { display: flex; gap: 7px; margin-top: 9px; }
  .java-presets button { height: 25px; padding: 0 9px; color: #4d6e58; border: 1px solid #cfddd0; border-radius: 5px; background: #fff; font-size: 10px; cursor: pointer; }
  .java-save { margin-top: 9px; height: 28px; padding: 0 12px; color: #fff; border: 0; border-radius: 6px; background: #527b63; font-size: 10px; cursor: pointer; }
  .detection-list { display: grid; gap: 6px; max-height: 320px; overflow-y: auto; }
  .detection-row { display: grid; gap: 3px; padding: 10px 12px; color: #43584a; text-align: left; border: 1px solid #e4eae4; border-radius: 7px; background: #fafcf9; cursor: pointer; }
  .detection-row:hover { border-color: #9dc0a5; background: #f2f7f1; }
  .detection-row span { font-size: 11px; }
  .detection-row small { overflow: hidden; color: #9aa79f; font-size: 9px; text-overflow: ellipsis; white-space: nowrap; }
  .source-settings { margin-top: 22px; padding-top: 18px; border-top: 1px solid #eef1ed; }
  .source-row { display: flex; align-items: center; justify-content: space-between; gap: 12px; margin-bottom: 8px; }
  .source-row label { color: #66776c; font-size: 11px; }
  .source-row select { height: 32px; padding: 0 9px; color: #43584a; border: 1px solid #dfe6df; border-radius: 6px; background: #fff; font-size: 11px; }
  .directory-note { overflow-wrap: anywhere; margin: 1px 0 5px; color: #686a72; font-size: 10px; line-height: 1.5; }
  .dialog-actions { display: flex; justify-content: flex-end; gap: 9px; margin-top: 23px; }
  .cancel-button, .danger-button { min-width: 88px; height: 39px; padding: 0 13px; border: 1px solid #dddddd; border-radius: 6px; cursor: pointer; font-size: 11px; }
  .cancel-button { color: #484d54; background: white; }
  .cancel-button:hover { background: #f5f5f5; }
  .danger-button { color: white; border-color: #cb2245; background: #cb2245; }
  .danger-button:hover:enabled { background: #b7193d; }
  .danger-button:disabled { opacity: .55; cursor: wait; }

  .account-dialog { width: min(100%, 462px); max-height: min(88vh, 760px); overflow-y: auto; }
  .current-account { display: flex; align-items: center; gap: 11px; margin: 16px 0 6px; padding: 12px 13px; border: 1px solid #dddddd; border-radius: 9px; background: #f5f5f5; }
  .account-id { display: grid; gap: 3px; min-width: 0; }
  .account-id b { overflow: hidden; color: #2c2e31; font-size: 13px; font-weight: 660; text-overflow: ellipsis; white-space: nowrap; }
  .account-id small { overflow: hidden; color: #83868d; font-size: 10px; text-overflow: ellipsis; white-space: nowrap; }
  .account-state { margin-left: auto; padding: 4px 8px; color: #e08325; white-space: nowrap; border: 1px solid #f9eacc; border-radius: 20px; background: #f5f5f5; font-size: 10px; }
  .account-state.weak { color: #a44419; border-color: #f2d495; background: #f9eacc; }
  .inline-action { margin-bottom: 4px; padding: 5px 0; color: #e08325; background: none; border: 0; font-size: 11px; text-decoration: underline; text-underline-offset: 3px; cursor: pointer; }
  .account-list { display: grid; gap: 2px; margin: 10px 0 2px; padding: 6px; border: 1px solid #dddddd; border-radius: 9px; }
  .account-row { display: flex; align-items: center; gap: 2px; }
  .account-option { display: flex; flex: 1; align-items: center; gap: 9px; min-width: 0; padding: 7px 8px; color: #2c2e31; background: transparent; border: 0; border-radius: 7px; text-align: left; cursor: pointer; }
  .account-option:hover { background: #f5f5f5; }
  .account-option.chosen { background: #f5f5f5; }
  .account-remove { display: grid; width: 24px; height: 24px; flex: 0 0 auto; place-items: center; color: #cb2245; background: transparent; border: 0; border-radius: 5px; font-size: 16px; cursor: pointer; }
  .account-remove:hover { color: #cb2245; background: #fee5e7; }
  .auth-tabs { display: flex; gap: 3px; margin: 16px 0 12px; padding: 3px; border: 1px solid #dddddd; border-radius: 8px; background: #f5f5f5; }
  .auth-tabs button { flex: 1; height: 30px; color: #686a72; background: transparent; border: 0; border-radius: 6px; font-size: 11px; cursor: pointer; transition: color .15s ease, background .15s ease; }
  .auth-tabs button:hover { color: #c66019; }
  .auth-tabs button.active { color: #c66019; background: #ffffff; box-shadow: 0 1px 3px rgba(26, 32, 44,.09); font-weight: 620; }
  .auth-note { margin: 0 0 11px; color: #686a72; font-size: 11px; line-height: 1.65; }
  .auth-form { display: grid; gap: 8px; }
  .auth-form label { color: #484d54; font-size: 11px; font-weight: 600; }
  .auth-form input { width: 100%; height: 40px; padding: 0 11px; color: #2c2e31; border: 1px solid #dddddd; border-radius: 6px; background: #ffffff; }
  .auth-form input::placeholder { color: #adb0b3; }
  .code-box { display: flex; align-items: center; gap: 10px; margin-bottom: 11px; padding: 12px 14px; border: 1px dashed #dddddd; border-radius: 8px; background: #f5f5f5; }
  .code-box b { flex: 1; color: #1a202c; font-family: ui-monospace, Consolas, monospace; font-size: 19px; font-weight: 680; letter-spacing: .18em; }
  .code-box button { padding: 5px 10px; color: #c66019; background: #ffffff; border: 1px solid #dddddd; border-radius: 5px; font-size: 10px; cursor: pointer; }
  .code-box button:hover { background: #f5f5f5; }
  .device-actions { display: flex; align-items: center; justify-content: space-between; gap: 10px; margin-bottom: 6px; }
  .ghost-button { height: 34px; padding: 0 12px; color: #c66019; background: #ffffff; border: 1px solid #dddddd; border-radius: 6px; font-size: 11px; cursor: pointer; }
  .ghost-button:hover { background: #f5f5f5; }
  .waiting { display: flex; align-items: center; gap: 7px; color: #83868d; font-size: 10px; }
  .spinner { width: 11px; height: 11px; border: 1.6px solid #dddddd; border-top-color: #e08325; border-radius: 50%; animation: spin .8s linear infinite; }
  @keyframes spin { to { transform: rotate(360deg); } }
  .dialog-submit.wide { width: 100%; }
  .link-button { display: block; width: 100%; margin-top: 9px; padding: 2px 0; color: #686a72; background: none; border: 0; font-size: 10px; text-align: center; cursor: pointer; }
  .link-button:hover { color: #c66019; }
  .auth-error { margin: 12px 0 0; padding: 9px 11px; color: #b7193d; background: #fee5e7; border: 1px solid #fccfd3; border-radius: 6px; font-size: 11px; line-height: 1.6; }
  .launch-button:disabled { opacity: .55; cursor: wait; transform: none; }
  .toast { position: fixed; z-index: 30; right: 26px; bottom: 112px; display: flex; align-items: center; gap: 10px; padding: 12px 15px; color: #484d54; border: 1px solid #dddddd; border-radius: 7px; background: #ffffff; box-shadow: 0 8px 24px rgba(26, 32, 44,.1); font-size: 11px; animation: menu-in .16s ease both; }
  .toast-dot { width: 6px; height: 6px; box-shadow: none; }

  :global(button) { -webkit-tap-highlight-color: transparent; transition: transform .125s ease-out; }
  :global(button:active:not(:disabled)) { transform: scale(.97); }
  @media (prefers-reduced-motion: reduce) {
    :global(button:active:not(:disabled)) { transform: none; }
  }

  @media (max-width: 900px) {
    .nav-shell { padding: 12px 16px 0; }
    .nav-profile-copy { display: none; }
    .nav-profile { padding: 0 4px; }
    .nav-pill { padding: 0 11px; }
    .content-scroll { padding: 84px 24px 140px; }
    .launch-dock { padding-right: 24px; padding-left: 24px; }
  }
  @media (max-width: 620px) {
    .nav-shell { padding: 10px 10px 0; }
    .nav-brand-name { display: none; }
    .nav-seg--left { padding: 4px 8px; }
    .nav-pill { padding: 0 10px; }
    .nav-pill span { display: none; }
    .nav-pill :global(svg) { width: 17px; height: 17px; }
    .nav-icon-button { width: 32px; }
    .window-control { width: 28px; }
    .content-scroll { padding: 78px 15px 132px; }
    .welcome-row { align-items: start; margin-bottom: 18px; }
    h1 { font-size: 27px; }
    .welcome-copy { max-width: 270px; font-size: 11px; }
    .date-note { display: none; }
    .world-stage { min-height: 268px; }
    .stage-copy { width: 65%; min-height: 220px; padding: 21px 18px; background: linear-gradient(90deg,#f5f5f5 70%,rgba(245, 245, 245,0)); }
    .stage-version { margin-top: 27px; font-size: 9px; }
    .stage-copy h2 { font-size: 28px; }
    .stage-caption { font-size: 10px; }
    .map-art { left: 20%; }
    .map-label, .map-scale, .map-coordinates { display: none; }
    .stage-footer { padding: 0 14px; font-size: 9px; }
    .stage-footer b { font-size: 9px; }
    .quick-row { margin-top: 23px; }
    .quick-stats { flex-wrap: wrap; gap: 13px 4px; padding: 13px 12px; }
    .stat-block { flex-basis: calc(50% - 4px); gap: 8px; }
    .stat-divider { display: none; }
    .stat-icon { width: 30px; height: 30px; }
    .stat-block b { font-size: 11px; }
    .text-button { font-size: 10px; }
    .launch-dock { min-height: 79px; gap: 10px; padding: 10px 12px; }
    .world-swatch { width: 38px; height: 38px; }
    .active-world { gap: 8px; }
    .world-meta { min-width: 0; }
    .world-meta b { max-width: 91px; overflow: hidden; font-size: 12px; text-overflow: ellipsis; white-space: nowrap; }
    .world-meta small { font-size: 9px; }
    .switcher-button { width: 30px; height: 30px; }
    .dock-separator { height: 35px; margin-left: 2px; }
    .launch-button { min-width: 132px; min-height: 48px; gap: 8px; padding: 6px 8px; }
    .play-symbol { width: 27px; height: 27px; }
    .launch-label { font-size: 11px; }
    .launch-label small, .launch-key { display: none; }
    .instance-menu { left: -62px; width: min(264px, calc(100vw - 82px)); }
    .toast { right: 12px; bottom: 94px; left: 12px; justify-content: center; text-align: center; }
  }
  @media (prefers-reduced-motion: reduce) {
    *, *::before, *::after { scroll-behavior: auto !important; animation-duration: .01ms !important; animation-iteration-count: 1 !important; transition-duration: .01ms !important; }
  }
</style>
