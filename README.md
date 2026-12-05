# mccsjs Launcher

mccsjs Launcher（MCL）是 Windows 上 Minecraft Java 版的开源启动器，基于 Tauri 2、Rust 和 Svelte 5 构建，全部数据留在本地。

> 独立第三方项目，与 Mojang Studios 和 Microsoft 无关联。微软登录需要拥有 Minecraft Java 版的微软账户。

## 功能

- **实例管理**：创建和切换本地实例，每个实例有独立目录、游戏版本和加载器选择。删除实例记录不会动游戏文件、模组和存档。
- **正版登录**：OAuth 2.0 授权码流程加 PKCE，走 Xbox Live、XSTS 和 Minecraft 服务的完整认证链。只有 Minecraft 资料接口确认拥有游戏后才标记为就绪。
- **离线与第三方登录**：支持离线档案和 Yggdrasil 认证源。
- **游戏安装**：版本清单缓存、库规则筛选、有界并发下载、SHA1 校验、资源索引与资源对象。支持分段下载与失败换源。
- **加载器安装**：Fabric、Quilt 通过 profile 安装；Forge、NeoForge 通过 installer JAR 解包与处理器链安装。
- **资源发现**：Modrinth 与 CurseForge 双源，五类内容，支持搜索、筛选、分页、收藏与依赖解析。
- **下载源**：四类可配置下载源，支持失败自动换源、临时熔断、健康度记录与大文件分段下载。
- **Java 管理**：扫描本机 Java 运行时，按主版本设置默认值。
- **本地凭据**：访问令牌与刷新令牌存在系统凭据库，不写进普通配置文件。

默认浅色主题，无边框窗口配自定义标题栏。

配置在 `%APPDATA%\com.mccsjs.launcher\launcher.json`，实例创建在同级的 `game\instances` 目录。

## 代码结构

```
src/                      前端
  routes/+page.svelte     主页与实例面板
  lib/ResourcePanel.svelte 资源发现页
  lib/InstancesPanel.svelte 实例库页
  app.html                页面外壳
src-tauri/                后端
  src/lib.rs              应用装配
  src/model.rs            数据模型
  src/store.rs            配置读写
  src/vault.rs            系统凭据库
  src/commands.rs         Tauri 命令
  src/auth/               认证模块
  src/install/            版本与加载器安装
  src/download_source.rs  下载源路由
  src/transfer.rs         连接健康度与熔断
  src/java.rs             Java 发现
  src/resource.rs         Modrinth 资源
  src/curseforge.rs       CurseForge 资源
  tauri.conf.json         窗口与打包设置
```

前后端通过 Tauri 命令通信。每个命令返回完整状态快照，前端一次性替换状态。

## 开发

需要 Node 20+、Rust 1.85+，Windows 上还需要 WebView2。

```powershell
npm install
npm run tauri dev
```

只构建前端：

```powershell
npm run build
```

打发行包：

```powershell
npm run tauri build
```

## 许可

GPL-3.0-only，详见 [LICENSE](LICENSE)。
