import { inject, type InjectionKey, type Ref } from "vue";

export interface WorkspaceWindowDefinition {
  id: string;
  title: string;
  shortLabel?: string;
  minWidth?: number;
  defaultWeight?: number;
}

export interface WorkspaceDropHint {
  id: string;
  side: "before" | "after";
}

export interface WorkspaceLayoutContext {
  draggingId: Ref<string | null>;
  dropHint: Ref<WorkspaceDropHint | null>;
  compact: Ref<boolean>;
  startDrag: (id: string, event: DragEvent) => void;
  endDrag: () => void;
  moveByOffset: (id: string, offset: number) => void;
}

export const WORKSPACE_LAYOUT_KEY: InjectionKey<WorkspaceLayoutContext> =
  Symbol("workspace-layout");

export function useWorkspaceLayoutContext(): WorkspaceLayoutContext {
  const context = inject(WORKSPACE_LAYOUT_KEY);
  if (!context) {
    throw new Error("WorkspaceDragHandle must be placed inside WindowWorkspace");
  }
  return context;
}
