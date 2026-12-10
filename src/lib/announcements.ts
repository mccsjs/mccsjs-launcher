export interface BundledAnnouncement {
  version: string;
  notes: string;
  published_at: string;
}

export const BUNDLED_ANNOUNCEMENTS: BundledAnnouncement[] = [
  {
    version: "1.0.2",
    notes: `## 1.0.2 更新内容

### 更新页面
- 侧栏新增「下载」入口，独立更新页面
- 版本信息 + 检查更新 + 更新公告 + 版本历史
- 更新公告内置在代码里，无需联网即可浏览历史

### 设置页
- 新增「更新」标签页：版本信息、检查更新、历史公告
- 历史公告与内置公告合并显示

### 下载系统
- 新增「自动」下载源模式：官方优先，镜像实测更快时自动切换
- libraries.minecraft.net 新增 Aliyun + CERNET 镜像路由，国内更快

### 实例目录
- natives 移入版本目录内（.minecraft/versions/<名>/natives/）
- Java 运行时移入 .minecraft/runtime/，与 PCL/HMCL 完全对齐

### Bug 修复
- 编辑 GC 预设不再误改加载器版本
- 便携模式 asset 协议 scope 修复，logo 不再坏图
- 加载器安装器阶段显示不确定进度条
- 实例卡片背景与图标不再重叠

### UI
- 侧栏「启动器更新」改名「下载」
- 设置页更新标签排版优化`,
    published_at: "2026-12-10T09:00:00Z",
  },
  {
    version: "1.0.1",
    notes: `## 1.0.1 更新内容

### 下载系统
- 并发下载提升至 64，国内镜像自动降频防限流
- 停滞检测：5 秒无数据自动重连，不再无声卡死
- 自适应超时：首字节/整体分离，慢源不误杀
- 熔断器抖动：冷却时间随机化，避免全员同时撞墙
- 熔断打开也照常尝试，不再直接判死
- 403 路由死刑：立即切镜像继续下载
- 失败自动清理半截文件，不再残留 .seg 分段
- 全局库/资源复用：已有文件零网络请求直接复制
- 整合包导入 CurseForge 元数据去重，导入不再卡 30 秒
- 新增「自动」下载源模式：官方优先，镜像实测更快时自动切换
- libraries.minecraft.net 新增 Aliyun + CERNET 镜像路由，国内更快

### 实例目录
- 实例目录对齐 PCL/HMCL 通用格式（.minecraft/versions/<名>/）
- natives 移入版本目录内（.minecraft/versions/<名>/natives/）
- Java 运行时移入 .minecraft/runtime/
- 启动时自动迁移旧 instances/ 目录
- 存储面板清理：隐藏已废弃的实例/快照目录

### 加载器图标
- 实例无 logo 时显示加载器专属图标（Forge→铁砧、Fabric、NeoForge 等）
- 新建实例/发现页加载器按钮带图标
- 图标加载失败自动回退加载器图标

### 更新系统
- 启动器自更新：自动检查 up.mccsjs.cn 新版本
- 立即更新/本次忽略/查看公告
- 设置页手动检查更新，忽略可撤销
- 更新公告历史记录
- 设置页新增「更新」标签页

### 服务器分类
- 服务器项目显示地址 + 复制按钮
- 加入游戏：安装服务器端内容 → 游戏里连 IP 玩

### 实例页
- 有 logo 时不显示背景，避免冲突
- 实例卡片背景优先，无背景才显示图标
- 侧栏磁贴图标优先，无图标才显示背景

### Bug 修复
- 编辑 GC 预设不再误改加载器版本（不再自动回退最新版）
- 便携模式 asset 协议 scope 修复，logo 不再坏图
- 加载器安装器阶段显示不确定进度条，不再像卡死

### UI 优化
- 新建实例弹窗加宽，加载器按钮带图标
- 发现页原版游戏区加宽
- 上传弹窗英文文案汉化
- WebView2 右键菜单 release 版禁用
- 设置页文案统一为「启动器」
- 工具栏标题改为 mccsjs Launcher
- 侧栏 logo 点击跳转登录账号页
- 发现页默认原版游戏标签
- 登录后侧栏 logo 显示账户头像

### 构建
- LTO + panic=abort + NSIS LZMA 压缩，安装包更小
- 版本号 1.0.0 → 1.0.1`,
    published_at: "2026-12-10T06:00:00Z",
  },
];
