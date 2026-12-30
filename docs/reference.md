# SciBento 使用与开发参考

SciBento 是基于 Tauri 2、Vue 3 和 TypeScript 的本地论文写作应用。进程、隔离目录、JSON-RPC 与审批策略由 Rust 管理。

## 论文导航

- 在「我的论文」继续上次编辑，或单击论文进入编辑器。可新建中文期刊、英文期刊和学位论文，也可打开 TeX 文件、本地工程目录或导入 ZIP。
- 在「文献库」阅读 PDF 或选择目标论文插入引用。新引用需要确认 BibTeX 键和标题，写入目标工程已有的 references.bib。作者、年份等信息需要补全。
- 在「素材库」选择图片或数据并添加到论文。通过「素材库 → ⋯ → 旧版资料库」访问原有资料。原项目也可通过全局搜索进入。
- 右上角的 Agent 侧栏按页面保留会话。写作时点选建议可将任务和选中段落填入输入框，确认后再发送。
- 在资源库用 ⌘ 或 Ctrl 点选多项，Shift 连选，空格预览。将文件拖入资源库会创建副本。同名文件不会被覆盖。拖动资源经过已打开的 Agent 或 LaTeX 标签，可继续拖到对话区或编辑器中。LaTeX 沿用原有插图及附件格式限制。
- 文献库按阅读页码显示进度，到达末页时标作已读。最近访问记录、标签、侧栏尺寸、阅读页码和编辑位置保存在本机。启动时先显示「我的论文」，选择标签后加载文档。
- 右键标签可以固定、取消固定或关闭其他标签。打开 Agent 侧栏后，点击展开按钮可在完整会话视图继续工作。

| 操作 | macOS 快捷键（其他平台用 Ctrl 替代 ⌘） |
| --- | --- |
| 搜索资源、项目、会话、成果和操作 | ⌘ K 或 ⌘ T |
| 打开搜索结果或引用资源和成果 | Enter 或 ⌘ Enter |
| 新建论文 | ⌘ N |
| 打开 PDF 或 TeX | ⌘ O |
| 切换导航栏、Agent 侧栏 | ⌘ B、⌘ Shift A |
| 切换标签、关闭标签 | ⌘ 1–9、⌘ W |
| 后退、前进 | ⌘ [、⌘ ] |
| 阅读或写作时切换专注模式 | ⌘ Shift F |
| 打开设置 | ⌘ , |

## 桌面运行

```powershell
npm ci
npm run desktop
```

构建可独立运行的调试版桌面程序：

```powershell
npm run desktop:build
```

Windows 可执行文件生成在：

```text
src-tauri/target/debug/scibento.exe
```

只检查界面构建：

```powershell
npm run build
```

只检查 Rust（需要 Rust stable 与 Tauri 平台依赖）：

```powershell
cargo fmt --manifest-path src-tauri/Cargo.toml -- --check
cargo test --manifest-path src-tauri/Cargo.toml
```

Tauri 的构建脚本会校验 `externalBin` 对应的平台文件，因此运行 Rust 测试前也需要先完成下一节的 Sidecar 放置。

## 界面与字体

- 窗口使用 `decorations: false`，由前端绘制 36px 顶栏和 Windows 最小化、最大化/还原、关闭按钮。
- 组件样式基于 shadcn-vue（Reka UI + Tailwind CSS，neutral 暗色主题），图标统一来自 `lucide-vue-next`，全局线宽为 `1.5`。
- 英文使用本地打包的 Inter 4.1（SIL Open Font License 1.1），中文使用本地打包的 HarmonyOS Sans SC。
- 字体许可文件位于 `src/assets/fonts/`，并随应用复制到 `public/licenses/`。HarmonyOS Sans Fonts © Huawei Device Co., Ltd.；Inter © The Inter Project Authors。
- 论文写作界面使用 Tectonic 0.15.0（MIT）作为内置 LaTeX 编译器，sidecar 许可文件位于 `src-tauri/binaries/tectonic-LICENSE.txt`。

## Sidecar 二进制

`src-tauri/tauri.conf.json` 已配置：

- `bundle.externalBin`: `binaries/codex`、`binaries/codex-code-mode-host`、`binaries/tectonic`、`binaries/uv`
- `bundle.resources`: `templates/*`、`skills/**/*`

运行或打包前，把对应目标三元组的可执行文件放进 `src-tauri/binaries/`。例如 Windows x64 使用：

```text
src-tauri/binaries/codex-x86_64-pc-windows-msvc.exe
src-tauri/binaries/codex-code-mode-host-x86_64-pc-windows-msvc.exe
src-tauri/binaries/tectonic-x86_64-pc-windows-msvc.exe
src-tauri/binaries/uv-x86_64-pc-windows-msvc.exe
```

Codex 和 codex-code-mode-host 必须取自同一版本、同一架构的官方安装包。Linux 与 macOS 使用同一命名规则，不带 `.exe`。Tauri 会在打包时按目标三元组解析这些文件。Rust 侧调用 `sidecar("codex")`，不带 `binaries/` 前缀。

## 科研项目与资源库

- 在侧栏「科研项目」旁点击加号，填写名称即可在 `~/SciBento Projects` 下新建同名文件夹。也可自选父目录或绑定已有文件夹。编辑项目时可以归档，在全局资源库底部恢复。归档不删除原文件。目录索引跳过符号链接、隐藏项、常见构建目录和部分密钥格式。请仅绑定适合科研检索的目录，文件名过滤不能识别所有敏感文件。
- 「项目文件」按目录分页浏览，也可在当前目录递归搜索。普通源码、配置文件和界面素材默认不出现在资源库。常见工程清单和大型源码目录会生成程序项目摘要，双击可浏览成员。项目文件可单独收录、移出、忽略或直接引用。移出后仍能在项目中检索，忽略后不再列出。忽略项在「资源 → 整理 → 收录规则」恢复。扫描也遵守项目中的 `.gitignore`。
- 在项目的「资源」页或全局资源库打开「整理」。在全局对话中输入 `/整理 收录实验绘图脚本，标注数据版本` 可预填要求。默认使用本地快速检查，每批最多 500 项，比较内容时限制单个文件 16 MiB、每批 128 MiB。智能模式每批向已配置的模型提供最多 60 个候选的相对路径、类型、大小、摘要和整理要求。深度模式另附前 20 项中的文本开头，每项最多 700 字节。模型需要可用的登录或服务配置。
- 每个项目保留一批待审建议。勾选应用后本批结束，展示名、整理标签、关联与收录状态只写入本机数据库。「历史」可依次撤销。按项目和模式记录已检查文件的修改时间，输入新要求或勾选重新分析可复查。重复和关联检查限于同批候选，版本与关系需人工核实。全局默认和项目独立规则支持自动精选、仅手动、全部文件，以及按类型和路径排除。
- 项目概览按类型统计资源，列出最近修改。资源库提供列表、网格、按目录分组、收藏、标签和跨项目关联。关联会让目标项目的 Agent 获得检索权限。导入副本会复制一个文件到应用数据目录的 `library/managed` 或项目根目录，重名不覆盖。
- 使用 Cmd/Ctrl + K 搜索全部资源。应用在 `research.sqlite3` 保存本地索引。PDF.js 在后台处理不超过 32 MiB 的 PDF，最多索引 50 万字符，不做 OCR。文本、代码及 CSV 等索引前 256 KiB。大型文件、其他二进制格式可按名称、路径、类型和标签检索。文件移动或重命名后可能视为新资源。
- 使用 Cmd/Ctrl + Shift + A 或右上角 Agent 打开当前工作对象的对话。侧栏开关、最近会话和历史按工作对象隔离。同一 LaTeX 工程的章节共享会话。侧栏右上角可以新建或查找历史会话。收起侧栏、切换页面或关闭标签不会停止任务。项目根目录是新会话的起点。要从程序子目录开始，可在程序资源详情选择「在此目录新建对话」。
- 在「项目文件」和「资源」中单击文件查看详情，双击在工作区打开。选择「交给 Agent」、拖入文件或输入 @ 可在草稿中提及资源，每轮最多 12 个。删除提及不会删除原件。
- 提及用于指出任务重点，Agent 仍可检索项目中的其他材料。项目会话使用原路径。跨项目材料会在发送前确认，完全访问模式除外。历史成果复用保留独立目录与副本。
- 输入框只显示一个审批模式。新会话默认「帮我批准」。工具执行记录独立滚动，结束后折叠。等待人工决定时，在对应会话里选择允许或拒绝。详见[会话和权限](agent-capabilities.md)。
- 科研 MCP 通过同一可执行文件的 `--research-mcp` 模式提供 `get_project_context`、`search_resources`、`read_resource`、`list_project_files`、`manage_resources`、`update_library`、`inspect_artifact`、`list_artifacts`、`register_artifact` 和 `get_history`。当前会话可查询最近 8 次任务。项目说明、检索结果和引用内容可能发送给所选模型。隔离会话另有 `edit_resource`，它可按版本替换用户指定的原件文本，受原生工具审批、项目归属和版本校验约束。
- “合并程序资源”默认按项目进行逻辑归并。Agent 用 `manage_resources` 指定一个主程序和成员 ID。项目列表展示主程序，在详情中可展开成员，搜索仍能找到子程序。要求“拆分主程序的成员”可撤销归并。归并不移动文件，不修改源码，不影响全局列表。需要改动程序逻辑时请明确说明要合并源码。

## 科研成果与任务记录

从成果详情选择「交给 Agent 修改」可基于已有版本创建新版本。修改时，已登记为依赖的脚本保留在版本内，单独声明为输出的代码仍可独立登记。成果文件较多时默认显示输出、声明的脚本和数据、已变化或未快照的材料，点击「展开其余关联文件」可查看完整列表。

在资源库或项目内打开「科研成果」和「任务记录」。项目目录模式在任务前后比较受支持文件的大小和修改时间，按需计算内容哈希并保存快照。大小和修改时间均未改变的外部改动可能无法识别。源码变更记入任务，显式登记后才生成独立代码成果。隔离工作区比较文件的 SHA-256。普通目录模式也会扫描所选目录的子目录，目录较大时可能增加等待时间。专用论文问答、编辑修复不经过该任务入口。

- 每轮成功任务自动保存新增或修改的文件，按同一会话中的相对路径归组，同名图片格式合并。归档不会删除快照。多个进程同时修改同一个工作目录时也可能被记录，建议使用独立工作区。
- MCP 的 `register_artifact` 可提交相对路径、说明和参数。只有经本轮文件变化校验的输出才会按声明登记。无有效声明时按任务标记相关文件，不证明脚本实际读取了该数据。通过 `read_resource` 读取的内容记录为摘录。
- 点击成果卡片选择历史版本、预览材料、跳回原会话或导出 ZIP。通过 @ 选择完整成果，或使用「交给 Agent 修改」。明确修改时，只有一个同类输出组才会自动接续指定成果。历史聊天恢复为本地记录，继续提问会新建模型线程，需要的文件可再次引用。
- 项目来源按指纹检查。超过 100 MiB 的外部输入依赖原件，原件丢失或发生变化时不再用新文件替代旧版本。其余快照在应用数据目录的 `objects/` 按内容去重。聊天、任务描述、执行命令和来源信息存储在本机 SQLite 中，可能含敏感信息。导出前请核对材料范围。材料包包含材料、说明和清单，不包含完整运行环境，未自动验证复现。

## Agent 引擎

设置中的「Agent 引擎」指定新会话首次发起任务和独立任务使用的运行时。主对话、论文问答、翻译和 LaTeX 共用 Rust 的 `AgentRouter`。默认选择保存在应用数据目录的 `agent-runtime.json`。现有线程和审批按原引擎分发。线程失效后重新创建的会话按新的默认引擎分发。

目前仅注册 Codex。DSH 尚未接入。后续适配器需实现 `agent/runtime.rs` 的 `AgentRuntime`，为线程、审批及其事件统一添加 `dsh:` 前缀，并在 `AgentRouter::new` 中注册。注册前需要验证权限、流式事件、结构化输出及退出清理。

## 桥接边界

- 常驻进程：`codex app-server`，JSON-RPC 2.0 over newline-delimited stdio。
- 握手顺序：`initialize` 响应 → `initialized` 通知 → `thread/start` → `turn/start` → 持续处理通知直至 `turn/completed`。
- 消费 `item/agentMessage/delta` 并通过 `turn:delta` 实时推送；Codex 会话和论文写作对话都会边生成边显示，最终完成时再用完整结果校准。
- 科研会话用项目或程序目录作为原生 `thread/start` 的 `cwd`，传递项目说明和所选资源。审批模式按会话生效，启动应用后恢复默认值。阅读页问答使用右上角 Agent 的审批设置。翻译和编辑修复保留各自的权限配置。
- `CODEX_HOME` 固定为 `<app_data_dir>/codex_home`，不会读写系统 `~/.codex`。
- 会话目录为 `<app_data_dir>/workspaces/<workspace_id>/`，只创建空工作目录，不预置工作流文件。
- 应用收到 `RunEvent::Exit` 时终止 Codex 进程树；sidecar 启用进程组/Windows Job Object。

全局 Agent 通过 [Codex 桥接层](../src-tauri/src/agent/codex.rs) 在建线程和每轮启动时发送原生权限参数。Codex 处理沙箱与自动审核。人工请求经 `turn:approval_needed` 送达会话，用户选择通过 `respond_approval` 回传。专用入口保留原来的兼容处理。

## 读论文

阅读页使用 PDF.js 渲染本地 PDF，右上角 Agent 使用当前文献的检索上下文。

- 支持缩放、页码跳转、全文搜索、目录、图表标题、划词翻译、高亮和页码引用。
- 选中原文后点「解释」或「问 AI」可将页码和选文填入当前页面的 Agent 草稿。确认后发送。
- 导入的 PDF 按 SHA-256 去重并保存到 `<app_data_dir>/papers/<doc_id>/`。
- 提取文本写入本地 SQLite FTS5 索引；完整原文同时保存为 `paper.md`。
- 中短篇论文直接注入全文；超长论文使用完整索引、目录、命中原文和工作区 `paper.md`。
- 单词优先使用本地学术词表；句子翻译和论文问答使用隔离的 Codex 会话，并缓存翻译结果。

由于 `CODEX_HOME` 与系统 `~/.codex` 隔离，首次使用问答或句子翻译前需要在隔离目录完成登录：

```powershell
$env:CODEX_HOME = "$env:APPDATA\com.scibento.desktop\codex_home"
codex login
```

## 论文写作

- 移动本地工程后，点「我的论文」中标为不可用的论文，再选择新位置的主文件。重新定位沿用原工程 ID 和历史，清除旧的预览缓存。
- 编辑时临时草稿保存在本机 WebView 存储。再次打开同一文件时，可选择恢复与磁盘内容不同的草稿。草稿恢复前会保存当前磁盘版本。存储配额耗尽或清除应用数据会影响恢复。
- 右上角 Agent 使用临时论文副本，引用的资料单独提供。副本涵盖支持导入的普通论文文件，跳过隐藏项、链接、依赖目录、构建目录和根目录的内部 project.json。每次最多 2000 个文件、合计 200 MB、单文件 100 MB。每轮以已保存的论文为准，想在一组修改上继续改稿时请先应用该组。
- 「版本历史 → Agent 修改记录」可查看文件差异、整组应用、放弃、撤销和重新应用。发生中断时可从这里恢复。操作遇到文件冲突会停止。版本保留在应用数据目录的 paper_reviews 中。直接修改原稿的外部程序、MCP 资源操作及副本外的文件均不在此记录中。
- 编译后在 PDF 工具栏导出。导出前重新核对主文件及受支持的工程内容，未在工程内的依赖与环境变化需要自行重新编译。
- 将 ZIP 保存到工程外。导出跳过隐藏项、构建目录和部分依赖目录，遇到不支持回导的普通附件或链接会报错。ZIP 最多 2000 项（含项目元数据），并非整个目录的完整备份。

“论文写作”路由使用 Tectonic sidecar 编译 LaTeX，并在应用内使用 PDF.js 预览结果：

- 一级界面是论文项目首页：可选择已有项目、把任意本地 LaTeX 文件夹直接作为项目打开，或在用户选择的父目录中创建同名文件夹作为新项目；进入项目后才展示写作工作区，并可随时返回项目首页。
- 项目保存在 `<app_data_dir>/latex_projects/<project_id>/`，包含 `main.tex`、`sections/`、`references.bib`、`figures/` 和内部 `.build/` 目录。
- 本地文件夹项目采用绑定方式：文件仍留在用户选择的目录，应用只保存项目元数据与打开记录，不会搬移原目录。
- 左侧可切换论文大纲、文献、素材和工程文件。大纲按主文件和静态引用的章节排列。点击标题可跨文件定位。
- 在「版本历史」手动保存当前源文件、比较差异和恢复。恢复前会备份当前文件。版本保存在应用数据目录的 chapter_versions 中，不随论文 ZIP 导出。
- 编辑器基于 CodeMirror 6，支持 `.tex/.bib` 高亮、自动保存、错误跳转和 LaTeX 补全。
- 文件树支持文件搜索、全部展开/折叠、排序切换、隐藏不支持文件、多选、批量删除、复制/剪切/粘贴、拖拽移动、右键菜单、重命名冲突预检和资源导入。
- 重命名、移动或删除 `.tex/.bib`、图片文件及文件夹时，会同步更新项目内 `\input`、`\include`、`\subfile`、`\includegraphics`、`\bibliography` 和 `\addbibresource` 引用；主文件及其所在目录受到保护。
- PNG、JPG 与 PDF 资源可在写作区直接预览，EPS 保留完整导入与引用能力。
- 图片支持工具栏一键插入、从 Windows 资源管理器或文件树拖入编辑器、剪贴板截图粘贴；预览面板可设置宽度、居中/通栏排版、图注和标签，并生成或复制标准 `figure` LaTeX 代码。
- 项目文件树支持拖入任意类型文件；图片、PDF 仍进入 `figures/` 并可插入，EPS 进入 `figures/` 预览，其他文件按目标目录保存。拖到编辑器时，可插入图片继续插入，其他类型只导入项目。
- 图片导入与粘贴按 SHA-256 自动去重，校验 PNG/JPG/PDF 文件签名并显示像素尺寸、文件大小和引用次数；EPS 会提示先转换为 PDF 或 PNG。
- 编辑器支持 `\cite{}` 文献键、`\ref{}` 标签和 `\includegraphics{}` 项目资源补全。
- 项目可导出和导入 `.texproj.zip` 压缩包，自动排除 `.build` 编译产物并保留完整源码与资源。
- 编译默认按需下载缺失的 TeX 宏包并缓存到 `<app_data_dir>/cache/tectonic`；之后的编译可离线完成。在右上角「更多操作」中可选「仅使用离线宏包」，此时只使用已缓存宏包。
- Tectonic 以 `--untrusted` 运行，关闭 shell escape；文件访问限制在项目目录内，编译超时或切换离开页面时会停止进程。
- 内置中文 `ctexart`（Fandol 字体）与英文 `article` 模板，支持 BibTeX 和结构化编译诊断。
- 支持 SyncTeX 双向定位：工具栏定位或 `Ctrl+Shift+L`、双击源码行号、`Ctrl+双击` 源码正文可跳到 PDF；双击 PDF 页面可反向打开对应 `.tex` 文件与源码行。
- 支持在 PDF 中划词并提出修改要求，由隔离的 Codex 会话生成替换后的源码内容；界面只显示修改结果，可编辑后应用或拒绝，源码在生成期间发生变化时会拒绝覆盖。
- 编译失败时可在诊断面板点击“Codex 修复”，把结构化诊断、日志末尾和项目源码交给内置 Codex 分析；模型只返回 JSON 修改方案，Rust 预校验全部文件与行范围后一次性应用并自动重新编译。
- 默认编译工程主文件，切到章节不会改变编译入口。

## 旧版演示工程

当前版本已停用演示编辑器。原有演示工程仍保存在应用数据目录的 presentation_projects 下。可用系统应用打开原有 PPTX。

<details>
<summary>旧版本功能与文件格式记录</summary>

- 新建项目继续使用 Slidev 官方 Markdown 解析器读取 `slides.md`，支持 16:9 演示幻灯片和 1:1 学术海报模板。
- 导入的 `.pptx` 使用独立的原生 PPTX 项目模式：项目保留 `source.pptx`，通过内置 `uv` 与 `python-pptx` 提取幻灯片尺寸、元素坐标、层级、文本、图片、表格和基础样式到 `pptx-model.json`，不再转换为 Slidev Markdown。
- 原生 PPTX 预览按元素在源文件中的绝对坐标渲染，支持分组元素展开、文字框内边距与换行、段落/字号/粗体/颜色、图片、表格和图表占位，并提供真实幻灯片缩略图。
- 演示项目保存在 `<app_data_dir>/presentation_projects/<project_id>/`；Slidev 项目包含 `slides.md` 与 `assets/`，原生 PPTX 项目包含 `source.pptx`、`pptx-model.json` 与 `assets/`。
- 工作区由可拖动换位、可调宽的“评论与消息”和“幻灯片”两个窗口组成；点击元素后添加的评论会绑定该元素，不选择元素也可以直接向 Codex 发送针对整份演示文稿的消息。
- 原生 PPTX 项目提交评论时，只把评论指向的目标元素交给内置 Codex。Codex 返回结构化修改，Rust 校验元素、坐标范围、颜色与可修改字段后，由 `python-pptx` 写回目标 shape、刷新模型和预览；无法安全应用的修改不会标记为完成。
- 未选择元素的消息会附带完整 `pptx-model.json` 上下文；Codex 可以返回修改，也可以只回复说明，界面会保留回复内容。
- Slidev 项目继续支持预览并应用 Codex 生成的完整 Markdown；Slidev 与原生 PPTX 项目都可导出 `.pptx`，原生项目导出当前 `source.pptx`。

</details>
