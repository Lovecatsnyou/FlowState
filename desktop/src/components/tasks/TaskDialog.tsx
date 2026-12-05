import { useEffect, useId, useRef, type ReactNode, type RefObject } from "react";
import { Icon } from "../Icon";

export interface TaskDialogProps {
  title: string;
  busy: boolean;
  trigger: HTMLElement;
  fallbackFocus: RefObject<HTMLButtonElement | null>;
  onDismiss: () => void;
  children: ReactNode;
}

export function TaskDialog({ title, busy, trigger, fallbackFocus, onDismiss, children }: TaskDialogProps) {
  const ref = useRef<HTMLDialogElement>(null);
  const titleId = useId();

  useEffect(() => {
    const dialog = ref.current;
    if (!dialog) return;

    dialog.showModal();
    dialog.querySelector<HTMLElement>("[data-initial-focus]")?.focus();
    return () => {
      dialog.close();
      const target = trigger.isConnected ? trigger : fallbackFocus.current;
      target?.focus();
    };
  }, [trigger, fallbackFocus]);

  return (
    <dialog ref={ref} className="task-dialog" aria-labelledby={titleId} aria-busy={busy}
      onCancel={(event) => {
        event.preventDefault();
        if (!busy) onDismiss();
      }}>
      <header className="task-dialog__header">
        <h2 id={titleId}>{title}</h2>
        <button type="button" className="icon-button icon-button--quiet" aria-label="Закрыть"
          disabled={busy} onClick={onDismiss}>
          <Icon name="close" />
        </button>
      </header>
      {children}
    </dialog>
  );
}
