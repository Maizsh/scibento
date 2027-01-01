export const tools = {
  agent: "内置 Agent",
  codex: "Codex",
  agy: "Antigravity",
} as const;

export type AgentTool = keyof typeof tools;
export type CliProvider = Exclude<AgentTool, "agent">;

export interface ToolPage {
  active: AgentTool;
  terminals: { provider: CliProvider; running: boolean }[];
}

export function selectTool(pages: Map<string, ToolPage>, key: string, tool: AgentTool) {
  if (!pages.has(key)) pages.set(key, { active: "agent", terminals: [] });
  const page = pages.get(key)!;
  page.active = tool;
  if (tool !== "agent" && !page.terminals.some((item) => item.provider === tool)) {
    page.terminals.push({ provider: tool, running: false });
  }
}
