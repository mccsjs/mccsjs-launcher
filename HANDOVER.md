# mccsjs Launcher 交接文档

> 给 DeepSeek 的上下文。读完这份再动手。

## 项目定位

Tauri 2 + React + TypeScript 的 Minecraft 启动器，对标 MCL/Axolotl/Lumi。
后端 Rust（约 40 个模块），前端 React SPA。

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

## 当前待验证

- [ ] 整合包导入全流程（资源索引 + 资源文件下载 + loader 安装）
- [ ] 头像第三方双层显示
- [ ] NeoForge 版本列表走镜像
- [ ] 限流器调高后下载速度

## 回滚标签

- `before-bundle-split` — 懒加载改动前
- `before-metadata-fast-fail` — 元数据超时修复前
- `before-cf-parallel` — CF 并行前
- `before-neoforge-mirror` — NeoForge 镜像前
- `before-mcim-mirror` — MCIM 镜像前
- `before-avatar-fix` — 头像修复前
