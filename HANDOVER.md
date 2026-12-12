# mccsjs Launcher 交接文档

> 给 DeepSeek 的上下文。读完这份再动手。

## 项目定位

Tauri 2 + React + TypeScript 的 Minecraft 启动器，对标 MCL/Axolotl/Lumi。
后端 Rust（约 40 个模块），前端 React SPA。当前版本 **1.0.6**（最新版号见 `src-tauri/Cargo.toml`，本地公告在 `src/lib/announcements.ts`）。

> 协作约定（必读）：只做静态检查（`cargo check` + `tsc --noEmit`），零错误零 warning；**禁止跑 build 和任何网络测试**；动手前打回滚标签，每个阶段本地提交；注释 ≤10 字、只写功能；简体中文回答。参考项目先读真实代码再提炼，不臆测。

## 关键路径

| 项 | 路径 |
|---|---|
| 项目根 | `E:/LAUNCHER` |
| 后端 | `src-tauri/src/` |
| 前端 | `src/` |
| 参考 MCL | `E:/sjwjj/MCL` |
| 参考 Axolotl | `D:/sjwjj/Axolotl` |
| 参考 Lumi | `D:/sjwjj/LumiLauncher` |
| dev 日志 | `C:/Users/mccsjs/AppData/Roaming/com.mccsjs.launcher/logs/` |
| release 数据 | 安装目录下 `mcl/`（便携模式） |
| 实例目录 | `.minecraft/versions/<实例名>/`（PCL/HMCL 通用格式，游戏目录=实例目录） |

> 实例目录与 PCL/HMCL 对齐：游戏数据根 `.minecraft`（versions/assets/libraries），私有数据 `mcl/`（mccsjs.db、skins、media、日志、staging）。实例目录唯一来源是数据库 `dir_override`，新建与导入都落在 `.minecraft/versions/<名>/`；目录内写 `<名>.json`（`inheritsFrom` + `jar` 指向真实版本），PCL/HMCL 可直接识别。

## 构建与检查

```bash
bun run dev          # 开发模式（CHANNEL=dev，数据在 C 盘 AppData）
bun run build        # 正式构建（CHANNEL=release，便携模式）
cargo check          # Rust 静态检查（必须零错误零 warning）
tsc --noEmit         # 前端静态检查
```

**禁止跑 build**（项目规矩：流量环境，只做静态检查）。

## 更新系统（up.mccsjs.cn，MCL 风格）

- 更新服务器 `https://up.mccsjs.cn/`，静态清单：`latest.json`（release）/ `beta.json`（beta/dev）
- 清单字段：version / notes / force_update / published_at / download_url / sha256 / size
- 启动时 `check_app_update` 检查（版本号数字比较），有新版弹窗（UpdateModal）→ 下载（SHA-256+大小双校验、`update:progress` 事件）→ `/S` 静默安装
- 命令：check_app_update / download_app_update / install_app_update（commands/update_commands.rs）
- `update::install_source()` 提示文案已改为自更新说明

## 下载系统架构（核心，已踩坑验证）

### 两条 HTTP 路径

1. **`NetworkManager::send`** — 走限流器 + 重试，**实测工作正常**
2. **`download_one_reporting` → `send_download_range`** — 走 budget 信号量，**实测挂死**

**规则**：元数据（资源索引/manifest）和小文件（<8MB）必须走 `send` 路径。
大文件（客户端 jar）保留 `download_one_reporting` 分段流式。

### reqwest 超时不靠谱

reqwest 的 `.timeout()` 在重定向场景下**实测不触发**（验证过两次）。
HTTP 调用必须用 `tokio::time::timeout` 硬包一层，否则挂死请求会永久占用限流器许可。

```rust
// 正确写法
let result = match tokio::time::timeout(
    Duration::from_secs(30),
    client.send_download_once(request),
).await {
    Ok(result) => result,
    Err(_) => Err(Error::other("download request timed out")),
};
```

### 限流器

- `REQUESTS_PER_MINUTE = 1200`（每秒 20 个）
- `MAX_CONCURRENT_REQUESTS = 16`
- 限流器许可被挂死任务占满 = 所有新请求堵死 → "突然卡住"

### 镜像系统（`download/mirror.rs`）

| 源 | 镜像 |
|---|---|
| piston-meta.mojang.com 等 | BMCLAPI |
| resources.download.minecraft.net | BMCLAPI `/assets` |
| libraries.minecraft.net | BMCLAPI `/maven` + `/libraries` |
| maven.minecraftforge.net / maven.fabricmc.net | BMCLAPI `/maven` |
| maven.neoforged.net/releases | BMCLAPI `/maven/` + `neoforged.forgecdn.net` |
| meta.fabricmc.net | BMCLAPI `/fabric-meta` |
| repo.maven.apache.org / repo1.maven.org | 阿里云 + CERNET |
| api.modrinth.com/v2/ | MCIM `/modrinth` |
| api.curseforge.com/v1/ | MCIM `/curseforge` |
| cdn.modrinth.com / edge.forgecdn.net | MCIM |

`RouteSource` 变体：`Official, Bmclapi, Aliyun, Cernet, Alternate, Mcim`

### NeoForge 版本列表

用 `maven-metadata.xml`（不是 `/api/maven/versions/`），走 BMCLAPI 镜像。
解析用 `quick-xml`（已加依赖）。

## 拖放系统（`drops.rs`，2081 行）

- 后端识别：整合包/启动器配置/实例/模组/光影/资源包/地图/投影
- 支持 8 种启动器格式：PCL/HMCL/Prism/Modrinth/CurseForge/ATLauncher 等
- 前端 `DropHost.tsx` 处理拖放，调用 `api.inspectDropPaths`
- 整合包导入：`import_pack_file` → `prepare_import`（读 zip + 并行 CF API）→ `finish_import_in_background`

## 整合包导入流程

```
前端点击 → import_pack_file（同步）
  → prepare_import（读 zip + resolve_curseforge 4 个并行 API + 建实例）
  → finish_import_in_background（后台：install_version → 下载资源/库/natives → 装 loader）
```

`resolve_curseforge` 里 4 个 CF API 调用已用 `tokio::join!` 并行。

## 头像系统

- 第三方账户：`getAccountSkinUrl` → 下载皮肤转 data URL → SVG 裁头（MCL 同款）
- 官方/离线：mc-heads.net / minotar.net
- `TextureCrop` 组件用 canvas 画双层（data URL 无跨域限制）
- 创建/安装实例成功后自动分配版本封面图作 logo（`media::auto_logo`，已有自定义 logo 不覆盖）；整合包导入自动取项目图标；自定义图标走 `set_instance_logo` + BannerLibrary
- 无 logo 时前端按加载器显示内置图标兜底（`loaderIconSrc`：原版→草方块、OptiFine/Cleanroom 专属、其余→石头），图标文件在 `public/icons/`

## 皮肤预览

`SkinViewer.tsx` 用 `skinview3d`（含 three.js），已改 lazy 加载（AppearancePanel 里 `lazy(() => import(...))`）。

## 前端懒加载

- `App.tsx`：8 个 view 改 lazy（只留 HomeView 静态）
- `SkinViewer`：lazy（three.js 拆独立 chunk）
- Suspense fallback：spinner / CharacterShimmer

## 已修的关键 Bug（按时间）

1. NeoForge 版本列表走 `/api/maven/` 不匹配镜像 → 改 maven-metadata.xml
2. 资源索引走 `download_one_reporting` 挂死 → 改 `send` 路径
3. 小文件（资源对象）同挂死 → <8MB 全改 `send` 路径
4. reqwest timeout 不触发 → tokio 硬超时
5. 限流器 250/分钟太慢 → 1200/分钟
6. 整合包导入 CF API 串行 → `tokio::join!` 并行
7. 头像第三方单层 → 下载皮肤转 data URL + SVG 双层
8. LegacyFabric 缺 game 字段解析失败 → `#[serde(default)]`
9. LiteLoader 不支持版本报错 → 返回空列表

## 实例链接与自动扫描（2026-12-11）

实例"链接外部启动器"是一等身份：`instance_links` 表（root / version_id / version_json）。有 link 的实例启动走 `VersionRoots::linked` 从源 `.minecraft` 就地读，不下载；`list_installed_versions` 也据 link 判定已安装。

- 拖入导入（`drops.rs`）：`version_id` 为空时用版本 json 的 file_stem 兜底
- 前端 `isInstanceInstalled`（`src/lib/loader.ts`）：优先按 `launch_version_id` 判定
- 迁移向导链接模式（`migrate/gamedir.rs`）：Symlink 时写 link + launch_version_id，否则启动会退回下载
- 启动自动扫描（`compat.rs` + `lib.rs` setup）：扫 `.minecraft/versions`，文件夹即实例；注册时写 link → 免下载；身份识别支持 mainClass / `--fml.*` 参数 / libraries 坐标

## 发现页：全部来源（2026-12-12，进行中）

来源切换是竖排抽屉（`DiscoverView.tsx` 的 `SourceDrawer`），三选项：全部来源 / Modrinth / CurseForge，**默认全部来源**。地图强制 CurseForge、服务器强制 Modrinth（不显示抽屉）。

- 类型：`BrowseSource = SearchProvider | "all"`（`src/lib/types.ts`）；`SearchProvider` 保持两值，项目详情/安装仍需具体来源
- store：`DiscoverBrowse.provider: BrowseSource`，默认 `all`
- **后端跨源聚合**（`search/`）：`Provider::All` → `tokio::join!` 并发拉两源；`search/merge.rs` 做交错排序 + 名字/作者去重 + 下载量相加；单源失败不挡另一源；`ProjectSummary.source` 标记结果来源，前端安装/详情用 `projectProvider(project)` 读它
- **已知边界**：offset 分页 + 每源拉取深度 ≤100 → "全部来源"最多归并两源各前 100 条，`total` 受限。翻页靠每页从头归并再切片（不错位，但翻不出 100 条以后）。**待办：改成 Axolotl 式后端游标会话才能无限翻页**（改 API 契约 + 前端分页改 cursor 驱动）
- 方案出处：Axolotl 架构（后端通用资源引擎、sources=[] 即全部、MCP 多端复用、身份持久化）+ Lumi 算法内核（interleave / merge / addPages 下沉后端）。长远结论：跨源是数据层能力，放后端；去重排序用 Lumi 精细算法

## 其他近期改动（2026-12-12）

- 崩溃诊断：启动失败弹诊断窗、规则分析、最近 30 次启动记录（见 1.0.6 公告）
- MC 百科中文名：内置词表，中文搜索自动转平台名，同名词条按浏览量消歧
- 实例详情页：有 logo 时也显示封面 banner 作背景（`InstanceView.tsx`）
- 实例"更多操作"菜单加入「固定到侧栏 / 取消固定」；侧栏磁贴右上角的 Pin 角标已移除（固定功能保留）
- 「浏览整合包」跳到发现页整合包 tab（删了 `DiscoverView` 挂载时强制 `setKind("vanilla")` 的 effect）

## 当前待验证 / 待办

- [ ] 整合包导入全流程（资源索引 + 资源文件下载 + loader 安装）
- [ ] 头像第三方双层显示
- [ ] NeoForge 版本列表走镜像
- [ ] 限流器调高后下载速度
- [ ] **跨源搜索实测**：全部来源是否真的混合两平台、翻页边界、单源失败提示（当前只做了静态检查 + 归并单测，未跑网络）
- [ ] 3 个未推送提交（目录见下）
- [ ] `latest.json` 仍是 1.0.2 旧清单，发布时需由发布流程重新生成（不要本地手改指向新包）

## 回滚标签

- `before-bundle-split` — 懒加载改动前
- `before-metadata-fast-fail` — 元数据超时修复前
- `before-cf-parallel` — CF 并行前
- `before-neoforge-mirror` — NeoForge 镜像前
- `before-mcim-mirror` — MCIM 镜像前
- `before-avatar-fix` — 头像修复前
- `before-link-install-fix` — 链接实例版本识别修复前
- `before-migrate-link-fix` — 迁移向导链接修复前
- `before-autoscan-compat` — 启动自动扫描前
- `before-1.0.5` — 版本升级前
- `before-discover-tab-nav` — 发现页 tab 跳转修复前
- `before-banner-backdrop` — 封面背景前
- `before-pin-in-menu` — 菜单固定项前
- `before-remove-pin-badge` — 移除 Pin 角标前
- `before-source-drawer` — 来源抽屉前
- `before-cross-source-search` — 跨源聚合搜索前

## Git 状态（交接时）

- 分支 `main`，**领先 origin/main 3 个提交未推送**：
  - `99a304d` 移除侧栏磁贴右上角固定标
  - `3bf19d7` 来源抽屉 + 默认全部来源（前端）
  - `b21cd57` 后端跨源聚合搜索 + 前端接入
- 工作区有未跟踪目录 `.box-agent/`（非本会话创建，未碰、未提交）
- 所有近期改动已过 `cargo check` + `tsc --noEmit`；归并单测 2 passed
