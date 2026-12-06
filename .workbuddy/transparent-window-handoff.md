# dev 启动窗口空白/透明问题 — 排查交接文档

> 给后续 agent（WorkBuddy）接手用。前置 agent 已做大量实测，结论与方案如下。
> 现象：项目 `bun run dev` 启动后，窗口出现但**完全空白/透明，看不到任何 UI**；有时进程活着但永远不加载页面。
> 用户反馈：**只有通过 WorkBuddy 启动链路才会出现**，用户手动终端启动正常。

## 一、已确认的事实（都有实测证据）

### 1. 卡死实例的准确特征（关键）
- 进程存活，Tauri 窗口已创建（标题 "Basalt Launcher"，class `Tauri Window`）。
- **日志文件一条新行都没有**（健康实例 0.5s 内就有 6 行）。
  - 原因：Tauri v2 在 `RunEvent::Ready` 的内部 setup 里**先创建窗口（WebView2 控制器）**，**再**跑用户 setup（`logging::init` 在用户 setup 里）。控制器创建回调永不返回 → 用户 setup 从未执行 → 无日志。
- WebView2 浏览器进程已启动（browser + gpu-process + 2 utility），但**没有 renderer 进程** → 页面从未开始加载。
- 若临时加了 `--remote-debugging-port=9223`（config `additionalBrowserArgs`）：DevTools `/json/list` 有 page target，但 WebSocket 连上后 `Runtime.evaluate` 永不返回。
- 主线程在消息循环等待（线程状态 `Wait/UserRequest`），窗口"Responding=True"。
- 对窗口 **resize、hide+show 都救不回来**，只能强杀进程。
- 健康实例对照：日志完整（`basalt starting` → `startup complete` → `frontend: launcher ready`），DOM/CSS 全部正常（CDP 实测 `#root` children=1、背景 `rgb(0,0,0)`、rect 1460x850、dpr 1.5），窗口正常渲染 UI。

### 2. 复现数据（本地时间）
| 启动方式 | 结果 |
|---|---|
| 用户手动终端 | 正常（17:32、17:46 等多次） |
| 我直接跑 `src-tauri/target/debug/basalt-launcher.exe`（带独立 vite） | 25+ 次全部正常，含 12 次"强杀后立即重启"压力测试 |
| `bun run dev`（agent 的 bash 里跑） | 8 轮中 **2 轮卡死**（20:40:23、20:41:13），6 轮正常 |
| WorkBuddy 启动链路 | 用户报告必现（20:10:03、20:33:33 两次实测均卡死） |

结论：**卡死与"通过 agent 链路 + tauri dev"强相关**，与前端代码无关（卡死时页面根本没加载）。

### 3. 已排除项
- **前端/CSS/渲染**：排除。卡死实例无 renderer，页面未加载；健康实例一切正常。
- **透明窗口本身**：排除。临时把 config 改为 `transparent:false + backgroundColor:"#000000"` 后卡死依旧（2/8）→ 根因在 WebView2 环境/控制器创建环节。已还原 config 为原值（`transparent:true, shadow:false`）。
- **单实例插件/多实例冲突**：排除。卡死时确认无其他 basalt 进程；插件源码审查无阻塞点（duplicate 会 `process::exit(0)` 干净退出）。
- **WebView2 崩溃**：排除。Crashpad 只有强制杀进程时的 dump；卡死实例无崩溃、进程全部 Responding。
- **wry 升级回归**：基本排除。wry 0.55.1→0.58.2 的控制器创建代码逐行比对**完全一致**（都走 `CreateCoreWebView2ControllerWithOptions` + `ControllerOptions3` 透明背景），降级大概率无效。

### 4. 环境
- Windows 11 Insider **26300.9711**，WebView2 运行时 **158.0.4370.61**（最新通道），NVIDIA RTX 4070（驱动 32.0.16.1742，2026-09-30），150% 缩放，2560x1440。
- WebView2Feedback #5492：144+ 运行时透明窗口在 Win11 上有已知回归（artifacts/空白），本机 158 属高风险区。
- 依赖版本（今天刚升级）：tauri 2.13.0 / wry 0.58.2 / tao 0.38.0 / webview2-com 0.39.1（升级前：2.11.3 / 0.55.1 / 0.35.3 / 0.38.2）。

## 二、根因假设（按优先级）

1. **agent 宿主环境的进程树/Job 对象/环境变量差异**影响 WebView2 启动。
   证据：用户手动终端正常；agent 链路卡死；我直接 exe 正常但 `bun run dev`（agent 链路）卡死 → 链路差异真实存在。
2. **WebView2 158 + Win11 26300 + NVIDIA 组合**偶发环境/控制器初始化挂起（间歇性，与启动链路松耦合）。
3. tauri dev 链路本身（cargo run 的环境变量/时序）。

## 三、修复方案（按顺序执行）

### 步骤 1：环境对比（最可能命中，优先做）
- 复现一次卡死（用下方脚本），保持卡死实例存活，对比健康实例：
  - 环境变量差异（重点查 `WEBVIEW2_*`、`HTTP(S)_PROXY`、`TAURI_*`、代理相关）；
  - Job 对象成员关系（`IsProcessInJob`；PowerShell 查不了就用 Process Explorer）；
  - 完整性级别/受限令牌。
- 对比方式：让 agent 用**脱离继承链**的方式启动 dev（如 `cmd /c start "" bun run dev` 或 PowerShell `Start-Process`），若卡死消失 → 坐实是宿主环境继承问题，修复=启动方式约定（无需改代码）。

### 步骤 2：若排除环境 → WebView2 侧实验
- 安装稍旧的稳定通道 WebView2 Evergreen 运行时（如 143/144），重测 10 轮；若全绿 → 运行时回归，修复=固定运行时版本或等微软修复。
- 或临时在 config `additionalBrowserArgs` 加 `--disable-gpu` / `--disable-gpu-compositing`（注意：该字段会**替换** wry 默认的 `--disable-features=msWebOOUI,msPdfOOUI,msSmartScreenProtection`，需把默认值一并带上）。验证后评估性能代价（皮肤查看器是 WebGL）。

### 步骤 3：应用侧加固（无论根因，建议做）
- **把窗口创建从 config 移入用户 setup**（logging init 之后手动 `WebviewWindowBuilder`），这样"创建窗口/webview"也能打日志，卡死现场可定位。
- 可选看门狗：后台线程检测 20s 内窗口未就绪则 `PostThreadMessage(WM_QUIT)` 让进程以明确错误退出，避免"透明僵尸窗口"（改前先跟用户确认 UX）。

### 步骤 4：验证（通过标准）
- 连续 **10 次 agent 链路**启动 dev，全部满足：日志新增 ≥6 行 + `frontend: launcher ready` + printwin 采样非全黑。
- 同时确认用户手动启动路径不受影响；`bun run check` 退出码 0。

## 四、诊断脚本（已放在 `.workbuddy/transparent-window-diag/`）

- `dev_cycles.sh`：连续 N 轮 `bun run dev`，每轮记录日志新增行数 + PrintWindow 采样。**用法前把脚本里 bun 路径改成实际路径**（原为 workbuddy 内置 bun：`/c/Users/mccsjs/.workbuddy/binaries/node/versions/22.23.4-6/node_modules/bun/bin`）。
- `printwin.ps1`：不受遮挡影响的窗口表面抓取（PrintWindow + PW_RENDERFULLCONTENT），输出中心/左/右三个采样像素。全 `0,0,0` = 卡死；非黑 = 已渲染。
- `cdp.js`：WebView2 DevTools 客户端（需临时在 config 加 `additionalBrowserArgs: "--remote-debugging-port=9223"` 并重建）。卡死签名：WS 连上但 evaluate 挂起。

快速判定卡死：启动后 8 秒看日志文件
`%APPDATA%\com.megalithofficial.basalt-launcher\logs\basalt.2026-12-06.log`
无新增行 = 卡死（正常应 0.5s 内出现 `basalt starting` 等 6 行）。

## 五、当前仓库状态

- `src-tauri/tauri.conf.json`：**已是原始值**（`transparent:true, shadow:false`），opaque 实验已回滚，勿再改透明配置（除非走步骤 2 的 A/B 测试并记录）。
- `src/components/HeroArt.tsx`、`src/views/HomeView.tsx`、`public/bg.png` 是**另一个 agent（WorkBuddy）在做的首页动态背景功能**，与本问题无关，勿动。
- 无其他源码改动。
