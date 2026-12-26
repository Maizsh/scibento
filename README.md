# SciBento

Tauri 2 + Vue 3 + TypeScript 桌面软件。应用以原生桌面窗口运行，界面包含会话侧栏、任务运行区、审批/会话检查器和状态栏。所有 Codex 进程、隔离目录、JSON-RPC 与审批策略都位于 Rust 侧，界面层不直接调用 Shell。

## 桌面运行

```powershell
npm install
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

- `bundle.externalBin`: `binaries/codex`、`binaries/uv`
- `bundle.resources`: `templates/*`、`skills/**/*`

运行或打包前，把对应目标三元组的可执行文件放进 `src-tauri/binaries/`。例如 Windows x64 使用：

```text
src-tauri/binaries/codex-x86_64-pc-windows-msvc.exe
src-tauri/binaries/uv-x86_64-pc-windows-msvc.exe
```

Linux 与 macOS 使用同一命名规则，不带 `.exe`。Tauri 会在打包时按目标三元组解析这些文件。Rust 侧调用 `sidecar("codex")`，不带 `binaries/` 前缀。

## 桥接边界

- 常驻进程：`codex app-server`，JSON-RPC 2.0 over newline-delimited stdio。
- 握手顺序：`initialize` 响应 → `initialized` 通知 → `thread/start` → `turn/start` → 持续处理通知直至 `turn/completed`。
- 消费 `item/agentMessage/delta` 并通过 `turn:delta` 实时推送；Codex 会话和论文写作对话都会边生成边显示，最终完成时再用完整结果校准。
- Codex 路由保留欢迎页、上下文栏、项目选择、权限选择、会话菜单和输入框；选择项目目录后会作为原生 `thread/start` 的 `cwd`。用户原始输入直接发送，不拼接任务 Prompt、不注入 `AGENTS.md`。权限默认跟随 Codex 自身配置，也可全局选择原生 `:read-only`、`:workspace`、`:danger-full-access` 配置，映射到协议的 `approvalPolicy`、`sandbox` 与 `sandboxPolicy`；论文问答、划词修改、翻译和编译修复共用这份全局权限。完全访问模式由桥接层自动放行服务端审批请求。
- `CODEX_HOME` 固定为 `<app_data_dir>/codex_home`，不会读写系统 `~/.codex`。
- 会话目录为 `<app_data_dir>/workspaces/<workspace_id>/`，只创建空工作目录，不预置工作流文件。
- 应用收到 `RunEvent::Exit` 时终止 Codex 进程树；sidecar 启用进程组/Windows Job Object。

审批由 [`src-tauri/src/codex_bridge.rs`](src-tauri/src/codex_bridge.rs) 统一处理：

- 工作目录内、可验证的只读命令和只读权限请求自动返回放行。
- 工作目录内包含明确绘图代码的 `uv run python` 命令自动返回放行。
- 文件修改、越界路径、网络访问、写 StdIn、人工 checkpoint 及其他操作发出 `turn:approval_needed`，等待 Rust 侧 `respond_approval(request_id, approved)`。

## 读论文

“读论文”工作区使用 PDF.js 渲染本地 PDF，左侧为论文问答，右侧为阅读器：

- 支持缩放、页码跳转、全文搜索、目录、图表标题、划词翻译、高亮和页码引用。
- 论文对话与 PDF 阅读器是独立窗口组件，由通用 `WindowWorkspace` 管理；拖动标题栏手柄可换位，方向键可辅助换位，拖动分隔线可调宽，双击分隔线复位，布局保存在本地。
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

“论文写作”路由使用 Tectonic sidecar 编译 LaTeX，并在应用内使用 PDF.js 预览结果：

- 一级界面是论文项目首页：可选择已有项目、把任意本地 LaTeX 文件夹直接作为项目打开，或在用户选择的父目录中创建同名文件夹作为新项目；进入项目后才展示写作工作区，并可随时返回项目首页。
- 项目保存在 `<app_data_dir>/latex_projects/<project_id>/`，包含 `main.tex`、`sections/`、`references.bib`、`figures/` 和内部 `.build/` 目录。
- 本地文件夹项目采用绑定方式：文件仍留在用户选择的目录，应用只保存项目元数据与打开记录，不会搬移原目录。
- 编辑器、编译预览和论文写作对话是三个独立窗口组件，由 `WindowWorkspace` 管理，可拖动换位、调整宽度、双击分隔线复位，并持久化布局。
- 每个窗口都可单独关闭；关闭后组件保持挂载，并在写论文页面顶部出现对应“打开编辑器 / 打开预览 / 打开对话”按钮，可随时恢复且不丢状态。
- 论文写作对话与 Codex 页面共用全局原生权限设置，以当前项目目录作为原生 `cwd`，不额外收集文件或注入自定义 Prompt；支持多轮对话与 Markdown 渲染。
- 编辑器基于 CodeMirror 6，支持 `.tex/.bib` 高亮、自动保存、错误跳转和 LaTeX 补全。
- 文件树支持文件搜索、全部展开/折叠、排序切换、隐藏不支持文件、多选、批量删除、复制/剪切/粘贴、拖拽移动、右键菜单、重命名冲突预检和资源导入。
- 重命名、移动或删除 `.tex/.bib`、图片文件及文件夹时，会同步更新项目内 `\input`、`\include`、`\subfile`、`\includegraphics`、`\bibliography` 和 `\addbibresource` 引用；主文件及其所在目录受到保护。
- PNG、JPG 与 PDF 资源可在写作区直接预览，EPS 保留完整导入与引用能力。
- 图片支持工具栏一键插入、从 Windows 资源管理器或文件树拖入编辑器、剪贴板截图粘贴；预览面板可设置宽度、居中/通栏排版、图注和标签，并生成或复制标准 `figure` LaTeX 代码。
- 项目文件树支持拖入任意类型文件；图片、PDF 仍进入 `figures/` 并可插入，EPS 进入 `figures/` 预览，其他文件按目标目录保存。拖到编辑器时，可插入图片继续插入，其他类型只导入项目。
- 图片导入与粘贴按 SHA-256 自动去重，校验 PNG/JPG/PDF 文件签名并显示像素尺寸、文件大小和引用次数；EPS 会提示先转换为 PDF 或 PNG。
- 编辑器支持 `\cite{}` 文献键、`\ref{}` 标签和 `\includegraphics{}` 项目资源补全。
- 项目可导出和导入 `.texproj.zip` 压缩包，自动排除 `.build` 编译产物并保留完整源码与资源。
- 编译默认按需下载缺失的 TeX 宏包并缓存到 `<app_data_dir>/cache/tectonic`；之后的编译可离线完成。工具栏可切换“离线编译”，此时只使用已缓存宏包。
- Tectonic 以 `--untrusted` 运行，关闭 shell escape；文件访问限制在项目目录内，编译超时或切换离开页面时会停止进程。
- 内置中文 `ctexart`（Fandol 字体）与英文 `article` 模板，支持 BibTeX 和结构化编译诊断。
- 支持 SyncTeX 双向定位：工具栏定位或 `Ctrl+Shift+L`、双击源码行号、`Ctrl+双击` 源码正文可跳到 PDF；双击 PDF 页面可反向打开对应 `.tex` 文件与源码行。
- 支持在 PDF 中划词并提出修改要求，由隔离的 Codex 会话生成替换后的源码内容；界面只显示修改结果，可编辑后应用或拒绝，源码在生成期间发生变化时会拒绝覆盖。
- 编译失败时可在诊断面板点击“Codex 修复”，把结构化诊断、日志末尾和项目源码交给内置 Codex 分析；模型只返回 JSON 修改方案，Rust 预校验全部文件与行范围后一次性应用并自动重新编译。
- 编译入口跟随当前编辑器展示的 `.tex` 文件，而不是固定使用项目主文件；没有打开代码文件时才回退到 `project.mainFile`，编译修复后的自动重编译沿用原入口。

## PPT 与海报

- 新建项目继续使用 Slidev 官方 Markdown 解析器读取 `slides.md`，支持 16:9 演示幻灯片和 1:1 学术海报模板。
- 导入的 `.pptx` 使用独立的原生 PPTX 项目模式：项目保留 `source.pptx`，通过内置 `uv` 与 `python-pptx` 提取幻灯片尺寸、元素坐标、层级、文本、图片、表格和基础样式到 `pptx-model.json`，不再转换为 Slidev Markdown。
- 原生 PPTX 预览按元素在源文件中的绝对坐标渲染，支持分组元素展开、文字框内边距与换行、段落/字号/粗体/颜色、图片、表格和图表占位，并提供真实幻灯片缩略图。
- 演示项目保存在 `<app_data_dir>/presentation_projects/<project_id>/`；Slidev 项目包含 `slides.md` 与 `assets/`，原生 PPTX 项目包含 `source.pptx`、`pptx-model.json` 与 `assets/`。
- 工作区由可拖动换位、可调宽的“评论与消息”和“幻灯片”两个窗口组成；点击元素后添加的评论会绑定该元素，不选择元素也可以直接向 Codex 发送针对整份演示文稿的消息。
- 原生 PPTX 项目提交评论时，只把评论指向的目标元素交给内置 Codex。Codex 返回结构化修改，Rust 校验元素、坐标范围、颜色与可修改字段后，由 `python-pptx` 写回目标 shape、刷新模型和预览；无法安全应用的修改不会标记为完成。
- 未选择元素的消息会附带完整 `pptx-model.json` 上下文；Codex 可以返回修改，也可以只回复说明，界面会保留回复内容。
- Slidev 项目继续支持预览并应用 Codex 生成的完整 Markdown；Slidev 与原生 PPTX 项目都可导出 `.pptx`，原生项目导出当前 `source.pptx`。
