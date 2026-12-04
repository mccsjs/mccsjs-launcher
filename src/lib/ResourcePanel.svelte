<script lang="ts">
  import { onMount } from 'svelte';
  import { invoke } from '@tauri-apps/api/core';

  type Props = {
    instances: { id: string; name: string; version: string; loader: string; color: string }[];
    instanceId: string | null;
  };

  let { instances, instanceId }: Props = $props();

  type Source = 'all' | 'modrinth' | 'curseforge';
  type Kind = 'mod' | 'resourcepack' | 'shader' | 'world' | 'datapack';

  type Hit = {
    key: string;
    id: string;
    source: 'modrinth' | 'curseforge';
    title: string;
    author: string;
    description: string;
    iconUrl: string | null;
    categories: string[];
    downloads: number;
    updated: string;
    gallery: string[];
  };

  type SearchResult = { hits: any[]; total: number };

  type ResourceDetail = {
    description: string;
    gallery: string[];
    team: string[];
    versions: string[];
    dependencies: string[];
  };

  const kinds: { value: Kind; label: string; icon: string; placeholder: string }[] = [
    { value: 'mod', label: '模组', icon: '▦', placeholder: '搜索模组' },
    { value: 'resourcepack', label: '资源包', icon: '◈', placeholder: '搜索资源包' },
    { value: 'shader', label: '光影', icon: '✧', placeholder: '搜索光影' },
    { value: 'world', label: '地图', icon: '◇', placeholder: '搜索地图' },
    { value: 'datapack', label: '数据包', icon: '▤', placeholder: '搜索数据包' }
  ];

  const loaders = ['原版', 'Fabric', 'Forge', 'NeoForge', 'Quilt'];

  // 中文名映射
  const displayNames: Record<string, string> = {
    sodium: '钠',
    iris: 'Iris 光影',
    create: '机械动力',
    waystones: '传送石碑',
    jei: '物品管理器',
    jade: 'Jade',
    geckolib: 'GeckoLib',
    fabricapi: 'Fabric API',
    rei: 'REI 物品查看器',
    journeymap: '小地图'
  };

  let kind = $state<Kind>('mod');
  let source = $state<Source>('all');
  let keyword = $state('');
  let sort = $state('downloads');
  let version = $state('');
  let loader = $state('原版');
  let hideInstalled = $state(false);
  let hits = $state<Hit[]>([]);
  let total = $state(0);
  let offset = $state(0);
  let mrOffset = $state(0);
  let cfOffset = $state(0);
  let loading = $state(false);
  let firstLoad = $state(true);
  let warning = $state('');
  let notice = $state('');
  let noticeTimer: ReturnType<typeof setTimeout>;
  let debounce: ReturnType<typeof setTimeout>;
  let view = $state<'grid' | 'list'>('grid');
  let filterOpen = $state(false);
  let favorites = $state<Hit[]>([]);
  let favoriteOnly = $state(false);
  let installed = $state<string[]>([]);
  let detail = $state<Hit | null>(null);
  let detailVersions = $state<string[]>([]);
  let detailInfo = $state<ResourceDetail | null>(null);
  let targetId = $state<string | null>(null);
  let sentinel: HTMLDivElement | null = $state(null);
  let observer: IntersectionObserver | undefined;
  const resultCache = new Map<string, { hits: Hit[]; total: number; at: number }>();

  const currentInstance = $derived(instances.find((item) => item.id === targetId));
  const hasFilter = $derived(version.trim() !== '' || loader !== '原版' || hideInstalled || sort !== 'downloads');

  function showNotice(message: string) {
    notice = message;
    clearTimeout(noticeTimer);
    noticeTimer = setTimeout(() => (notice = ''), 2800);
  }

  function displayName(hit: Hit) {
    const key = hit.title.toLowerCase().replace(/[^a-z0-9]/g, '');
    return displayNames[key] || '';
  }

  function normalize(hit: any, from: 'modrinth' | 'curseforge'): Hit {
    if (from === 'modrinth') {
      return {
        key: `mr-${hit.project_id}`,
        id: String(hit.project_id),
        source: from,
        title: hit.title || '',
        author: hit.author || '',
        description: hit.description || '',
        iconUrl: hit.icon_url || null,
        categories: hit.categories || [],
        downloads: hit.downloads || 0,
        updated: hit.date_modified || '',
        gallery: hit.gallery || []
      };
    }
    return {
      key: `cf-${hit.id}`,
      id: String(hit.id),
      source: from,
      title: hit.name || '',
      author: (hit.authors || []).map((a: any) => a.name).filter(Boolean).join(', '),
      description: hit.summary || '',
      iconUrl: hit.thumbnail_url || null,
      categories: (hit.categories || []).map((c: any) => c.name).filter(Boolean),
      downloads: hit.download_count || 0,
      updated: hit.date_modified || '',
      gallery: []
    };
  }

  function dedupe(items: Hit[]) {
    const seen = new Set<string>();
    return items.filter((item) => {
      const identity = `${item.title.toLowerCase()}|${item.author.toLowerCase()}`;
      if (seen.has(identity)) return false;
      seen.add(identity);
      return true;
    });
  }

  async function fetchSource(from: 'modrinth' | 'curseforge', start: number) {
    if (from === 'modrinth') {
      const result = await invoke<SearchResult>('search_resources', {
        query: keyword.trim(), kind, sort, offset: start, version, loader
      });
      return { items: result.hits.map((hit) => normalize(hit, 'modrinth')), total: result.total };
    }
    const result = await invoke<SearchResult>('search_curseforge', {
      query: keyword.trim(), kind, offset: start, version
    });
    return { items: result.hits.map((hit) => normalize(hit, 'curseforge')), total: result.total };
  }

  async function load(reset = true) {
    if (favoriteOnly) {
      hits = favorites;
      total = favorites.length;
      firstLoad = false;
      return;
    }
    if (loading) return;
    loading = true;
    warning = '';
    const start = reset ? 0 : offset;
    const cacheKey = `${source}|${kind}|${keyword.trim()}|${sort}|${version}|${loader}|${start}`;
    const cached = resultCache.get(cacheKey);
    if (cached && Date.now() - cached.at < 600000) {
      hits = reset ? cached.hits : [...hits, ...cached.hits];
      total = cached.total;
      firstLoad = false;
      loading = false;
      return;
    }
    try {
      let next: Hit[];
      if (source === 'all') {
        const results = await Promise.allSettled([
          fetchSource('modrinth', reset ? 0 : mrOffset),
          fetchSource('curseforge', reset ? 0 : cfOffset)
        ]);
        if (results[1].status === 'rejected') warning = 'CurseForge 暂时不可用，只显示 Modrinth 结果';
        const mr = results[0].status === 'fulfilled' ? results[0].value : { items: [], total: 0 };
        const cf = results[1].status === 'fulfilled' ? results[1].value : { items: [], total: 0 };
        next = [...mr.items, ...cf.items].sort((a, b) => b.downloads - a.downloads);
        mrOffset = (reset ? 0 : mrOffset) + mr.items.length;
        cfOffset = (reset ? 0 : cfOffset) + cf.items.length;
        offset = mrOffset + cfOffset;
        total = mr.total + cf.total;
      } else {
        const result = await fetchSource(source, start);
        next = result.items;
        offset = start + next.length;
        total = result.total;
      }
      next = dedupe(next);
      if (hideInstalled) next = next.filter((item) => !installed.some((name) => item.title.toLowerCase().includes(name)));
      hits = reset ? next : [...hits, ...next];
      resultCache.set(cacheKey, { hits: next, total, at: Date.now() });
      firstLoad = false;
    } catch (error) {
      firstLoad = false;
      showNotice(String(error));
    } finally {
      loading = false;
    }
  }

  function scheduleSearch() {
    clearTimeout(debounce);
    debounce = setTimeout(() => load(true), 250);
  }

  function resetAndLoad() {
    hits = [];
    offset = 0;
    mrOffset = 0;
    cfOffset = 0;
    total = 0;
    firstLoad = true;
    load(true);
  }

  async function loadInstalled() {
    if (!targetId) {
      installed = [];
      return;
    }
    try {
      const items = await invoke<{ name: string }[]>('list_installed_resources', { instanceId: targetId, kind });
      installed = items.map((item) => item.name.toLowerCase());
    } catch {
      installed = [];
    }
  }

  onMount(() => {
    targetId = instanceId;
    try {
      favorites = JSON.parse(localStorage.getItem('mcl-favorites') || '[]');
      view = (localStorage.getItem('mcl-resource-view') as 'grid' | 'list') || 'grid';
    } catch {
      favorites = [];
    }
    loadInstalled();
    resetAndLoad();
  });

  $effect(() => {
    kind;
    targetId;
    loadInstalled();
  });

  $effect(() => {
    if (sentinel && hits.length > 0 && hits.length < total) {
      observer?.disconnect();
      observer = new IntersectionObserver((entries) => {
        if (entries[0].isIntersecting && !loading) load(false);
      });
      observer.observe(sentinel);
    }
  });

  function toggleFavorite(hit: Hit) {
    favorites = favorites.some((item) => item.key === hit.key)
      ? favorites.filter((item) => item.key !== hit.key)
      : [...favorites, hit];
    localStorage.setItem('mcl-favorites', JSON.stringify(favorites));
  }

  function switchView(next: 'grid' | 'list') {
    view = next;
    localStorage.setItem('mcl-resource-view', next);
  }

  async function installHit(hit: Hit) {
    if (!targetId) {
      showNotice('请先在右上角选择目标实例');
      return;
    }
    try {
      const names = hit.source === 'curseforge'
        ? await invoke<string[]>('install_curseforge', { instanceId: targetId, projectId: Number(hit.id), kind })
        : await invoke<string[]>('install_resource', { instanceId: targetId, projectId: hit.id, kind });
      showNotice(names.length > 1 ? `已安装 ${names.length} 个文件` : `已安装 ${names[0]}`);
      await loadInstalled();
    } catch (error) {
      showNotice(String(error));
    }
  }

  async function openDetail(hit: Hit) {
    detail = hit;
    detailVersions = [];
    detailInfo = null;
    try {
      const info = await invoke<ResourceDetail>('resource_detail', { source: hit.source, projectId: hit.id });
      detailInfo = info;
      detailVersions = info.versions;
    } catch {
      detailVersions = [];
    }
  }

  function isInstalled(hit: Hit) {
    return installed.some((name) => hit.title.toLowerCase().includes(name.slice(0, 10)));
  }

  function relativeTime(value: string) {
    if (!value) return '';
    const days = Math.floor((Date.now() - new Date(value).getTime()) / 86400000);
    if (Number.isNaN(days)) return '';
    if (days <= 0) return '今天';
    if (days < 30) return `${days} 天前`;
    if (days < 365) return `${Math.floor(days / 30)} 个月前`;
    return `${Math.floor(days / 365)} 年前`;
  }

  function formatDownloads(value: number) {
    if (value >= 100000000) return `${(value / 100000000).toFixed(1)} 亿`;
    if (value >= 10000) return `${(value / 10000).toFixed(1)} 万`;
    return String(value);
  }

  function resetFilters() {
    sort = 'downloads';
    version = '';
    loader = '原版';
    hideInstalled = false;
    resetAndLoad();
  }
</script>

<div class="discover">
  <header class="discover-head">
    <div>
      <p class="eyebrow"><span></span>资源发现</p>
      <h1>发现内容</h1>
    </div>
    <div class="head-actions">
      <button class:fav={favoriteOnly} class="fav-link" onclick={() => { favoriteOnly = !favoriteOnly; hits = favorites; total = favorites.length; firstLoad = false; }}>
        <span>♡</span> 收藏夹
      </button>
      <div class="target-picker">
        {#if currentInstance}<span class="target-avatar" style={`--swatch:${currentInstance.color}`}></span>{/if}
        <span>装到</span>
        <select bind:value={targetId}>
          {#each instances as instance (instance.id)}
            <option value={instance.id}>{instance.name} · {instance.version}</option>
          {/each}
          {#if instances.length === 0}<option value={null}>暂无实例</option>{/if}
        </select>
      </div>
    </div>
  </header>

  <nav class="kind-tabs" aria-label="内容分类">
    {#each kinds as item (item.value)}
      <button class:active={!favoriteOnly && kind === item.value} onclick={() => { kind = item.value; favoriteOnly = false; resetAndLoad(); }}>
        <span class="kind-icon">{item.icon}</span>{item.label}
      </button>
    {/each}
    <button class:active={favoriteOnly} onclick={() => { favoriteOnly = true; hits = favorites; total = favorites.length; firstLoad = false; }}>
      <span class="kind-icon">♡</span>收藏
    </button>
  </nav>

  <div class="tool-row">
    <div class="source-pills" role="group" aria-label="资源来源">
      <button class:active={source === 'all'} onclick={() => { source = 'all'; resetAndLoad(); }}>全部</button>
      <button class:active={source === 'modrinth'} onclick={() => { source = 'modrinth'; resetAndLoad(); }}>Modrinth</button>
      <button class:active={source === 'curseforge'} onclick={() => { source = 'curseforge'; resetAndLoad(); }}>CurseForge</button>
    </div>

    <form class="search-box" onsubmit={(event) => { event.preventDefault(); resetAndLoad(); }}>
      <svg viewBox="0 0 24 24" aria-hidden="true"><circle cx="11" cy="11" r="6.5"/><path d="m16 16 4 4"/></svg>
      <input bind:value={keyword} oninput={scheduleSearch} placeholder={kinds.find((item) => item.value === kind)?.placeholder} aria-label="搜索资源" spellcheck="false" />
    </form>

    <div class="tool-actions">
      <div class="filter-wrap">
        <button class:active={filterOpen} onclick={() => (filterOpen = !filterOpen)}>筛选</button>
        {#if filterOpen}
          <div class="filter-pop">
            <label for="filter-sort">排序</label>
            <select id="filter-sort" bind:value={sort} onchange={resetAndLoad}>
              <option value="relevance">相关度</option>
              <option value="downloads">下载量</option>
              <option value="updated">最近更新</option>
              <option value="created">最新发布</option>
            </select>
            <label for="filter-version">游戏版本</label>
            <input id="filter-version" bind:value={version} placeholder="留空不限" onchange={resetAndLoad} />
            <label for="filter-loader">加载器</label>
            <select id="filter-loader" bind:value={loader} onchange={resetAndLoad}>
              {#each loaders as item}<option value={item}>{item}</option>{/each}
            </select>
            <label class="check"><input type="checkbox" bind:checked={hideInstalled} onchange={resetAndLoad} /> 隐藏已安装</label>
            <button class="filter-reset" onclick={resetFilters}>恢复默认</button>
          </div>
        {/if}
      </div>
      <div class="view-switch">
        <button class:active={view === 'grid'} aria-label="网格视图" onclick={() => switchView('grid')}>▦</button>
        <button class:active={view === 'list'} aria-label="列表视图" onclick={() => switchView('list')}>☰</button>
      </div>
    </div>
  </div>

  {#if hasFilter && !favoriteOnly}
    <div class="active-filters">
      <span class="filter-lock">▣</span>
      只显示适用于 Minecraft {version || '全部版本'} · {loader === '原版' ? '不限加载器' : loader} 的资源
      <button onclick={resetFilters}>解除筛选</button>
    </div>
  {/if}

  {#if !targetId}<div class="warning">还没有实例，先到实例库创建一个，才能安装资源</div>{/if}
  {#if warning}<div class="warning">{warning}</div>{/if}

  {#if firstLoad}
    <div class:list={view === 'list'} class="skeleton-grid">
      {#each Array(6) as _}<div class="skeleton-card"><span></span><i></i><i></i><i></i></div>{/each}
    </div>
  {:else if hits.length === 0}
    <div class="empty">
      <div class="empty-icon">◇</div>
      <b>{favoriteOnly ? '收藏夹是空的' : '没有找到内容'}</b>
      <p>{favoriteOnly ? '点卡片上的心形就能收藏' : '换个关键词，或者调整筛选条件'}</p>
    </div>
  {:else}
    <div class:list={view === 'list'} class="result-grid">
      {#each hits as hit (hit.key)}
        <article class="result-card">
          <div class="card-top">
            <button class="card-icon" onclick={() => openDetail(hit)} aria-label={`查看 ${hit.title}`}>
              {#if hit.iconUrl}<img src={hit.iconUrl} alt="" loading="lazy" />{:else}<span>{hit.title.slice(0, 1).toUpperCase()}</span>{/if}
            </button>
            <div class="card-title">
              <button class="title-link" onclick={() => openDetail(hit)}>
                {#if displayName(hit)}<b>{displayName(hit)}</b><em>{hit.title}</em>{:else}<b>{hit.title}</b>{/if}
              </button>
              <small>{hit.author || '未知作者'} · <span class="source-mark">{hit.source === 'modrinth' ? 'Modrinth' : 'CurseForge'}</span></small>
            </div>
            <div class="card-menu">
              <button class:fav={favorites.some((item) => item.key === hit.key)} class="heart" aria-label="收藏" onclick={() => toggleFavorite(hit)}>♡</button>
            </div>
          </div>
          <p class="card-desc">{hit.description || '暂无介绍'}</p>
          <div class="card-tags">
            {#each hit.categories.slice(0, 3) as tag}<span>{tag}</span>{/each}
            {#if hit.categories.length > 3}<span>+{hit.categories.length - 3}</span>{/if}
          </div>
          <div class="card-foot">
            <span class="metrics">↓ {formatDownloads(hit.downloads)} · {relativeTime(hit.updated)}</span>
            <button class:done={isInstalled(hit)} class="install-btn" onclick={() => installHit(hit)} disabled={!targetId}>
              {isInstalled(hit) ? '✓ 已安装' : '↓ 安装'}
            </button>
          </div>
        </article>
      {/each}
    </div>
    <div bind:this={sentinel} class="sentinel">
      {#if loading}<span>正在加载…</span>{:else if hits.length >= total}<span>到底了</span>{/if}
    </div>
  {/if}

  {#if detail}
    <div class="mask" role="presentation" onclick={(event) => { if (event.target === event.currentTarget) detail = null; }}>
      <div class="detail" role="dialog" aria-modal="true">
        <button class="detail-close" onclick={() => (detail = null)}>×</button>
        <div class="detail-head">
          {#if detail.iconUrl}<img src={detail.iconUrl} alt="" />{:else}<span>{detail.title.slice(0, 1).toUpperCase()}</span>{/if}
          <div>
            <h2>{displayName(detail) || detail.title}</h2>
            <p>{detailInfo?.team?.join('、') || detail.author} · {detail.source === 'modrinth' ? 'Modrinth' : 'CurseForge'}</p>
          </div>
          <button class:fav={favorites.some((item) => item.key === detail!.key)} class="detail-heart" onclick={() => toggleFavorite(detail!)}>♡</button>
        </div>
        {#if detailInfo && detailInfo.gallery.length > 0}
          <div class="gallery">
            {#each detailInfo.gallery.slice(0, 4) as image}<img src={image} alt="" loading="lazy" />{/each}
          </div>
        {/if}
        <p class="detail-desc">{detailInfo?.description || detail.description || '暂无介绍'}</p>
        <div class="detail-tags">{#each detail.categories as tag}<span>{tag}</span>{/each}</div>
        <div class="detail-stats">
          <span>下载 {formatDownloads(detail.downloads)}</span>
          <span>更新 {relativeTime(detail.updated)}</span>
          <span>目标 {currentInstance?.version ?? '未选实例'}</span>
        </div>
        <h3>可用版本</h3>
        <div class="version-list">
          {#each detailVersions.slice(0, 12) as item}<span>{item}</span>{/each}
          {#if detailVersions.length === 0}<span>暂时读不到版本列表</span>{/if}
        </div>
        <div class="detail-foot">
          <button class="fav-wide" onclick={() => toggleFavorite(detail!)}>{favorites.some((item) => item.key === detail!.key) ? '取消收藏' : '收藏'}</button>
          <button onclick={() => installHit(detail!)} disabled={!targetId}>安装到实例</button>
        </div>
      </div>
    </div>
  {/if}

  {#if notice}<div class="toast" role="status">{notice}</div>{/if}
</div>

<style>
  .discover { --ink: #2d3d34; --muted: #8b9a90; --line: #e4eae4; display: grid; gap: 16px; padding-bottom: 48px; }
  .discover-head { display: flex; align-items: flex-end; justify-content: space-between; gap: 16px; }
  .eyebrow { display: flex; align-items: center; gap: 8px; margin: 0 0 8px; color: #688174; font-size: 11px; font-weight: 650; }
  .eyebrow span { width: 17px; height: 1px; background: #82a28f; }
  .discover-head h1 { margin: 0; color: #2b3932; font-size: clamp(26px, 3vw, 34px); font-weight: 680; letter-spacing: -.05em; }
  .head-actions { display: flex; align-items: center; gap: 16px; }
  .fav-link { display: flex; align-items: center; gap: 5px; color: #84938a; background: none; border: 0; font-size: 11px; cursor: pointer; }
  .fav-link span { font-size: 14px; }
  .fav-link.fav { color: #b86855; }
  .target-picker { display: flex; align-items: center; gap: 7px; height: 34px; padding: 0 6px 0 8px; color: #8b9a90; border: 1px solid #dfe6df; border-radius: 18px; background: #fff; font-size: 11px; }
  .target-avatar { width: 20px; height: 20px; border: 1px solid #d9e3d9; border-radius: 50%; background: var(--swatch, #91a08d); }
  .target-picker select { max-width: 160px; color: #43584a; border: 0; background: transparent; font-size: 11px; outline: 0; }
  .kind-tabs { display: flex; gap: 4px; padding-bottom: 9px; overflow-x: auto; border-bottom: 1px solid var(--line); }
  .kind-tabs button { display: flex; align-items: center; gap: 6px; padding: 8px 12px; color: #7d8c83; white-space: nowrap; background: transparent; border: 0; border-radius: 7px; font-size: 12px; cursor: pointer; }
  .kind-tabs button:hover { color: #42624e; background: #f1f5f1; }
  .kind-tabs button.active { color: #3b6249; background: #eaf2eb; font-weight: 650; }
  .kind-icon { font-size: 13px; }
  .tool-row { display: flex; align-items: center; gap: 10px; flex-wrap: wrap; }
  .source-pills { display: flex; gap: 2px; padding: 3px; border: 1px solid #e1e8e1; border-radius: 18px; background: #f6f9f5; }
  .source-pills button { padding: 5px 12px; color: #84938a; background: transparent; border: 0; border-radius: 14px; font-size: 11px; cursor: pointer; }
  .source-pills button.active { color: #3d604b; background: #fff; box-shadow: 0 1px 3px rgba(40,60,45,.08); font-weight: 620; }
  .search-box { display: flex; flex: 1; align-items: center; gap: 9px; min-width: 220px; height: 40px; padding: 0 13px; border: 1px solid #dfe6df; border-radius: 8px; background: #fff; }
  .search-box svg { width: 16px; height: 16px; flex: 0 0 auto; fill: none; stroke: #94a29a; stroke-width: 1.7; stroke-linecap: round; }
  .search-box input { flex: 1; min-width: 0; height: 100%; color: #334339; background: transparent; border: 0; outline: 0; font-size: 12px; }
  .search-box input::placeholder { color: #b4bdb6; }
  .tool-actions { display: flex; align-items: center; gap: 8px; }
  .filter-wrap { position: relative; }
  .filter-wrap > button, .view-switch button { height: 34px; padding: 0 12px; color: #6e7f74; border: 1px solid #dfe6df; border-radius: 7px; background: #fff; font-size: 11px; cursor: pointer; }
  .filter-wrap > button.active { color: #3d604b; border-color: #b8cbb9; background: #f2f7f1; }
  .filter-pop { position: absolute; z-index: 8; top: 40px; right: 0; display: grid; gap: 7px; width: 220px; padding: 14px; border: 1px solid #e1e8e1; border-radius: 9px; background: #fff; box-shadow: 0 12px 32px rgba(36,52,40,.13); }
  .filter-pop label { color: #728378; font-size: 10px; font-weight: 600; }
  .filter-pop select, .filter-pop input:not([type=checkbox]) { width: 100%; height: 32px; padding: 0 8px; color: #334339; border: 1px solid #dfe6df; border-radius: 6px; background: #fff; font-size: 11px; }
  .filter-pop .check { display: flex; align-items: center; gap: 7px; }
  .filter-reset { margin-top: 3px; padding: 6px 0; color: #5c7f6a; background: none; border: 0; font-size: 10px; text-decoration: underline; cursor: pointer; }
  .view-switch { display: flex; gap: 2px; }
  .view-switch button { width: 34px; padding: 0; font-size: 14px; }
  .view-switch button.active { color: #3d604b; border-color: #b8cbb9; background: #f2f7f1; }
  .active-filters { display: flex; align-items: center; gap: 7px; width: fit-content; padding: 7px 11px; color: #708174; border: 1px solid #dce7dc; border-radius: 16px; background: #f4f8f3; font-size: 10px; }
  .filter-lock { color: #7d9a84; }
  .active-filters button { color: #4c7c60; background: none; border: 0; font-size: 10px; text-decoration: underline; cursor: pointer; }
  .warning { padding: 9px 12px; color: #8d6a41; border: 1px solid #ecdfc9; border-radius: 7px; background: #faf5ea; font-size: 11px; }
  .result-grid, .skeleton-grid { display: grid; grid-template-columns: repeat(auto-fill, minmax(268px, 1fr)); gap: 12px; }
  .result-grid.list, .skeleton-grid.list { grid-template-columns: 1fr; }
  .result-card { display: grid; gap: 10px; padding: 15px; border: 1px solid #e4eae4; border-radius: 12px; background: #fff; transition: border-color .15s ease, box-shadow .15s ease; }
  .result-card:hover { border-color: #c9d9cb; box-shadow: 0 5px 18px rgba(45,64,49,.06); }
  .card-top { display: grid; grid-template-columns: 44px 1fr auto; align-items: center; gap: 10px; }
  .card-icon { display: grid; width: 44px; height: 44px; overflow: hidden; place-items: center; color: #fff; background: linear-gradient(135deg,#7ba3c4,#5b7fa6); border: 0; border-radius: 10px; font-size: 17px; font-weight: 700; cursor: pointer; }
  .card-icon img { width: 100%; height: 100%; object-fit: cover; }
  .card-title { min-width: 0; }
  .title-link { display: block; overflow: hidden; width: 100%; padding: 0; text-align: left; background: none; border: 0; cursor: pointer; }
  .title-link b { display: block; overflow: hidden; color: #2e3f35; font-size: 13px; font-weight: 660; text-overflow: ellipsis; white-space: nowrap; }
  .title-link em { display: block; overflow: hidden; margin-top: 1px; color: #93a099; font-size: 9px; font-style: normal; text-overflow: ellipsis; white-space: nowrap; }
  .card-title small { display: block; overflow: hidden; margin-top: 3px; color: #9aa79f; font-size: 10px; text-overflow: ellipsis; white-space: nowrap; }
  .source-mark { color: #7d9a84; }
  .card-menu { display: flex; align-items: center; gap: 2px; }
  .heart { color: #b3bdb4; background: none; border: 0; font-size: 17px; cursor: pointer; }
  .heart.fav { color: #c9755f; }
  .card-desc { overflow: hidden; margin: 0; color: #7f8d84; font-size: 11px; line-height: 1.6; text-overflow: ellipsis; white-space: nowrap; }
  .card-tags { display: flex; gap: 5px; flex-wrap: wrap; }
  .card-tags span { padding: 3px 7px; color: #6d8273; border: 1px solid #e2eae2; border-radius: 4px; background: #f6f9f5; font-size: 9px; }
  .card-foot { display: flex; align-items: center; justify-content: space-between; gap: 8px; padding-top: 10px; border-top: 1px solid #f0f3f0; }
  .metrics { color: #98a59c; font-size: 10px; white-space: nowrap; }
  .install-btn { min-width: 68px; height: 29px; padding: 0 11px; color: #3f7355; border: 1px solid #9dc0a5; border-radius: 14px; background: #fff; font-size: 10px; cursor: pointer; }
  .install-btn:hover:enabled { background: #f1f7f1; }
  .install-btn.done { color: #62856b; border-color: #d5e0d6; background: #f4f8f3; }
  .install-btn:disabled { opacity: .5; cursor: not-allowed; }
  .result-grid.list .result-card { grid-template-columns: 1fr auto; align-items: center; gap: 12px; }
  .result-grid.list .card-top { min-width: 0; }
  .result-grid.list .card-desc, .result-grid.list .card-tags { display: none; }
  .result-grid.list .card-foot { padding: 0; border: 0; gap: 14px; }
  .skeleton-card { display: grid; gap: 9px; padding: 15px; border: 1px solid #e8ede8; border-radius: 12px; background: #fff; }
  .skeleton-card span, .skeleton-card i { display: block; height: 10px; border-radius: 4px; background: linear-gradient(90deg,#eef2ee,#f7f9f6,#eef2ee); animation: pulse 1.2s ease infinite; }
  .skeleton-card span { width: 44px; height: 44px; border-radius: 10px; }
  .skeleton-card i:nth-child(2) { width: 62%; }
  .skeleton-card i:nth-child(3) { width: 100%; }
  .skeleton-card i:nth-child(4) { width: 45%; }
  @keyframes pulse { 50% { opacity: .55; } }
  .empty { display: grid; justify-items: center; gap: 6px; padding: 46px 20px; color: #8b9a90; border: 1px dashed #dce5dc; border-radius: 10px; background: #fafcf9; }
  .empty-icon { color: #a8bbab; font-size: 30px; }
  .empty b { color: #526257; font-size: 13px; }
  .empty p { margin: 0; font-size: 11px; }
  .sentinel { padding: 12px; color: #9aa79f; font-size: 10px; text-align: center; }
  .mask { position: fixed; z-index: 25; inset: 0; display: grid; place-items: center; padding: 24px; background: rgba(35,48,39,.25); backdrop-filter: blur(3px); }
  .detail { position: relative; width: min(100%, 560px); max-height: 84vh; overflow-y: auto; padding: 24px; border: 1px solid #e4eae4; border-radius: 13px; background: #fff; box-shadow: 0 25px 80px rgba(35,48,39,.2); }
  .detail-close { position: absolute; top: 13px; right: 15px; width: 28px; height: 28px; color: #85938a; background: none; border: 0; font-size: 20px; cursor: pointer; }
  .detail-head { display: flex; align-items: center; gap: 13px; margin-bottom: 14px; padding-right: 28px; }
  .detail-head img, .detail-head > span { width: 56px; height: 56px; flex: 0 0 auto; object-fit: cover; border-radius: 10px; background: #e9f1e9; color: #4d755e; font-size: 22px; font-weight: 700; }
  .detail-head > span { display: grid; place-items: center; }
  .detail-head h2 { margin: 0; color: #304136; font-size: 19px; font-weight: 680; }
  .detail-head p { margin: 5px 0 0; color: #93a099; font-size: 11px; }
  .detail-heart { margin-left: auto; color: #b3bdb4; background: none; border: 0; font-size: 20px; cursor: pointer; }
  .detail-heart.fav { color: #c9755f; }
  .gallery { display: grid; grid-template-columns: repeat(2, 1fr); gap: 7px; margin-bottom: 14px; }
  .gallery img { width: 100%; height: 108px; object-fit: cover; border: 1px solid #e6ebe6; border-radius: 7px; }
  .detail-desc { color: #6f8075; font-size: 12px; line-height: 1.75; }
  .detail-tags { display: flex; gap: 6px; flex-wrap: wrap; margin: 12px 0; }
  .detail-tags span { padding: 4px 8px; color: #69806f; border: 1px solid #e0e9e0; border-radius: 5px; background: #f5f8f4; font-size: 10px; }
  .detail-stats { display: flex; flex-wrap: wrap; gap: 16px; padding: 10px 0; color: #8b9a90; border-top: 1px solid #edf1ed; border-bottom: 1px solid #edf1ed; font-size: 11px; }
  .detail h3 { margin: 16px 0 8px; color: #45564a; font-size: 12px; }
  .version-list { display: flex; gap: 6px; flex-wrap: wrap; }
  .version-list span { padding: 4px 8px; color: #6b7f71; border: 1px solid #e2e9e2; border-radius: 5px; background: #f5f8f4; font-size: 10px; }
  .detail-foot { display: flex; gap: 9px; margin-top: 20px; }
  .detail-foot button { flex: 1; height: 38px; color: #fff; border: 1px solid #527b63; border-radius: 7px; background: #527b63; font-size: 12px; cursor: pointer; }
  .detail-foot .fav-wide { color: #5d7f68; border-color: #d5e0d6; background: #fff; }
  .toast { position: fixed; z-index: 40; right: 26px; bottom: 112px; padding: 11px 15px; color: #506055; border: 1px solid #e1e8e1; border-radius: 7px; background: #fff; box-shadow: 0 8px 24px rgba(39,56,43,.1); font-size: 11px; }
  @media (max-width: 620px) {
    .result-grid { grid-template-columns: 1fr; }
    .result-grid.list .result-card { grid-template-columns: 1fr; }
    .discover-head { align-items: start; }
    .toast { right: 12px; left: 68px; text-align: center; }
  }
</style>
