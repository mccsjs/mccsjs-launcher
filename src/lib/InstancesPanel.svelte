<script lang="ts">
  import { invoke } from '@tauri-apps/api/core';
  import { fade, fly } from 'svelte/transition';

  type Instance = {
    id: string;
    name: string;
    version: string;
    loader: string;
    color: string;
    createdAt: number;
    gameDirectory: string;
    installed: boolean;
    lastPlayed: number | null;
    pinned: boolean;
    group: string | null;
  };

  type Props = {
    instances: {
      id: string;
      name: string;
      version: string;
      loader: string;
      color: string;
      createdAt: number;
      gameDirectory: string;
      installed: boolean;
      lastPlayed: number | null;
      pinned: boolean;
      group: string | null;
    }[];
    groups: { id: string; name: string; color: string }[];
    selectedId: string | null;
    onSelect: (id: string) => void;
    onCreate: () => void;
    onSnapshot: (snapshot: {
      instances: Instance[];
      selectedInstanceId: string | null;
      instanceGroups: { id: string; name: string; color: string }[];
    }) => void;
    onBack: () => void;
  };

  let { instances, groups, selectedId, onSelect, onCreate, onSnapshot, onBack }: Props = $props();

  type SortKey = 'pinned' | 'name' | 'created' | 'lastPlayed';
  let sort = $state<SortKey>('pinned');
  let view = $state<'grid' | 'list'>('grid');
  let keyword = $state('');
  let activeGroup = $state<string>('all');
  let menuOpen = $state<string | null>(null);
  let renameTarget = $state<Instance | null>(null);
  let newGroupName = $state('');
  let renameGroupName = $state('');
  let renameGroupTarget = $state<{ id: string; name: string } | null>(null);
  let moveTarget = $state<Instance | null>(null);
  let deleteTarget = $state<Instance | null>(null);
  let busy = $state(false);
  let notice = $state('');
  let noticeTimer: ReturnType<typeof setTimeout>;
  let debounce: ReturnType<typeof setTimeout>;

  const sortOptions: { value: SortKey; label: string }[] = [
    { value: 'pinned', label: '置顶优先' },
    { value: 'name', label: '名称' },
    { value: 'created', label: '创建时间' },
    { value: 'lastPlayed', label: '最近游玩' },
  ];

  const loaderColors: Record<string, string> = {
    '原版': '#7b9b67',
    'Fabric': '#6b8cce',
    'Forge': '#bf8d5e',
    'NeoForge': '#8c7e9d',
    'Quilt': '#5e9d8c',
  };

  function relativeTime(ts: number | null): string {
    if (!ts) return '从未游玩';
    const diff = Date.now() / 1000 - ts;
    if (diff < 60) return '刚刚';
    if (diff < 3600) return `${Math.floor(diff / 60)} 分钟前`;
    if (diff < 86400) return `${Math.floor(diff / 3600)} 小时前`;
    if (diff < 604800) return `${Math.floor(diff / 86400)} 天前`;
    return new Date(ts * 1000).toLocaleDateString('zh-CN');
  }

  const filtered = $derived.by(() => {
    let list = instances;
    if (activeGroup !== 'all') {
      list = list.filter((i) => i.group === activeGroup);
    }
    const q = keyword.trim().toLowerCase();
    if (q) {
      list = list.filter((i) =>
        `${i.name} ${i.version} ${i.loader} ${i.group ?? ''}`.toLowerCase().includes(q)
      );
    }
    const sorted = [...list];
    sorted.sort((a, b) => {
      if (sort === 'pinned') {
        if (a.pinned !== b.pinned) return a.pinned ? -1 : 1;
        return (b.lastPlayed ?? 0) - (a.lastPlayed ?? 0);
      }
      if (sort === 'name') return a.name.localeCompare(b.name, 'zh');
      if (sort === 'created') return b.createdAt - a.createdAt;
      return (b.lastPlayed ?? 0) - (a.lastPlayed ?? 0);
    });
    return sorted;
  });

  const groupCounts = $derived.by(() => {
    const counts: Record<string, number> = { all: instances.length };
    for (const i of instances) {
      const key = i.group ?? 'ungrouped';
      counts[key] = (counts[key] ?? 0) + 1;
    }
    return counts;
  });

  function showNotice(msg: string) {
    notice = msg;
    clearTimeout(noticeTimer);
    noticeTimer = setTimeout(() => (notice = ''), 2600);
  }

  async function doAction(fn: () => Promise<void>) {
    busy = true;
    try {
      await fn();
    } catch (e) {
      showNotice(String(e));
    } finally {
      busy = false;
    }
  }

  async function renameInstance() {
    if (!renameTarget) return;
    await doAction(async () => {
      onSnapshot(await invoke('rename_instance', { id: renameTarget!.id, name: renameTarget!.name }));
      renameTarget = null;
    });
  }

  async function togglePin(inst: Instance) {
    await doAction(async () => {
      onSnapshot(await invoke('toggle_instance_pin', { id: inst.id }));
    });
  }

  async function openDir(inst: Instance) {
    await doAction(async () => {
      await invoke('open_instance_directory', { id: inst.id });
    });
  }

  async function cloneInstance(inst: Instance) {
    await doAction(async () => {
      onSnapshot(await invoke('clone_instance', { id: inst.id }));
      showNotice('实例已克隆');
    });
  }

  async function deleteInstance() {
    if (!deleteTarget) return;
    await doAction(async () => {
      onSnapshot(await invoke('delete_instance', { id: deleteTarget!.id }));
      deleteTarget = null;
      showNotice('实例记录已删除');
    });
  }

  async function moveInstance() {
    if (!moveTarget) return;
    await doAction(async () => {
      onSnapshot(await invoke('set_instance_group', { id: moveTarget!.id, group: null }));
      moveTarget = null;
    });
  }

  async function createGroup() {
    const name = newGroupName.trim();
    if (!name) return;
    await doAction(async () => {
      onSnapshot(await invoke('create_instance_group', { name }));
      newGroupName = '';
      showNotice('分组已创建');
    });
  }

  async function renameGroup() {
    if (!renameGroupTarget) return;
    const name = renameGroupName.trim();
    if (!name) return;
    await doAction(async () => {
      onSnapshot(await invoke('rename_instance_group', { id: renameGroupTarget!.id, name }));
      renameGroupTarget = null;
    });
  }

  async function deleteGroup(id: string) {
    await doAction(async () => {
      onSnapshot(await invoke('delete_instance_group', { id }));
      if (activeGroup === id) activeGroup = 'all';
      showNotice('分组已删除');
    });
  }

  function closeMenu() {
    menuOpen = null;
  }

  function onDocumentClick(e: MouseEvent) {
    const target = e.target as HTMLElement;
    if (!target.closest('.card-menu') && !target.closest('.group-menu')) {
      closeMenu();
    }
  }

  import { onMount } from 'svelte';
  onMount(() => {
    document.addEventListener('click', onDocumentClick);
    return () => document.removeEventListener('click', onDocumentClick);
  });
</script>

<svelte:window on:keydown={(e) => { if (e.key === 'Escape') { closeMenu(); onBack(); } }} />

<div class="instances-page">
  <header class="ip-header">
    <button class="back-btn" onclick={onBack} aria-label="返回">
      <svg viewBox="0 0 24 24"><path d="m15 5-7 7 7 7"/></svg>
    </button>
    <h1>实例库</h1>
    <span class="count-badge">{instances.length}</span>
    <button class="new-btn" onclick={onCreate}>
      <svg viewBox="0 0 24 24"><path d="M12 5v14M5 12h14"/></svg>
      新建实例
    </button>
  </header>

  <div class="ip-toolbar">
    <div class="search-wrap">
      <svg class="search-icon" viewBox="0 0 24 24"><circle cx="11" cy="11" r="7"/><path d="m20 20-3.5-3.5"/></svg>
      <input type="text" placeholder="搜索实例…" bind:value={keyword} />
    </div>
    <select class="sort-select" bind:value={sort}>
      {#each sortOptions as opt}<option value={opt.value}>{opt.label}</option>{/each}
    </select>
    <div class="view-toggle">
      <button class:active={view === 'grid'} onclick={() => (view = 'grid')} aria-label="网格视图">
        <svg viewBox="0 0 24 24"><rect x="4" y="4" width="7" height="7" rx="1"/><rect x="13" y="4" width="7" height="7" rx="1"/><rect x="4" y="13" width="7" height="7" rx="1"/><rect x="13" y="13" width="7" height="7" rx="1"/></svg>
      </button>
      <button class:active={view === 'list'} onclick={() => (view = 'list')} aria-label="列表视图">
        <svg viewBox="0 0 24 24"><path d="M4 6h16M4 12h16M4 18h16"/></svg>
      </button>
    </div>
  </div>

  <div class="group-chips">
    <button class="chip" class:active={activeGroup === 'all'} onclick={() => (activeGroup = 'all')}>
      全部 <span class="chip-count">{groupCounts.all ?? 0}</span>
    </button>
    {#each groups as g}
      <button class="chip" class:active={activeGroup === g.name} onclick={() => (activeGroup = g.name)}>
        <span class="chip-dot" style={`background:${g.color}`}></span>
        {g.name} <span class="chip-count">{groupCounts[g.name] ?? 0}</span>
      </button>
    {/each}
    <button class="chip add-chip" aria-label="新建分组" onclick={() => (newGroupName = '', (document.querySelector('.group-add-input') as HTMLElement)?.focus())}>
      <svg viewBox="0 0 24 24"><path d="M12 5v14M5 12h14"/></svg>
    </button>
    {#if newGroupName.trim() !== ''}
      <input class="group-add-input" bind:value={newGroupName} placeholder="分组名" onkeydown={(e) => { if (e.key === 'Enter') createGroup(); if (e.key === 'Escape') newGroupName = ''; }} />
    {/if}
    {#each groups as g}
      <span class="group-menu-wrap">
        <button class="group-more" onclick={(e) => { e.stopPropagation(); renameGroupTarget = { id: g.id, name: g.name }; renameGroupName = g.name; }}>⋮</button>
      </span>
    {/each}
  </div>

  {#if notice}
    <div class="ip-notice" transition:fly|local={{ y: -12, duration: 200 }}>{notice}</div>
  {/if}

  {#if filtered.length === 0}
    <div class="empty-state">
      <svg viewBox="0 0 64 64" class="empty-icon"><rect x="12" y="14" width="40" height="36" rx="4" fill="none" stroke="currentColor" stroke-width="2"/><path d="M12 24h40M22 14v36M42 14v36" fill="none" stroke="currentColor" stroke-width="1.5"/></svg>
      <p>{instances.length === 0 ? '还没有实例，去创建第一个吧' : '没有匹配的实例'}</p>
      {#if instances.length === 0}<button class="primary empty-create" onclick={onCreate}>新建实例</button>{/if}
    </div>
  {:else}
    {#if view === 'grid'}
      <div class="grid" role="list">
        {#each filtered as inst, i (inst.id)}
          <article class="card" in:fly|local={{ x: 20, duration: 200, delay: i * 30 }}>
            <div class="card-cover" style={`--cover:${inst.color}`}>
              <span class="cover-letter">{inst.name.slice(0, 1).toUpperCase()}</span>
              {#if inst.pinned}<span class="pin-badge" title="已置顶"><svg viewBox="0 0 24 24"><path d="M12 2v6l3-1 1 4 3 1v2H8v-2l3-1 1-4 3 1z" fill="currentColor"/></svg></span>{/if}
              <button class="card-menu-btn" onclick={(e) => { e.stopPropagation(); menuOpen = menuOpen === inst.id ? null : inst.id; }} aria-label="更多操作">
                <svg viewBox="0 0 24 24"><circle cx="12" cy="5" r="1.5" fill="currentColor"/><circle cx="12" cy="12" r="1.5" fill="currentColor"/><circle cx="12" cy="19" r="1.5" fill="currentColor"/></svg>
              </button>
              {#if menuOpen === inst.id}
                <div class="card-menu" role="menu">
                  <button role="menuitem" onclick={() => { renameTarget = inst; menuOpen = null; }}>重命名</button>
                  <button role="menuitem" onclick={() => { togglePin(inst); menuOpen = null; }}>{inst.pinned ? '取消置顶' : '置顶'}</button>
                  <button role="menuitem" onclick={() => { openDir(inst); menuOpen = null; }}>打开目录</button>
                  <button role="menuitem" onclick={() => { cloneInstance(inst); menuOpen = null; }}>克隆</button>
                  <button role="menuitem" onclick={() => { moveTarget = inst; menuOpen = null; }}>移出分组</button>
                  <button role="menuitem" class="danger" onclick={() => { deleteTarget = inst; menuOpen = null; }}>删除</button>
                </div>
              {/if}
            </div>
            <div class="card-body">
              <h3 class="card-name">{inst.name}</h3>
              <div class="card-meta">
                <span class="loader-tag" style={`--lc:${loaderColors[inst.loader] ?? '#888'}`}>{inst.loader}</span>
                <span class="ver-tag">{inst.version}</span>
              </div>
              <div class="card-time">
                <svg viewBox="0 0 24 24" class="time-icon"><circle cx="12" cy="12" r="9"/><path d="M12 7v5l3 2"/></svg>
                {relativeTime(inst.lastPlayed)}
              </div>
              {#if inst.group}<span class="group-tag">{inst.group}</span>{/if}
            </div>
            <button class="card-select" class:selected={inst.id === selectedId} onclick={() => onSelect(inst.id)} aria-label={`选择 ${inst.name}`}>
              <svg viewBox="0 0 24 24"><path d="M8 5v14l11-7z" fill="currentColor"/></svg>
            </button>
          </article>
        {/each}
      </div>
    {:else}
      <div class="list" role="list">
        {#each filtered as inst, i (inst.id)}
          <article class="list-row" in:fly|local={{ x: 20, duration: 200, delay: i * 20 }}>
            <span class="list-swatch" style={`--cover:${inst.color}`}></span>
            <div class="list-info">
              <div class="list-name">{inst.name}{#if inst.pinned}<span class="list-pin">★</span>{/if}</div>
              <div class="list-meta">
                <span class="loader-tag" style={`--lc:${loaderColors[inst.loader] ?? '#888'}`}>{inst.loader}</span>
                <span>{inst.version}</span>
                <span class="list-time">{relativeTime(inst.lastPlayed)}</span>
              </div>
            </div>
            <button class="list-select" class:selected={inst.id === selectedId} onclick={() => onSelect(inst.id)} aria-label={`选择 ${inst.name}`}>
              <svg viewBox="0 0 24 24"><path d="M8 5v14l11-7z" fill="currentColor"/></svg>
            </button>
            <button class="list-menu-btn" onclick={(e) => { e.stopPropagation(); menuOpen = menuOpen === inst.id ? null : inst.id; }} aria-label="更多">
              <svg viewBox="0 0 24 24"><circle cx="12" cy="5" r="1.5" fill="currentColor"/><circle cx="12" cy="12" r="1.5" fill="currentColor"/><circle cx="12" cy="19" r="1.5" fill="currentColor"/></svg>
            </button>
            {#if menuOpen === inst.id}
              <div class="card-menu list-menu">
                <button role="menuitem" onclick={() => { renameTarget = inst; menuOpen = null; }}>重命名</button>
                <button role="menuitem" onclick={() => { togglePin(inst); menuOpen = null; }}>{inst.pinned ? '取消置顶' : '置顶'}</button>
                <button role="menuitem" onclick={() => { openDir(inst); menuOpen = null; }}>打开目录</button>
                <button role="menuitem" onclick={() => { cloneInstance(inst); menuOpen = null; }}>克隆</button>
                <button role="menuitem" onclick={() => { moveTarget = inst; menuOpen = null; }}>移出分组</button>
                <button role="menuitem" class="danger" onclick={() => { deleteTarget = inst; menuOpen = null; }}>删除</button>
              </div>
            {/if}
          </article>
        {/each}
      </div>
    {/if}
  {/if}
</div>

{#if renameTarget}
  <div class="modal-backdrop" role="presentation" onclick={(e) => { if (e.target === e.currentTarget) renameTarget = null; }} onkeydown={(e) => { if (e.key === 'Escape') renameTarget = null; }}>
    <div class="modal" role="dialog" aria-modal="true">
      <h3>重命名「{renameTarget.name}」</h3>
      <input type="text" bind:value={renameTarget.name} maxlength="28" onkeydown={(e) => { if (e.key === 'Enter') renameInstance(); if (e.key === 'Escape') renameTarget = null; }} />
      <div class="modal-actions">
        <button onclick={() => (renameTarget = null)}>取消</button>
        <button class="primary" disabled={busy || !renameTarget.name.trim()} onclick={renameInstance}>确认</button>
      </div>
    </div>
  </div>
{/if}

{#if deleteTarget}
  <div class="modal-backdrop" role="presentation" onclick={(e) => { if (e.target === e.currentTarget) deleteTarget = null; }} onkeydown={(e) => { if (e.key === 'Escape') deleteTarget = null; }}>
    <div class="modal" role="alertdialog" aria-modal="true">
      <h3>删除「{deleteTarget.name}」？</h3>
      <p class="modal-note">只会移除启动器里的实例记录。游戏文件、模组和存档都会保留在磁盘上。</p>
      <div class="modal-actions">
        <button onclick={() => (deleteTarget = null)}>取消</button>
        <button class="danger" disabled={busy} onclick={deleteInstance}>删除记录</button>
      </div>
    </div>
  </div>
{/if}

{#if renameGroupTarget}
  <div class="modal-backdrop" role="presentation" onclick={(e) => { if (e.target === e.currentTarget) renameGroupTarget = null; }} onkeydown={(e) => { if (e.key === 'Escape') renameGroupTarget = null; }}>
    <div class="modal" role="dialog" aria-modal="true">
      <h3>重命名分组「{renameGroupTarget.name}」</h3>
      <input type="text" bind:value={renameGroupName} maxlength="16" onkeydown={(e) => { if (e.key === 'Enter') renameGroup(); if (e.key === 'Escape') renameGroupTarget = null; }} />
      <div class="modal-actions">
        <button onclick={() => (renameGroupTarget = null)}>取消</button>
        <button class="primary" disabled={busy || !renameGroupName.trim()} onclick={renameGroup}>确认</button>
      </div>
    </div>
  </div>
{/if}

<style>
  .instances-page { display: flex; flex-direction: column; gap: 16px; }

  .ip-header { display: flex; align-items: center; gap: 12px; }
  .ip-header h1 { font-size: 22px; font-weight: 700; margin: 0; }
  .count-badge { font-size: 13px; color: #8a8f98; background: #f0f1f3; padding: 2px 10px; border-radius: 20px; }
  .new-btn { display: flex; align-items: center; gap: 5px; height: 34px; margin-left: auto; padding: 0 13px; color: #fff; border: 1px solid #527b63; border-radius: 9px; background: #527b63; font-size: 12px; cursor: pointer; }
  .new-btn:hover { background: #456f56; }
  .new-btn svg { width: 15px; height: 15px; fill: none; stroke: currentColor; stroke-width: 2; stroke-linecap: round; }
  .empty-create { margin-top: 12px; }
  .back-btn { display: grid; place-items: center; width: 36px; height: 36px; border: none; border-radius: 10px; background: #f0f1f3; cursor: pointer; color: #2c2e31; }
  .back-btn svg { width: 20px; height: 20px; fill: none; stroke: currentColor; stroke-width: 2; }

  .ip-toolbar { display: flex; gap: 10px; align-items: center; }
  .search-wrap { flex: 1; position: relative; }
  .search-icon { position: absolute; left: 12px; top: 50%; transform: translateY(-50%); width: 18px; height: 18px; fill: none; stroke: #8a8f98; stroke-width: 2; }
  .search-wrap input { width: 100%; padding: 8px 12px 8px 36px; border: 1px solid #d8dade; border-radius: 10px; font-size: 14px; background: #fff; }
  .sort-select { padding: 8px 12px; border: 1px solid #d8dade; border-radius: 10px; font-size: 14px; background: #fff; cursor: pointer; }
  .view-toggle { display: flex; gap: 4px; }
  .view-toggle button { display: grid; place-items: center; width: 36px; height: 36px; border: 1px solid #d8dade; border-radius: 10px; background: #fff; cursor: pointer; color: #5a5e66; }
  .view-toggle button.active { background: #2c2e31; color: #fff; border-color: #2c2e31; }
  .view-toggle button svg { width: 18px; height: 18px; fill: none; stroke: currentColor; stroke-width: 2; }

  .group-chips { display: flex; gap: 6px; flex-wrap: wrap; align-items: center; }
  .chip { display: inline-flex; align-items: center; gap: 5px; padding: 5px 12px; border: 1px solid #d8dade; border-radius: 20px; font-size: 13px; background: #fff; cursor: pointer; color: #2c2e31; }
  .chip.active { background: #2c2e31; color: #fff; border-color: #2c2e31; }
  .chip-dot { width: 8px; height: 8px; border-radius: 50%; }
  .chip-count { font-size: 11px; color: #8a8f98; }
  .chip.active .chip-count { color: #b0b4ba; }
  .add-chip { padding: 5px 10px; }
  .add-chip svg { width: 14px; height: 14px; fill: none; stroke: currentColor; stroke-width: 2; }
  .group-add-input { padding: 5px 10px; border: 1px solid #d8dade; border-radius: 20px; font-size: 13px; width: 100px; }
  .group-menu-wrap { display: inline-flex; }
  .group-more { border: none; background: none; cursor: pointer; font-size: 16px; color: #8a8f98; padding: 0 2px; }

  .ip-notice { padding: 8px 14px; background: #eef6ee; border: 1px solid #c8e0c8; border-radius: 10px; font-size: 13px; color: #3a6a3a; }

  .empty-state { display: flex; flex-direction: column; align-items: center; gap: 12px; padding: 48px; color: #8a8f98; }
  .empty-icon { width: 56px; height: 56px; }

  .grid { display: grid; grid-template-columns: repeat(auto-fill, minmax(220px, 1fr)); gap: 14px; }
  .card { position: relative; border: 1px solid #e4e6e9; border-radius: 14px; background: #fff; overflow: hidden; cursor: pointer; transition: box-shadow 0.15s; }
  .card:hover { box-shadow: 0 4px 16px rgba(0,0,0,0.08); }
  .card-cover { position: relative; height: 100px; background: linear-gradient(135deg, var(--cover, #7b9b67), color-mix(in srgb, var(--cover, #7b9b67) 60%, #000)); display: grid; place-items: center; }
  .cover-letter { font-size: 36px; font-weight: 700; color: rgba(255,255,255,0.85); }
  .pin-badge { position: absolute; top: 8px; left: 8px; width: 18px; height: 18px; color: #ffd24a; }
  .pin-badge svg { width: 18px; height: 18px; }
  .card-menu-btn { position: absolute; top: 8px; right: 8px; width: 28px; height: 28px; border: none; border-radius: 8px; background: rgba(0,0,0,0.25); cursor: pointer; color: #fff; display: grid; place-items: center; }
  .card-menu-btn svg { width: 16px; height: 16px; }
  .card-menu { position: absolute; top: 36px; right: 8px; z-index: 10; min-width: 120px; background: #fff; border: 1px solid #e4e6e9; border-radius: 10px; box-shadow: 0 8px 24px rgba(0,0,0,0.12); padding: 4px; }
  .card-menu button { display: block; width: 100%; text-align: left; padding: 7px 12px; border: none; background: none; font-size: 13px; cursor: pointer; border-radius: 6px; color: #2c2e31; }
  .card-menu button:hover { background: #f0f1f3; }
  .card-menu button.danger { color: #c04040; }
  .card-body { padding: 12px 14px; }
  .card-name { font-size: 15px; font-weight: 600; margin: 0 0 8px; white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
  .card-meta { display: flex; gap: 6px; margin-bottom: 8px; }
  .loader-tag { font-size: 11px; padding: 2px 8px; border-radius: 6px; background: color-mix(in srgb, var(--lc, #888) 15%, #fff); color: var(--lc, #888); font-weight: 500; }
  .ver-tag { font-size: 11px; padding: 2px 8px; border-radius: 6px; background: #f0f1f3; color: #5a5e66; }
  .card-time { display: flex; align-items: center; gap: 4px; font-size: 12px; color: #8a8f98; }
  .time-icon { width: 13px; height: 13px; fill: none; stroke: currentColor; stroke-width: 2; }
  .group-tag { display: inline-block; margin-top: 6px; font-size: 11px; padding: 2px 8px; border-radius: 6px; background: #eef0f3; color: #5a5e66; }
  .card-select { position: absolute; bottom: 10px; right: 10px; width: 32px; height: 32px; border: 2px solid #fff; border-radius: 50%; background: rgba(255,255,255,0.9); cursor: pointer; display: grid; place-items: center; box-shadow: 0 2px 6px rgba(0,0,0,0.1); }
  .card-select.selected { background: #2c2e31; border-color: #fff; }
  .card-select svg { width: 16px; height: 16px; color: #fff; }

  .list { display: flex; flex-direction: column; gap: 6px; }
  .list-row { position: relative; display: flex; align-items: center; gap: 12px; padding: 10px 14px; border: 1px solid #e4e6e9; border-radius: 12px; background: #fff; cursor: pointer; }
  .list-row:hover { box-shadow: 0 2px 8px rgba(0,0,0,0.06); }
  .list-swatch { width: 36px; height: 36px; border-radius: 10px; background: linear-gradient(135deg, var(--cover, #7b9b67), color-mix(in srgb, var(--cover, #7b9b67) 60%, #000)); flex-shrink: 0; }
  .list-info { flex: 1; min-width: 0; }
  .list-name { font-size: 14px; font-weight: 600; display: flex; align-items: center; gap: 6px; }
  .list-pin { color: #ffd24a; font-size: 12px; }
  .list-meta { display: flex; gap: 8px; align-items: center; font-size: 12px; color: #8a8f98; margin-top: 3px; }
  .list-time { margin-left: auto; }
  .list-select { width: 32px; height: 32px; border: 2px solid #e4e6e9; border-radius: 50%; background: #fff; cursor: pointer; display: grid; place-items: center; flex-shrink: 0; }
  .list-select.selected { background: #2c2e31; border-color: #2c2e31; }
  .list-select svg { width: 14px; height: 14px; color: #fff; }
  .list-menu-btn { width: 28px; height: 28px; border: none; background: none; cursor: pointer; color: #8a8f98; display: grid; place-items: center; flex-shrink: 0; }
  .list-menu-btn svg { width: 16px; height: 16px; }
  .list-menu { position: absolute; right: 14px; top: 48px; z-index: 10; }

  .modal-backdrop { position: fixed; inset: 0; background: rgba(0,0,0,0.3); display: grid; place-items: center; z-index: 100; }
  .modal { background: #fff; border-radius: 16px; padding: 24px; width: 360px; max-width: 90vw; box-shadow: 0 16px 48px rgba(0,0,0,0.16); }
  .modal h3 { font-size: 17px; margin: 0 0 16px; }
  .modal input { width: 100%; padding: 10px 12px; border: 1px solid #d8dade; border-radius: 10px; font-size: 14px; margin-bottom: 16px; }
  .modal-note { font-size: 13px; color: #8a8f98; margin-bottom: 16px; }
  .modal-actions { display: flex; gap: 8px; justify-content: flex-end; }
  .modal-actions button { padding: 8px 18px; border: 1px solid #d8dade; border-radius: 10px; font-size: 14px; cursor: pointer; background: #fff; }
  .modal-actions button.primary { background: #2c2e31; color: #fff; border-color: #2c2e31; }
  .modal-actions button.danger { background: #c04040; color: #fff; border-color: #c04040; }
  .modal-actions button:disabled { opacity: 0.5; cursor: not-allowed; }
</style>
