import { useMemo } from "react";

import type { Task } from "./types";
import { useStore } from "../store";

const NO_TASKS: Task[] = [];

export function isActive(task: Task): boolean {
  return task.state === "running";
}

function ordered(tasks: Record<string, Task>, order: string[]): Task[] {
  return order.map((id) => tasks[id]).filter(Boolean);
}

export function useTasks(): Task[] {
  const tasks = useStore((s) => s.tasks);
  const order = useStore((s) => s.taskOrder);
  return useMemo(() => ordered(tasks, order), [tasks, order]);
}

export function useActiveTasks(): Task[] {
  const all = useTasks();
  return useMemo(() => all.filter(isActive), [all]);
}

export function useFinishedTasks(): Task[] {
  const all = useTasks();
  return useMemo(() => all.filter((t) => !isActive(t)).reverse(), [all]);
}

export function useInstanceTask(instanceId: string | null | undefined): Task | null {
  const active = useActiveTasks();
  return useMemo(
    () => (instanceId ? (active.find((t) => t.instance_id === instanceId) ?? null) : null),
    [active, instanceId],
  );
}

export function useProjectTask(projectId: string | null | undefined): Task | null {
  const active = useActiveTasks();
  return useMemo(
    () => (projectId ? (active.find((t) => t.project_id === projectId) ?? null) : null),
    [active, projectId],
  );
}

export function useActiveTasksByInstance(): Map<string, Task> {
  const active = useActiveTasks();
  return useMemo(() => {
    const map = new Map<string, Task>();
    for (const task of active) {
      if (task.instance_id && !map.has(task.instance_id)) map.set(task.instance_id, task);
    }
    return map;
  }, [active]);
}

export function useActiveTasksByProject(): Map<string, Task> {
  const active = useActiveTasks();
  return useMemo(() => {
    const map = new Map<string, Task>();
    for (const task of active) {
      if (task.project_id && !map.has(task.project_id)) map.set(task.project_id, task);
    }
    return map;
  }, [active]);
}

export function useActiveProjectIds(): Set<string> {
  const active = useActiveTasks();
  return useMemo(
    () => new Set(active.map((t) => t.project_id).filter((id): id is string => !!id)),
    [active],
  );
}

export function useTasksForInstance(instanceId: string | null | undefined): Task[] {
  const all = useTasks();
  return useMemo(() => {
    if (!instanceId) return NO_TASKS;
    const matched = all.filter((t) => t.instance_id === instanceId);
    return matched.length > 0 ? matched : NO_TASKS;
  }, [all, instanceId]);
}

export function taskFraction(task: Task): number | null {
  if (task.total_bytes > 0) return task.downloaded_bytes / task.total_bytes;
  if (task.total > 0) return task.completed / task.total;
  return null;
}

const STAGE_LABELS: Record<string, string> = {
  starting: "准备中",
  preparing: "准备中",
  metadata: "读取元数据",
  "assets-index": "获取资源索引",
  downloading: "下载中",
  "version-jar": "下载版本核心",
  natives: "解压原生库",
  "loader-profile": "读取加载器配置",
  "loader-installer": "运行加载器安装器",
  installing: "正在安装",
  "game-files": "校验游戏文件",
  "content-files": "校验内容文件",
  "safety-snapshot": "创建安全快照",
  "copying-instance": "复制实例",
  "activating-upgrade": "应用升级",
  "modpack-files": "下载整合包文件",
  "modpack-overrides": "应用整合包覆盖",
  "java-metadata": "读取 Java 信息",
  "java-download": "下载 Java",
  "java-extract": "解压 Java",
  copying: "复制文件",
  hashing: "计算校验值",
  compressing: "压缩文件",
  indexing: "建立索引",
  "verifying-and-staging": "校验并暂存",
  "activating-restore": "应用还原",
  validating: "校验中",
  importing: "导入中",
  recording: "记录中",
  instances: "统计实例",
  caches: "统计缓存",
  snapshots: "统计快照",
  unreferenced: "统计无引用文件",
  done: "就绪",
};

export function stageLabel(stage: string): string {
  return STAGE_LABELS[stage] ?? stage.replace(/-/g, " ");
}

export function instanceTaskLabel(task: Task): string {
  if (task.kind === "instance_repair") return "正在修复实例";
  if (task.kind === "instance_duplicate") return "正在复制实例";
  if (task.kind === "modpack_upgrade") return "正在升级整合包";
  if (task.kind === "snapshot_create") return "正在创建快照";
  if (task.kind === "snapshot_restore") return "正在还原快照";
  return stageLabel(task.stage);
}

export function aggregateFraction(tasks: Task[]): number | null {
  const bytes = tasks.filter((t) => t.total_bytes > 0);
  if (bytes.length > 0) {
    const done = bytes.reduce((n, t) => n + t.downloaded_bytes, 0);
    const total = bytes.reduce((n, t) => n + t.total_bytes, 0);
    return total > 0 ? done / total : null;
  }
  const counted = tasks.filter((t) => t.total > 0);
  if (counted.length === 0) return null;
  const done = counted.reduce((n, t) => n + t.completed, 0);
  const total = counted.reduce((n, t) => n + t.total, 0);
  return total > 0 ? done / total : null;
}
