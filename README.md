# mccsjs Launcher

一个轻量的 Minecraft Java 版桌面启动器，简称 MCL。基于 Tauri 2、Rust、Svelte 5 构建，目前面向 Windows 桌面端。

> 非官方产品，与 Mojang Studios 及 Microsoft 无隶属关系。使用微软正版登录需要自行拥有 Minecraft Java 版。

## 是什么

- **实例管理**：每个实例有独立目录、版本与模组加载器记录，删除记录不会动游戏文件、模组和存档
- **三条登录路径**：微软正版、离线档案、第三方认证源，三种身份在界面上明确区分
- **微软正版**：系统浏览器授权码加 PKCE 换取令牌，再走 Xbox Live、XSTS、Minecraft Services 确认 Java 版档案
- **离线档案**：本机生成身份，UUID 与离线模式一致，只能进单机与离线服务器
- **第三方认证**：兼容 Authlib-Injector 协议的认证服务器，地址可自行填写
- **凭据安全**：访问令牌、刷新令牌只进系统凭据库，配置文件里只有账户名、UUID 这类非敏感信息
- **界面**：默认浅色，无边框窗口，标题栏自绘

版本安装、Java 运行时、游戏进程启动尚未接入，当前版本只负责实例与账户。

配置文件位于 `%APPDATA%\com.mccsjs.launcher\launcher.json`，实例默认放在同目录的 `game\instances` 下。

## 代码结构

```
src/                     前端
  routes/+page.svelte    界面与命令绑定
  app.html               页面外壳
src-tauri/               后端
  src/lib.rs             启动装配
  src/model.rs           数据模型
  src/store.rs           配置读写
  src/vault.rs           系统凭据库
  src/commands.rs        Tauri 命令
  src/auth/mod.rs        认证入口
  src/auth/microsoft.rs  微软登录
  src/auth/offline.rs    离线档案
  src/auth/yggdrasil.rs  第三方认证
  src/auth/callback.rs   回环回调
  tauri.conf.json        窗口与打包配置
```

前后端通过 Tauri 命令通信。所有命令返回完整状态快照，前端整体替换，不做增量同步。

## 开发

前置：Node 20+、Rust 1.85+、Windows 需安装 WebView2 运行时。

```powershell
npm install
npm run tauri dev
```

前端单独构建：

```powershell
npm run build
```

打包：

```powershell
npm run tauri build
```
