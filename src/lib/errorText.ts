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

export type FailureCause =
  | "rate_limited"
  | "integrity"
  | "auth"
  | "disk"
  | "timeout"
  | "network"
  | "unknown";

export interface FailureAdvice {
  cause: FailureCause;
  summary: string;
  hint: string;
}

const RULES: Array<[RegExp, () => FailureAdvice]> = [
  [
    /(429|too many requests|限流)/i,
    () => ({
      cause: "rate_limited",
      summary: "下载源限流",
      hint: "并发连接过高，可在设置中降低最大并发数后重试。",
    }),
  ],
  [
    /(checksum|校验|size mismatch|大小不匹配|verification)/i,
    () => ({
      cause: "integrity",
      summary: "文件校验未通过",
      hint: "内容可能被截断，重试会自动更换下载源。",
    }),
  ],
  [
    /(403|401|forbidden|unauthorized|拒绝)/i,
    () => ({
      cause: "auth",
      summary: "下载源拒绝访问",
      hint: "检查网络代理设置，或切换到其他下载源后重试。",
    }),
  ],
  [
    /(disk|磁盘|storage full|os error 28|os error 112|locked|占用)/i,
    () => ({
      cause: "disk",
      summary: "本地磁盘错误",
      hint: "检查磁盘空间，或等待杀毒软件扫描完成后重试。",
    }),
  ],
  [
    /(timeout|超时|stalled|too slow|速度过慢|中断)/i,
    () => ({
      cause: "timeout",
      summary: "下载超时或停滞",
      hint: "网络不稳定，会自动切换下载源重试；也可降低并发数。",
    }),
  ],
  [
    /(error decoding|decoding response|tcp|reset|connect|连接|no download source)/i,
    () => ({
      cause: "network",
      summary: "网络连接异常",
      hint: "检查网络或代理设置，重试会自动更换下载源。",
    }),
  ],
];

/// 从错误文本推断根因与建议
export function classifyFailure(text: string | null | undefined): FailureAdvice | null {
  if (!text) return null;
  for (const [pattern, build] of RULES) {
    if (pattern.test(text)) return build();
  }
  return null;
}
