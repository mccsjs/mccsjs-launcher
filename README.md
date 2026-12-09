<div align="center">
  <img src="public/icon.webp" width="96" alt="mccsjs Launcher 图标">
  <h1>mccsjs Launcher</h1>
  <p>一个界面精致、功能完整的 Minecraft 启动器。</p>

  [![状态](https://img.shields.io/badge/状态-Beta-orange)](#项目状态)
  [![平台](https://img.shields.io/badge/平台-Windows-0078D6)](#安装)
  [![Tauri](https://img.shields.io/badge/Tauri-2-24C8DB?logo=tauri&logoColor=white)](https://tauri.app/)
  [![许可](https://img.shields.io/badge/许可-GPL--3.0-blue)](#许可)
</div>

![mccsjs 游戏页面](docs/hero.png)

mccsjs 把视觉设计和实用功能放在同等重要的位置。它在保持界面统一、美观的同时，不牺牲对实例、加载器、内容、账户和启动参数的控制。

本项目是 [Basalt Launcher](https://github.com/MegalithOfficial/basalt-launcher) 的再开发版：以原项目为基础重新设计架构与界面，仅支持 Windows，界面全量汉化，并移除 Discord 相关集成。开发过程中借鉴了 [Axolotl Launcher](https://github.com/Axolotl-Launcher/Axolotl) 的下载系统与实例图标机制，以及 [Lumi Launcher](https://github.com/mccsjs/LumiLauncher) 的拖放与动态背景做法。

## 功能

- **实例管理**：每个实例独立保存存档、模组、资源包、光影、设置和启动选项。
- **加载器支持**：安装并切换 Fabric、Quilt、NeoForge 和 Forge。
- **内容发现**：浏览 Modrinth 和 CurseForge，支持兼容性筛选、依赖解析、更新日志和更新检查。
- **整合包安装**：直接从 Modrinth 整合包创建实例。
- **微软账户**：支持设备码登录、多个账户管理和令牌静默刷新。
- **皮肤与披风**：导入、预览、保存和应用皮肤，在同一界面管理披风。
- **Java 检测**：从系统和常见版本管理器中查找兼容运行时，支持全局及单实例覆盖。
- **后台任务可见**：查看下载和安装进度、取消任务、恢复中断的操作。
- **诊断工具**：启动器日志与游戏输出分离、日志级别可调、可预览最终启动命令。
- **动态背景**：首页背景使用封面与游戏截图轮播，带淡入推镜和缓慢呼吸效果。

## 项目状态

本项目仅支持 Windows，目前处于 Beta 阶段。附带复现步骤的问题反馈最有帮助。

## 安装

从 [GitHub Releases](https://github.com/mccsjs/mccsjs-launcher/releases) 下载 Windows 安装包（`.exe` / `.msi`）。

## 从源码运行

先安装 [Rust](https://rustup.rs/)、[Bun](https://bun.sh/) 以及 [Tauri 所需的系统依赖](https://v2.tauri.app/start/prerequisites/)，然后在仓库根目录执行：

```bash
bun install
bun run dev
```

开发模式下 Windows 应由你在自己的终端启动，不要通过 AI 助手的后台任务链路启动，否则 WebView2 可能初始化失败导致窗口空白。

构建发布版本：

```bash
bun run build
```

## 直接启动实例

使用 `-l` 或 `--launch` 可以跳过启动器窗口直接启动实例：

```bash
mccsjs-Launcher -l 4f9c2a81
mccsjs-Launcher --launch "我的实例"
```

名称唯一时可以直接用名称。ID 前缀至少 8 位且无歧义，也接受完整 ID。

`-L` 或 `--list` 会列出所有实例及对应的启动选择器，然后退出，不打开窗口：

```bash
$ mccsjs-Launcher --list
d241539f	Fabulously Optimized 1.21.11
36e80ff1	Just Create SMP
```

也可以打开实例菜单选择**复制启动参数**，把结果粘贴到桌面快捷方式、Steam 启动项或其他可以执行命令的地方。

## CurseForge

Modrinth 无需额外配置即可使用。发布版内置 CurseForge 密钥，因此 CurseForge 搜索和整合包安装开箱即用。

从源码构建时需要自己的密钥：密钥在构建时由 `MCL_CURSEFORGE_API_KEY` 环境变量编译进程序。也可以在**设置 → 集成**中填写密钥，该值优先于内置密钥。

申请密钥需要人工审核，耗时可能比预期长。在 [console.curseforge.com](https://console.curseforge.com/) 登录后打开 **API KEYS** 页面，但那里显示的密钥在 CurseForge 批准申请前会返回 `403`。

请勿提交 API 密钥，也不要在问题反馈中包含密钥。

## 项目结构

便携安装目录与 PCL/HMCL 通用格式对齐：

- `.minecraft/` — 游戏数据根：`versions/`（实例，游戏目录即实例目录）、`assets/`、`libraries/`
- `mcl/` — 启动器私有数据：数据库、皮肤库、媒体、日志
- `src-tauri/src/` — Rust 后端，负责数据、命令和启动逻辑
- `src/` — React 前端界面
- `docs/` — 截图和文档
- `scripts/` — 构建与发布脚本

## 致谢与许可

本项目基于 [Basalt Launcher](https://github.com/MegalithOfficial/basalt-launcher) 再开发，遵循 [GPL-3.0-only](LICENSE) 许可证分发。Basalt Launcher 遵循相同的 GPL-3.0-only 许可证，原版权声明在 [LICENSE](LICENSE) 中保留。对外分发本修改版时必须提供完整源码、保留全部版权声明并标注修改者。

开发过程中借鉴了以下开源项目（均为 GPL-3.0 兼容许可）：

- [Axolotl Launcher](https://github.com/Axolotl-Launcher/Axolotl) — HTTP/2 镜像下载、端点探测、实例图标机制
- [Lumi Launcher](https://github.com/mccsjs/LumiLauncher) — 拖放导入、首页动态背景

## 免责声明

非 Minecraft 官方产品。未经 Mojang 或 Microsoft 认可，也不与其关联。

mccsjs 从 Mojang 官方服务器下载游戏文件，不重新分发这些文件。Minecraft 是 Mojang AB 的商标。
