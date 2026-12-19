# 青雀的名字与界面

<img src="../../client/assets/vesivo-mark.svg" width="64" alt="青雀 Vesivo 标志">

## 名字的来历

**青雀（Vesivo）**　万事纷至，一苇从容。

李商隐[《汉宫词》](https://m.gushiwen.cn/mingju/juv_7e3ad10b3a4a.aspx)里的青雀是传信的使者。古人也曾把青雀刻在船头，后来便用[「青雀」借指船](https://dict.revised.moe.edu.tw/dictView.jsp?ID=102029&la=0&powerMode=0)。信使与轻舟，正好呼应青雀做的两件事。它替你留心来往的消息，也帮你把答应的事一件件办妥。

对外介绍首次写「青雀（Vesivo）」，正文简称「青雀」。操作步骤沿用界面原文，例如「退出 Vesivo」。应用名 `Vesivo.app`、标识 `app.vesivo.client` 和数据目录均沿用[客户端配置](../../src-tauri/tauri.conf.json)与[运行架构](../architecture/runtime.md)中的英文名称。

## 标志

[标志母版](../../client/assets/vesivo-mark.svg)为墨蓝色对话气泡，确认勾和右上方开口留白。主色为 `#0B4A80`。侧栏、连接页和网页图标共用母版，深色侧栏使用白色标志。

修改母版后运行 `npm run brand:generate`。macOS 构建使用[图标目录](../../src-tauri/icons/)中的 `Vesivo.icns`、`icon.png` 和 `tray-template@2x.png`。需要完整交付包时，可用 `npm run brand:generate -- --export .local/Vesivo-Logo` 导出到尚未创建的目录。导出包含五款图形、16 至 2048 像素的 24 种尺寸、矢量文件、平台图标及校验清单，保留在本地。

## 界面参考

| 主题 | 强调色 | 底色 | 侧栏 |
| --- | --- | --- | --- |
| 浅色 | `#375A7D` | `#F8F9FB` | `#F1F2F4` |
| 深色 | `#97A9BB` | `#1B1E22` | `#171A1E` |

浅色正文使用石墨色 `#252A33`。布局、间距和选中态可对照[设计源预览](../../design/approved/ink-blue/vesivo-ink-blue-preview.html)与[原始清单](../../design/approved/ink-blue/manifest.json)。下载仓库后可直接打开[独立 HTML 预览](../../design/approved/ink-blue/vesivo-ink-blue-standalone.html)。

预览保留定稿时的标志和示例数据。当前页面、按钮和状态请查看[页面实现](../../client/pages/)与[使用指南](../phase4/user/guide.md)。
