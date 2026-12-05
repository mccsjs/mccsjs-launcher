<script lang="ts">
  import { onMount, tick } from 'svelte';
  import { invoke } from '@tauri-apps/api/core';
  import { marked } from 'marked';
  import DOMPurify from 'dompurify';

  type Props = {
    instances: { id: string; name: string; version: string; loader: string; color: string }[];
    instanceId: string | null;
  };

  let { instances, instanceId }: Props = $props();

  type Source = 'all' | 'modrinth' | 'curseforge';
  type Kind = 'modpack' | 'mod' | 'resourcepack' | 'world' | 'datapack' | 'shader' | 'server';
  type Sort = 'relevance' | 'downloads' | 'updated' | 'newest';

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
    featuredGallery: string | null;
    color: number | null;
    address: string | null;
    playersOnline: number | null;
    playersMax: number | null;
  };

  type Favorite = { hit: Hit; kind: Kind };
  type SearchResult = { hits: any[]; total: number };
  type ResourceDetail = {
    description: string;
    format: string;
    gallery: string[];
    team: string[];
    versions: string[];
    dependencies: string[];
    gameVersions: string[];
    loaders: string[];
    published: string;
  };
  type ResourceVersion = {
    name: string;
    date: string;
    downloads: number;
    gameVersions: string[];
    loaders: string[];
    channel: string;
  };

  const icons = {
    modpack: 'M21 8.5 12 3 3 8.5v7L12 21l9-5.5zM3 8.5l9 5 9-5M12 21v-7.5',
    mod: 'M4 4h6v6H4zM14 4h6v6h-6zM4 14h6v6H4zM14 14h6v6h-6z',
    resourcepack: 'M4 5h16v14H4zM4 16l5-5 4 4 3-3 4 4M9 9a1 1 0 1 0 .01 0',
    world: 'M3 6l6-2 6 2 6-2v14l-6 2-6-2-6 2zM9 4v14M15 6v14',
    datapack: 'M12 3 3 7.5 12 12l9-4.5zM3 12l9 4.5 9-4.5M3 16.5 12 21l9-4.5',
    shader: 'M12 3l1.8 4.7 4.7 1.8-4.7 1.8L12 16l-1.8-4.7-4.7-1.8 4.7-1.8zM18 15l.9 2.1 2.1.9-2.1.9L18 21l-.9-2.1-2.1-.9 2.1-.9z',
    server: 'M4 4h16v6H4zM4 14h16v6H4zM8 7h.01M8 17h.01',
    heart: 'M12 20s-7-4.4-7-9a4 4 0 0 1 7-2.7A4 4 0 0 1 19 11c0 4.6-7 9-7 9z',
    search: 'M11 4a7 7 0 1 0 0 14 7 7 0 0 0 0-14zM16.5 16.5 21 21',
    filter: 'M4 6h16M7 12h10M10 18h4',
    grid: 'M4 4h7v7H4zM13 4h7v7h-7zM4 13h7v7H4zM13 13h7v7h-7z',
    list: 'M4 6h16M4 12h16M4 18h16',
    download: 'M12 4v11M7.5 10.5 12 15l4.5-4.5M5 19h14',
    clock: 'M12 4a8 8 0 1 0 0 16 8 8 0 0 0 0-16zM12 8v4.5l3 1.8',
    plus: 'M12 5v14M5 12h14',
    check: 'm5 12 4.5 4.5L19 7',
    copy: 'M9 9h10v10H9zM5 15V5h10',
    up: 'M12 19V5M6 11l6-6 6 6',
    users: 'M8 11a3 3 0 1 0 0-6 3 3 0 0 0 0 6zM2.5 19a5.5 5.5 0 0 1 11 0M15.5 5.5a3 3 0 0 1 0 5.6M17 13.5a5.5 5.5 0 0 1 4.5 5.5',
    close: 'm5 5 14 14M19 5 5 19',
    compass: 'M12 3a9 9 0 1 0 0 18 9 9 0 0 0 0-18zM15.5 8.5l-2 5-5 2 2-5z',
    calendar: 'M4 6h16v14H4zM4 10h16M8 3v4M16 3v4',
    back: 'm15 5-7 7 7 7',
    forward: 'm9 5 7 7-7 7'
  };

  const kinds: { value: Kind; label: string; placeholder: string }[] = [
    { value: 'modpack', label: '整合包', placeholder: '搜索整合包' },
    { value: 'mod', label: '模组', placeholder: '搜索模组' },
    { value: 'resourcepack', label: '资源包', placeholder: '搜索资源包' },
    { value: 'world', label: '地图', placeholder: '搜索地图' },
    { value: 'datapack', label: '数据包', placeholder: '搜索数据包' },
    { value: 'shader', label: '光影包', placeholder: '搜索光影包' },
    { value: 'server', label: '服务器', placeholder: '搜索服务器' }
  ];

  const kindIcon: Record<Kind, string> = {
    modpack: icons.modpack,
    mod: icons.mod,
    resourcepack: icons.resourcepack,
    world: icons.world,
    datapack: icons.datapack,
    shader: icons.shader,
    server: icons.server
  };

  const sources: { value: Source; label: string }[] = [
    { value: 'all', label: '全部' },
    { value: 'modrinth', label: 'Modrinth' },
    { value: 'curseforge', label: 'CurseForge' }
  ];

  const sortLabels: Record<Sort, string> = {
    relevance: '相关度',
    downloads: '下载量',
    updated: '最近更新',
    newest: '最新发布'
  };

  const sortOptions: { value: Sort; label: string }[] = [
    { value: 'relevance', label: '相关度' },
    { value: 'downloads', label: '下载量' },
    { value: 'updated', label: '最近更新' },
    { value: 'newest', label: '最新发布' }
  ];

  const loaders = ['原版', 'Fabric', 'Forge', 'NeoForge', 'Quilt'];

  const loaderTags = new Set([
    'fabric', 'forge', 'neoforge', 'quilt', 'fabric-api', 'iris', 'optifine', 'bukkit',
    'paper', 'spigot', 'purpur', 'folia', 'velocity', 'waterfall', 'bungeecord', 'sponge',
    'vanilla', 'datapack', 'minecraft', 'liteloader', 'modloader', 'rift', 'canvas',
    'geyser', 'java-agent', 'nilloader', 'ornithe', 'legacy-fabric', 'babric', 'bta-babric'
  ]);

  let kind = $state<Kind>('modpack');
  let source = $state<Source>('all');
  let keyword = $state('');
  let sort = $state<Sort>('relevance');
  let version = $state('');
  let loader = $state('原版');
  let hideInstalled = $state(false);
  let view = $state<'grid' | 'list'>('grid');
  let filterOpen = $state(false);
  let favoriteOnly = $state(false);
  let hits = $state<Hit[]>([]);
  let total = $state(0);
  let mrTotal = $state(0);
  let cfTotal = $state(0);
  let page = $state(1);
  let loadingPage = $state<number | null>(null);
  let firstLoad = $state(true);
  let warning = $state('');
  let notice = $state('');
  let installing = $state<string | null>(null);
  let favorites = $state<Favorite[]>([]);
  let installed = $state<string[]>([]);
  let targetId = $state<string | null>(null);
  let detail = $state<Hit | null>(null);
  let detailKind = $state<Kind>('mod');
  let detailInfo = $state<ResourceDetail | null>(null);
  let detailVersions = $state<ResourceVersion[]>([]);
  let detailTab = $state<'intro' | 'versions' | 'gallery'>('intro');
  let galleryIndex = $state<number | null>(null);
  let tabWrap: HTMLElement | null = $state(null);
  let tabBar = $state({ left: 4, width: 0, ready: false });
  let tabDelays = $state({ left: '0ms', width: '0ms' });
  let savedScroll = 0;
  let showTop = $state(false);
  let rootEl: HTMLElement | null = $state(null);
  let filterWrap: HTMLDivElement | null = $state(null);
  let pageInput = $state('');
  let requestId = 0;
  let lastInstanceId: string | null = null;

  let noticeTimer: ReturnType<typeof setTimeout>;
  let debounce: ReturnType<typeof setTimeout>;

  type PageData = { hits: Hit[]; mrTotal: number; cfTotal: number; warning: string; at: number };
  const pageCache = new Map<string, PageData>();
  const pageLoads = new Map<string, Promise<PageData>>();
  const pageSize = 18;

  const meta = $derived(kinds.find((item) => item.value === kind) ?? kinds[0]);
  const currentInstance = $derived(instances.find((item) => item.id === targetId));
  const isCompact = $derived(kind === 'mod' || kind === 'datapack');
  const installable = $derived(
    kind === 'mod' || kind === 'resourcepack' || kind === 'shader' || kind === 'world' || kind === 'datapack'
  );
  const supportsLoader = $derived(kind === 'mod' || kind === 'modpack');
  const supportsVersion = $derived(kind !== 'server');
  const canHideInstalled = $derived(installable);
  const showTarget = $derived(!favoriteOnly && installable);
  const activeFilters = $derived(
    Number(sort !== 'relevance') +
      Number(supportsVersion && version.trim() !== '') +
      Number(supportsLoader && loader !== '原版') +
      Number(canHideInstalled && hideInstalled)
  );

  const activeChips = $derived.by(() => {
    const chips: { key: string; label: string; clear: () => void }[] = [];
    if (sort !== 'relevance') {
      chips.push({ key: 'sort', label: sortLabels[sort], clear: () => { sort = 'relevance'; resetAndLoad(); } });
    }
    if (supportsVersion && version.trim()) {
      chips.push({ key: 'version', label: version.trim(), clear: () => { version = ''; resetAndLoad(); } });
    }
    if (supportsLoader && loader !== '原版') {
      chips.push({ key: 'loader', label: loader, clear: () => { loader = '原版'; resetAndLoad(); } });
    }
    if (canHideInstalled && hideInstalled) {
      chips.push({ key: 'hide', label: '隐藏已安装', clear: () => { hideInstalled = false; resetAndLoad(); } });
    }
    return chips;
  });

  const shownHits = $derived.by(() => {
    if (!favoriteOnly) return hits;
    const query = keyword.trim().toLowerCase();
    return favorites
      .filter((item) => source === 'all' || item.hit.source === source)
      .filter((item) => {
        if (!query) return true;
        return `${item.hit.title} ${item.hit.description} ${item.hit.author}`.toLowerCase().includes(query);
      })
      .map((item) => item.hit);
  });

  const pageCount = $derived.by(() => {
    if (favoriteOnly) return 1;
    const base = source === 'all' && kind !== 'server' ? Math.max(mrTotal, cfTotal) : total;
    return Math.max(1, Math.ceil(base / pageSize));
  });

  const pageItems = $derived.by(() => {
    const out: (number | 'gap')[] = [];
    const last = pageCount;
    const current = page;
    const wanted = new Set<number>([1, last, current]);
    if (current <= 3) [2, 3, 4].forEach((value) => wanted.add(value));
    if (current >= last - 2) [last - 1, last - 2, last - 3].forEach((value) => wanted.add(value));
    wanted.add(current - 1);
    wanted.add(current + 1);
    const numbers = [...wanted].filter((value) => value >= 1 && value <= last).sort((a, b) => a - b);
    let previous = 0;
    for (const value of numbers) {
      if (previous > 0 && value - previous > 1) out.push('gap');
      out.push(value);
      previous = value;
    }
    return out;
  });

  const categoryTags = $derived(
    (detail?.categories ?? []).filter((tag) => !loaderTags.has(tag.toLowerCase()))
  );
  const gameVersionPool = $derived.by(() => {
    const all = detailInfo?.gameVersions ?? [];
    const stable = all.filter((value) => /^\d+\.\d+(\.\d+)?$/.test(value));
    return [...(stable.length ? stable : all)].sort((a, b) => versionRank(b) - versionRank(a));
  });
  const gameVersionTags = $derived(gameVersionPool.slice(0, 16));
  const gameVersionExtra = $derived(Math.max(0, gameVersionPool.length - 16));
  const platformTags = $derived.by(() => {
    if (detailInfo?.loaders.length) return detailInfo.loaders;
    return (detail?.categories ?? []).filter((tag) => loaderTags.has(tag.toLowerCase()));
  });
  const descriptionHtml = $derived.by(() => {
    if (!detailInfo) return '';
    const raw = detailInfo.description || detail?.description || '';
    if (!raw.trim()) return '<p>暂无介绍</p>';
    const source =
      detailInfo.format === 'html'
        ? raw
        : (marked.parse(raw, { async: false, gfm: true, breaks: false }) as string);
    const clean = DOMPurify.sanitize(source, {
      USE_PROFILES: { html: true },
      ADD_ATTR: ['target', 'loading']
    });
    return clean
      .replace(/<a /g, '<a target="_blank" rel="noreferrer noopener" ')
      .replace(/<img /g, '<img loading="lazy" ');
  });

  function showNotice(message: string) {
    notice = message;
    clearTimeout(noticeTimer);
    noticeTimer = setTimeout(() => (notice = ''), 2800);
  }

  const loaderNames: Record<string, string> = {
    fabric: 'Fabric',
    forge: 'Forge',
    neoforge: 'NeoForge',
    quilt: 'Quilt',
    liteloader: 'LiteLoader',
    cauldron: 'Cauldron',
    rift: 'Rift',
    iris: 'Iris',
    optifine: 'OptiFine',
    canvas: 'Canvas',
    minecraft: '原版',
    datapack: '数据包',
    paper: 'Paper',
    purpur: 'Purpur',
    spigot: 'Spigot',
    folia: 'Folia',
    velocity: 'Velocity',
    waterfall: 'Waterfall',
    bungeecord: 'BungeeCord'
  };

  function prettyLoader(value: string) {
    return loaderNames[value.toLowerCase()] ?? value;
  }

  function versionRank(value: string) {
    const match = /^(\d+)\.(\d+)(?:\.(\d+))?/.exec(value);
    if (!match) return -1;
    const rank = Number(match[1]) * 1000000 + Number(match[2]) * 1000 + Number(match[3] ?? 0);
    return /(pre|rc|snapshot|alpha|beta)/i.test(value) ? rank - 0.5 : rank;
  }

  function channelLabel(channel: string) {
    if (channel === 'beta') return 'Beta';
    if (channel === 'alpha') return 'Alpha';
    return '正式版';
  }

  function dateText(value: string) {
    const date = new Date(value);
    if (Number.isNaN(date.valueOf())) return '—';
    return date.toLocaleDateString('zh-CN', { year: 'numeric', month: 'short', day: 'numeric' });
  }

  function measureTabBar() {
    if (!tabWrap) return;
    const active = tabWrap.querySelector<HTMLElement>('button.active');
    if (!active) return;
    const left = active.offsetLeft;
    const width = active.offsetWidth;
    if (!tabBar.ready) {
      tabBar = { left, width: width, ready: false };
      requestAnimationFrame(() => (tabBar = { ...tabBar, ready: true }));
      return;
    }
    const movingRight = left > tabBar.left;
    tabDelays = { left: movingRight ? '0ms' : '200ms', width: movingRight ? '200ms' : '0ms' };
    tabBar = { ...tabBar, left, width };
  }

  function stepGallery(step: number) {
    const total = detailInfo?.gallery.length ?? 0;
    if (!total) return;
    galleryIndex = ((galleryIndex ?? 0) + step + total) % total;
  }

  function norm(value: string) {
    return value.toLowerCase().replace(/[^a-z0-9\u4e00-\u9fa5]/g, '');
  }

  function normalize(raw: any, from: 'modrinth' | 'curseforge'): Hit {
    if (from === 'modrinth') {
      const id = String(raw.projectId ?? raw.project_id ?? '');
      return {
        key: `mr-${id}`,
        id,
        source: from,
        title: raw.title || '',
        author: raw.author || '',
        description: raw.description || '',
        iconUrl: raw.iconUrl || raw.icon_url || null,
        categories: raw.categories || [],
        downloads: raw.downloads || 0,
        updated: raw.dateModified || raw.date_modified || '',
        featuredGallery: raw.featuredGallery || raw.featured_gallery || null,
        color: raw.color || null,
        gallery: [
          raw.featuredGallery || raw.featured_gallery || null,
          ...((raw.gallery || []).filter(Boolean))
        ].filter(Boolean) as string[],
        address: raw.address || null,
        playersOnline: raw.playersOnline ?? raw.players_online ?? null,
        playersMax: raw.playersMax ?? raw.players_max ?? null
      };
    }
    return {
      key: `cf-${raw.id}`,
      id: String(raw.id),
      source: from,
      title: raw.name || '',
      author: (raw.authors || []).map((item: any) => item.name).filter(Boolean).join(', '),
      description: raw.summary || '',
      iconUrl: raw.logo?.url || raw.thumbnailUrl || raw.thumbnail_url || null,
      categories: (raw.categories || []).map((item: any) => item.name).filter(Boolean),
      downloads: raw.downloadCount || raw.download_count || 0,
      updated: raw.dateModified || raw.date_modified || '',
      featuredGallery: null,
      color: null,
      gallery: (raw.screenshots || [])
        .map((item: any) => item?.url || item)
        .filter((url: string) => typeof url === 'string' && url.startsWith('https://')),
      address: null,
      playersOnline: null,
      playersMax: null
    };
  }

  function dedupe(items: Hit[]) {
    const seen = new Set<string>();
    return items.filter((item) => {
      const identity = `${norm(item.title)}|${norm(item.author)}`;
      if (seen.has(identity)) return false;
      seen.add(identity);
      return true;
    });
  }

  function interleave(a: Hit[], b: Hit[]) {
    const out: Hit[] = [];
    const count = Math.max(a.length, b.length);
    for (let index = 0; index < count; index += 1) {
      if (a[index]) out.push(a[index]);
      if (b[index]) out.push(b[index]);
    }
    return out;
  }

  function versionArg() {
    return kind === 'server' ? '' : version.trim();
  }

  function loaderArg() {
    return supportsLoader ? loader : '原版';
  }

  async function fetchSource(from: 'modrinth' | 'curseforge', start: number) {
    if (from === 'modrinth') {
      const result = await invoke<SearchResult>('search_resources', {
        query: keyword.trim(),
        kind,
        sort,
        offset: start,
        version: versionArg(),
        loader: loaderArg()
      });
      return { items: result.hits.map((hit) => normalize(hit, 'modrinth')), total: result.total };
    }
    const result = await invoke<SearchResult>('search_curseforge', {
      query: keyword.trim(),
      kind,
      sort,
      offset: start,
      version: versionArg()
    });
    return { items: result.hits.map((hit) => normalize(hit, 'curseforge')), total: result.total };
  }

  function queryKey() {
    const actual: Source = kind === 'server' ? 'modrinth' : source;
    return `${actual}|${kind}|${keyword.trim()}|${sort}|${versionArg()}|${loaderArg()}`;
  }

  function mergeRange(mr: Hit[], cf: Hit[]) {
    if (sort === 'downloads') return [...mr, ...cf].sort((a, b) => b.downloads - a.downloads);
    if (sort === 'updated') {
      return [...mr, ...cf].sort((a, b) => (Date.parse(b.updated) || 0) - (Date.parse(a.updated) || 0));
    }
    return interleave(mr, cf);
  }

  async function fetchPage(target: number): Promise<PageData> {
    const start = (target - 1) * pageSize;
    const actual: Source = kind === 'server' ? 'modrinth' : source;
    let items: Hit[] = [];
    let mrPageTotal = 0;
    let cfPageTotal = 0;
    let pageWarning = '';
    if (actual === 'all') {
      const results = await Promise.allSettled([
        fetchSource('modrinth', start),
        fetchSource('curseforge', start)
      ]);
      const mr = results[0].status === 'fulfilled' ? results[0].value : { items: [], total: 0 };
      const cf = results[1].status === 'fulfilled' ? results[1].value : { items: [], total: 0 };
      if (results[0].status === 'rejected' && results[1].status === 'rejected') {
        throw new Error(String(results[0].reason));
      }
      if (results[0].status === 'rejected') pageWarning = `Modrinth 搜索失败：${String(results[0].reason)}`;
      else if (results[1].status === 'rejected') pageWarning = 'CurseForge 暂时不可用，只显示 Modrinth 结果';
      mrPageTotal = mr.total;
      cfPageTotal = cf.total;
      items = mergeRange(mr.items, cf.items);
    } else {
      const result = await fetchSource(actual, start);
      items = result.items;
      if (actual === 'modrinth') mrPageTotal = result.total;
      else cfPageTotal = result.total;
    }
    if (canHideInstalled && hideInstalled) items = items.filter((item) => !isInstalled(item));
    items = dedupe(items);
    return { hits: items, mrTotal: mrPageTotal, cfTotal: cfPageTotal, warning: pageWarning, at: Date.now() };
  }

  function trimPageCache() {
    while (pageCache.size > 60) {
      const oldest = pageCache.keys().next().value;
      if (oldest === undefined) break;
      pageCache.delete(oldest);
    }
  }

  async function getPage(target: number): Promise<PageData> {
    const key = `${queryKey()}|${target}`;
    const cached = pageCache.get(key);
    if (cached && Date.now() - cached.at < 600000) return cached;
    const inflight = pageLoads.get(key);
    if (inflight) return inflight;
    const request = fetchPage(target)
      .then((data) => {
        pageCache.set(key, data);
        trimPageCache();
        return data;
      })
      .finally(() => pageLoads.delete(key));
    pageLoads.set(key, request);
    return request;
  }

  function applyPage(target: number, data: PageData) {
    page = target;
    hits = data.hits;
    mrTotal = data.mrTotal;
    cfTotal = data.cfTotal;
    total = data.mrTotal + data.cfTotal;
    warning = data.warning;
    firstLoad = false;
    enrichCovers(data.hits);
  }

  async function loadPage(target: number, silent = false) {
    if (favoriteOnly) return;
    const goal = Math.min(Math.max(1, target), Math.max(1, pageCount));
    if (silent) {
      getPage(goal).catch(() => {});
      return;
    }
    const cached = pageCache.get(`${queryKey()}|${goal}`);
    if (cached && Date.now() - cached.at < 600000) {
      requestId += 1;
      applyPage(goal, cached);
      if (goal < pageCount) getPage(goal + 1).catch(() => {});
      return;
    }
    const id = ++requestId;
    loadingPage = goal;
    try {
      const data = await getPage(goal);
      if (id !== requestId) return;
      applyPage(goal, data);
      if (goal < pageCount) getPage(goal + 1).catch(() => {});
    } catch (error) {
      if (id !== requestId) return;
      firstLoad = false;
      showNotice(String(error));
    } finally {
      if (id === requestId) loadingPage = null;
    }
  }

  function scheduleSearch() {
    clearTimeout(debounce);
    debounce = setTimeout(() => resetAndLoad(), 260);
  }

  function resetAndLoad() {
    if (favoriteOnly) return;
    firstLoad = true;
    hits = [];
    page = 1;
    total = 0;
    mrTotal = 0;
    cfTotal = 0;
    warning = '';
    loadPage(1);
  }

  function goPage(target: number) {
    if (favoriteOnly || loadingPage !== null) return;
    if (target < 1 || target > pageCount) return;
    if (target === page && !firstLoad) return;
    loadPage(target);
    scrollToTop();
  }

  function jumpToPage(event: SubmitEvent) {
    event.preventDefault();
    const value = Number(pageInput);
    pageInput = '';
    if (Number.isFinite(value)) goPage(Math.round(value));
  }

  function switchKind(next: Kind) {
    kind = next;
    favoriteOnly = false;
    if (next === 'server') source = 'modrinth';
    resetAndLoad();
  }

  function switchSource(next: Source) {
    source = next;
    resetAndLoad();
  }

  function switchView(next: 'grid' | 'list') {
    view = next;
    localStorage.setItem('mcl-resource-view', next);
  }

  function toggleFavoritesView() {
    favoriteOnly = !favoriteOnly;
    filterOpen = false;
    if (!favoriteOnly) resetAndLoad();
  }

  function toggleFavorite(hit: Hit, itemKind: Kind = kind) {
    const exists = favorites.some((item) => item.hit.key === hit.key);
    favorites = exists
      ? favorites.filter((item) => item.hit.key !== hit.key)
      : [...favorites, { hit, kind: itemKind }];
    localStorage.setItem('mcl-favorites', JSON.stringify(favorites));
  }

  function isFavorite(hit: Hit) {
    return favorites.some((item) => item.hit.key === hit.key);
  }

  function kindOf(hit: Hit): Kind {
    if (!favoriteOnly) return kind;
    return favorites.find((item) => item.hit.key === hit.key)?.kind ?? kind;
  }

  async function loadInstalled() {
    if (!targetId || !installable) {
      installed = [];
      return;
    }
    try {
      const items = await invoke<{ name: string }[]>('list_installed_resources', {
        instanceId: targetId,
        kind
      });
      installed = items.map((item) => item.name.toLowerCase());
    } catch {
      installed = [];
    }
  }

  function isInstalled(hit: Hit) {
    if (!installable) return false;
    const title = norm(hit.title);
    if (title.length < 3) return false;
    return installed.some((name) => {
      const file = norm(name.replace(/\.[^.]+$/, ''));
      if (file.length < 3) return false;
      return file.includes(title.slice(0, 10)) || title.includes(file.slice(0, 10));
    });
  }

  async function installHit(hit: Hit, itemKind: Kind) {
    if (itemKind === 'modpack') {
      openDetail(hit, itemKind);
      return;
    }
    if (itemKind === 'server') {
      copyAddress(hit);
      return;
    }
    if (!targetId) {
      showNotice('先在右上角选择目标实例');
      return;
    }
    installing = hit.key;
    try {
      const names = hit.source === 'curseforge'
        ? await invoke<string[]>('install_curseforge', {
            instanceId: targetId,
            projectId: Number(hit.id),
            kind: itemKind
          })
        : await invoke<string[]>('install_resource', {
            instanceId: targetId,
            projectId: hit.id,
            kind: itemKind
          });
      showNotice(names.length > 1 ? `已安装 ${names.length} 个文件` : `已安装 ${names[0]}`);
      await loadInstalled();
    } catch (error) {
      showNotice(String(error));
    } finally {
      installing = null;
    }
  }

  async function copyAddress(hit: Hit) {
    if (!hit.address) return;
    try {
      await navigator.clipboard.writeText(hit.address);
      showNotice('服务器地址已复制');
    } catch {
      showNotice(`地址：${hit.address}`);
    }
  }

  async function openDetail(hit: Hit, itemKind: Kind = kindOf(hit)) {
    savedScroll = (rootEl?.querySelector('.panel-body') as HTMLElement | null)?.scrollTop ?? 0;
    detail = hit;
    detailKind = itemKind;
    detailTab = 'intro';
    detailInfo = null;
    detailVersions = [];
    galleryIndex = null;
    tabBar = { left: 4, width: 0, ready: false };
    try {
      const [info, versions] = await Promise.all([
        invoke<ResourceDetail>('resource_detail', { source: hit.source, projectId: hit.id }),
        invoke<ResourceVersion[]>('resource_versions', { source: hit.source, projectId: hit.id }).catch(() => [])
      ]);
      detailInfo = info;
      detailVersions = versions.length
        ? versions
        : info.versions.map((name) => ({
            name,
            date: '',
            downloads: 0,
            gameVersions: [],
            loaders: [],
            channel: 'release'
          }));
    } catch {
      detailInfo = null;
    }
  }

  async function closeDetail() {
    detail = null;
    detailInfo = null;
    detailVersions = [];
    galleryIndex = null;
    await tick();
    const body = rootEl?.querySelector('.panel-body') as HTMLElement | null;
    if (body) body.scrollTop = savedScroll;
  }

  function kindTitle(hit: Hit) {
    return kinds.find((item) => item.value === kindOf(hit))?.label ?? '资源';
  }

  function plain(text: string) {
    return text
      .replace(/<br\s*\/?>/gi, '\n')
      .replace(/<[^>]+>/g, ' ')
      .replace(/[ \t]+/g, ' ')
      .replace(/\n{3,}/g, '\n\n')
      .trim();
  }

  function coverOf(hit: Hit) {
    return hit.featuredGallery || hit.gallery[0] || null;
  }

  function hueOf(hit: Hit) {
    if (hit.color != null) return Math.round(hit.color % 360);
    let hue = 0;
    for (const char of hit.key) hue = (hue * 31 + char.charCodeAt(0)) % 360;
    return hue;
  }

  function coverStyle(hit: Hit) {
    return `--hue:${hueOf(hit)}`;
  }

  const coverFetched = new Set<string>();
  const iconFetched = new Set<string>();

  /// 图标失败时重拉
  async function refreshIcon(hit: Hit) {
    if (iconFetched.has(hit.key)) return;
    iconFetched.add(hit.key);
    try {
      const meta = await invoke<{ cover: string | null; icon: string | null }>('resource_meta', {
        source: hit.source,
        projectId: hit.id
      });
      applyMeta(hit, meta);
    } catch {
      hit.iconUrl = null;
    }
  }

  function applyMeta(hit: Hit, meta: { cover: string | null; icon: string | null }) {
    if (meta.cover) {
      if (!hit.featuredGallery) hit.featuredGallery = meta.cover;
      if (!hit.gallery.includes(meta.cover)) hit.gallery = [meta.cover, ...hit.gallery];
    }
    if (meta.icon) hit.iconUrl = meta.icon;
  }

  /// 并发补全封面
  function enrichCovers(items: Hit[]) {
    const missing = items.filter(
      (hit) => (!coverOf(hit) && !coverFetched.has(hit.key)) || (!hit.iconUrl && !iconFetched.has(hit.key))
    );
    if (!missing.length) return;
    missing.forEach((hit) => {
      coverFetched.add(hit.key);
      iconFetched.add(hit.key);
    });
    const queue = [...missing];
    const worker = async () => {
      while (queue.length) {
        const hit = queue.shift();
        if (!hit) return;
        try {
          const meta = await invoke<{ cover: string | null; icon: string | null }>('resource_meta', {
            source: hit.source,
            projectId: hit.id
          });
          applyMeta(hit, meta);
        } catch {
          /* 补全失败时保留占位 */
        }
      }
    };
    // 四路并发补全
    Array.from({ length: Math.min(4, missing.length) }, worker);
  }

  function tagsOf(hit: Hit) {
    return hit.categories.filter((tag) => !loaderTags.has(tag.toLowerCase())).slice(0, 3);
  }

  function extraTags(hit: Hit) {
    const count = hit.categories.filter((tag) => !loaderTags.has(tag.toLowerCase())).length;
    return Math.max(0, count - 3);
  }

  function relativeTime(value: string) {
    if (!value) return '';
    const at = Date.parse(value);
    if (Number.isNaN(at)) return '';
    const days = Math.floor((Date.now() - at) / 86400000);
    if (days <= 0) return '今天';
    if (days < 30) return `${days} 天前`;
    if (days < 365) return `${Math.floor(days / 30)} 个月前`;
    return `${Math.floor(days / 365)} 年前`;
  }

  function formatCount(value: number) {
    if (value >= 100000000) return `${(value / 100000000).toFixed(1)} 亿`;
    if (value >= 10000) return `${(value / 10000).toFixed(1)} 万`;
    return String(value);
  }

  function onlineText(hit: Hit) {
    if (hit.playersOnline === null) return '在线人数未知';
    const max = hit.playersMax ?? 0;
    return max > 0 ? `${hit.playersOnline} / ${max} 在线` : `${hit.playersOnline} 人在线`;
  }

  function useInstanceFilter() {
    if (!currentInstance) return;
    version = currentInstance.version;
    if (supportsLoader) loader = currentInstance.loader;
    resetAndLoad();
  }

  function resetFilters() {
    sort = 'relevance';
    version = '';
    loader = '原版';
    hideInstalled = false;
    resetAndLoad();
  }

  function scrollToTop() {
    const parent = rootEl?.querySelector('.panel-body') as HTMLElement | null;
    parent?.scrollTo({ top: 0, behavior: 'smooth' });
  }

  $effect(() => {
    if (!rootEl) return;
    const parent = rootEl.querySelector('.panel-body') as HTMLElement | null;
    if (!parent) return;
    const onScroll = () => (showTop = parent.scrollTop > 640);
    parent.addEventListener('scroll', onScroll, { passive: true });
    onScroll();
    return () => parent.removeEventListener('scroll', onScroll);
  });

  $effect(() => {
    detailTab;
    detail;
    detailInfo;
    void tick().then(() => measureTabBar());
  });

  function handleKeydown(event: KeyboardEvent) {
    if (event.key !== 'Escape') return;
    if (galleryIndex !== null) {
      galleryIndex = null;
      return;
    }
    if (detail) void closeDetail();
    if (filterOpen) filterOpen = false;
  }

  function handleWindowDown(event: MouseEvent) {
    if (!filterOpen) return;
    if (filterWrap && !filterWrap.contains(event.target as Node)) filterOpen = false;
  }

  onMount(() => {
    try {
      const raw = JSON.parse(localStorage.getItem('mcl-favorites') || '[]');
      favorites = (Array.isArray(raw) ? raw : [])
        .map((item: any) => (item?.hit ? item : { hit: item, kind: 'mod' }))
        .filter((item: any) => item.hit?.key);
      view = (localStorage.getItem('mcl-resource-view') as 'grid' | 'list') || 'grid';
    } catch {
      favorites = [];
    }
    loadInstalled();
    resetAndLoad();
  });

  $effect(() => {
    if (instanceId !== lastInstanceId) {
      lastInstanceId = instanceId;
      if (instanceId) targetId = instanceId;
    }
  });

  $effect(() => {
    kind;
    targetId;
    loadInstalled();
  });
</script>

{#snippet glyph(d: string)}
  <svg viewBox="0 0 24 24" aria-hidden="true"><path d={d} /></svg>
{/snippet}

{#snippet action(hit: Hit, itemKind: Kind)}
  {#if itemKind === 'server'}
    <button class="action-btn" onclick={(event) => { event.stopPropagation(); copyAddress(hit); }}>
      {@render glyph(icons.copy)} 复制地址
    </button>
  {:else if itemKind === 'modpack'}
    <button class="action-btn" onclick={(event) => { event.stopPropagation(); openDetail(hit, itemKind); }}>
      查看
    </button>
  {:else}
    <button
      class:done={isInstalled(hit)}
      class="action-btn"
      disabled={!targetId || installing === hit.key}
      onclick={(event) => { event.stopPropagation(); installHit(hit, itemKind); }}
    >
      {#if installing === hit.key}
        安装中…
      {:else if isInstalled(hit)}
        {@render glyph(icons.check)} 已安装
      {:else}
        {@render glyph(icons.plus)} 安装
      {/if}
    </button>
  {/if}
{/snippet}

{#snippet metaBlock(hit: Hit, itemKind: Kind)}
  <div class="meta">
    {#if itemKind === 'server'}
      <span>{@render glyph(icons.users)}{onlineText(hit)}</span>
    {:else}
      <span>{@render glyph(icons.download)}{formatCount(hit.downloads)}</span>
    {/if}
    <span>{@render glyph(icons.clock)}{relativeTime(hit.updated) || '更新时间未知'}</span>
  </div>
{/snippet}

{#snippet tagsBlock(hit: Hit)}
  <div class="tags">
    {#if hit.address}<span class="tag mono">{hit.address}</span>{/if}
    {#each tagsOf(hit) as tag}<span class="tag">{tag}</span>{/each}
    {#if extraTags(hit) > 0}<span class="tag">+{extraTags(hit)}</span>{/if}
  </div>
{/snippet}

<svelte:window onkeydown={handleKeydown} onmousedown={handleWindowDown} />

<div class="discover" bind:this={rootEl}>
  {#if detail}
    <div class="detail-page">
      <div class="detail-col">
        <div class="detail-top">
          <button class="back-pill" onclick={closeDetail}>
            {@render glyph(icons.back)}
            <span>返回资源</span>
          </button>
          <span class="detail-crumb">{kindTitle(detail)} · {detail.source === 'modrinth' ? 'Modrinth' : 'CurseForge'}</span>
        </div>

        {#if currentInstance && installable}
          <div class="instance-bar">
            <span class="instance-main">
              <span class="instance-icon" style={`--swatch:${currentInstance.color}`}>
                {currentInstance.name.slice(0, 1).toUpperCase()}
              </span>
              <span class="instance-copy">
                <b>{currentInstance.name}</b>
                <span class="instance-meta">{currentInstance.loader} · {currentInstance.version}</span>
              </span>
            </span>
            <span class="instance-note">安装到此实例</span>
          </div>
        {/if}

        <header class="project-head">
          <div class="ph-main">
            <span class="ph-icon">
              {#if detail.iconUrl}<img src={detail.iconUrl} alt="" />{:else}<span>{detail.title.slice(0, 1).toUpperCase()}</span>{/if}
            </span>
            <div class="ph-copy">
              <div class="ph-title"><h1>{detail.title}</h1></div>
              <p class="ph-summary">{plain(detail.description || '暂无简介')}</p>
              <div class="ph-stats">
                <span class="stat">
                  <svg viewBox="0 0 24 24" aria-hidden="true"><path d={icons.download} /></svg>
                  {formatCount(detail.downloads)}
                </span>
                {#if categoryTags.length > 0}
                  <div class="ph-tags">
                    {#each categoryTags.slice(0, 4) as tag (tag)}<span class="pill">{tag}</span>{/each}
                  </div>
                {/if}
              </div>
            </div>
          </div>
          <div class="ph-actions">
            <button
              class:fav={isFavorite(detail)}
              class="icon-btn"
              aria-label="收藏"
              onclick={() => toggleFavorite(detail!, detailKind)}
            >
              {@render glyph(icons.heart)}
            </button>
            {#if detail.address}
              <button class="install-btn" onclick={() => copyAddress(detail!)}>
                {@render glyph(icons.copy)} 复制地址
              </button>
            {:else}
              <button
                class="install-btn"
                disabled={detailKind === 'modpack' || !targetId || installing === detail.key}
                title={detailKind === 'modpack' ? '整合包安装将在之后接入' : ''}
                onclick={() => installHit(detail!, detailKind)}
              >
                {#if installing === detail.key}
                  安装中…
                {:else if isInstalled(detail)}
                  已安装
                {:else}
                  {@render glyph(icons.download)} 安装
                {/if}
              </button>
            {/if}
          </div>
        </header>

        <nav
          class="pill-tabs"
          class:ready={tabBar.ready}
          bind:this={tabWrap}
          aria-label="详情分类"
          style={`--ld:${tabDelays.left};--wd:${tabDelays.width}`}
        >
          <span class="tab-slider" style={`left:${tabBar.left}px;width:${tabBar.width}px`} aria-hidden="true"></span>
          <button class:active={detailTab === 'intro'} onclick={() => (detailTab = 'intro')}>介绍</button>
          <button class:active={detailTab === 'versions'} onclick={() => (detailTab = 'versions')}>版本</button>
          {#if detailInfo && detailInfo.gallery.length > 0}
            <button class:active={detailTab === 'gallery'} onclick={() => (detailTab = 'gallery')}>图片</button>
          {/if}
        </nav>

        {#if detailTab === 'intro'}
          {#if !detailInfo}
            <div class="info-card loading-card"><span class="spinner"></span> 正在载入详情</div>
          {:else}
            <article class="info-card md-card markdown-body">{@html descriptionHtml}</article>
          {/if}
        {:else if detailTab === 'versions'}
          {#if detailVersions.length > 0}
            <div class="version-table">
              <div class="vt-head">
                <span></span>
                <span>版本</span>
                <span>游戏版本</span>
                <span class="vt-platform">平台</span>
                <span class="vt-date">发布时间</span>
                <span class="vt-num">下载</span>
              </div>
              {#each detailVersions as item, index (item.name + index)}
                <div class="vt-row">
                  <span
                    class:beta={item.channel === 'beta'}
                    class:alpha={item.channel === 'alpha'}
                    class="channel"
                    title={channelLabel(item.channel)}
                  ></span>
                  <span class="vt-name" title={item.name}>{item.name || '未命名版本'}</span>
                  <div class="vt-tags">
                    {#each item.gameVersions.slice(0, 3) as value (value)}<span class="pill">{value}</span>{/each}
                    {#if item.gameVersions.length > 3}<span class="pill">+{item.gameVersions.length - 3}</span>{/if}
                    {#if item.gameVersions.length === 0}<span class="muted">—</span>{/if}
                  </div>
                  <div class="vt-tags vt-platform">
                    {#each item.loaders.slice(0, 2) as value (value)}<span class="pill">{prettyLoader(value)}</span>{/each}
                    {#if item.loaders.length > 2}<span class="pill">+{item.loaders.length - 2}</span>{/if}
                    {#if item.loaders.length === 0}<span class="muted">—</span>{/if}
                  </div>
                  <span class="vt-date">{item.date ? dateText(item.date) : '—'}</span>
                  <span class="vt-num">{formatCount(item.downloads ?? 0)}</span>
                </div>
              {/each}
            </div>
          {:else}
            <div class="info-card muted-card">暂无版本信息</div>
          {/if}
        {:else if detailInfo && detailInfo.gallery.length > 0}
          <div class="gallery-grid">
            {#each detailInfo.gallery as image, index (image)}
              <button class="gallery-card" onclick={() => (galleryIndex = index)} aria-label="查看图片">
                <img src={image} alt="" loading="lazy" />
              </button>
            {/each}
          </div>
        {:else}
          <div class="info-card muted-card">暂无图片</div>
        {/if}
      </div>

      <aside class="detail-rail" aria-label="项目信息">
        <section class="rail-sec">
          <h2>兼容性</h2>
          <div class="rail-group">
            <h3>Minecraft：Java 版</h3>
            <div class="rail-tags">
              {#each gameVersionTags as value (value)}<span class="pill">{value}</span>{/each}
              {#if gameVersionExtra > 0}<span class="pill">+{gameVersionExtra}</span>{/if}
              {#if gameVersionTags.length === 0}<span class="pill">未知</span>{/if}
            </div>
          </div>
          {#if detailKind !== 'resourcepack'}
            <div class="rail-group">
              <h3>支持的平台</h3>
              <div class="rail-tags">
                {#each platformTags as value (value)}<span class="pill">{prettyLoader(value)}</span>{/each}
                {#if platformTags.length === 0}<span class="pill">原版</span>{/if}
              </div>
            </div>
          {/if}
        </section>
        <section class="rail-sec">
          <h2>分类</h2>
          <div class="rail-tags">
            {#each categoryTags as tag (tag)}<span class="pill">{tag}</span>{/each}
            {#if categoryTags.length === 0}<span class="pill">未标注</span>{/if}
          </div>
        </section>
        {#if detailInfo && detailInfo.team.length > 0}
          <section class="rail-sec">
            <h2>创作者</h2>
            <div class="rail-people">
              {#each detailInfo.team as name (name)}
                <span class="person">
                  <span class="avatar">{name.slice(0, 1).toUpperCase()}</span>
                  <span class="person-name">{name}</span>
                </span>
              {/each}
            </div>
          </section>
        {/if}
        <section class="rail-sec">
          <h2>详情</h2>
          <div class="rail-rows">
            <div class="row">{@render glyph(icons.download)}<span>{formatCount(detail.downloads)} 次下载</span></div>
            {#if detailInfo?.published}
              <div class="row">{@render glyph(icons.calendar)}<span>发布于 {relativeTime(detailInfo.published)}</span></div>
            {/if}
            <div class="row">{@render glyph(icons.clock)}<span>更新于 {relativeTime(detail.updated) || '未知'}</span></div>
            <div class="row">{@render glyph(icons.compass)}<span>{detail.source === 'modrinth' ? 'Modrinth' : 'CurseForge'}</span></div>
          </div>
        </section>
      </aside>
    </div>
  {:else}
  <div class="panel-head">
  <header class="page-head">
    <h1>{favoriteOnly ? '收藏夹' : '发现内容'}</h1>
    <div class="head-actions">
      <button class:fav={favoriteOnly} class="fav-toggle" aria-pressed={favoriteOnly} onclick={toggleFavoritesView}>
        {@render glyph(icons.heart)}
        <span>收藏夹</span>
        {#if favorites.length > 0}<span class="fav-count">{favorites.length}</span>{/if}
      </button>
      {#if showTarget}
        <label class="target-picker">
          <span class="target-dot" style={`--swatch:${currentInstance?.color ?? '#adb0b3'}`}></span>
          <span class="target-label">装到</span>
          <select bind:value={targetId}>
            {#each instances as instance (instance.id)}
              <option value={instance.id}>{instance.name}</option>
            {/each}
            {#if instances.length === 0}<option value="">暂无实例</option>{/if}
          </select>
        </label>
      {/if}
    </div>
  </header>

  <nav class="kind-tabs" aria-label="资源分类">
    {#each kinds as item (item.value)}
      <button class:active={!favoriteOnly && kind === item.value} onclick={() => switchKind(item.value)}>
        {@render glyph(kindIcon[item.value])}
        <span>{item.label}</span>
      </button>
    {/each}
  </nav>

  <div class="toolbar">
    {#if kind !== 'server'}
      <div class="segmented" role="group" aria-label="资源来源">
        {#each sources as item (item.value)}
          <button class:active={source === item.value} onclick={() => switchSource(item.value)}>{item.label}</button>
        {/each}
      </div>
    {/if}

    <form class="search" onsubmit={(event) => { event.preventDefault(); resetAndLoad(); }}>
      {@render glyph(icons.search)}
      <input
        bind:value={keyword}
        oninput={scheduleSearch}
        placeholder={favoriteOnly ? '搜索收藏' : meta.placeholder}
        aria-label="搜索资源"
        spellcheck="false"
      />
      {#if keyword}
        <button type="button" class="search-clear" aria-label="清空搜索" onclick={() => { keyword = ''; resetAndLoad(); }}>
          {@render glyph(icons.close)}
        </button>
      {/if}
    </form>

    {#if !favoriteOnly}
      <div class="filter-wrap" bind:this={filterWrap}>
        <button class:active={filterOpen || activeFilters > 0} class="filter-button" onclick={() => (filterOpen = !filterOpen)}>
          {@render glyph(icons.filter)}
          <span>筛选</span>
          {#if activeFilters > 0}<span class="count">{activeFilters}</span>{/if}
        </button>
        {#if filterOpen}
          <div class="filter-pop" role="dialog" aria-label="筛选条件">
            <label for="filter-sort">排序</label>
            <select id="filter-sort" bind:value={sort} onchange={resetAndLoad}>
              {#each sortOptions as option (option.value)}
                <option value={option.value}>{option.label}</option>
              {/each}
            </select>
            {#if supportsVersion}
              <label for="filter-version">游戏版本</label>
              <input id="filter-version" bind:value={version} placeholder="留空不限" onchange={resetAndLoad} />
            {/if}
            {#if supportsLoader}
              <label for="filter-loader">加载器</label>
              <select id="filter-loader" bind:value={loader} onchange={resetAndLoad}>
                {#each loaders as item (item)}<option value={item}>{item}</option>{/each}
              </select>
            {/if}
            {#if canHideInstalled}
              <label class="check">
                <input type="checkbox" bind:checked={hideInstalled} onchange={resetAndLoad} />
                隐藏已安装
              </label>
            {/if}
            {#if currentInstance && supportsVersion}
              <button class="filter-quick" onclick={useInstanceFilter}>按当前实例筛选</button>
            {/if}
            <button class="filter-reset" onclick={resetFilters}>恢复默认</button>
          </div>
        {/if}
      </div>
    {/if}

    <div class="segmented view-toggle" role="group" aria-label="视图">
      <button class:active={view === 'grid'} aria-label="卡片视图" onclick={() => switchView('grid')}>
        {@render glyph(icons.grid)}
      </button>
      <button class:active={view === 'list'} aria-label="列表视图" onclick={() => switchView('list')}>
        {@render glyph(icons.list)}
      </button>
    </div>
  </div>

  {#if activeChips.length > 0 && !favoriteOnly}
    <div class="chips">
      {#each activeChips as chip (chip.key)}
        <button class="chip" onclick={chip.clear}>{chip.label}<span>×</span></button>
      {/each}
    </div>
  {/if}

  {#if showTarget && instances.length === 0}
    <div class="notice-bar">还没有实例，先到主页创建一个，才能把资源装进实例</div>
  {/if}
  {#if warning}<div class="notice-bar">{warning}</div>{/if}
  </div>

  <div class="panel-body">
  {#if firstLoad && !favoriteOnly}
    <div class:list={view === 'list'} class="result-grid">
      {#each Array(6) as _, index (index)}
        {#if isCompact}
          <div class="skeleton compact">
            <span class="sk-icon"></span>
            <div class="sk-lines"><i></i><i></i></div>
            <i class="sk-wide"></i>
            <i class="sk-short"></i>
          </div>
        {:else}
          <div class="skeleton card">
            <span class="sk-cover"></span>
            <div class="sk-body">
              <div class="sk-lines"><i></i><i></i></div>
              <i class="sk-wide"></i>
              <i class="sk-short"></i>
            </div>
          </div>
        {/if}
      {/each}
    </div>
  {:else if shownHits.length === 0}
    <div class="empty">
      <span class="empty-art">{@render glyph(favoriteOnly ? icons.heart : icons.compass)}</span>
      <b>{favoriteOnly ? '收藏夹还是空的' : '没有找到内容'}</b>
      <p>{favoriteOnly ? '点卡片上的心形就能收藏' : '换个关键词，或者放宽筛选条件'}</p>
    </div>
  {:else}
    <div class:list={view === 'list'} class:dimmed={loadingPage !== null} class="result-grid">
      {#each shownHits as hit (hit.key)}
        {@const itemKind = kindOf(hit)}
        {#if view === 'list'}
          <div
            class="list-row"
            role="button"
            tabindex="0"
            onclick={() => openDetail(hit, itemKind)}
            onkeydown={(event) => { if (event.key === 'Enter' || event.key === ' ') { event.preventDefault(); openDetail(hit, itemKind); } }}
          >
            <span class="card-icon large">
              {#if hit.iconUrl}<img src={hit.iconUrl} alt="" loading="lazy" onerror={() => refreshIcon(hit)} />{:else}<span>{hit.title.slice(0, 1).toUpperCase()}</span>{/if}
            </span>
            <div class="list-main">
              <div class="list-title">
                <b>{hit.title}</b>
                <small>{itemKind === 'server' && hit.address ? hit.address : (hit.author || '未知作者')}</small>
                <span class="src">{hit.source === 'modrinth' ? 'Modrinth' : 'CurseForge'}</span>
              </div>
              <p class="card-desc one">{hit.description || '暂无介绍'}</p>
              {@render tagsBlock(hit)}
            </div>
            <div class="list-meta">
              {#if itemKind === 'server'}
                <span>{onlineText(hit)}</span>
              {:else}
                <span>{formatCount(hit.downloads)} 次下载</span>
              {/if}
              <span>{relativeTime(hit.updated) || '未知'}</span>
            </div>
            <button
              class:fav={isFavorite(hit)}
              class="heart plain"
              aria-label="收藏"
              onclick={(event) => { event.stopPropagation(); toggleFavorite(hit, itemKind); }}
            >
              {@render glyph(icons.heart)}
            </button>
            {@render action(hit, itemKind)}
          </div>
        {:else if itemKind === 'mod' || itemKind === 'datapack'}
          <div
            class="card compact"
            role="button"
            tabindex="0"
            onclick={() => openDetail(hit, itemKind)}
            onkeydown={(event) => { if (event.key === 'Enter' || event.key === ' ') { event.preventDefault(); openDetail(hit, itemKind); } }}
          >
            <div class="compact-head">
              <span class="card-icon large">
                {#if hit.iconUrl}<img src={hit.iconUrl} alt="" loading="lazy" />{:else}<span>{hit.title.slice(0, 1).toUpperCase()}</span>{/if}
              </span>
              <div class="titles">
                <b class="card-name">{hit.title}</b>
                <small class="card-author">{hit.author || '未知作者'} · {hit.source === 'modrinth' ? 'Modrinth' : 'CurseForge'}</small>
              </div>
              <button
                class:fav={isFavorite(hit)}
                class="heart plain"
                aria-label="收藏"
                onclick={(event) => { event.stopPropagation(); toggleFavorite(hit, itemKind); }}
              >
                {@render glyph(icons.heart)}
              </button>
            </div>
            <p class="card-desc">{hit.description || '暂无介绍'}</p>
            {@render tagsBlock(hit)}
            <div class="card-foot">
              {@render metaBlock(hit, itemKind)}
              {@render action(hit, itemKind)}
            </div>
          </div>
        {:else}
          <div
            class="card"
            role="button"
            tabindex="0"
            onclick={() => openDetail(hit, itemKind)}
            onkeydown={(event) => { if (event.key === 'Enter' || event.key === ' ') { event.preventDefault(); openDetail(hit, itemKind); } }}
          >
            <div class="cover" style={coverStyle(hit)}>
              {#if coverOf(hit)}
                <img class="cover-img" src={coverOf(hit)} alt="" loading="lazy" />
              {:else}
                <div class="cover-fallback">
                  {#if hit.iconUrl}
                    <img src={hit.iconUrl} alt="" loading="lazy" />
                  {:else}
                    <span class="cover-letter">{hit.title.slice(0, 1).toUpperCase()}</span>
                  {/if}
                </div>
              {/if}
              <div class="source-badges">
                <span class="source-badge">{hit.source === 'modrinth' ? 'Modrinth' : 'CurseForge'}</span>
              </div>
              <div class="cover-actions">
                <button
                  class:fav={isFavorite(hit)}
                  class="heart"
                  aria-label="收藏"
                  onclick={(event) => { event.stopPropagation(); toggleFavorite(hit, itemKind); }}
                >
                  {@render glyph(icons.heart)}
                </button>
              </div>
            </div>
            <div class="card-body">
              <div class="title-row">
                {#if coverOf(hit)}
                  <span class="card-icon">
                    {#if hit.iconUrl}<img src={hit.iconUrl} alt="" loading="lazy" onerror={() => refreshIcon(hit)} />{:else}<span>{hit.title.slice(0, 1).toUpperCase()}</span>{/if}
                  </span>
                {/if}
                <div class="titles">
                  <b class="card-name">{hit.title}</b>
                  <small class="card-author">{itemKind === 'server' && hit.address ? hit.address : (hit.author || '未知作者')}</small>
                </div>
              </div>
              <p class="card-desc">{hit.description || '暂无介绍'}</p>
              {@render tagsBlock(hit)}
              <div class="card-foot">
                {@render metaBlock(hit, itemKind)}
                {@render action(hit, itemKind)}
              </div>
            </div>
          </div>
        {/if}
      {/each}
    </div>
    {#if !favoriteOnly && !firstLoad && pageCount > 1}
      <div class="pager">
        <span class="pager-total">共 {formatCount(total)} 个结果</span>
        <div class="pager-controls">
          <button class="page-step" disabled={page <= 1 || loadingPage !== null} onclick={() => goPage(page - 1)} aria-label="上一页">
            {@render glyph(icons.back)}
          </button>
          {#each pageItems as item, index (index)}
            {#if item === 'gap'}
              <span class="pager-gap">…</span>
            {:else}
              <button
                class:active={item === page}
                disabled={loadingPage !== null}
                aria-current={item === page ? 'page' : undefined}
                onclick={() => goPage(item)}
              >
                {#if loadingPage === item}<span class="spinner"></span>{:else}{item}{/if}
              </button>
            {/if}
          {/each}
          <button class="page-step" disabled={page >= pageCount || loadingPage !== null} onclick={() => goPage(page + 1)} aria-label="下一页">
            {@render glyph(icons.forward)}
          </button>
        </div>
        {#if pageCount > 9}
          <form class="pager-jump" onsubmit={jumpToPage}>
            <span>跳至</span>
            <input bind:value={pageInput} inputmode="numeric" aria-label="页码" placeholder={String(page)} />
            <span>页</span>
          </form>
        {:else}
          <span class="pager-count">第 {page} / {pageCount} 页</span>
        {/if}
      </div>
    {/if}
  {/if}

  </div>

  {#if showTop}
    <button class="to-top" aria-label="回到顶部" onclick={scrollToTop}>
      {@render glyph(icons.up)}
    </button>
  {/if}
  {/if}

  {#if galleryIndex !== null && detailInfo && detailInfo.gallery[galleryIndex]}
    <div
      class="lightbox"
      role="dialog"
      aria-modal="true"
      aria-label="查看图片"
      tabindex="-1"
      onclick={(event) => { if (event.target === event.currentTarget) galleryIndex = null; }}
      onkeydown={(event) => { if (event.key === 'Escape') galleryIndex = null; }}
    >
      <button class="lb-close" aria-label="关闭" onclick={(event) => { event.stopPropagation(); galleryIndex = null; }}>
        {@render glyph(icons.close)}
      </button>
      {#if detailInfo.gallery.length > 1}
        <button class="lb-nav prev" aria-label="上一张" onclick={(event) => { event.stopPropagation(); stepGallery(-1); }}>
          {@render glyph(icons.back)}
        </button>
      {/if}
      <img src={detailInfo.gallery[galleryIndex]} alt="" />
      {#if detailInfo.gallery.length > 1}
        <button class="lb-nav next" aria-label="下一张" onclick={(event) => { event.stopPropagation(); stepGallery(1); }}>
          {@render glyph(icons.forward)}
        </button>
      {/if}
    </div>
  {/if}

  {#if notice}<div class="toast" role="status">{notice}</div>{/if}
</div>

<style>
  .discover {
    --ink: #1a202c;
    --muted: #686a72;
    --line: #dddddd;
    --accent: #e08325;
    display: flex;
    flex-direction: column;
    width: 100%;
    height: 100%;
    min-height: 0;
  }

  .panel-head { position: relative; z-index: 5; display: grid; flex: 0 0 auto; gap: 16px; padding: 92px 42px 0; background: #ebebeb; }
  .panel-body { display: grid; flex: 1 1 auto; align-content: start; gap: 16px; min-height: 0; padding: 14px 42px 40px; overflow-y: auto; overscroll-behavior: contain; scrollbar-width: none; -ms-overflow-style: none; }
  .panel-body::-webkit-scrollbar { display: none; }

  .page-head { display: flex; align-items: center; justify-content: space-between; gap: 16px; }
  .page-head h1 { margin: 0; color: #1a202c; font-size: clamp(24px, 2.6vw, 29px); font-weight: 700; letter-spacing: -.045em; }
  .head-actions { display: flex; align-items: center; gap: 10px; }

  .fav-toggle { display: inline-flex; align-items: center; gap: 6px; height: 34px; padding: 0 13px; color: #686a72; border: 1px solid #dddddd; border-radius: 999px; background: #ffffff; font-size: 11px; cursor: pointer; transition: color .15s ease, border-color .15s ease, background .15s ease; }
  .fav-toggle svg { width: 14px; height: 14px; fill: none; stroke: currentColor; stroke-width: 1.8; stroke-linecap: round; stroke-linejoin: round; }
  .fav-toggle:hover { color: #c66019; border-color: #dddddd; }
  .fav-toggle.fav { color: #db2777; border-color: #fccfd3; background: #fdf2f8; }
  .fav-toggle.fav svg { fill: currentColor; }
  .fav-count { display: grid; min-width: 17px; height: 17px; padding: 0 5px; place-items: center; color: #e08325; border-radius: 999px; background: #f5f5f5; font-size: 9px; }

  .target-picker { display: flex; align-items: center; gap: 7px; height: 34px; padding: 0 8px 0 9px; color: #686a72; border: 1px solid #dddddd; border-radius: 999px; background: #ffffff; font-size: 11px; }
  .target-dot { width: 18px; height: 18px; flex: 0 0 auto; border: 1px solid #dddddd; border-radius: 50%; background: var(--swatch, #adb0b3); }
  .target-label { color: #83868d; }
  .target-picker select { max-width: 150px; color: #2c2e31; border: 0; background: transparent; font-size: 11px; outline: 0; cursor: pointer; }

  .kind-tabs { display: flex; gap: 2px; overflow-x: auto; border-bottom: 1px solid var(--line); scrollbar-width: none; }
  .kind-tabs::-webkit-scrollbar { display: none; }
  .kind-tabs button { position: relative; display: inline-flex; align-items: center; height: 38px; gap: 7px; padding: 0 12px; color: #686a72; white-space: nowrap; background: none; border: 0; border-radius: 8px 8px 0 0; font-size: 12px; cursor: pointer; transition: color .15s ease, background .15s ease; }
  .kind-tabs button svg { width: 15px; height: 15px; fill: none; stroke: currentColor; stroke-width: 1.6; stroke-linecap: round; stroke-linejoin: round; }
  .kind-tabs button:hover { color: #c66019; background: #f5f5f5; }
  .kind-tabs button.active { color: #c66019; font-weight: 650; }
  .kind-tabs button.active::after { position: absolute; right: 10px; bottom: -1px; left: 10px; height: 2px; content: ""; background: #e08325; border-radius: 2px 2px 0 0; }

  .toolbar { display: flex; align-items: center; gap: 10px; flex-wrap: wrap; }
  .segmented { display: flex; gap: 2px; padding: 3px; border: 1px solid #dddddd; border-radius: 999px; background: #f5f5f5; }
  .segmented button { height: 30px; padding: 0 13px; color: #686a72; white-space: nowrap; background: transparent; border: 0; border-radius: 999px; font-size: 11px; cursor: pointer; transition: color .15s ease, background .15s ease; }
  .segmented button.active { color: #c66019; background: #ffffff; box-shadow: 0 1px 3px rgba(26, 32, 44, .1); font-weight: 650; }
  .view-toggle button { display: grid; width: 32px; padding: 0; place-items: center; }
  .view-toggle svg { width: 15px; height: 15px; fill: none; stroke: currentColor; stroke-width: 1.6; stroke-linecap: round; stroke-linejoin: round; }

  .search { display: flex; flex: 1; align-items: center; gap: 8px; min-width: 210px; height: 38px; padding: 0 13px; border: 1px solid #dddddd; border-radius: 999px; background: #ffffff; transition: border-color .15s ease, box-shadow .15s ease; }
  .search:focus-within { border-color: #eec08a; box-shadow: 0 0 0 3px rgba(224,131,37, .08); }
  .search svg { width: 15px; height: 15px; flex: 0 0 auto; fill: none; stroke: #83868d; stroke-width: 1.7; stroke-linecap: round; }
  .search input { flex: 1; min-width: 0; height: 100%; color: #2c2e31; background: none; border: 0; outline: 0; font-size: 12px; }
  .search input::placeholder { color: #adb0b3; }
  .search-clear { display: grid; width: 20px; height: 20px; flex: 0 0 auto; place-items: center; color: #adb0b3; background: none; border: 0; cursor: pointer; }
  .search-clear svg { width: 11px; height: 11px; stroke: currentColor; stroke-width: 2; }

  .filter-wrap { position: relative; }
  .filter-button { display: inline-flex; align-items: center; height: 38px; gap: 6px; padding: 0 14px; color: #686a72; border: 1px solid #dddddd; border-radius: 999px; background: #ffffff; font-size: 11px; cursor: pointer; }
  .filter-button svg { width: 14px; height: 14px; fill: none; stroke: currentColor; stroke-width: 1.7; stroke-linecap: round; }
  .filter-button.active { color: #c66019; border-color: #dddddd; background: #f5f5f5; }
  .filter-button .count { display: grid; min-width: 16px; height: 16px; padding: 0 4px; place-items: center; color: #ffffff; border-radius: 999px; background: #e08325; font-size: 9px; }
  .filter-pop { position: absolute; z-index: 12; top: 44px; right: 0; display: grid; gap: 7px; width: 236px; padding: 14px; border: 1px solid #dddddd; border-radius: 12px; background: #ffffff; box-shadow: 0 16px 44px rgba(26, 32, 44, .16); animation: pop-in .16s cubic-bezier(.2, .75, .25, 1) both; }
  .filter-pop label { color: #686a72; font-size: 10px; font-weight: 600; }
  .filter-pop label.check { display: flex; align-items: center; gap: 7px; font-weight: 500; }
  .filter-pop select, .filter-pop input:not([type=checkbox]) { width: 100%; height: 32px; padding: 0 9px; color: #2c2e31; border: 1px solid #dddddd; border-radius: 7px; background: #ffffff; font-size: 11px; }
  .filter-quick { margin-top: 1px; padding: 7px 0; color: #c66019; border: 1px dashed #dddddd; border-radius: 7px; background: #f5f5f5; font-size: 10px; cursor: pointer; }
  .filter-quick:hover { background: #f5f5f5; }
  .filter-reset { padding: 5px 0; color: #686a72; background: none; border: 0; font-size: 10px; text-decoration: underline; text-underline-offset: 3px; cursor: pointer; }
  @keyframes pop-in { from { opacity: 0; transform: translateY(6px) scale(.96); } to { opacity: 1; transform: translateY(0) scale(1); } }

  .chips { display: flex; flex-wrap: wrap; gap: 6px; }
  .chip { display: inline-flex; align-items: center; height: 26px; gap: 5px; padding: 0 10px; color: #e08325; border: 1px solid #dddddd; border-radius: 999px; background: #f5f5f5; font-size: 10px; cursor: pointer; }
  .chip span { color: #83868d; }
  .chip:hover { border-color: #dddddd; }

  .notice-bar { padding: 9px 12px; color: #a44419; border: 1px solid #f2d495; border-radius: 8px; background: #f9eacc; font-size: 11px; }

  .result-grid { display: grid; grid-template-columns: repeat(auto-fill, minmax(288px, 1fr)); gap: 16px; }
  .result-grid.list { grid-template-columns: 1fr; gap: 9px; }

  .card { display: flex; flex-direction: column; overflow: hidden; min-width: 0; border: 1px solid #dddddd; border-radius: 14px; background: #ffffff; cursor: pointer; transition: border-color .18s ease, box-shadow .18s ease, transform .125s ease-out; }
  .card:hover { border-color: #dddddd; box-shadow: 0 9px 28px rgba(26, 32, 44, .08); transform: translateY(-1px); }
  .card:active { transform: translateY(0) scale(.99); }
  .card:focus-visible { outline: 3px solid #e08325; outline-offset: 2px; }

  .cover { position: relative; overflow: hidden; aspect-ratio: 16 / 9; background: #fdf1e5; }
  .cover-img { width: 100%; height: 100%; object-fit: cover; transition: transform .45s cubic-bezier(.2, .7, .3, 1); }
  .card:hover .cover-img { transform: scale(1.035); }
  .cover-fallback { position: absolute; inset: 0; display: grid; place-items: center; background: radial-gradient(120% 90% at 50% 112%, hsl(var(--hue), 72%, 58%), transparent 62%), linear-gradient(135deg, hsl(var(--hue), 62%, 49%), hsl(var(--hue), 66%, 37%)); }
  .cover-fallback::before { position: absolute; inset: 0; content: ""; background-image: radial-gradient(rgba(255, 255, 255, .16) 1px, transparent 1px); background-size: 12px 12px; opacity: .5; }
  .cover-fallback img { position: relative; width: 64px; height: 64px; object-fit: cover; border-radius: 14px; box-shadow: 0 12px 26px rgba(26, 32, 44, .18); }
  .cover-letter { position: relative; color: #ffffff; font-size: 27px; font-weight: 700; text-shadow: 0 2px 8px rgba(0, 0, 0, .22); }
  .source-badges { position: absolute; top: 10px; right: 10px; display: flex; gap: 5px; }
  .source-badge { padding: 4px 8px; color: #2c2e31; border: 1px solid rgba(255, 255, 255, .55); border-radius: 999px; background: rgba(255, 255, 255, .82); font-size: 9px; font-weight: 600; backdrop-filter: blur(6px); }
  .cover-actions { position: absolute; top: 10px; left: 10px; opacity: 0; transition: opacity .16s ease; }
  .card:hover .cover-actions, .cover-actions:focus-within { opacity: 1; }

  .card-body { display: flex; flex: 1; flex-direction: column; gap: 9px; padding: 13px 14px 14px; }
  .title-row { display: flex; align-items: center; gap: 10px; min-width: 0; }
  .titles { display: grid; gap: 2px; min-width: 0; flex: 1; }
  .card-name { display: block; overflow: hidden; color: #1a202c; font-size: 15px; font-weight: 660; letter-spacing: -.01em; text-overflow: ellipsis; white-space: nowrap; }
  .card-author { display: block; overflow: hidden; color: #83868d; font-size: 11px; text-overflow: ellipsis; white-space: nowrap; }
  .card-desc { display: -webkit-box; overflow: hidden; margin: 0; min-height: 2.6em; color: #686a72; font-size: 12px; line-height: 1.55; -webkit-box-orient: vertical; -webkit-line-clamp: 2; line-clamp: 2; }
  .card-desc.one { min-height: 0; -webkit-line-clamp: 1; line-clamp: 1; }
  .tags { display: flex; gap: 5px; overflow: hidden; white-space: nowrap; }
  .tag { flex: 0 0 auto; padding: 3px 8px; color: #686a72; border: 1px solid #dddddd; border-radius: 6px; background: #f8f8f8; font-size: 9px; text-transform: capitalize; }
  .tag.mono { color: #1f68c0; font-family: ui-monospace, Consolas, monospace; text-transform: none; }
  .card-foot { display: flex; align-items: flex-end; gap: 8px; margin-top: auto; padding-top: 2px; }
  .meta { display: grid; gap: 3px; color: #83868d; font-size: 10px; }
  .meta span { display: inline-flex; align-items: center; gap: 4px; white-space: nowrap; }
  .meta svg { width: 12px; height: 12px; fill: none; stroke: currentColor; stroke-width: 1.7; stroke-linecap: round; stroke-linejoin: round; }

  .card-icon { display: grid; width: 38px; height: 38px; flex: 0 0 auto; overflow: hidden; place-items: center; color: #83868d; border-radius: 9px; background: transparent; font-size: 15px; font-weight: 700; }
  .card-icon span { color: #83868d; }
  .card-icon.large { width: 44px; height: 44px; border-radius: 10px; }
  .card-icon img { width: 100%; height: 100%; object-fit: cover; }

  .card.compact { gap: 9px; padding: 14px; border-radius: 12px; }
  .compact-head { display: flex; align-items: center; gap: 10px; min-width: 0; }
  .compact-head .titles { min-width: 0; }

  .heart { display: grid; width: 30px; height: 30px; flex: 0 0 auto; place-items: center; color: #adb0b3; border: 0; border-radius: 50%; background: rgba(255, 255, 255, .88); box-shadow: 0 2px 8px rgba(26, 32, 44, .14); cursor: pointer; transition: color .15s ease, transform .15s ease; }
  .heart svg { width: 15px; height: 15px; fill: none; stroke: currentColor; stroke-width: 1.8; stroke-linecap: round; stroke-linejoin: round; }
  .heart:hover { transform: scale(1.06); }
  .heart.fav { color: #db2777; }
  .heart.fav svg { fill: currentColor; }
  .heart.plain { background: transparent; box-shadow: none; }

  .action-btn { display: inline-flex; align-items: center; height: 32px; gap: 5px; margin-left: auto; padding: 0 13px; color: #c66019; white-space: nowrap; border: 1px solid #eec08a; border-radius: 999px; background: #ffffff; font-size: 11px; font-weight: 600; cursor: pointer; transition: background .15s ease, border-color .15s ease; }
  .action-btn svg { width: 13px; height: 13px; fill: none; stroke: currentColor; stroke-width: 2; stroke-linecap: round; stroke-linejoin: round; }
  .action-btn:hover:enabled { border-color: #eec08a; background: #f5f5f5; }
  .action-btn.done { color: #e08325; border-color: #dddddd; background: #f8f8f8; }
  .action-btn:disabled { opacity: .55; cursor: not-allowed; }

  .list-row { display: flex; align-items: center; gap: 13px; min-width: 0; padding: 12px 14px; border: 1px solid #dddddd; border-radius: 12px; background: #ffffff; cursor: pointer; transition: border-color .15s ease, box-shadow .15s ease; }
  .list-row:hover { border-color: #dddddd; box-shadow: 0 5px 18px rgba(26, 32, 44, .06); }
  .list-row:focus-visible { outline: 3px solid #e08325; outline-offset: 2px; }
  .list-main { display: grid; flex: 1; gap: 4px; min-width: 0; }
  .list-title { display: flex; align-items: baseline; gap: 8px; min-width: 0; }
  .list-title b { overflow: hidden; color: #1a202c; font-size: 13px; font-weight: 660; text-overflow: ellipsis; white-space: nowrap; }
  .list-title small { color: #83868d; white-space: nowrap; font-size: 10px; }
  .list-title .src { margin-left: auto; color: #83868d; font-size: 9px; }
  .list-meta { display: grid; flex: 0 0 auto; gap: 3px; color: #83868d; font-size: 10px; text-align: right; }

  .skeleton { overflow: hidden; border: 1px solid #e5e5e8; border-radius: 12px; background: #ffffff; }
  .skeleton.card { display: flex; flex-direction: column; }
  .skeleton .sk-cover { display: block; aspect-ratio: 16 / 9; background: linear-gradient(90deg, #f5f5f5 25%, #ececec 37%, #f5f5f5 63%); background-size: 300% 100%; animation: shimmer 1.6s ease-in-out infinite; }
  .sk-body { display: grid; gap: 9px; padding: 13px 14px 14px; }
  .sk-lines { display: grid; flex: 1; gap: 6px; }
  .sk-lines i, .sk-wide, .sk-short { display: block; height: 9px; border-radius: 4px; background: linear-gradient(90deg, #f5f5f5 25%, #ececec 37%, #f5f5f5 63%); background-size: 300% 100%; animation: shimmer 1.6s ease-in-out infinite; }
  .sk-lines i:first-child { width: 62%; height: 12px; }
  .sk-lines i:last-child { width: 38%; }
  .sk-wide { width: 100%; }
  .sk-short { width: 48%; }
  .skeleton.compact { display: grid; gap: 9px; padding: 14px; }
  .skeleton.compact .sk-icon { width: 44px; height: 44px; border-radius: 10px; background: linear-gradient(90deg, #f5f5f5 25%, #ececec 37%, #f5f5f5 63%); background-size: 300% 100%; animation: shimmer 1.6s ease-in-out infinite; }
  @keyframes shimmer { from { background-position: 100% 0; } to { background-position: 0 0; } }
  @keyframes overlay-in { from { opacity: 0; } to { opacity: 1; } }

  .empty { display: grid; justify-items: center; gap: 6px; padding: 48px 20px; color: #686a72; border: 1px dashed #dddddd; border-radius: 12px; background: #ffffff; }
  .empty-art { color: #adb0b3; }
  .empty-art svg { width: 32px; height: 32px; fill: none; stroke: currentColor; stroke-width: 1.4; stroke-linecap: round; stroke-linejoin: round; }
  .empty b { color: #484d54; font-size: 13px; }
  .empty p { margin: 0; font-size: 11px; }

  .spinner { width: 12px; height: 12px; border: 1.6px solid #dddddd; border-top-color: #e08325; border-radius: 50%; animation: spin .8s linear infinite; }
  @keyframes spin { to { transform: rotate(360deg); } }

  .result-grid.dimmed { opacity: .55; pointer-events: none; transition: opacity .15s ease; }
  .pager { display: flex; align-items: center; justify-content: center; flex-wrap: wrap; gap: 12px 16px; padding: 18px 0 6px; }
  .pager-total { color: #83868d; font-size: 11px; }
  .pager-controls { display: flex; align-items: center; gap: 4px; }
  .pager-controls button { display: grid; min-width: 32px; height: 32px; padding: 0 8px; place-items: center; color: #686a72; border: 1px solid #dddddd; border-radius: 999px; background: #ffffff; font-size: 11px; cursor: pointer; transition: color .15s ease, border-color .15s ease, background .15s ease; }
  .pager-controls button:hover:enabled { color: #c66019; border-color: #dddddd; background: #f8f8f8; }
  .pager-controls button.active { color: #ffffff; border-color: #e08325; background: #e08325; font-weight: 650; }
  .pager-controls button:disabled { opacity: .45; cursor: not-allowed; }
  .pager-controls .page-step svg { width: 14px; height: 14px; fill: none; stroke: currentColor; stroke-width: 2; stroke-linecap: round; stroke-linejoin: round; }
  .pager-gap { display: grid; width: 24px; height: 32px; place-items: center; color: #adb0b3; font-size: 12px; }
  .pager-jump { display: flex; align-items: center; gap: 5px; color: #83868d; font-size: 11px; }
  .pager-jump input { width: 52px; height: 28px; padding: 0 6px; color: #2c2e31; text-align: center; border: 1px solid #dddddd; border-radius: 7px; background: #ffffff; font-size: 11px; }
  .pager-count { color: #83868d; font-size: 11px; }
  @keyframes spin { to { transform: rotate(360deg); } }

  .detail-page { display: flex; width: 100%; flex: 1 1 auto; min-height: 0; padding-top: 92px; animation: page-in .22s cubic-bezier(.2, .75, .25, 1) both; }
  @keyframes page-in { from { opacity: 0; transform: translateY(10px); } to { opacity: 1; transform: none; } }
  .detail-col { display: flex; flex: 1 1 auto; flex-direction: column; gap: 16px; min-width: 0; padding: 0 24px 28px; overflow-y: auto; overscroll-behavior: contain; scrollbar-width: none; -ms-overflow-style: none; }
  .detail-col::-webkit-scrollbar, .detail-rail::-webkit-scrollbar { display: none; }
  .detail-top { display: flex; align-items: center; gap: 12px; }
  .back-pill { display: inline-flex; align-items: center; height: 36px; gap: 6px; padding: 0 14px 0 10px; color: #2c2e31; border: 0; border-radius: 999px; background: #ffffff; box-shadow: inset 0 0 0 1px #dddddd, 0 1px 1px rgba(0, 0, 0, .12); font-size: 14px; font-weight: 600; cursor: pointer; }
  .back-pill:hover { color: #c66019; }
  .back-pill svg { width: 18px; height: 18px; fill: none; stroke: currentColor; stroke-width: 2; stroke-linecap: round; stroke-linejoin: round; }
  .detail-crumb { color: #83868d; font-size: 14px; }

  .instance-bar { display: flex; flex: 0 0 auto; align-items: center; justify-content: space-between; gap: 12px; padding-bottom: 16px; border-bottom: 1px solid #dddddd; }
  .instance-main { display: flex; align-items: center; gap: 12px; min-width: 0; }
  .instance-icon { display: grid; width: 48px; height: 48px; flex: 0 0 auto; place-items: center; color: #ffffff; border-radius: 12px; background: var(--swatch, #adb0b3); font-size: 17px; font-weight: 700; }
  .instance-copy { display: flex; flex-direction: column; gap: 4px; min-width: 0; }
  .instance-copy b { overflow: hidden; color: #1a202c; font-size: 16px; font-weight: 800; text-overflow: ellipsis; white-space: nowrap; }
  .instance-meta { color: #484d54; font-size: 14px; font-weight: 600; }
  .instance-note { color: #484d54; font-size: 14px; font-weight: 600; white-space: nowrap; }

  .project-head { display: flex; flex: 0 0 auto; flex-wrap: wrap; align-items: flex-start; gap: 16px; padding-bottom: 16px; border-bottom: 1px solid #dddddd; }
  .ph-main { display: flex; flex: 1 1 320px; min-width: 0; align-items: flex-start; gap: 16px; }
  .ph-icon { display: grid; width: 96px; height: 96px; flex: 0 0 auto; place-items: center; overflow: hidden; color: #c66019; border: 1px solid #dddddd; border-radius: 16px; background: #ffffff; box-shadow: 0 2px 4px rgba(50, 50, 100, .1); font-size: 38px; font-weight: 700; }
  .ph-icon img { width: 100%; height: 100%; object-fit: contain; }
  .ph-copy { display: flex; min-width: 0; flex-direction: column; justify-content: center; gap: 8px; }
  .ph-title { display: flex; flex-wrap: wrap; align-items: center; gap: 8px; }
  .ph-title h1 { margin: 0; color: #1a202c; font-size: 24px; font-weight: 600; line-height: 1; }
  .ph-summary { display: -webkit-box; overflow: hidden; max-width: 44rem; margin: 0; color: #2c2e31; font-size: 16px; line-height: 1.5; -webkit-box-orient: vertical; -webkit-line-clamp: 2; line-clamp: 2; }
  .ph-stats { display: flex; flex-wrap: wrap; align-items: center; gap: 12px; }
  .ph-stats .stat { display: inline-flex; align-items: center; gap: 8px; color: #2c2e31; font-size: 16px; font-weight: 600; }
  .ph-stats .stat svg { width: 24px; height: 24px; fill: none; stroke: #484d54; stroke-width: 1.8; stroke-linecap: round; stroke-linejoin: round; }
  .ph-tags { display: flex; flex-wrap: wrap; gap: 8px; }
  .pill { display: inline-flex; align-items: center; gap: 4px; padding: 4px 8px; color: #484d54; border: 1px solid #dddddd; border-radius: 999px; background: #ffffff; font-size: 14px; line-height: 1; white-space: nowrap; text-transform: capitalize; }
  .ph-actions { display: flex; flex-wrap: wrap; align-items: center; gap: 8px; }
  .icon-btn { position: relative; display: grid; width: 48px; height: 48px; place-items: center; color: #484d54; border: 0; border-radius: 16px; background: #ffffff; box-shadow: inset 0 0 0 1px #dddddd, 0 1px 1px rgba(0, 0, 0, .12); cursor: pointer; transition: color .15s ease; }
  .icon-btn svg { width: 24px; height: 24px; fill: none; stroke: currentColor; stroke-width: 1.8; stroke-linecap: round; stroke-linejoin: round; }
  .icon-btn:hover { color: #c66019; }
  .icon-btn.fav { color: #db2777; }
  .icon-btn.fav svg { fill: currentColor; }
  .install-btn { position: relative; display: inline-flex; align-items: center; height: 48px; gap: 8px; padding: 0 14px; overflow: hidden; color: #ffffff; border: 0; border-radius: 16px; background: #e08325; box-shadow: 0 0 0 1px rgba(224, 131, 37, .3), 0 2px 4px rgba(0, 0, 0, .04), 0 5px 8px rgba(0, 0, 0, .04), 0 10px 18px rgba(0, 0, 0, .03), 0 24px 48px rgba(0, 0, 0, .03); font-size: 16px; font-weight: 800; line-height: 20px; cursor: pointer; transition: background .15s ease; }
  .install-btn::before { position: absolute; inset: 0; padding: 1px; pointer-events: none; content: ""; border-radius: inherit; background: linear-gradient(180deg, rgba(255, 255, 255, .3), rgba(255, 255, 255, 0)); -webkit-mask: linear-gradient(#000 0 0) content-box, linear-gradient(#000 0 0); mask: linear-gradient(#000 0 0) content-box, linear-gradient(#000 0 0); -webkit-mask-composite: xor; mask-composite: exclude; }
  .install-btn:hover:enabled { background: #c66019; }
  .install-btn:disabled { opacity: .5; cursor: not-allowed; }
  .install-btn svg { width: 24px; height: 24px; fill: none; stroke: currentColor; stroke-width: 2; stroke-linecap: round; stroke-linejoin: round; }

  .pill-tabs { position: relative; display: flex; width: fit-content; max-width: 100%; flex: 0 0 auto; padding: 4px; overflow-x: auto; border-radius: 999px; background: #f8f8f8; scrollbar-width: none; }
  .pill-tabs::-webkit-scrollbar { display: none; }
  .pill-tabs button { position: relative; z-index: 1; height: 32px; padding: 0 16px; color: #1a202c; white-space: nowrap; border: 0; border-radius: 999px; background: transparent; font-size: 14px; font-weight: 700; cursor: pointer; transition: color .15s ease; }
  .pill-tabs button.active { color: #ffffff; }
  .tab-slider { position: absolute; z-index: 0; top: 4px; bottom: 4px; border-radius: 999px; background: #e08325; opacity: 0; pointer-events: none; }
  .pill-tabs.ready .tab-slider { opacity: 1; transition: left 150ms cubic-bezier(.4, 0, .2, 1) var(--ld, 0ms), width 150ms cubic-bezier(.4, 0, .2, 1) var(--wd, 0ms); }

  .info-card { padding: 16px; border: 1px solid #ffffff; border-radius: 16px; background: #f8f8f8; }
  .loading-card { display: flex; min-height: 160px; align-items: center; justify-content: center; gap: 8px; color: #83868d; font-size: 14px; }
  .muted-card { display: grid; min-height: 120px; place-items: center; color: #83868d; font-size: 14px; }
  .muted { color: #83868d; font-size: 13px; }
  .md-card { color: #2c2e31; font-size: 16px; line-height: 1.5; }
  .md-card > :global(:first-child) { margin-top: 0; }
  .md-card > :global(:last-child) { margin-bottom: 0; }
  .md-card :global(p) { margin: 0 0 16px; }
  .md-card :global(h1), .md-card :global(h2) { margin: 24px 0 16px; padding: 10px 0 5px; color: #1a202c; border-bottom: 1px solid #dddddd; font-size: 1.5em; font-weight: 700; line-height: 1.25; }
  .md-card :global(h3), .md-card :global(h4), .md-card :global(h5), .md-card :global(h6) { margin: 24px 0 16px; color: #1a202c; font-size: 1.17em; font-weight: 700; line-height: 1.25; }
  .md-card :global(ul), .md-card :global(ol) { margin: 0 0 16px; padding-left: 1.6em; }
  .md-card :global(li) { margin: 4px 0; }
  .md-card :global(a) { color: #1f68c0; text-decoration: none; }
  .md-card :global(a:hover) { text-decoration: underline; }
  .md-card :global(img) { max-width: 100%; height: auto; }
  .md-card :global(details) { margin: 0 0 16px; padding: 8px 12px; border: 1px solid #dddddd; border-radius: 8px; }
  .md-card :global(summary) { color: #1a202c; font-weight: 600; cursor: pointer; }
  .md-card :global(details > *:not(summary)) { margin-top: 12px; }
  .md-card :global(code) { padding: 2px 5px; border-radius: 6px; background: #ebebeb; font-family: ui-monospace, Consolas, monospace; font-size: .9em; }
  .md-card :global(pre) { overflow-x: auto; margin: 0 0 16px; padding: 12px 14px; border-radius: 10px; background: #ebebeb; }
  .md-card :global(pre code) { padding: 0; background: none; }
  .md-card :global(blockquote) { margin: 0 0 16px; padding: 0 1em; color: #484d54; border-left: 4px solid #dddddd; }
  .md-card :global(hr) { height: 0; margin: 24px 0; border: 0; border-top: 1px solid #dddddd; }
  .md-card :global(table) { width: 100%; margin: 0 0 16px; border-collapse: collapse; }
  .md-card :global(th), .md-card :global(td) { padding: 6px 10px; border: 1px solid #dddddd; text-align: left; }

  .version-table { flex: 0 0 auto; overflow: hidden; border: 1px solid #ffffff; border-radius: 16px; }
  .vt-head, .vt-row { display: grid; grid-template-columns: 16px minmax(120px, 1.4fr) minmax(120px, 1fr) minmax(100px, .9fr) 110px 72px; align-items: center; gap: 8px; padding: 0 16px; }
  .vt-head { height: 48px; color: #2c2e31; background: #f8f8f8; font-size: 15px; font-weight: 600; }
  .vt-row { min-height: 56px; padding-top: 8px; padding-bottom: 8px; color: #484d54; border-top: 1px solid #ffffff; font-size: 14px; }
  .vt-name { overflow: hidden; color: #1a202c; font-weight: 500; text-overflow: ellipsis; white-space: nowrap; }
  .vt-tags { display: flex; flex-wrap: wrap; gap: 4px; min-width: 0; }
  .vt-tags .pill { padding: 3px 7px; font-size: 12px; }
  .vt-date, .vt-num { color: #484d54; font-size: 13px; white-space: nowrap; }
  .vt-num { text-align: right; }
  .channel { width: 10px; height: 10px; border-radius: 50%; background: #00af5c; box-shadow: 0 0 0 3px rgba(0, 175, 92, .14); }
  .channel.beta { background: #e08325; box-shadow: 0 0 0 3px rgba(224, 131, 37, .16); }
  .channel.alpha { background: #cb2245; box-shadow: 0 0 0 3px rgba(203, 34, 69, .14); }

  .gallery-grid { display: grid; grid-template-columns: repeat(auto-fill, minmax(272px, 1fr)); gap: 16px; }
  .gallery-card { overflow: hidden; padding: 0; border: 1px solid #dddddd; border-radius: 16px; background: #f5f5f5; cursor: zoom-in; }
  .gallery-card img { display: block; width: 100%; aspect-ratio: 16 / 9; object-fit: cover; transition: transform .2s ease; }
  .gallery-card:hover img { transform: scale(1.02); }

  .detail-rail { display: flex; flex: 0 0 210px; flex-direction: column; width: 210px; align-self: stretch; overflow-y: auto; background: #f8f8f8; scrollbar-width: none; -ms-overflow-style: none; }
  .rail-sec { display: flex; flex-direction: column; gap: 12px; padding: 16px; border-bottom: 1px solid rgba(224, 131, 37, .16); }
  .rail-sec h2 { margin: 0; color: #1a202c; font-size: 18px; font-weight: 700; line-height: 1.2; }
  .rail-group { display: flex; flex-direction: column; gap: 8px; }
  .rail-group h3 { margin: 0; color: #2c2e31; font-size: 16px; font-weight: 400; }
  .rail-tags { display: flex; flex-wrap: wrap; gap: 4px; }
  .rail-tags .pill { background: rgba(255, 255, 255, .5); border-color: rgba(224, 131, 37, .16); }
  .rail-people { display: flex; flex-direction: column; gap: 10px; }
  .person { display: flex; align-items: center; gap: 8px; min-width: 0; color: #2c2e31; font-size: 15px; font-weight: 600; }
  .avatar { display: grid; width: 28px; height: 28px; flex: 0 0 auto; place-items: center; color: #c66019; border: 1px solid #dddddd; border-radius: 50%; background: #ffffff; font-size: 12px; font-weight: 700; }
  .person-name { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .rail-rows { display: flex; flex-direction: column; gap: 12px; }
  .rail-rows .row { display: flex; align-items: center; gap: 8px; color: #2c2e31; font-size: 15px; font-weight: 600; line-height: 1.3; }
  .rail-rows .row svg { width: 24px; height: 24px; flex: 0 0 auto; fill: none; stroke: #484d54; stroke-width: 1.7; stroke-linecap: round; stroke-linejoin: round; }

  .lightbox { position: fixed; z-index: 70; inset: 0; display: grid; place-items: center; padding: 60px; background: rgba(10, 14, 20, .72); backdrop-filter: blur(6px); animation: overlay-in .18s ease both; }
  .lightbox img { max-width: min(92vw, 1200px); max-height: 82vh; object-fit: contain; border-radius: 16px; box-shadow: 0 24px 80px rgba(0, 0, 0, .5); }
  .lb-close, .lb-nav { position: absolute; display: grid; place-items: center; color: #2c2e31; border: 0; border-radius: 50%; background: #ffffff; box-shadow: 0 6px 18px rgba(0, 0, 0, .28); cursor: pointer; }
  .lb-close { top: 22px; right: 24px; width: 40px; height: 40px; }
  .lb-nav { top: 50%; width: 44px; height: 44px; transform: translateY(-50%); }
  .lb-nav.prev { left: 22px; }
  .lb-nav.next { right: 22px; }
  .lb-close svg, .lb-nav svg { width: 20px; height: 20px; fill: none; stroke: currentColor; stroke-width: 2; stroke-linecap: round; stroke-linejoin: round; }

  .to-top { position: fixed; z-index: 18; right: 26px; bottom: 26px; display: grid; width: 40px; height: 40px; place-items: center; color: #e08325; border: 1px solid #dddddd; border-radius: 50%; background: rgba(255, 255, 255, .92); box-shadow: 0 8px 22px rgba(26, 32, 44, .14); cursor: pointer; backdrop-filter: blur(8px); }
  .to-top:hover { color: #c66019; border-color: #dddddd; }
  .to-top svg { width: 17px; height: 17px; fill: none; stroke: currentColor; stroke-width: 1.8; stroke-linecap: round; stroke-linejoin: round; }

  .toast { position: fixed; z-index: 40; right: 26px; bottom: 78px; padding: 11px 15px; color: #484d54; border: 1px solid #dddddd; border-radius: 8px; background: #ffffff; box-shadow: 0 8px 24px rgba(26, 32, 44, .12); font-size: 11px; }

  @media (max-width: 900px) {
    .panel-head { padding: 84px 24px 0; }
    .panel-body { padding: 12px 24px 32px; }
    .detail-page { display: block; padding: 84px 0 0; overflow-y: auto; overscroll-behavior: contain; scrollbar-width: none; -ms-overflow-style: none; }
    .detail-page::-webkit-scrollbar { display: none; }
    .detail-col { overflow: visible; padding: 0 24px 24px; }
    .detail-rail { width: auto; flex: none; overflow: visible; border-top: 1px solid rgba(224, 131, 37, .16); }
    .vt-head, .vt-row { grid-template-columns: 16px minmax(110px, 1.4fr) minmax(110px, 1fr) 96px; }
    .vt-platform, .vt-num { display: none; }
    .gallery-grid { grid-template-columns: repeat(auto-fill, minmax(220px, 1fr)); }
  }

  @media (max-width: 720px) {
    .result-grid { grid-template-columns: 1fr; }
    .list-row { flex-wrap: wrap; }
    .list-meta { display: none; }
    .page-head { align-items: flex-start; }
  }

  @media (max-width: 620px) {
    .panel-head { padding: 78px 15px 0; }
    .panel-body { padding: 10px 15px 28px; }
    .detail-page { padding: 78px 0 0; }
    .detail-col { padding: 0 15px 20px; }
    .ph-main { flex-basis: 100%; gap: 12px; }
    .ph-icon { width: 72px; height: 72px; font-size: 30px; }
    .ph-title h1 { font-size: 21px; }
    .ph-summary { font-size: 14px; }
    .ph-actions { width: 100%; justify-content: flex-end; }
    .gallery-grid { grid-template-columns: 1fr; }
    .vt-head, .vt-row { grid-template-columns: 16px minmax(96px, 1.4fr) minmax(96px, 1fr); }
    .vt-date { display: none; }
    .lightbox { padding: 20px; }
  }
</style>
