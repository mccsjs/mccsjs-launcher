<script lang="ts">
  import { onMount } from 'svelte';
  import { invoke } from '@tauri-apps/api/core';

  type Props = {
    instanceId: string | null;
    version: string;
    loader: string;
  };

  let { instanceId, version, loader }: Props = $props();

  type Kind = 'mod' | 'resourcepack' | 'shader';

  type ResourceHit = {
    projectId: string;
    slug: string;
    title: string;
    description: string;
    iconUrl: string | null;
    downloads: number;
  };

  type SearchResult = {
    hits: ResourceHit[];
    total: number;
  };

  type CfHit = {
    id: number;
    name: string;
    summary: string;
    thumbnailUrl: string | null;
    downloadCount: number;
  };

  type CfResult = {
    hits: CfHit[];
    total: number;
  };

  type InstalledResource = {
    name: string;
    size: number;
  };

  let source = $state<'modrinth' | 'curseforge'>('modrinth');
  let hasKey = $state(false);
  let keyDraft = $state('');
  let kind = $state<Kind>('mod');
  let keyword = $state('');
  let hits = $state<ResourceHit[]>([]);
  let total = $state(0);
  let offset = $state(0);
  let sort = $state('downloads');
  let installed = $state<InstalledResource[]>([]);
  let busy = $state(false);
  let searched = $state(false);
  let notice = $state('');
  let noticeTimer: ReturnType<typeof setTimeout>;

  const tabs: { value: Kind; label: string }[] = [
    { value: 'mod', label: '模组' },
    { value: 'resourcepack', label: '材质包' },
    { value: 'shader', label: '光影' }
  ];

  onMount(async () => {
    try {
      hasKey = await invoke<boolean>('has_curseforge_key');
    } catch {
      hasKey = false;
    }
  });

  async function saveKey(event: SubmitEvent) {
    event.preventDefault();
    try {
      await invoke('set_curseforge_key', { key: keyDraft });
      hasKey = true;
      keyDraft = '';
      showNotice('API Key 已保存到系统凭据库');
    } catch (error) {
      showNotice(String(error));
    }
  }

  function switchSource(next: 'modrinth' | 'curseforge') {
    source = next;
    hits = [];
    offset = 0;
    total = 0;
    searched = false;
  }

  function showNotice(message: string) {
    notice = message;
    clearTimeout(noticeTimer);
    noticeTimer = setTimeout(() => (notice = ''), 2800);
  }

  async function loadInstalled() {
    if (!instanceId) {
      installed = [];
      return;
    }
    try {
      installed = await invoke<InstalledResource[]>('list_installed_resources', {
        instanceId,
        kind
      });
    } catch (error) {
      showNotice(String(error));
    }
  }

  $effect(() => {
    kind;
    instanceId;
    loadInstalled();
  });

  async function searchResources(event: SubmitEvent) {
    event.preventDefault();
    busy = true;
    searched = true;
    hits = [];
    try {
      if (source === 'curseforge') {
        const result = await invoke<CfResult>('search_curseforge', {
          query: keyword.trim(),
          kind,
          offset: 0
        });
        hits = result.hits.map((item) => ({
          projectId: String(item.id),
          slug: '',
          title: item.name,
          description: item.summary,
          iconUrl: item.thumbnailUrl,
          downloads: item.downloadCount
        }));
        total = result.total;
      } else {
        const result = await invoke<SearchResult>('search_resources', {
          query: keyword.trim(),
          kind,
          sort,
          offset: 0
        });
        hits = result.hits;
        total = result.total;
      }
      offset = hits.length;
    } catch (error) {
      hits = [];
      showNotice(String(error));
    } finally {
      busy = false;
    }
  }

  async function loadMore() {
    busy = true;
    try {
      if (source === 'curseforge') {
        const result = await invoke<CfResult>('search_curseforge', {
          query: keyword.trim(),
          kind,
          offset
        });
        hits = [
          ...hits,
          ...result.hits.map((item) => ({
            projectId: String(item.id),
            slug: '',
            title: item.name,
            description: item.summary,
            iconUrl: item.thumbnailUrl,
            downloads: item.downloadCount
          }))
        ];
        total = result.total;
      } else {
        const result = await invoke<SearchResult>('search_resources', {
          query: keyword.trim(),
          kind,
          sort,
          offset
        });
        hits = [...hits, ...result.hits];
        total = result.total;
      }
      offset = hits.length;
    } catch (error) {
      showNotice(String(error));
    } finally {
      busy = false;
    }
  }

  async function installResource(hit: ResourceHit) {
    if (!instanceId) {
      showNotice('请先选择一个实例');
      return;
    }
    busy = true;
    try {
      const names = source === 'curseforge'
        ? await invoke<string[]>('install_curseforge', {
            instanceId,
            projectId: Number(hit.projectId),
            kind
          })
        : await invoke<string[]>('install_resource', {
            instanceId,
            projectId: hit.projectId,
            kind
          });
      showNotice(names.length > 1 ? `已安装 ${names.length} 个文件` : `已安装 ${names[0]}`);
      await loadInstalled();
    } catch (error) {
      showNotice(String(error));
    } finally {
      busy = false;
    }
  }

  async function removeResource(name: string) {
    if (!instanceId) return;
    busy = true;
    try {
      await invoke('remove_resource', { instanceId, kind, name });
      showNotice(`已移除 ${name}`);
      await loadInstalled();
    } catch (error) {
      showNotice(String(error));
    } finally {
      busy = false;
    }
  }

  function formatSize(bytes: number) {
    if (bytes < 1024) return `${bytes} B`;
    if (bytes < 1024 * 1024) return `${Math.round(bytes / 1024)} KB`;
    return `${(bytes / 1024 / 1024).toFixed(1)} MB`;
  }

  function formatDownloads(value: number) {
    if (value >= 1000000) return `${(value / 1000000).toFixed(1)}M`;
    if (value >= 1000) return `${Math.round(value / 1000)}K`;
    return String(value);
  }
</script>

<div class="resource-page">
  <div class="resource-heading">
    <p class="eyebrow"><span class="eyebrow-line"></span>资源库</p>
    <h1>发现，<em>然后装进去。</em></h1>
    <p class="resource-copy">从 Modrinth 搜索模组、材质包与光影。文件会下载到当前实例，不会动其他实例</p>
  </div>

  {#if !instanceId}
    <div class="resource-empty">先在实例库里选择一个实例，才能安装资源</div>
  {:else}
    <div class="resource-context">
      <span class="context-dot"></span>
      当前实例 <b>{version}</b> · {loader}
    </div>
  {/if}

  <div class="source-tabs" role="tablist" aria-label="资源来源">
    <button role="tab" aria-selected={source === 'modrinth'} class:active={source === 'modrinth'} onclick={() => switchSource('modrinth')}>Modrinth</button>
    <button role="tab" aria-selected={source === 'curseforge'} class:active={source === 'curseforge'} onclick={() => switchSource('curseforge')}>CurseForge</button>
  </div>

  {#if source === 'curseforge' && !hasKey}
    <form class="key-form" onsubmit={saveKey}>
      <label for="cf-key">CurseForge API Key</label>
      <input id="cf-key" type="password" bind:value={keyDraft} placeholder="填你自己申请的 API Key" spellcheck="false" />
      <button type="submit" disabled={!keyDraft.trim()}>保存</button>
      <small>只写入系统凭据库，不进配置文件</small>
    </form>
  {/if}

  <div class="resource-tabs" role="tablist" aria-label="资源类型">
    {#each tabs as tab (tab.value)}
      <button
        role="tab"
        aria-selected={kind === tab.value}
        class:active={kind === tab.value}
        onclick={() => { kind = tab.value; hits = []; searched = false; offset = 0; total = 0; }}
      >{tab.label}</button>
    {/each}
  </div>

  <form class="resource-search" onsubmit={searchResources}>
    <svg viewBox="0 0 24 24" aria-hidden="true"><circle cx="11" cy="11" r="6.5"/><path d="m16 16 4 4"/></svg>
    <input bind:value={keyword} placeholder="搜索资源名称" aria-label="搜索资源" spellcheck="false" />
    {#if source === 'modrinth'}<select aria-label="排序方式" bind:value={sort}>
      <option value="downloads">下载量</option>
      <option value="relevance">相关度</option>
      <option value="updated">最近更新</option>
      <option value="created">最新发布</option>
    </select>{/if}
    <button type="submit" disabled={busy || !keyword.trim()}>{busy ? '搜索中…' : '搜索'}</button>
  </form>

  {#if hits.length > 0}
    <div class="resource-grid">
      {#each hits as hit (hit.projectId)}
        <article class="resource-card">
          <div class="card-icon">
            {#if hit.iconUrl}
              <img src={hit.iconUrl} alt="" loading="lazy" />
            {:else}
              <span>{hit.title.slice(0, 1).toUpperCase()}</span>
            {/if}
          </div>
          <div class="card-body">
            <b title={hit.title}>{hit.title}</b>
            <p>{hit.description || '暂无介绍'}</p>
            <div class="card-meta"><span>↓ {formatDownloads(hit.downloads)}</span><span>{source === 'modrinth' ? 'Modrinth' : 'CurseForge'}</span></div>
          </div>
          <button class="card-install" disabled={busy || !instanceId} onclick={() => installResource(hit)}>安装</button>
        </article>
      {/each}
    </div>
    {#if hits.length > 0}
      <div class="resource-more">
        <span>共 {total} 个结果 · 已显示 {hits.length}</span>
        {#if hits.length < total}<button onclick={loadMore} disabled={busy}>加载更多</button>{/if}
      </div>
    {/if}
  {:else if searched}
    <div class="resource-empty">没有找到匹配的资源，换个关键词试试</div>
  {/if}

  <section class="installed-section">
    <div class="installed-heading"><h3>已安装</h3><span>{installed.length} 个文件</span></div>
    {#if installed.length === 0}
      <p class="installed-empty">当前实例还没有这类资源</p>
    {:else}
      <ul class="installed-list">
        {#each installed as item (item.name)}
          <li>
            <span class="file-mark"></span>
            <span class="file-name" title={item.name}>{item.name}</span>
            <small>{formatSize(item.size)}</small>
            <button aria-label={`移除 ${item.name}`} onclick={() => removeResource(item.name)} disabled={busy}>×</button>
          </li>
        {/each}
      </ul>
    {/if}
  </section>

  {#if notice}<div class="resource-toast" role="status">{notice}</div>{/if}
</div>

<style>
  .resource-page { --ink: #2f4036; --muted: #8b9a90; display: grid; gap: 18px; padding-bottom: 40px; }
  .resource-heading .eyebrow { display: flex; align-items: center; gap: 8px; margin: 0 0 9px; color: #688174; font-size: 11px; font-weight: 650; }
  .eyebrow-line { width: 17px; height: 1px; background: #82a28f; }
  .resource-heading h1 { margin: 0; color: #2b3932; font-size: clamp(26px, 3vw, 34px); font-weight: 680; letter-spacing: -.05em; }
  .resource-heading h1 em { color: #67816e; font-style: normal; font-weight: 480; }
  .resource-copy { margin: 9px 0 0; color: #839088; font-size: 12px; line-height: 1.65; }
  .resource-context { display: flex; align-items: center; gap: 8px; width: fit-content; padding: 7px 11px; color: #6e8075; border: 1px solid #dfe8df; border-radius: 6px; background: #f8faf7; font-size: 11px; }
  .resource-context b { color: #40584a; }
  .context-dot { width: 6px; height: 6px; background: #78a787; border-radius: 50%; }
  .source-tabs { display: flex; width: fit-content; gap: 18px; border-bottom: 1px solid #e4eae4; }
  .source-tabs button { padding: 0 2px 9px; color: #8b9a90; background: transparent; border: 0; border-bottom: 2px solid transparent; font-size: 11px; cursor: pointer; }
  .source-tabs button.active { color: #3f6851; border-bottom-color: #5d8c72; font-weight: 650; }
  .key-form { display: grid; grid-template-columns: 1fr auto; gap: 8px; align-items: center; padding: 13px; border: 1px solid #e4eae4; border-radius: 9px; background: #fbfcfa; }
  .key-form label { grid-column: 1 / -1; color: #607066; font-size: 11px; font-weight: 600; }
  .key-form input { width: 100%; height: 38px; padding: 0 11px; color: #334339; border: 1px solid #dfe6df; border-radius: 6px; background: #fff; font-size: 11px; }
  .key-form button { height: 38px; padding: 0 15px; color: #fff; border: 1px solid #527b63; border-radius: 6px; background: #527b63; font-size: 11px; cursor: pointer; }
  .key-form small { grid-column: 1 / -1; color: #9aa79f; font-size: 10px; }
  .resource-tabs { display: flex; width: fit-content; gap: 3px; padding: 3px; border: 1px solid #e6ebe6; border-radius: 8px; background: #f5f8f4; }
  .resource-tabs button { min-width: 84px; height: 30px; color: #7b8a81; background: transparent; border: 0; border-radius: 6px; font-size: 11px; cursor: pointer; }
  .resource-tabs button.active { color: #35563f; background: #fff; box-shadow: 0 1px 3px rgba(40,60,45,.09); font-weight: 620; }
  .resource-search { display: flex; align-items: center; gap: 9px; max-width: 560px; height: 42px; padding: 0 6px 0 13px; border: 1px solid #dfe6df; border-radius: 8px; background: #fff; }
  .resource-search svg { width: 16px; height: 16px; flex: 0 0 auto; fill: none; stroke: #93a29a; stroke-width: 1.7; stroke-linecap: round; }
  .resource-search input { flex: 1; min-width: 0; height: 100%; color: #334339; background: transparent; border: 0; outline: 0; font-size: 12px; }
  .resource-search input::placeholder { color: #b4bdb6; }
  .resource-search select { height: 30px; padding: 0 7px; color: #69796f; border: 1px solid #e2e8e2; border-radius: 6px; background: #fbfcfa; font-size: 10px; cursor: pointer; }
  .resource-search button { height: 30px; padding: 0 14px; color: #f7faf7; border: 1px solid #527b63; border-radius: 6px; background: #527b63; font-size: 11px; cursor: pointer; }
  .resource-search button:hover:enabled { background: #456f56; }
  .resource-search button:disabled { opacity: .5; cursor: not-allowed; }
  .resource-grid { display: grid; grid-template-columns: repeat(auto-fill, minmax(274px, 1fr)); gap: 11px; }
  .resource-card { position: relative; display: grid; grid-template-columns: 40px 1fr auto; align-items: start; gap: 10px; padding: 13px; border: 1px solid #e4eae4; border-radius: 9px; background: #fbfcfa; }
  .card-icon { display: grid; width: 40px; height: 40px; overflow: hidden; place-items: center; color: #4f7460; border-radius: 7px; background: #eaf1e9; font-size: 16px; font-weight: 700; }
  .card-icon img { width: 100%; height: 100%; object-fit: cover; }
  .card-body { min-width: 0; }
  .card-body b { display: block; overflow: hidden; color: #34453a; font-size: 12px; font-weight: 650; text-overflow: ellipsis; white-space: nowrap; }
  .card-body p { display: -webkit-box; overflow: hidden; margin: 5px 0 7px; color: #8b9a90; font-size: 10px; line-height: 1.55; -webkit-line-clamp: 2; line-clamp: 2; -webkit-box-orient: vertical; }
  .card-meta { display: flex; gap: 10px; color: #9aa79f; font-size: 9px; }
  .card-install { align-self: center; padding: 5px 10px; color: #4f7460; border: 1px solid #d5e0d6; border-radius: 6px; background: #fff; font-size: 10px; cursor: pointer; }
  .card-install:hover:enabled { background: #f1f6f1; }
  .card-install:disabled { opacity: .5; cursor: not-allowed; }
  .resource-more { display: flex; align-items: center; justify-content: space-between; padding: 2px 3px; color: #94a099; font-size: 10px; }
  .resource-more button { padding: 6px 12px; color: #4f7460; border: 1px solid #d5e0d6; border-radius: 6px; background: #fff; font-size: 10px; cursor: pointer; }
  .resource-more button:hover:enabled { background: #f1f6f1; }
  .resource-empty { padding: 22px; color: #8b9a90; border: 1px dashed #dce5dc; border-radius: 9px; background: #fafcf9; font-size: 11px; text-align: center; }
  .installed-section { margin-top: 6px; }
  .installed-heading { display: flex; align-items: baseline; justify-content: space-between; margin-bottom: 9px; }
  .installed-heading h3 { margin: 0; color: #3a4940; font-size: 14px; font-weight: 660; }
  .installed-heading span { color: #9aa49d; font-size: 10px; }
  .installed-empty { margin: 0; padding: 16px; color: #9aa49d; border: 1px solid #e9ede9; border-radius: 8px; background: #fbfcfa; font-size: 11px; }
  .installed-list { display: grid; gap: 2px; margin: 0; padding: 0; list-style: none; }
  .installed-list li { display: flex; align-items: center; gap: 10px; padding: 9px 12px; border: 1px solid #e9ede9; border-radius: 7px; background: #fbfcfa; }
  .file-mark { width: 7px; height: 9px; flex: 0 0 auto; border: 1px solid #9db49f; border-radius: 2px; background: #e8f0e7; }
  .file-name { overflow: hidden; color: #46564b; font-size: 11px; text-overflow: ellipsis; white-space: nowrap; }
  .installed-list small { margin-left: auto; color: #9aa79f; font-size: 10px; white-space: nowrap; }
  .installed-list button { width: 22px; height: 22px; flex: 0 0 auto; color: #9a837d; border: 0; border-radius: 5px; background: transparent; font-size: 15px; cursor: pointer; }
  .installed-list button:hover { color: #9e5249; background: #faece9; }
  .resource-toast { position: fixed; z-index: 30; right: 26px; bottom: 112px; padding: 11px 15px; color: #506055; border: 1px solid #e1e8e1; border-radius: 7px; background: #fff; box-shadow: 0 8px 24px rgba(39,56,43,.1); font-size: 11px; }
  @media (max-width: 620px) {
    .resource-grid { grid-template-columns: 1fr; }
    .resource-toast { right: 12px; left: 68px; text-align: center; }
  }
</style>
