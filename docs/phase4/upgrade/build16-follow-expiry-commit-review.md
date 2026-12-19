# Build16 关注期限提交修复独立源审

有限结论：C 固定提交 `7cfa1660c3ac9d2474fd952da332293c2edf1890`（基线 `5a6e2b8ff6c62c1976dcf779f5e9c724d1a1444f`）两文件源审通过，0 项实质问题。B 仅核 ConversationsPage.vue、对应实际 SFC fixture、作者收据及三份原日志；没有重跑测试、真实 GUI/App/SDK、网络、数据库或 Keychain，也未修改 C 源或辅助算子。

change 与 update/save 边界采集实际日期控件值，保留未同步的草稿；暂停仍只提交 chat.expiresAtMs，不暗中批准新日期。只有显式 save 提交草稿，badInput 阻止请求并清旧成功通知，合法清空仍为 null，不默认期限或放宽后端。成功后仅在 chatId、账号 alias、编辑代次仍相同时清草稿并采信确认快照；失败及较新编辑保留。切会话重置和账号变化清选择、快照 revision 守卫保持。chats.update 本身不在 store 的 alias-bound 正则中，本审不将其描述成 store 按 alias 拒收；账号场景仅作源码边界核对，不称新增执行测试。

fixture 使用实际 setup/render、Vue native v-model 与 Pinia/IPC 内存端口，日期通过替身 DOM 控件事件输入，未直接赋 draft ref；展示组件和 DOM 宿主仍是替身，清理 mock/global。原基线 Page 摘要、两最终源码及三原日志摘要匹配：首红1用例在最终11中重叠，最终11/11为5新+6旧，typecheck exit0，不累计为12。私有审阅摘要 `dcdffe1102d29a75a8f9f3963eac34eb658347fcbdc79a64b3b6ba79fc15aa0f`，精确来源见同名 JSON。

规范化材料只证明当时保存的 follow 期限为 null、独立 grant 有期限；没有真实 WebKit 事件或发出 payload 轨迹。本修复证明一个可合成复现的源码缺口，不证明本次现场 null 的唯一因果；未构建/安装、未授予新实测或重试额度。
