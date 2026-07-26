# 奶酪日记开发文档

## 项目架构

- `src-tauri`：Tauri 2 + Rust。负责托盘、全局快捷键、截图、图片压缩、本地 SQLite、AI 请求、导出和 Windows 窗口行为。
- `src`：React + Vite + TypeScript。包含“今日记录 / 补录与证据 / 设置”三个主页面；今日记录页现在只保留日期、日总结、处理队列和活动时间线，条目可直接在时间线上编辑，图片点击后以全屏遮罩预览。
- 本地存储：SQLite 保存截图记录、图文活动条目、日总结和非敏感设置；压缩后的图片文件保存在应用数据目录；API Key 存入 Windows Credential Manager。
- AI 接入：默认使用 Kimi，`Base URL = https://api.moonshot.cn/v1`、`Model = kimi-k2.6`、`apiMode = chat_completions`，设置页可手动覆盖。
- 发布：MIT 开源，GitHub Actions 在 tag 或手动触发时构建 Windows Public Beta 安装包。

## 快速开始指南

1. 安装 Node.js 24+。
2. 安装 Rust stable 和 Windows Tauri 构建依赖。
3. 执行 `npm install`。
4. 执行 `npm run dev` 启动前端页面。
5. 另开终端执行 `npm run tauri dev` 启动桌面应用。
6. 在设置页点击“使用 Kimi 默认配置”，然后保存 API Key 和截图快捷键。
7. 点击“修改”后按下新的快捷键组合，系统会直接捕捉按键结果。
8. 返回“今日记录”页后按截图快捷键录入活动，点击时间线条目的“编辑”可直接修正原条目，点击缩略图可打开全屏预览。
9. 在“补录与证据”页填写精确时间和内容后保存，可为该条目补充最多 4 张图片。

## 常用命令汇总

- 安装依赖：`npm install`
- 前端开发：`npm run dev`
- 前端构建：`npm run build`
- 前端测试：`npm run test`
- Tauri 开发：`npm run tauri dev`
- Tauri 打包：`npm run tauri build`
- Rust 测试：`cd src-tauri && cargo test`
- Rust 格式化：`cd src-tauri && cargo fmt`
- Rust 编译检查：`cd src-tauri && cargo check --no-default-features`
- Rust 开发构建：`cd src-tauri && cargo build --no-default-features`

## 监控信息汇总

- 今日记录页的处理队列只显示一行：`图片分析中，剩余 xx` 或 `暂无待分析图片`。
- 活动时间线标题旁直接显示当前条目总数。
- 时间线条目支持原地编辑，保存后会回到只读状态。
- 图片点击后应以全屏遮罩方式预览，不应再停留在卡片内部。
- 前端仅保留 warn/error 轻提示，不再显示“已保存”“已生成”这类成功状态条。
- Markdown、JSON、PDF 导出只保留日期、日总结和活动条目，不包含截图证据或本地图片路径。
- 截图证据管理页仍会显示抓图状态，便于删除或重试。

## 输出汇总

- SQLite 数据库：`cheese-diary.sqlite3`
- 截图与条目图片：`captures/YYYY-MM-DD/*.jpg` 和 `captures/YYYY-MM-DD/entry-images/*.jpg`
- Markdown 导出：`YYYY-MM-DD.md`
- JSON 导出：`YYYY-MM-DD.json`
- PDF 导出：`YYYY-MM-DD.pdf`
- Windows 安装包：GitHub Releases 中的 Windows 构建产物
