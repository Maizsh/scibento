import type { Tab } from "./useWorkspaceTabs";

// A tab is disposable. Documents publish their persistent ID after loading.
export function pageKey(t: Tab): string {
  if (t.kind === "home") return "home";
  if (t.kind === "library") return t.project ? "project:" + t.project : t.id;
  const target = t.external
    ? "id:" + t.external
    : t.asset
      ? "asset:" + t.asset
      : t.path
        ? "path:" + t.path
        : "start";
  return JSON.stringify([t.kind, t.project || "", target]);
}

export function isResolvingDocument(before: Tab, after: Tab) {
  return (
    before.id === after.id &&
    before.kind === after.kind &&
    ["writing", "slides", "paper"].includes(before.kind) &&
    !before.external &&
    !!after.external &&
    !!(before.path || before.asset)
  );
}

export function approvalOwner(
  workspace: string | null | undefined,
  tabs: Tab[],
) {
  if (!workspace) return;
  return tabs.find((t) => {
    const id = t.external;
    if (!id) return false;
    if (t.kind === "paper") return workspace === "paper-" + id.slice(0, 24);
    if (t.kind === "writing")
      return (
        workspace === "latex-chat-" + id.slice(0, 44) ||
        workspace === "latex-edit-" + id.slice(0, 40) ||
        workspace === "latex-compile-fix-" + id.slice(0, 32)
      );
    return (
      t.kind === "slides" &&
      (workspace === "presentation-edit-" + id.slice(0, 36) ||
        workspace === "presentation-pptx-edit-" + id.slice(0, 32))
    );
  });
}

export function sessionForPage<
  T extends { id: string; page: Tab; archived?: boolean },
>(sessions: T[], key: string, preferred?: string) {
  const candidates = sessions.filter(
    (s) => !s.archived && pageKey(s.page) === key,
  );
  return candidates.find((s) => s.id === preferred) ?? candidates[0];
}
