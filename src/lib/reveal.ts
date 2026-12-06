import { toast } from "sonner";

import { api } from "./api";

export function openFolder(path: string) {
  void api.openFolder(path).catch((error) =>
    toast.error("无法打开文件夹", { description: String(error) }),
  );
}

export function openFile(path: string) {
  void api.openFile(path).catch((error) =>
    toast.error("无法打开文件", { description: String(error) }),
  );
}
