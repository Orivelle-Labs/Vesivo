<p align="center">
  <img src="client/assets/vesivo-mark.svg" width="88" height="88" alt="青雀图标">
</p>

<h1 align="center">青雀（Vesivo）</h1>

<p align="center">青雀是 Mac 上的个人 AI 助手。它把飞书群聊进展整理成每日简报，帮你起草回复，记下答应过的事。</p>

<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="docs/assets/showcase/overview-dark.png">
    <source media="(prefers-color-scheme: light)" srcset="docs/assets/showcase/overview-light.png">
    <img src="docs/assets/showcase/overview-light.png" width="920" alt="青雀概览，集中展示待处理会话、回复草稿、收信趋势、近期任务和学习记录">
  </picture>
</p>

<p align="center"><sub>macOS 版概览 · 1.1.0 工程版示例数据</sub></p>

## ✨ 从读消息到跟进事项

### 追踪项目进展

选出重点群聊，告诉青雀你关心的事。即使没人 @你，也能从每日简报了解哪些决定已敲定、哪些问题还没解决。每条进展都能回到原文核对，紧急事项还可开启提醒。

### 审阅回复，积累经验

在「待处理」集中审阅私聊和群内 @你或 @所有人的来信。青雀结合上下文、截图和获准读取的[飞书云文档](docs/phase4/user/guide.md#自动阅读云文档)起草回复。你可以补充要点、要求改写，或用熟悉的[表情回应](docs/phase4/user/guide.md#表情回应)原消息。

在[沟通偏好](docs/phase4/user/guide.md#设置称呼和语气)里，可以为每位联系人分别设置称呼、关系和语气。比如向领导请假时用「您」，和熟悉的同事接着聊就直接问进展。称呼留空时，青雀会直接说事，避免直呼姓名。

飞书话题群和开启话题模式的普通群都能[按话题搜索和回复](docs/phase4/user/guide.md#按话题查看和回复)。可按标题、正文或发言人查找本机收录的讨论，各话题单独起草，回复发回原话题。开启「@我专项收信」后，沉寂超过 7 天的话题里新发的 @我 也能被发现。

默认逐条确认后发送。你可以为指定范围的新来信开启文字自动发送。**需要你做决定，或不清楚你做过什么时，青雀会先问你。** 你可以选择答案或补充实际情况，之后的草稿仍需你确认。添加表情和涉及来信文档的回复也始终由你确认。

遇到现场检查、本人签批或适合当面沟通的事情，青雀会说明[为什么建议你亲自处理](docs/phase4/user/guide.md#亲自处理)。你可以接手、转为任务，或请青雀辅助起草。即使发出了回复，事项也会留在「待处理」里，等你确认办妥。

勾选对话和相关截图，青雀会把能复用的排查方法、决策依据和操作流程分开整理。每条知识都能核对所引原文，区分「待验证」「已执行」和「已验证」。你的做事和表达习惯单独存为「个人偏好」。逐条确认后默认只用于原会话。也可以[开启回复学习](docs/phase4/user/guide.md#记忆与学习)，从实际回复和修改稿中积累经验，或[整理重复、补充和冲突的记忆](docs/phase4/user/guide.md#整理建议与安排学习)。

### 跟进承诺，安排日程

把无需回复的消息直接转为[本机待办](docs/phase4/user/guide.md#本机待办)。开启自动收集和自主代理后，青雀还会从你的发言中识别承诺和约定日期。当你在后续回复里明确说已办妥，青雀可以把对应的自动待办标为完成。你可以查看完成依据，也可重新打开待办。

在「任务」点[交给青雀](docs/phase4/user/guide.md#交给青雀)，用一句话交代请假、问进度或协调交付。青雀先找人、查已有答复，等你核对对象和首条消息。遇到延期时，它会追问缺少的原因和新时间，保留原约定。后续常规追问沿用全局发送方式，新增联系人仍由你确认。

发完通知后，青雀仍会留意原会话里的相关反馈。即使中间讨论了别的事情，几天后对方再提起，仍能在「任务 → 已完成」查看[青雀总结和原话](docs/phase4/user/guide.md#查看委托的后续反馈)。只委托通知时，青雀不会主动催促。

需要开会时，可以按需授权查询空闲、创建飞书日程和邀请同事。

## 🚀 获取青雀

从 [GitHub Releases](https://github.com/Orivelle-Labs/Vesivo/releases/latest) 下载 DMG，适用于 macOS 15 及以上的 Apple 芯片 Mac。安装包采用自签名，请先[核对来源和签名](docs/phase4/user/guide.md#安装)。

1. 在「概览」[连接飞书](docs/phase4/user/guide.md#第一次连接飞书)，选好会话范围后开启「自动收集」。只收信无需模型。
2. 需要起草、分析或跟进时，在「设置 → 模型连接」登录 ChatGPT 或连接支持 Responses 的 API，再回到「概览」开启「自主代理」。要由青雀发送文字，请先[在飞书授权发送与回复](docs/phase4/user/guide.md#起草与发送)。

消息、任务和记忆保存在本机。青雀会把推理所需的文字、图片和你的表情回应等内容发给所选模型服务。看图需要模型支持图片输入。关闭窗口后默认驻留菜单栏，可随时查看未读、待处理和到期事项。Mac 休眠或应用退出时暂停工作。

## 关于「青雀」

「青雀」取自李商隐[《汉宫词》](https://m.gushiwen.cn/mingju/juv_7e3ad10b3a4a.aspx)中传递音讯的信使。

**万事纷至，一苇从容。**

## 📄 文档与许可证

[使用指南](docs/phase4/user/guide.md) · [项目文档](docs/README.md) · [许可证](LICENSE) · [版权声明](NOTICE)

Vesivo 采用 Apache-2.0 许可证。

Copyright 2026 Powerbyte
