<p align="center">
  <img src="client/assets/vesivo-mark.svg" width="88" height="88" alt="青雀图标">
</p>

<h1 align="center">青雀（Vesivo）</h1>

<p align="center">青雀是 Mac 上的个人 AI 助手，帮你在飞书里追踪项目进展、起草回复，把对话中的承诺整理成待办。</p>

<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="docs/assets/showcase/overview-dark.png">
    <source media="(prefers-color-scheme: light)" srcset="docs/assets/showcase/overview-light.png">
    <img src="docs/assets/showcase/overview-light.png" width="920" alt="青雀概览，集中展示待处理会话、回复草稿、收信趋势、近期任务和学习记录">
  </picture>
</p>

<p align="center"><sub>macOS 版预览 · 示例数据</sub></p>

## ✨ 消息、回复与跟进

### 追踪重点群聊

告诉青雀你关心哪些问题，即使没人 @ 你，也能从每日简报中看到项目进展、关键决定和待解决的问题。每条进展都可以回到群聊原文核对。

### 集中审阅回复

私聊和群内 @你或 @所有人的来信集中在「待处理」。青雀能读懂单独发来的截图，也能结合前后文字、富文本配图和指定资料起草回复。开启[自动阅读云文档](docs/phase4/user/guide.md#自动阅读云文档)后，青雀会用你的飞书权限阅读来信中的文档，相关回复始终由你确认。遇到需要你决定的问题时，会先给出可选的回复方向。默认由你逐条确认后发回原会话，也可以为指定范围的新来信开启自动发送。

在单聊或群聊里勾选一段对话，就能整理成案例或知识。也可以开启回复学习，让青雀从你在飞书里的实际回复和修改稿中总结措辞偏好与处理经验。确认后的记忆默认只用于原会话。

### 跟进承诺，安排日程

无需回复的事项可以直接转为本机任务。开启自动收集和自主代理后，青雀会结合会话前文，自动把你在新发言中明确答应的事项和约定日期记为本机待办。近期任务显示在概览里。需要持续跟进时，可以指定完成条件和下次跟进时间，也可以授权青雀查询空闲、创建飞书日程并邀请同事。

## 🚀 获取青雀

从 [GitHub Releases](https://github.com/Orivelle-Labs/Vesivo/releases/latest) 下载 DMG，适用于 macOS 15 及以上的 Apple 芯片 Mac。正式版的功能以发行说明为准。安装包采用自签名，安装前请[核对来源和签名](docs/phase4/user/guide.md#安装)。

打开 Vesivo，在「概览」连接飞书，选好会话范围后开启「自动收集」。只收信无需模型。使用起草、群聊分析或任务代理时，在「设置 → 模型连接」登录 ChatGPT 或选择 API 并填写密钥，再开启「自主代理」。

消息、任务和记忆保存在本机。推理时，相关文字和图片会发给你选择的模型服务。看图需要模型支持图片输入。关闭窗口后，青雀默认在后台运行。点菜单栏图标可查看未读消息和待处理事项，也可在「设置 → 通用」改为关闭窗口时退出。Mac 休眠或应用退出时暂停工作。

## 关于「青雀」

「青雀」取自李商隐[《汉宫词》](https://m.gushiwen.cn/mingju/juv_7e3ad10b3a4a.aspx)中传递音讯的信使。我们希望青雀也能帮你从纷繁的消息中找到重要的事，及时回应。

**万事纷至，一苇从容。**

## 📄 文档与许可证

[使用指南](docs/phase4/user/guide.md) · [项目文档](docs/README.md) · [许可证](LICENSE) · [版权声明](NOTICE)

Vesivo 采用 Apache-2.0 许可证。

Copyright 2026 Powerbyte
