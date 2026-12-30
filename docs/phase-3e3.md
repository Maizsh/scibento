# Phase 3E.3 全局 Agent 回归记录

在 macOS 独立 Tauri 实例中使用应用配置的 DeepSeek 服务。测试项目和应用数据库单独创建，样本均为合成数据。以下记录区分直接调用 Tauri 命令的多轮测试和 WebView 界面测试。配置说明见[会话和权限](agent-capabilities.md)。

## 同一 Codex 线程连续切换权限

准备 test.csv 和 sample0.txt 到 sample99.txt，每份样本只写一个对应整数。每轮等待完成，保留线程与工作区标识，统计人工请求和原生审核事件。

| 操作 | 实测结果 |
| --- | --- |
| 请求批准，读取全部样本并调用项目上下文、文件列表、资源搜索和正文读取 | 合计 4950，人工审批 0 次 |
| 请求批准，创建 manual.txt | 批准 1 次，完成写入与成果登记 |
| 帮我批准，修改 test.csv 整理标签 | 收到原生审核开始、低风险通过，人工审批 0 次 |
| 完全访问，更新整理标签、写 full.txt 和登记成果 | 人工审批 0 次 |
| 切回请求批准，整理标签改为 groupD | 批准 1 次。没有沿用上轮的完全访问 |

另用内置 Codex 测试命令联网。工作区沙箱首次拒绝，模型请求额外权限，原生自动审核通过后收到 HTTP 200。模型可能不重试，审核结论也会随请求改变。

## WebView 交互

- 在项目文件中选择未收录的 plotter/hidden.js，详情与工作区预览均显示文件内容。打开 Agent 后再次选择资源，文件详情恢复。
- 从详情交给 Agent，输入框显示可点击的 @test.csv。请求改为 groupDeny，在对话中拒绝。核对项目整理记录仍为 groupD。手工标签与整理标签独立存储。
- 执行 sleep 30 时点击停止，收到任务已停止状态，发送按钮恢复。
- 同一草稿加入另一个项目的 extra.csv。确认一次材料共享后，模型报告的工作目录仍为原项目。两个提及文件与未提及的 sample1.txt 均读出正确内容。四次调用合并在一组记录内，完成后折叠，前后两段模型回复均保留。

## 本地回归

运行 `cargo test --manifest-path src-tauri/Cargo.toml`、`cargo fmt --manifest-path src-tauri/Cargo.toml -- --check`、`node --experimental-strip-types --test tests/workspace-tabs.test.mjs` 和 `npm run build`。Rust 用例包括权限切换、MCP 工具配置、跨项目材料归属、LaTeX 大图预检和图片超限恢复。真实服务测试单独运行，不在单元测试中读取用户凭据或调用模型。
