# 整体计划

- 已完成✅️ 0. 项目文档重定义：从旧版自动采集脚本改为“奶酪日记”Public Beta 桌面应用
- 已完成✅️ 1. 应用骨架：Tauri + React + Rust，Windows 优先，中文 UI，i18n 预留
- 已完成✅️ 2. 本地数据与记录链路：SQLite、截图、手动补录、图文日程、密钥存储
- 已完成✅️ 3. AI 链路：Kimi 接入、截图分析、日总结、用户修正
- 已完成✅️ 4. 导出与发布：Markdown/JSON/PDF、GitHub Actions Windows Release
- 已完成✅️ 5. 前端体验重构：主界面聚焦活动时间线、全屏预览、去除多余统计和队列卡
- 未完成❌️ 6. 本机 Rust/Tauri 最终验收：`npm run tauri dev` 与 `npm run tauri build` 仍需人工确认

## 详细执行步骤

- 已完成✅️ 1. 删除旧版 Python 自动采集入口，建立新的 `src-tauri` 结构
- 已完成✅️ 2. 实现今日记录、补录编辑、设置三个核心页面
- 已完成✅️ 3. 实现托盘菜单、全局快捷键注册、关闭窗口隐藏到托盘的桌面行为
- 已完成✅️ 4. 实现截图保存、图片导入、前台窗口标题元信息读取
- 已完成✅️ 5. 实现 `captures`、`entries`、`daily_summaries`、`settings` 本地表结构
- 已完成✅️ 6. 实现 AI 截图分析、失败重试、未配置 API Key 时保留截图并提示
- 已完成✅️ 7. 实现手动条目锁定、日总结按需生成、手动总结保护
- 已完成✅️ 8. 实现 Markdown、JSON、PDF 三种导出
- 已完成✅️ 9. 补充前端工具函数测试、隐私说明、GitHub Release 工作流
- 已完成✅️ 10. 修复 Tauri 配置解析与 Rust API 兼容问题，完成 `cargo fmt`、`cargo check --no-default-features`、`cargo build --no-default-features`、`cargo test --no-default-features`
- 已完成✅️ 11. 运行 `npm run test` 与 `npm run build` 验证前端测试和构建
- 已完成✅️ 12. 重排首页为活动时间线布局：删除截图队列/统计卡/成功状态条，保留日期、日总结、处理队列和时间线
- 已完成✅️ 13. 修复时间线图片缩略图与全屏预览，并支持在时间线上直接编辑条目
- 已完成✅️ 14. 同步 `README.md`、`AGENTS.md`、`PLAN.md` 以反映当前结构
- 未完成❌️ 15. 手动运行 `npm run tauri dev` 验证窗口、托盘、快捷键与全屏预览
- 未完成❌️ 16. 发布前运行 `npm run tauri build` 验证安装包生成
