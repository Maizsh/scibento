export type ApprovalMode = "manual" | "auto-review" | "never";
export function newPermissions() {
  return { approval: "auto-review" as ApprovalMode };
}
export interface ApprovalItem {
  requestId: string;
  humanSummary: string;
  busy: boolean;
  pageKey?: string;
  sessionId?: string;
  threadId?: string | null;
  local?: (accepted: boolean) => void;
}
export interface Activity {
  id: string;
  kind: string;
  title: string;
  status: string;
  risk?: string;
}
export interface ActivityGroup {
  started: number;
  finished?: number;
  items: Activity[];
}
