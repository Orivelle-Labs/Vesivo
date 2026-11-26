# 已保存内部配置恢复与重授权独立源审

最终实现固定为 `cc62d8136ef3dc2defad9d9b3b07234db3b6326f`（初版 `8dcbd42acdf4a0f2ef7c41f476e5b62e8f5be85c`，基线 `8000904bf4e0347bd430bd9fc6d607c97171aa23`）；作者最终收据为 `0ad2c50ab7bb47a2fab745950e20db8cf04b9bae`。审查只读源码、合成测试及作者现有日志，没有重跑测试、读取实际配置/Vault、执行 SDK 或安装候选。

原缺口确实可达：CLI 已保存有效配置后，冗余 created 安全项删除失败或取消/旧 epoch 阻止 service 设置 ready；旧 restore 在身份未授权时失败，配置状态仍停在 recovery_required，GUI 只对 ready 显示重授权。实际 Node-only 准备没有 CLI 落盘，不能称该用户流程已触发此缺口。

新本地恢复使用 no-follow/nonblock、私有权限、当前 uid、单链接、常规文件及有界 FD 读取，验证单个 Vesivo/Feishu 配置、已知字段类型及与 appId 匹配的官方安全引用。锁定 CLI `ac22a60a23d66c37d43a7ec6d9e99b99a4320356` 的公开 `cmd/config/init.go` 明确初始化空 users 数组，`ForStorage` 生成 keychain 标签及 appsecret:appId 引用；该标签并非宿主 Keychain 可访问性证明。这里只返回稳定 app/name/brand/ref 摘要及内部 appId，不解析安全引用，也不发 SDK、OAuth 或身份请求。

恢复只产生 config ready / needs_authorization / identity unverified，读取、发送和代理均不因此就绪。持久私有 marker 从 snapshot 删除，不进 agent context；取消、失败、重启和设置 DPoP required 不会清除它。后续本人单独点击原重授权按钮才进入同配置检查、required 设置/读回及 OAuth；配置丢失、损坏或替换时不落回 config init 或 registration begin。marker 的任何存在都会拒绝归档，即使文件已丢失且安全项看似 awaiting_browser。

初版源审发现一项冻结前阻塞：正常 no-wait 返回 pending 后，原 connection.complete 没有复核 marker。B 与 A 均确认此缺口。最终增量使 complete 在 required 前、required 后和 OAuth 成功返回后复核；identity await 后再验证当前稳定引用与实际 appId，再允许清 marker。epoch/session、revision/attempt 和取消守卫保留。新增第十组合用例覆盖正常 pending、完成前文件/引用失配、required/complete/identity 期间换配置及身份返回错误 appId。该阻塞已关闭，不删除源审过程。

三份最终源码、作者收据和五份现有日志摘要均匹配。作者新增用例按阶段共 10 个独特例：首八 8/8，optional 两例为重叠窄复验，第九 archive 组合 1/1，最终 pending 组合 1/1（其七种变体仍只计一个用例）；另三旧回归 3/3。没有把这些结果写成最终全十例重跑，也没有将作者执行改称审查人执行。

最终窄范围未关闭确定阻塞为 0。API/Codex 引用、逻辑账号/配置实例、旧安全项、历史及 11200 冻结由源码与合成断言覆盖；这不证明真实密钥可读、DPoP 可用、本人 OAuth/身份成立或新签名 GUI 连接成功。候选重建、安装与实际账户验证仍属单独验收。
