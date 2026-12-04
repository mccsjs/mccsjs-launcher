<script lang="ts">
  import { onMount } from 'svelte';
  import { invoke } from '@tauri-apps/api/core';
  import { openUrl } from '@tauri-apps/plugin-opener';
  import { getCurrentWindow } from '@tauri-apps/api/window';
  import ResourcePanel from '../lib/ResourcePanel.svelte';

  type Instance = {
    id: string;
    name: string;
    version: string;
    loader: string;
    color: string;
    createdAt: number;
    gameDirectory: string;
    installed: boolean;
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

  type AppSnapshot = {
    dataDirectory: string;
    gameDirectory: string;
    selectedInstanceId: string | null;
    instances: Instance[];
    accounts: Account[];
    selectedAccountId: string | null;
    microsoftClientId: string;
    microsoftLoginReady: boolean;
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
  let view = $state<'home' | 'resources'>('home');
  let chooserOpen = $state(false);
  let createOpen = $state(false);
  let settingsOpen = $state(false);
  let accountOpen = $state(false);
  let deleteTarget = $state<Instance | null>(null);
  let newName = $state('');
  let newVersion = $state('1.21.4');
  let newLoader = $state('原版');
  let nextGameDirectory = $state('');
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
      const snapshot = await invoke<AppSnapshot>('create_instance', { name, version: newVersion, loader: newLoader });
      applySnapshot(snapshot);
      newName = '';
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

  function startGame() {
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

  function accountInitial(account: Account | null) {
    return account?.name.slice(0, 1).toUpperCase() || '?';
  }

  function accountTint(account: Account | null) {
    if (!account) return '#dfe9dc';
    if (account.kind === 'microsoft') return '#dde7f2';
    if (account.kind === 'thirdparty') return '#f1e6d7';
    return '#dfe9dc';
  }

  function accountInk(account: Account | null) {
    if (!account) return '#47614e';
    if (account.kind === 'microsoft') return '#48637f';
    if (account.kind === 'thirdparty') return '#7c6242';
    return '#47614e';
  }

  function shortUuid(account: Account) {
    return `${account.uuid.slice(0, 8)}…${account.uuid.slice(-4)}`;
  }

  function openAccounts() {
    authError = '';
    accountOpen = true;
  }

  function closeAccounts() {
    accountOpen = false;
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
  <aside class="sidebar" aria-label="主导航">
    <a class="brand" href="#home" aria-label="mccsjs Launcher 主页">
      <span class="brand-mark" aria-hidden="true"><i></i><i></i><i></i><i></i></span>
      <span class="brand-text">
        <span class="brand-name">MCL</span>
        <small class="brand-full">mccsjs Launcher</small>
      </span>
    </a>

    <nav class="nav-group">
      <button class="nav-item" class:active={view === 'home'} onclick={() => (view = 'home')}>
        <svg viewBox="0 0 24 24" aria-hidden="true"><path d="m3.5 10.5 8.5-7 8.5 7v9a1 1 0 0 1-1 1h-15a1 1 0 0 1-1-1z"/><path d="M9 20v-6h6v6"/></svg>
        <span>主页</span>
      </button>
      <button class="nav-item" onclick={() => (chooserOpen = !chooserOpen)}>
        <svg viewBox="0 0 24 24" aria-hidden="true"><rect x="4" y="4" width="7" height="7" rx="1.5"/><rect x="13" y="4" width="7" height="7" rx="1.5"/><rect x="4" y="13" width="7" height="7" rx="1.5"/><rect x="13" y="13" width="7" height="7" rx="1.5"/></svg>
        <span>实例库</span>
      </button>
      <button class="nav-item" class:active={view === 'resources'} onclick={() => (view = 'resources')}>
        <svg viewBox="0 0 24 24" aria-hidden="true"><path d="M4 7h16M4 12h16M4 17h10"/><circle cx="18" cy="17" r="2.4"/></svg>
        <span>资源</span>
      </button>
    </nav>

    <div class="sidebar-bottom">
      <div class="connection"><span class="status-dot"></span><span>本地数据</span></div>
      <button class="nav-item settings" onclick={() => { nextGameDirectory = gameDirectory; settingsOpen = true; }}>
        <svg viewBox="0 0 24 24" aria-hidden="true"><circle cx="12" cy="12" r="3"/><path d="m19.4 15 .1.1a1.7 1.7 0 0 1-2.4 2.4L17 17.4a1.7 1.7 0 0 0-2.9 1.2v.2a1.7 1.7 0 0 1-3.4 0v-.2a1.7 1.7 0 0 0-2.9-1.2l-.1.1a1.7 1.7 0 1 1-2.4-2.4l.1-.1a1.7 1.7 0 0 0-1.2-2.9H4a1.7 1.7 0 0 1 0-3.4h.2A1.7 1.7 0 0 0 5.4 7l-.1-.1a1.7 1.7 0 1 1 2.4-2.4l.1.1a1.7 1.7 0 0 0 2.9-1.2v-.2a1.7 1.7 0 0 1 3.4 0v.2A1.7 1.7 0 0 0 17 4.6l.1-.1a1.7 1.7 0 1 1 2.4 2.4l-.1.1a1.7 1.7 0 0 0 1.2 2.9h.2a1.7 1.7 0 0 1 0 3.4h-.2a1.7 1.7 0 0 0-1.2 1.7Z"/></svg>
        <span>设置</span>
      </button>
      <button class="profile" onclick={openAccounts} aria-haspopup="dialog" aria-label="账户与登录">
        <span class="profile-avatar" style={`--avatar:${accountTint(currentAccount)};--avatar-ink:${accountInk(currentAccount)}`}>{accountInitial(currentAccount)}</span>
        <span class="profile-copy">
          <b>{currentAccount?.name ?? '未登录'}</b>
          <small>{currentAccount ? kindLabel[currentAccount.kind] : '点击添加账户'}</small>
        </span>
        <span class="profile-more" aria-hidden="true">···</span>
      </button>
    </div>
  </aside>

  <section class="main-panel" id="home">
    <header class="topbar" data-tauri-drag-region>
      <div class="breadcrumbs" data-tauri-drag-region><span>工作台</span><span class="crumb-slash">/</span><b>主页</b></div>
      <div class="top-actions" data-tauri-drag-region>
        <span class="build-label" data-tauri-drag-region><span class="status-dot"></span>基础功能阶段</span>
        <button class="icon-button" aria-label="查看通知" onclick={() => showNotice('暂时没有新消息')}>
          <svg viewBox="0 0 24 24" aria-hidden="true"><path d="M18 9a6 6 0 0 0-12 0c0 7-3 7-3 9h18c0-2-3-2-3-9"/><path d="M10 21h4"/></svg>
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
    </header>

    {#if view === 'resources'}
      <div class="content-scroll">
        <ResourcePanel instanceId={selectedId} version={selected?.version ?? ''} loader={selected?.loader ?? ''} />
      </div>
    {:else}
    <div class="content-scroll">
      <section class="welcome-row" aria-label="欢迎信息">
        <div>
          <p class="eyebrow"><span class="eyebrow-line"></span>你的方块世界</p>
          <h1>世界，<em>等你回来。</em></h1>
          <p class="welcome-copy">从上次离开的地方继续，或者整理好行囊，开启新的旅程。</p>
        </div>
        <div class="date-note"><svg class="sun-icon" viewBox="0 0 24 24" aria-hidden="true"><path d="M12 3v3m0 12v3m9-9h-3M6 12H3m15.36-6.36-2.12 2.12M7.76 16.24l-2.12 2.12m12.72 0-2.12-2.12M7.76 7.76 5.64 5.64"/><circle cx="12" cy="12" r="4"/></svg><span>每个世界<br /><b>都有下一章</b></span></div>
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
        <div class="section-heading"><div><h3>旅程概览</h3><p>最近的世界与准备状态</p></div><button class="text-button" onclick={() => showNotice('完整实例库即将开放')}>查看实例库 <span aria-hidden="true">↗</span></button></div>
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

    <footer class="launch-dock">
      <div class="active-world">
        <div class="world-swatch" style={`--swatch:${selected?.color ?? '#91a08d'}`} aria-hidden="true"><span></span><i></i></div>
        <div class="world-meta"><small>当前实例</small><b>{selected?.name ?? '未选择实例'}</b></div>
        {#if instances.length > 0}
          <div class="switcher-wrap">
            <button class:open={chooserOpen} class="switcher-button" aria-label="切换实例" aria-haspopup="listbox" aria-expanded={chooserOpen} onclick={() => (chooserOpen = !chooserOpen)}>
              <svg viewBox="0 0 24 24" aria-hidden="true"><path d="m7 10 5-5 5 5M17 14l-5 5-5-5"/></svg>
            </button>
            {#if chooserOpen}
              <div class="instance-menu" role="listbox" aria-label="选择实例">
                <div class="menu-heading"><span>选择实例</span><small>{instances.length} 个</small></div>
                {#each instances as instance (instance.id)}
                  <div class="instance-row">
                    <button class:chosen={instance.id === selectedId} class="instance-option" role="option" aria-selected={instance.id === selectedId} onclick={() => chooseInstance(instance.id)}>
                      <span class="option-swatch" style={`--swatch:${instance.color}`}><i></i></span>
                      <span class="option-copy"><b>{instance.name}</b><small>{instance.version} · {instance.loader} · {installProgress[instance.id]?.stage ?? (instance.installed ? '已安装' : '待安装')}</small></span>
                      {#if instance.id === selectedId}<svg class="check-icon" viewBox="0 0 24 24" aria-label="当前选择"><path d="m5 12 4 4L19 6"/></svg>{/if}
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
          <span class="play-symbol" aria-hidden="true"><svg viewBox="0 0 24 24"><path d="m8 5 11 7-11 7z"/></svg></span>
          <span class="launch-label">{instances.length ? (selectedInstall && selectedInstall.stage !== 'done' && selectedInstall.stage !== 'failed' ? '安装中' : selected?.installed ? '开始游戏' : '游戏未安装') : '创建实例'}<small>{instances.length ? (selected?.installed ? '启动所选世界' : '待接入版本安装') : '准备你的第一个世界'}</small></span>
          <span class="launch-key">↵</span>
        </button>
      </div>
    </footer>
  </section>

  {#if createOpen}
    <div class="modal-backdrop" role="presentation" onclick={(event) => { if (event.target === event.currentTarget) createOpen = false; }} onkeydown={(event) => { if (event.key === 'Escape') createOpen = false; }}>
      <div class="create-dialog" role="dialog" aria-modal="true" aria-labelledby="create-title" tabindex="-1">
        <button class="dialog-close" aria-label="关闭" onclick={() => (createOpen = false)}>×</button>
        <span class="dialog-mark"><span class="brand-mark" aria-hidden="true"><i></i><i></i><i></i><i></i></span></span>
        <p class="eyebrow">新建旅程</p>
        <h2 id="create-title">给这个世界一个名字</h2>
        <p class="dialog-copy">实例配置会保存在本机。当前先保存名称、版本和加载器；游戏文件安装将在下一阶段接入。</p>
        <form onsubmit={createInstance}>
          <label for="instance-name">实例名称</label>
          <input id="instance-name" bind:value={newName} maxlength="28" placeholder="例如：云杉山径" />
          <label for="instance-version">Minecraft 版本</label>
          <select id="instance-version" bind:value={newVersion}>
            {#each releaseVersions as version (version.id)}<option value={version.id}>{version.id}</option>{/each}
            {#if releaseVersions.length === 0}<option>1.21.4</option><option>1.21.1</option><option>1.20.1</option><option>1.19.4</option>{/if}
          </select>
          <label for="instance-loader">模组加载器</label>
          <select id="instance-loader" bind:value={newLoader}><option>原版</option><option>Fabric</option><option>Forge</option><option>NeoForge</option><option>Quilt</option></select>
          <button class="dialog-submit" type="submit" disabled={!newName.trim() || busy}>{busy ? '正在保存…' : '创建实例'} <span>→</span></button>
        </form>
      </div>
    </div>
  {/if}

  {#if settingsOpen}
    <div class="modal-backdrop" role="presentation" onclick={(event) => { if (event.target === event.currentTarget) settingsOpen = false; }}>
      <div class="create-dialog settings-dialog" role="dialog" aria-modal="true" aria-labelledby="settings-title" tabindex="-1">
        <button class="dialog-close" aria-label="关闭" onclick={() => (settingsOpen = false)}>×</button>
        <p class="eyebrow">本机设置</p>
        <h2 id="settings-title">游戏目录</h2>
        <p class="dialog-copy">新建实例会放在此目录的 instances 子目录中。已有实例不会被移动。</p>
        <form onsubmit={saveGameDirectory}>
          <label for="game-directory">存储位置</label>
          <input id="game-directory" bind:value={nextGameDirectory} spellcheck="false" />
          <p class="directory-note">启动器配置：{dataDirectory}</p>
          <button class="dialog-submit" type="submit" disabled={!nextGameDirectory.trim() || busy}>{busy ? '正在保存…' : '保存目录'} <span>→</span></button>
        </form>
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
        <h2 id="account-title">身份与登录</h2>

        {#if currentAccount}
          <div class="current-account">
            <span class="account-avatar large" style={`--avatar:${accountTint(currentAccount)};--avatar-ink:${accountInk(currentAccount)}`}>{accountInitial(currentAccount)}</span>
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

        {#if accounts.length > 1}
          <div class="account-list" role="list">
            {#each accounts as account (account.id)}
              <div class="account-row" role="listitem">
                <button class:chosen={account.id === selectedAccountId} class="account-option" onclick={() => chooseAccount(account.id)}>
                  <span class="account-avatar" style={`--avatar:${accountTint(account)};--avatar-ink:${accountInk(account)}`}>{accountInitial(account)}</span>
                  <span class="account-id"><b>{account.name}</b><small>{kindLabel[account.kind]}</small></span>
                  {#if account.id === selectedAccountId}<svg class="check-icon" viewBox="0 0 24 24" aria-label="当前账户"><path d="m5 12 4 4L19 6"/></svg>{/if}
                </button>
                <button class="account-remove" aria-label={`移除 ${account.name}`} onclick={() => removeAccount(account)}>×</button>
              </div>
            {/each}
          </div>
        {/if}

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
      </div>
    </div>
  {/if}

  {#if notice}<div class="toast" role="status"><span class="toast-dot"></span>{notice}</div>{/if}
</main>

<style>
  :global(*) { box-sizing: border-box; }
  :global(html) { min-width: 360px; min-height: 100%; background: #f3f5f3; }
  :global(body) { margin: 0; min-width: 360px; min-height: 100vh; color: #24302c; font-family: Inter, "Segoe UI", "Microsoft YaHei UI", sans-serif; font-size: 14px; -webkit-font-smoothing: antialiased; }
  :global(button), :global(input) { font: inherit; }
  :global(button:focus-visible), :global(a:focus-visible), :global(input:focus-visible) { outline: 3px solid #78a997; outline-offset: 3px; }
  .launcher-shell { --ink: #26342e; --muted: #7e8d85; --line: #e4e9e5; --accent: #487a66; display: flex; width: 100%; min-height: 100vh; background: #f5f7f4; }
  .sidebar { width: 216px; flex: 0 0 216px; display: flex; flex-direction: column; min-height: 100vh; padding: 28px 16px 18px; background: #fbfcfa; border-right: 1px solid #e7ebe7; }
  .brand { display: flex; align-items: center; gap: 11px; padding: 1px 12px 0; color: var(--ink); text-decoration: none; }
  .brand-mark { display: grid; grid-template-columns: repeat(2, 8px); grid-template-rows: repeat(2, 8px); gap: 3px; transform: rotate(-8deg); }
  .brand-mark i { display: block; background: #547c68; border-radius: 2px; }
  .brand-mark i:nth-child(2) { opacity: .72; transform: translateY(2px); }
  .brand-mark i:nth-child(3) { opacity: .52; transform: translateX(2px); }
  .brand-mark i:nth-child(4) { opacity: .85; }
  .brand-text { display: grid; gap: 2px; min-width: 0; }
  .brand-name { color: #2c3b33; font-size: 17px; font-weight: 750; letter-spacing: -.02em; line-height: 1; }
  .brand-full { color: #9aa79f; font-size: 9px; font-weight: 520; letter-spacing: .01em; line-height: 1; white-space: nowrap; }
  .nav-group { display: grid; gap: 6px; margin-top: 61px; }
  .nav-item { position: relative; display: flex; align-items: center; width: 100%; height: 43px; gap: 13px; padding: 0 12px; color: #718078; background: transparent; border: 0; border-radius: 8px; text-align: left; text-decoration: none; cursor: pointer; transition: color .16s ease, background .16s ease; }
  .nav-item:hover { color: #365b49; background: #f1f5f1; }
  .nav-item.active { color: #335c49; background: #eaf1ec; font-weight: 650; }
  .nav-item.active::before { position: absolute; top: 10px; bottom: 10px; left: -16px; width: 3px; content: ""; background: #5d8c72; border-radius: 0 3px 3px 0; }
  .nav-item svg, .icon-button svg, .stat-icon svg, .footer-pin svg, .switcher-button svg, .check-icon, .play-symbol svg { width: 18px; height: 18px; fill: none; stroke: currentColor; stroke-width: 1.7; stroke-linecap: round; stroke-linejoin: round; flex: 0 0 auto; }
  .sidebar-bottom { display: grid; gap: 13px; margin-top: auto; }
  .connection { display: flex; align-items: center; gap: 8px; padding: 0 12px; color: #8a9890; font-size: 12px; }
  .status-dot, .toast-dot { width: 7px; height: 7px; border-radius: 50%; background: #77a787; box-shadow: 0 0 0 3px #e8f2ea; }
  .settings { margin-bottom: 2px; }
  .profile { display: flex; align-items: center; width: 100%; gap: 10px; margin-top: 2px; padding: 13px 8px 2px; color: inherit; text-align: left; background: transparent; border: 0; border-top: 1px solid var(--line); cursor: pointer; transition: background .15s ease; }
  .profile:hover { background: #f2f6f2; }
  .profile-avatar { display: grid; width: 33px; height: 33px; flex: 0 0 auto; place-items: center; color: var(--avatar-ink, #47614e); background: var(--avatar, #dfe9dc); border-radius: 50%; font-size: 13px; font-weight: 700; }
  .profile-copy { display: grid; gap: 2px; min-width: 0; }
  .profile-copy b { overflow: hidden; color: #36433d; font-size: 12px; font-weight: 650; text-overflow: ellipsis; white-space: nowrap; }
  .profile-copy small { overflow: hidden; color: #99a39d; font-size: 11px; text-overflow: ellipsis; white-space: nowrap; }
  .profile-more { margin-left: auto; color: #9aa79f; font-size: 13px; font-weight: 700; letter-spacing: 1px; }
  .main-panel { position: relative; display: flex; flex: 1; flex-direction: column; min-width: 0; min-height: 100vh; }
  .topbar { display: flex; align-items: center; justify-content: space-between; height: 68px; flex: 0 0 68px; padding: 0 20px 0 38px; border-bottom: 1px solid #e9ede9; background: rgba(250,252,249,.76); }
  .breadcrumbs { display: flex; align-items: center; gap: 10px; color: #9aa59e; font-size: 12px; }
  .breadcrumbs b { color: #52625a; font-weight: 620; }
  .crumb-slash { color: #c5ccc7; }
  .top-actions { display: flex; align-items: center; gap: 20px; }
  .build-label { display: flex; align-items: center; gap: 8px; color: #94a098; font-size: 11px; }
  .build-label .status-dot { width: 6px; height: 6px; }
  .icon-button { display: flex; align-items: center; justify-content: center; width: 32px; height: 32px; color: #77857d; border: 0; border-radius: 7px; background: transparent; cursor: pointer; }
  .icon-button:hover { color: #355e4a; background: #eef3ef; }
  .icon-button svg { width: 17px; height: 17px; }
  .window-controls { display: flex; align-items: center; gap: 1px; margin-left: 2px; padding-left: 12px; border-left: 1px solid #e7ebe7; }
  .window-control { display: grid; width: 30px; height: 28px; place-items: center; color: #7d8a82; background: transparent; border: 0; border-radius: 6px; cursor: pointer; transition: color .14s ease, background .14s ease; }
  .window-control svg { width: 12px; height: 12px; fill: none; stroke: currentColor; stroke-width: 1.25; stroke-linecap: round; }
  .window-control:hover { color: #33513f; background: #eef3ef; }
  .window-control.close:hover { color: #fff; background: #c1584d; }
  .content-scroll { width: min(100%, 1180px); margin: 0 auto; padding: 30px 42px 126px; }
  .welcome-row { display: flex; align-items: end; justify-content: space-between; margin-bottom: 22px; }
  .eyebrow { display: flex; align-items: center; gap: 8px; margin: 0 0 11px; color: #688174; font-size: 11px; font-weight: 650; }
  .eyebrow-line { width: 17px; height: 1px; background: #82a28f; }
  h1 { margin: 0; color: #2b3932; font-size: clamp(27px, 3vw, 38px); font-weight: 680; letter-spacing: -.055em; line-height: 1.18; }
  h1 em { color: #67816e; font-style: normal; font-weight: 480; }
  .welcome-copy { margin: 10px 0 0; color: #839088; font-size: 13px; line-height: 1.7; }
  .date-note { display: flex; align-items: center; gap: 10px; margin-bottom: 4px; color: #93a099; font-size: 11px; line-height: 1.55; }
  .date-note b { color: #63766a; font-weight: 620; }
  .sun-icon { width: 21px; height: 21px; fill: none; stroke: #a98d58; stroke-width: 1.4; stroke-linecap: round; }
  .world-stage { position: relative; min-height: 286px; overflow: hidden; border: 1px solid #dce5dd; border-radius: 13px; background: #eaf0e7; }
  .stage-copy { position: relative; z-index: 2; width: 44%; min-height: 232px; padding: 26px 31px; background: linear-gradient(90deg, #eff3eb 65%, rgba(239,243,235,0)); }
  .stage-tag { display: inline-flex; align-items: center; gap: 7px; padding: 6px 9px; color: #697a6d; border: 1px solid rgba(122,145,126,.24); border-radius: 5px; background: rgba(255,255,255,.48); font-size: 10px; }
  .tiny-square { width: 6px; height: 6px; background: #779675; border-radius: 1px; }
  .stage-version { margin: 31px 0 7px; color: #8b998f; font-size: 11px; }
  .stage-copy h2 { margin: 0; color: #344539; font-size: clamp(27px, 3vw, 37px); font-weight: 690; letter-spacing: -.06em; }
  .stage-caption { margin: 8px 0 0; color: #809084; font-size: 12px; }
  .stage-progress { margin: 12px 0 0; color: #5d7f68; font-size: 11px; font-weight: 620; }
  .install-bar { width: 180px; height: 4px; margin-top: 7px; overflow: hidden; border-radius: 4px; background: #dbe5da; }
  .install-bar span { display: block; width: var(--fill, 6%); height: 100%; border-radius: inherit; background: #6f9a7c; transition: width .25s ease; }
  .map-art { position: absolute; inset: 0 0 0 28%; overflow: hidden; background: linear-gradient(122deg,#e7eee3,#dbe7db 57%,#d0e0d6); }
  .map-grid { position: absolute; inset: 0; opacity: .3; background-image: linear-gradient(90deg,rgba(255,255,255,.33) 1px,transparent 1px),linear-gradient(rgba(255,255,255,.33) 1px,transparent 1px); background-size: 42px 42px; mask-image: linear-gradient(90deg,transparent,#000 22%); }
  .contours { position: absolute; inset: -9% -4%; width: 108%; height: 118%; opacity: .47; fill: none; stroke: #a1b89f; stroke-width: 1; }
  .terrain { position: absolute; filter: drop-shadow(0 10px 12px rgba(68,96,76,.08)); }
  .terrain-one { width: 44%; height: 49%; top: 16%; left: 38%; background: #b9cdb3; clip-path: polygon(14% 5%,76% 0,100% 43%,76% 93%,25% 100%,0 56%); }
  .terrain-two { width: 35%; height: 37%; right: -2%; top: 6%; background: #c4d7bf; clip-path: polygon(5% 25%,59% 0,100% 20%,91% 82%,45% 100%,0 75%); }
  .terrain-three { width: 37%; height: 31%; top: 63%; left: 45%; background: #c6d7bb; clip-path: polygon(8% 15%,71% 0,100% 42%,71% 100%,22% 83%,0 47%); }
  .lake { position: absolute; width: 20%; height: 17%; top: 43%; left: 63%; background: #b5d5d4; border: 1px solid rgba(112,154,153,.24); border-radius: 54% 46% 59% 41% / 43% 38% 62% 57%; transform: rotate(-16deg); }
  .map-marker { position: absolute; top: 44%; left: 54%; display: grid; width: 29px; height: 29px; place-items: center; background: #fafcf8; border: 1px solid #97ad99; border-radius: 50%; box-shadow: 0 4px 13px rgba(47,76,55,.13); }
  .map-marker span { width: 9px; height: 9px; background: #5d866b; border-radius: 50%; box-shadow: 0 0 0 4px #e6eee5; }
  .map-label { position: absolute; color: #839782; font-size: 9px; letter-spacing: .06em; }
  .label-north { top: 24%; left: 59%; }
  .label-east { top: 69%; right: 12%; }
  .map-coordinates { position: absolute; right: 25px; bottom: 18px; color: #829385; font-family: ui-monospace, Consolas, monospace; font-size: 9px; letter-spacing: .06em; }
  .map-coordinates i { padding: 0 4px; color: #b0beb1; font-style: normal; }
  .map-compass { position: absolute; top: 20px; right: 23px; display: grid; justify-items: center; gap: 1px; color: #8a9d89; }
  .map-compass span { font-size: 8px; }
  .map-compass svg { width: 17px; height: 17px; fill: rgba(127,152,124,.32); stroke: #81967f; stroke-width: .8; }
  .map-scale { position: absolute; right: 27px; bottom: 43px; display: flex; align-items: center; gap: 6px; color: #85958a; }
  .map-scale span { width: 30px; height: 4px; border: 1px solid #96aa97; border-top: 0; }
  .map-scale small { font-size: 8px; }
  .stage-footer { position: relative; z-index: 2; display: flex; align-items: center; gap: 8px; height: 48px; padding: 0 23px; color: #859187; border-top: 1px solid rgba(139,162,142,.24); background: rgba(247,249,244,.68); font-size: 10px; }
  .stage-footer b { margin-left: auto; color: #728274; font-size: 10px; font-weight: 560; }
  .footer-pin svg { display: block; width: 14px; height: 14px; fill: none; stroke: #8a9a88; stroke-width: 1.6; stroke-linecap: round; stroke-linejoin: round; }
  .quick-row { margin-top: 26px; }
  .section-heading { display: flex; align-items: end; justify-content: space-between; margin-bottom: 13px; }
  .section-heading h3 { margin: 0; color: #3a4940; font-size: 15px; font-weight: 660; letter-spacing: -.02em; }
  .section-heading p { margin: 4px 0 0; color: #9aa49d; font-size: 11px; }
  .text-button { padding: 5px 0; color: #738679; background: transparent; border: 0; font-size: 11px; cursor: pointer; }
  .text-button:hover { color: #395f4c; }
  .text-button span { padding-left: 4px; }
  .quick-stats { display: flex; align-items: center; min-height: 81px; padding: 13px 19px; border: 1px solid #e4e9e5; border-radius: 9px; background: #fbfcfa; }
  .stat-block { display: flex; align-items: center; gap: 11px; flex: 1; min-width: 0; }
  .stat-icon { display: grid; width: 34px; height: 34px; flex: 0 0 auto; place-items: center; border-radius: 8px; }
  .stat-icon svg { width: 16px; height: 16px; }
  .stat-icon.green { color: #63836b; background: #edf3ed; }
  .stat-icon.blue { color: #6e8b9a; background: #edf2f3; }
  .stat-icon.amber { color: #a78d5c; background: #f5f1e8; }
  .stat-block > span:last-child { display: grid; gap: 3px; min-width: 0; }
  .stat-block small { overflow: hidden; color: #98a39b; font-size: 10px; text-overflow: ellipsis; white-space: nowrap; }
  .stat-block b { color: #4c5c51; font-size: 13px; font-weight: 650; white-space: nowrap; }
  .stat-block i { color: #98a39b; font-size: 10px; font-style: normal; font-weight: 450; }
  .stat-divider { width: 1px; height: 34px; margin: 0 18px; background: #e8ece8; }
  .launch-dock { position: fixed; z-index: 5; right: 0; bottom: 0; left: 216px; display: flex; align-items: center; justify-content: space-between; min-height: 95px; padding: 16px max(42px, calc((100vw - 1180px) / 2 + 42px)); border-top: 1px solid #e2e8e2; background: rgba(251,252,250,.96); box-shadow: 0 -8px 24px rgba(45,64,49,.035); backdrop-filter: blur(16px); }
  .active-world { display: flex; align-items: center; gap: 12px; }
  .world-swatch, .option-swatch { position: relative; display: block; overflow: hidden; background: var(--swatch); }
  .world-swatch { width: 47px; height: 47px; border: 3px solid #fff; border-radius: 8px; box-shadow: 0 0 0 1px #dce5dc; }
  .world-swatch::before, .option-swatch::before { position: absolute; top: 23%; left: 20%; width: 42%; height: 26%; content: ""; background: rgba(244,247,232,.68); clip-path: polygon(45% 0,100% 100%,0 100%); }
  .world-swatch::after, .option-swatch::after { position: absolute; right: 0; bottom: 0; left: 0; height: 34%; content: ""; background: rgba(42,76,55,.21); }
  .world-swatch span { position: absolute; right: 19%; bottom: 19%; width: 11px; height: 12px; background: rgba(249,247,224,.76); clip-path: polygon(25% 0,75% 0,100% 30%,75% 100%,25% 100%,0 30%); }
  .world-swatch i { position: absolute; z-index: 1; right: 16%; bottom: 17%; width: 4px; height: 6px; background: #57765d; }
  .world-meta { display: grid; gap: 4px; min-width: 112px; }
  .world-meta small { color: #94a097; font-size: 10px; }
  .world-meta b { color: #3d4e43; font-size: 14px; font-weight: 650; }
  .switcher-wrap { position: relative; }
  .switcher-button { display: grid; width: 34px; height: 34px; place-items: center; color: #73847a; border: 1px solid #e0e7e1; border-radius: 7px; background: #fff; cursor: pointer; transition: background .15s ease, border-color .15s ease, transform .15s ease; }
  .switcher-button:hover, .switcher-button.open { color: #3f6a51; border-color: #b8cbb9; background: #f2f7f1; }
  .switcher-button.open svg { transform: rotate(180deg); }
  .switcher-button svg { width: 16px; height: 16px; transition: transform .16s ease; }
  .dock-separator { width: 1px; height: 43px; margin: 0 auto 0 28px; background: #e8ece8; }
  .launch-actions { display: flex; align-items: center; }
  .launch-button { display: flex; align-items: center; gap: 13px; min-width: 190px; min-height: 55px; padding: 8px 15px; color: #f7faf7; text-align: left; border: 1px solid #406b55; border-radius: 8px; background: #527b63; box-shadow: 0 4px 12px rgba(61,103,74,.13); cursor: pointer; transition: background .15s ease, transform .15s ease, box-shadow .15s ease; }
  .launch-button:hover { background: #456f56; box-shadow: 0 7px 15px rgba(61,103,74,.18); transform: translateY(-1px); }
  .launch-button:active { transform: translateY(0); }
  .play-symbol { display: grid; width: 32px; height: 32px; flex: 0 0 auto; place-items: center; color: #527b63; border-radius: 6px; background: #e4eee3; }
  .play-symbol svg { width: 16px; height: 16px; fill: currentColor; stroke: none; }
  .launch-label { display: grid; gap: 2px; font-size: 13px; font-weight: 680; }
  .launch-label small { color: rgba(246,250,246,.72); font-size: 9px; font-weight: 450; }
  .launch-key { display: grid; width: 21px; height: 21px; margin-left: auto; place-items: center; color: rgba(255,255,255,.8); border: 1px solid rgba(255,255,255,.3); border-radius: 4px; font-size: 12px; }
  .instance-menu { position: absolute; z-index: 9; bottom: 51px; left: -78px; width: 264px; padding: 9px; border: 1px solid #e2e8e2; border-radius: 10px; background: #fff; box-shadow: 0 17px 45px rgba(36,52,40,.15); animation: menu-in .16s cubic-bezier(.2,.75,.25,1) both; transform-origin: bottom left; }
  @keyframes menu-in { from { opacity: 0; transform: translateY(5px) scale(.985); } to { opacity: 1; transform: translateY(0) scale(1); } }
  .menu-heading { display: flex; align-items: center; justify-content: space-between; padding: 7px 8px 9px; color: #506055; font-size: 11px; font-weight: 650; }
  .menu-heading small { color: #a0aaa2; font-size: 10px; font-weight: 500; }
  .instance-option { display: flex; align-items: center; width: 100%; gap: 10px; padding: 8px; color: #536157; border: 0; border-radius: 7px; background: #fff; text-align: left; cursor: pointer; }
  .instance-option:hover { background: #f4f7f3; }
  .instance-option.chosen { background: #eff5ef; }
  .instance-row { display: flex; align-items: center; gap: 2px; }
  .instance-row .instance-option { flex: 1; min-width: 0; }
  .delete-instance { display: grid; width: 25px; height: 25px; flex: 0 0 auto; place-items: center; color: #9a837d; border: 0; border-radius: 5px; background: transparent; font-size: 17px; cursor: pointer; }
  .delete-instance:hover { color: #9e5249; background: #faece9; }
  .install-mini { display: grid; width: 25px; height: 25px; flex: 0 0 auto; place-items: center; color: #5c8068; background: #eef5ef; border: 0; border-radius: 5px; font-size: 14px; cursor: pointer; }
  .install-mini:hover { color: #335c44; background: #e2eee3; }
  .option-swatch { width: 31px; height: 31px; flex: 0 0 auto; border-radius: 6px; }
  .option-swatch i { position: absolute; z-index: 1; right: 22%; bottom: 17%; width: 4px; height: 6px; background: #f7f2d9; }
  .option-copy { display: grid; gap: 3px; min-width: 0; }
  .option-copy b { overflow: hidden; color: #4a584d; font-size: 11px; font-weight: 620; text-overflow: ellipsis; white-space: nowrap; }
  .option-copy small { color: #9aa59d; font-size: 9px; }
  .check-icon { width: 15px; height: 15px; margin-left: auto; color: #568165; }
  .menu-divider { height: 1px; margin: 6px 4px; background: #edf0ed; }
  .new-instance-link { display: flex; align-items: center; width: 100%; gap: 7px; padding: 8px; color: #668171; border: 0; border-radius: 6px; background: #fff; text-align: left; font-size: 10px; cursor: pointer; }
  .new-instance-link:hover { background: #f4f7f3; }
  .plus-icon { position: relative; display: inline-block; width: 12px; height: 12px; }
  .plus-icon::before, .plus-icon::after { position: absolute; top: 5px; left: 2px; width: 8px; height: 1.5px; content: ""; background: currentColor; }
  .plus-icon::after { transform: rotate(90deg); }
  .modal-backdrop { position: fixed; z-index: 20; inset: 0; display: grid; place-items: center; padding: 24px; background: rgba(35,48,39,.25); backdrop-filter: blur(3px); }
  .create-dialog { position: relative; width: min(100%, 420px); padding: 31px; border: 1px solid #e4eae4; border-radius: 13px; background: #fbfcfa; box-shadow: 0 25px 80px rgba(35,48,39,.2); animation: menu-in .2s ease both; }
  .dialog-close { position: absolute; top: 15px; right: 17px; width: 30px; height: 30px; color: #829087; border: 0; border-radius: 6px; background: transparent; font-size: 21px; cursor: pointer; }
  .dialog-close:hover { background: #eef2ee; }
  .dialog-mark { display: grid; width: 42px; height: 42px; margin-bottom: 21px; place-items: center; border-radius: 9px; background: #eaf1e9; }
  .dialog-mark .brand-mark { transform: scale(1.05) rotate(-8deg); }
  .create-dialog .eyebrow { margin-bottom: 8px; font-size: 10px; }
  .create-dialog h2 { margin: 0; color: #304035; font-size: 22px; font-weight: 680; letter-spacing: -.045em; }
  .dialog-copy { margin: 9px 0 24px; color: #89968d; font-size: 12px; line-height: 1.65; }
  .create-dialog form { display: grid; gap: 9px; }
  .create-dialog label { color: #607066; font-size: 11px; font-weight: 600; }
  .create-dialog input, .create-dialog select { width: 100%; height: 43px; padding: 0 12px; color: #334339; border: 1px solid #dfe6df; border-radius: 6px; background: #fff; }
  .create-dialog select { cursor: pointer; }
  .create-dialog input::placeholder { color: #b4bdb6; }
  .dialog-submit { display: flex; align-items: center; justify-content: space-between; height: 43px; margin-top: 6px; padding: 0 13px; color: white; border: 1px solid #527b63; border-radius: 6px; background: #527b63; font-size: 12px; font-weight: 620; cursor: pointer; }
  .dialog-submit:hover:enabled { background: #456f56; }
  .dialog-submit:disabled { color: #aeb8af; border-color: #e7ece6; background: #eff2ee; cursor: not-allowed; }
  .dialog-submit span { font-size: 16px; }
  .directory-note { overflow-wrap: anywhere; margin: 1px 0 5px; color: #79877e; font-size: 10px; line-height: 1.5; }
  .dialog-actions { display: flex; justify-content: flex-end; gap: 9px; margin-top: 23px; }
  .cancel-button, .danger-button { min-width: 88px; height: 39px; padding: 0 13px; border: 1px solid #dfe6df; border-radius: 6px; cursor: pointer; font-size: 11px; }
  .cancel-button { color: #647269; background: white; }
  .cancel-button:hover { background: #f4f6f3; }
  .danger-button { color: white; border-color: #9d5149; background: #a75c53; }
  .danger-button:hover:enabled { background: #914b44; }
  .danger-button:disabled { opacity: .55; cursor: wait; }

  .account-dialog { width: min(100%, 462px); max-height: min(88vh, 760px); overflow-y: auto; }
  .current-account { display: flex; align-items: center; gap: 11px; margin: 16px 0 6px; padding: 12px 13px; border: 1px solid #e2e9e2; border-radius: 9px; background: #f4f7f3; }
  .account-avatar { display: grid; width: 30px; height: 30px; flex: 0 0 auto; place-items: center; color: var(--avatar-ink, #47614e); background: var(--avatar, #dfe9dc); border-radius: 50%; font-size: 12px; font-weight: 700; }
  .account-avatar.large { width: 38px; height: 38px; font-size: 15px; }
  .account-id { display: grid; gap: 3px; min-width: 0; }
  .account-id b { overflow: hidden; color: #33423a; font-size: 13px; font-weight: 660; text-overflow: ellipsis; white-space: nowrap; }
  .account-id small { overflow: hidden; color: #93a099; font-size: 10px; text-overflow: ellipsis; white-space: nowrap; }
  .account-state { margin-left: auto; padding: 4px 8px; color: #4f7a61; white-space: nowrap; border: 1px solid #cfe0d3; border-radius: 20px; background: #edf4ee; font-size: 10px; }
  .account-state.weak { color: #96724a; border-color: #e8dcc8; background: #f7f1e6; }
  .inline-action { margin-bottom: 4px; padding: 5px 0; color: #5c7f6a; background: none; border: 0; font-size: 11px; text-decoration: underline; text-underline-offset: 3px; cursor: pointer; }
  .account-list { display: grid; gap: 2px; margin: 10px 0 2px; padding: 6px; border: 1px solid #e6ebe6; border-radius: 9px; }
  .account-row { display: flex; align-items: center; gap: 2px; }
  .account-option { display: flex; flex: 1; align-items: center; gap: 9px; min-width: 0; padding: 7px 8px; color: #4a584d; background: transparent; border: 0; border-radius: 7px; text-align: left; cursor: pointer; }
  .account-option:hover { background: #f4f7f3; }
  .account-option.chosen { background: #eff5ef; }
  .account-remove { display: grid; width: 24px; height: 24px; flex: 0 0 auto; place-items: center; color: #9a837d; background: transparent; border: 0; border-radius: 5px; font-size: 16px; cursor: pointer; }
  .account-remove:hover { color: #9e5249; background: #faece9; }
  .auth-tabs { display: flex; gap: 3px; margin: 16px 0 12px; padding: 3px; border: 1px solid #e6ebe6; border-radius: 8px; background: #f5f8f4; }
  .auth-tabs button { flex: 1; height: 30px; color: #7b8a81; background: transparent; border: 0; border-radius: 6px; font-size: 11px; cursor: pointer; transition: color .15s ease, background .15s ease; }
  .auth-tabs button:hover { color: #45604f; }
  .auth-tabs button.active { color: #35563f; background: #fff; box-shadow: 0 1px 3px rgba(40,60,45,.09); font-weight: 620; }
  .auth-note { margin: 0 0 11px; color: #8a978e; font-size: 11px; line-height: 1.65; }
  .auth-form { display: grid; gap: 8px; }
  .auth-form label { color: #607066; font-size: 11px; font-weight: 600; }
  .auth-form input { width: 100%; height: 40px; padding: 0 11px; color: #334339; border: 1px solid #dfe6df; border-radius: 6px; background: #fff; }
  .auth-form input::placeholder { color: #b4bdb6; }
  .code-box { display: flex; align-items: center; gap: 10px; margin-bottom: 11px; padding: 12px 14px; border: 1px dashed #c8d8c9; border-radius: 8px; background: #f6f9f5; }
  .code-box b { flex: 1; color: #2f4636; font-family: ui-monospace, Consolas, monospace; font-size: 19px; font-weight: 680; letter-spacing: .18em; }
  .code-box button { padding: 5px 10px; color: #4f7460; background: #fff; border: 1px solid #d8e2d8; border-radius: 5px; font-size: 10px; cursor: pointer; }
  .code-box button:hover { background: #eef4ee; }
  .device-actions { display: flex; align-items: center; justify-content: space-between; gap: 10px; margin-bottom: 6px; }
  .ghost-button { height: 34px; padding: 0 12px; color: #4f7460; background: #fff; border: 1px solid #d5e0d6; border-radius: 6px; font-size: 11px; cursor: pointer; }
  .ghost-button:hover { background: #f1f6f1; }
  .waiting { display: flex; align-items: center; gap: 7px; color: #93a099; font-size: 10px; }
  .spinner { width: 11px; height: 11px; border: 1.6px solid #d3ded4; border-top-color: #6f9179; border-radius: 50%; animation: spin .8s linear infinite; }
  @keyframes spin { to { transform: rotate(360deg); } }
  .dialog-submit.wide { width: 100%; }
  .link-button { display: block; width: 100%; margin-top: 9px; padding: 2px 0; color: #87958c; background: none; border: 0; font-size: 10px; text-align: center; cursor: pointer; }
  .link-button:hover { color: #4a6a56; }
  .auth-error { margin: 12px 0 0; padding: 9px 11px; color: #8f4a43; background: #fbeeec; border: 1px solid #f0d9d5; border-radius: 6px; font-size: 11px; line-height: 1.6; }
  .launch-button:disabled { opacity: .55; cursor: wait; transform: none; }
  .toast { position: fixed; z-index: 30; right: 26px; bottom: 112px; display: flex; align-items: center; gap: 10px; padding: 12px 15px; color: #506055; border: 1px solid #e1e8e1; border-radius: 7px; background: #fff; box-shadow: 0 8px 24px rgba(39,56,43,.1); font-size: 11px; animation: menu-in .16s ease both; }
  .toast-dot { width: 6px; height: 6px; box-shadow: none; }

  @media (max-width: 900px) {
    .sidebar { width: 68px; flex-basis: 68px; padding: 24px 9px 15px; align-items: center; }
    .brand { padding: 0; }
    .brand-text, .nav-item span, .connection span:not(.status-dot), .profile-copy, .profile-more { display: none; }
    .nav-group { width: 100%; margin-top: 52px; }
    .nav-item { justify-content: center; padding: 0; }
    .nav-item.active::before { left: -9px; }
    .sidebar-bottom { width: 100%; justify-items: center; }
    .connection { padding: 0; }
    .profile { justify-content: center; width: 100%; padding: 13px 0 0; }
    .topbar { padding: 0 24px; }
    .content-scroll { padding: 31px 24px 140px; }
    .launch-dock { left: 68px; padding-right: 24px; padding-left: 24px; }
  }
  @media (max-width: 620px) {
    .sidebar { width: 56px; flex-basis: 56px; }
    .topbar { height: 58px; flex-basis: 58px; padding: 0 15px; }
    .top-actions { gap: 9px; }
    .build-label { display: none; }
    .content-scroll { padding: 25px 15px 132px; }
    .welcome-row { align-items: start; margin-bottom: 18px; }
    h1 { font-size: 27px; }
    .welcome-copy { max-width: 270px; font-size: 11px; }
    .date-note { display: none; }
    .world-stage { min-height: 268px; }
    .stage-copy { width: 65%; min-height: 220px; padding: 21px 18px; background: linear-gradient(90deg,#eff3eb 70%,rgba(239,243,235,0)); }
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
    .launch-dock { left: 56px; min-height: 79px; gap: 10px; padding: 10px 12px; }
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
    .toast { right: 12px; bottom: 94px; left: 68px; justify-content: center; text-align: center; }
  }
  @media (prefers-reduced-motion: reduce) {
    *, *::before, *::after { scroll-behavior: auto !important; animation-duration: .01ms !important; animation-iteration-count: 1 !important; transition-duration: .01ms !important; }
  }
</style>
