const EXACT: Record<string, string> = {
  "download stalled with no data": "下载中断：长时间没有收到数据",
  "download request timed out": "下载请求超时",
  "connect timed out": "连接超时",
  "small download timed out": "小文件下载超时",
  "download too slow": "下载速度过慢，已中止",
  "download budget wait timed out": "等待下载并发许可超时",
  "destination lock wait timed out": "等待目标文件锁超时",
  "no download source available": "没有可用的下载源",
  "request timed out": "请求超时",
};

const PATTERNS: Array<[RegExp, (match: RegExpMatchArray) => string]> = [
  [/^download failed with status (.+)$/i, (m) => `下载失败：服务器返回 ${m[1]}`],
  [/^download verification task failed: (.+)$/i, (m) => `下载校验任务失败：${m[1]}`],
  [/^conflicting downloads target (.+)$/i, (m) => `下载目标冲突：${m[1]}`],
  [/^error sending request for url \((.+)\)$/i, (m) => `请求失败：${m[1]}`],
  [/^(.*) \(after (\d+) attempts\)$/i, (m) => `${localizeError(m[1])}（已重试 ${m[2]} 次）`],
];

export function localizeError(text: string | null | undefined): string {
  if (!text) return "";
  const trimmed = text.trim();
  const exact = EXACT[trimmed];
  if (exact) return exact;
  for (const [pattern, render] of PATTERNS) {
    const match = trimmed.match(pattern);
    if (match) return render(match);
  }
  return trimmed;
}
