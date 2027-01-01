<div align="center">

# SciBento

**面向科研写作者的本地 LaTeX 论文工作台，集文献阅读、实验素材整理与 AI Agent 协作于一体。**

![Tauri](https://img.shields.io/badge/Tauri-2-24C8D8.svg)
![Vue](https://img.shields.io/badge/Vue-3.5-4FC08D.svg)
![Rust](https://img.shields.io/badge/Rust-2024-DEA584.svg)
![TypeScript](https://img.shields.io/badge/TypeScript-6.0-3178C6.svg)
![License](https://img.shields.io/badge/license-MIT-green.svg)

![GitHub stars](https://img.shields.io/github/stars/Maizsh/scibento?style=social)

[快速开始](#-快速开始) · [核心功能](#-核心功能) · [使用与开发参考](docs/reference.md) · [Agent 权限说明](docs/agent-capabilities.md)

---

<blockquote>
  <em><strong>读文献、理数据、写论文，让科研写作回归专注，让 AI 协作安全可控。</strong></em>
</blockquote>

<img src="docs/screenshots/home.png" alt="SciBento 我的论文首页，展示继续写作入口和按最近编辑时间排列的论文">

</div>

## ✨ 核心功能

### 📝 本地 LaTeX 论文工作台

直接打开已有的本地 LaTeX 工程，源文件保留在原目录中不搬移；也支持从**中文期刊（`ctexart`）**、**英文期刊（`article`）**、**学位论文**模板新建，或通过 `.texproj.zip` 导入与导出工程。

- **跨文件论文大纲**：即便论文拆分在十几个 `.tex` 章节文件中，仍可从「我的论文」一键继续写作、沿大纲跨文件跳转，编辑章节时默认编译整篇主文件。
- **现代源码编辑**：基于 CodeMirror 6，支持 `.tex/.bib` 语法高亮、自动保存、错误跳转，以及 `\cite{}` 文献键、`\ref{}` 标签、`\includegraphics{}` 项目资源补全。
- **智能引用重构**：重命名、移动或删除 `.tex/.bib`、图片及文件夹时，自动同步更新工程内的 `\input`、`\include`、`\subfile`、`\includegraphics`、`\bibliography` 和 `\addbibresource` 引用。
- **内置编译与双向预览**：通过内置 Tectonic 编译器（`--untrusted` 沙箱，关闭 shell escape）与 PDF.js 提供即时预览与 **SyncTeX 双向定位**；支持图片拖拽/粘贴插入与 SHA-256 去重，导出 PDF 前自动复核文件与编译产物一致性。

<img src="docs/screenshots/edit.png" alt="SciBento 写作界面，左侧为跨文件论文大纲，中间是 LaTeX 源码，右侧为 PDF 预览区">

### 📚 文献库与素材管理

在同一桌面工作区内串联文献阅读、实验素材与论文正文，减少跨软件切换：

- **内置 PDF 文献阅读器**：基于 PDF.js，支持缩放、目录、图表标题、全文检索（SQLite FTS5）、划词翻译、高亮、阅读进度记忆与页码引用；选中原文点「解释」或「问 AI」即可带页码填入当前页 Agent 草稿。
- **一键插入引用**：在「文献库」核对原文后可直接向目标论文插入引用——已有 BibTeX 条目通过引用键插入，新条目先写入标题与引用键到 `references.bib`（作者、年份等字段可随后补全）。
- **素材与科研项目管理**：从「素材库」把新图插入正文或将实验 CSV 添加到论文工程，原始实验文件保留在原处；支持科研项目索引、AI 辅助资源整理与科研成果版本追溯。

### 🤖 页面级 AI Agent 与改稿审阅

选中结果段落、打开右上角 **Agent** 侧栏并附上对应数据文件，即可让 Agent 协助润色文字、核对实验数字或推荐引用：

> 请把这段话中的 F1 分数与 results.csv 逐项核对。列出不一致的数字、对应的数据行和建议改法。先不要修改文件。

- **按页面隔离会话**：每个论文与页面保留独立对话上下文、草稿与引用。切换到另一篇论文讨论新问题后，切回原页面仍可继续之前的对话。
- **工作副本改稿审阅**：写作页中的 Agent 在临时论文副本内修改文件，在「审阅修改」查看差异后整组应用或放弃；若原稿已被外部修改，应用会自动中止以避免覆盖。
- **PDF 划词改稿与编译修复**：支持直接在 PDF 预览中划词提出修改要求；编译报错时可在诊断面板点击「Codex 修复」，由 Rust 预校验修改方案后一次性应用并重新编译。

<img src="docs/screenshots/agent.png" alt="SciBento 论文右侧的 Agent 侧栏，提供润色、数据核对和文献推荐入口">

*以上截图使用示例论文和数据。*

#### Agent 权限与安全边界

| 模式 | Codex 沙箱 | 审批策略 | 审核方式 |
| --- | --- | --- | --- |
| **请求批准** | `read-only` | `on-request` | 人工在对话中批准 |
| **帮我批准（默认）** | `workspace-write` | `on-request` | Codex 自动风险审核 |
| **完全访问** | `danger-full-access` | `never` | 无人工审批（受系统权限约束） |

- 内置 Agent 使用隔离的 `CODEX_HOME`（`<app_data_dir>/codex_home`），不读写系统 `~/.codex`；应用退出时自动终止子进程树。
- 科研 MCP（`--research-mcp`）提供项目上下文、资源检索/读取、成果登记与库管理等工具，并在服务端校验项目归属、任务与文件版本。
- 完全访问模式允许 Agent 操作副本之外的文件，改稿版本记录仅覆盖副本内受支持的文件。完整策略见 [Agent 权限说明](docs/agent-capabilities.md)。

### 💻 并行运行内置 Agent、Codex 与 Antigravity CLI

桌面端每个页面的侧栏顶部均可自由切换 **「内置 Agent」**、**「Codex」** 与 **「Antigravity」** 三个工作入口：

- **独立目录与后台运行**：两个原生 CLI 可分别选择工作目录、启动和停止。切换工具或收起侧栏时，已启动的任务会继续在后台运行；顶栏状态圆点指示内置 Agent 正在执行，或对应 CLI 进程仍在运行（含等待输入）。关闭页面会结束该页面的终端。
- **原生 CLI 集成**：请单独安装所需的 CLI。首次使用 [Antigravity CLI](https://antigravity.google/docs/getting-started/?app=antigravity&tab=cli) 时，按终端提示完成登录并确认目录信任。SciBento 会从 `PATH` 查找 `agy`，同时检查 Windows 的 `%LOCALAPPDATA%\agy\bin\agy.exe` 或 macOS/Linux 的 `~/.local/bin/agy`。
- **权限与并发提示**：原生 CLI 使用本机账号与权限，可直接修改文件且不经过 SciBento 的改稿审阅；内置 Agent 仍使用 Codex。并行工作时请避免多个工具同时修改同一文件。

### 🕒 版本历史与恢复保障

- **章节快照**：在「版本历史」中手动保存当前 `.tex` 章节快照，随时对比差异与恢复（恢复前自动备份当前磁盘文件）。
- **Agent 修改回滚**：在「版本历史 → Agent 修改记录」中可整组撤销或重新应用 Agent 的改稿记录。
- **草稿保护**：编辑过程中的临时草稿保存在本机存储中，再次打开文件时若检测到与磁盘内容不一致可选择恢复。

## 🛠️ 技术栈

| 层级 | 技术 |
| --- | --- |
| **桌面框架** | Tauri 2、Rust（Edition 2024） |
| **前端界面** | Vue 3、TypeScript、Vite 8、Tailwind CSS 4、Reka UI（shadcn-vue） |
| **源码与终端** | CodeMirror 6、xterm.js、portable-pty |
| **排版与阅读** | Tectonic（LaTeX）、PDF.js、SyncTeX |
| **本地索引** | SQLite（rusqlite + FTS5） |
| **AI 与 Sidecar** | Codex（`app-server` JSON-RPC）、Research MCP、uv、Antigravity CLI |

## 🚀 快速开始

### 1. 准备开发环境

确保本机已安装以下依赖：

- Node.js 与 npm
- Rust stable 工具链
- 当前操作系统的 [Tauri 2 平台开发依赖](https://v2.tauri.app/start/prerequisites/)

### 2. 放置 Sidecar 二进制文件

参考 [src-tauri/binaries/README.md](src-tauri/binaries/README.md)，将对应平台目标三元组的可执行文件放入 `src-tauri/binaries/`（Windows 需带 `.exe` 后缀）：

- `codex-<target-triple>`
- `codex-code-mode-host-<target-triple>`（须与 `codex` 来自同一版本、同一架构的发行包）
- `tectonic-<target-triple>`
- `uv-<target-triple>`

### 3. 安装依赖并启动桌面应用

```sh
npm ci
npm run desktop
```

### 4. 开始写作与模型配置

- 启动后，在「我的论文」中选择 **打开论文**，或从 **中文期刊 / 英文期刊 / 学位论文** 三种模板创建一篇新论文。
- 写作与阅读无需配置模型。如需使用内置 Agent、翻译或论文问答，可在应用设置中通过 ChatGPT 登录，或填写 OpenAI 兼容服务的 Base URL 和 API Key。

## ⚠️ 使用须知

- **开发状态**：SciBento 目前处于早期开发阶段。直接打开本地工程后编辑会写回原文件；章节快照与 Agent 修改记录保存在本机应用数据目录，不随工程 ZIP 导出。**请务必为重要论文另做独立备份。**
- **本地与联网**：首次编译时 Tectonic 可能联网按需下载缺少的宏包并缓存到本地；缓存齐备后可开启离线编译。
- **数据范围**：使用 Agent、翻译或论文问答时，相关文本和文件内容会发送给所配置的模型服务。处理未发表成果前，请先确认资料使用范围。

## 🧪 开发与测试

| 命令 | 用途 |
| --- | --- |
| `npm run build` | 检查前端 Vue / TypeScript 类型并构建 |
| `node --experimental-strip-types --test tests/*.test.mjs` | 运行前端逻辑测试（需支持 TypeScript 类型剥离的 Node.js） |
| `cargo test --manifest-path src-tauri/Cargo.toml` | 运行 Rust 单元测试（需先放置 Sidecar 二进制） |
| `cargo fmt --manifest-path src-tauri/Cargo.toml -- --check` | 检查 Rust 代码格式 |
| `npm run desktop:build` | 构建不含安装包的桌面调试版可执行文件 |

更多快捷键、数据目录结构、工程导入导出规则与详细架构说明，请参阅 [使用与开发参考](docs/reference.md) 与 [Agent 权限说明](docs/agent-capabilities.md)。

## 🤝 如何贡献

欢迎通过 Issue 反馈问题、提出功能建议，或直接提交 Pull Request 参与改进。开始开发前，请先阅读仓库指南 [AGENTS.md](AGENTS.md) 与 [使用与开发参考](docs/reference.md)，了解目录约定、代码规范与检查命令。

## ❤️ 贡献者

感谢所有为 SciBento 做出贡献的开发者！

[![Contributors](https://contrib.rocks/image?repo=Maizsh/scibento)](https://github.com/Maizsh/scibento/graphs/contributors)

## 📄 许可证

SciBento 基于 [MIT 许可证](LICENSE) 开源。
