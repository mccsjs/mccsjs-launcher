import { AlertTriangle } from "lucide-react";

import { useStore } from "../store";
import { DiagnosisPanel } from "./logs/DiagnosisPanel";
import { Modal, ModalBody, ModalFooter, ModalHeader } from "./Modal";

export function LaunchFailureModal() {
  const launchError = useStore((s) => s.launchError);
  const dismiss = useStore((s) => s.dismissLaunchError);
  const instances = useStore((s) => s.instances);
  const setView = useStore((s) => s.setView);
  const instance = launchError
    ? instances.find((item) => item.id === launchError.instanceId)
    : undefined;

  return (
    <Modal open={!!launchError} onClose={dismiss} size="lg" labelledBy="launch-failure-title">
      <ModalHeader
        title={<span id="launch-failure-title">启动失败</span>}
        subtitle={instance?.name}
        icon={<AlertTriangle className="size-5 text-danger" />}
        onClose={dismiss}
      />
      <ModalBody className="flex flex-col gap-3">
        <pre className="max-h-40 shrink-0 overflow-y-auto rounded-xl border border-border-soft bg-surface-2/60 px-3.5 py-2.5 font-mono text-xs whitespace-pre-wrap break-all text-content-muted">
          {launchError?.message}
        </pre>
        {instance && (
          <DiagnosisPanel
            instance={instance}
            text={launchError?.message}
            record={launchError?.recordId ?? null}
            primaryOnly
          />
        )}
      </ModalBody>
      <ModalFooter>
        <button
          onClick={dismiss}
          className="rounded-lg px-3 py-2 text-sm font-medium text-content-muted transition-colors hover:text-content"
        >
          关闭
        </button>
        <button
          onClick={() => {
            dismiss();
            setView("logs");
          }}
          className="rounded-lg px-4 py-2 text-sm font-semibold text-black shadow-md shadow-(color:--accent-glow) transition-all [background:linear-gradient(to_bottom,var(--accent),var(--accent-deep))] hover:[background:linear-gradient(to_bottom,var(--accent-bright),var(--accent))]"
        >
          查看日志
        </button>
      </ModalFooter>
    </Modal>
  );
}
