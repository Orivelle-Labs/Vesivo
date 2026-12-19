# 设计规范与预览

当前定稿为灰白、石墨与墨蓝。导航、卡片、字体、间距、尺寸、头像、选中态和布局沿用已确认源文件，不因文档整理重新设计。

- [源预览](../../design/approved/ink-blue/vesivo-ink-blue-preview.html)：设计实现参考。
- [独立预览](../../design/approved/ink-blue/vesivo-ink-blue-standalone.html)：本地直接打开查看。
- [原始校验清单](../../design/approved/ink-blue/manifest.json)：设计输入的文件摘要。

浅色强调色 `#375A7D`，正文 `#252A33`，底色 `#F8F9FB`，侧栏 `#F1F2F4`；深色强调色 `#97A9BB`，底色 `#1B1E22`，侧栏 `#171A1E`。完整颜色和尺寸以源文件及当前样式为准。

预览中的人物、会话、消息、模型配置、数字和成功状态为示例；设计检查不代替当前原生应用、飞书权限或真实业务验收。现行页面位于 [client/pages](../../client/pages/)。

## Vesivo 标志

[标志母版](../../client/assets/vesivo-mark.svg)采用墨蓝色 `#0B4A80`，确认勾和右上方开口透明。侧栏、连接页和网页图标共用母版。深色侧栏显示白色标志。上方存档预览保留当时的图形。

修改母版后运行 `npm run brand:generate`。macOS 构建只需提交 [图标目录](../../src-tauri/icons/) 下的 `Vesivo.icns`、窗口图标 `icon.png` 和菜单栏模板 `tray-template@2x.png`。

需要完整交付包时，运行 `npm run brand:generate -- --export .local/Vesivo-Logo`，指定尚未创建的目录。五款图形各导出 16 至 2048 像素的 24 个尺寸，另附矢量文件、平台图标及校验清单。完整交付包不纳入 Git。
