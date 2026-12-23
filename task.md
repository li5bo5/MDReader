# Task List

- [x] 阅读 `.agents` 核心与发布规则。
- [x] 实现目录栏单击临时展开、双击固定以及点击其他区域自动关闭。
- [x] 增加每个文件独立的阅读源码行滚动位置存储与恢复（最多 64 个文件，兼容旧版历史文件）。
- [x] 修复阅读区划词锚点跳变、松手 120 字兜底误选与块间/块内垂直边界命中精度。
- [x] 修复表格单元格行内代码胶囊底色遮挡选中高亮的问题，并拦截右键复制空串写入。
- [x] 同步版本号至 `0.6.0`（`Cargo.toml`、`Cargo.lock`、`assets/mdreader.manifest`、`README.md`）。
- [x] 终结旧进程并完成全量 `cargo test`（81/81 通过）与 `cargo build --release`（0 警告 0 错误）。
- [x] 生成 `Publish\MDReader_v0.6.0\` 绿色便携目录与 `Publish\MDReader-v0.6.0-win-x64.zip`。
- [x] 已获用户确认，执行 `git commit`、打标 `v0.6.0`、推送远端与创建 GitHub Release。
