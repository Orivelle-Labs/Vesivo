本次为 B 对 C 固定提交 `14f21cd0a57655db2f018ccf2fb16b16083bb83d`（父 `a6090c66f90073a5680110c15cc0aabceefcdc58`）的有限非作者审查，仅涉及 ConversationsPage.vue、新合成 fixture、作者收据与其列明的 7 份日志；0 个未关闭实质问题。源、fixture、父版本及日志 SHA256 均匹配收据，未重跑测试或 typecheck。

新增 dirty 标记保留同会话手动编辑的期限，包括主动清空；同会话 permissionRevision 回包只在未编辑时同步服务端期限。切会话重置标记并增加代次、加载目标已存期限；账号 watcher 清空当前选择。明确保存成功后还需当前 chat、账号 alias 与编辑代次相同，才清 dirty 并同步确认快照；保存中继续编辑或切换会话不会被旧成功覆盖，失败不清草稿或新增成功提示。toggle 继续携带已保存的 chat.expiresAtMs，未改为暗中提交草稿。切账号边界按源码审查，不计作六例以外的新测试通过。

fixture 使用实际 SFC setup/render、Vue 原生 v-model 与真实 Pinia call，经内存 JSON IPC；替换仅为展示组件和端口。编辑通过输入事件而非改内部 dirty/ref，原 pause 回包红例确有“输入未来时间后变空”的断言失败；测试未绕过待测 watcher/save。临时 resolver 随导入后注销，每例新 Pinia、卸载组件/清 interval、dispose store、清 mocks 并恢复所改 globals；未新增持久测试 hook 或产品旁路。

作者最终为 6 个唯一行为用例全部通过，typecheck exit 0。最早 fixture 模板编译失败、后续 Proxy/structuredClone 适配失败均保留；中间部分通过、单例修正及原红例不叠加为新用例。六例覆盖 pause 迟到回包、清空、确认值同步、失败保留、保存中继续编辑、切会话及旧 save 迟到。B 核来源和语义，不将作者验证改称 B 重跑。

修复尚未构建或安装，不证明 build13 现场 permission.expiry=null 的具体成因，也未验证实际日期选择器事件或真实 UI。Native、SDK、权限、模型、预算和真实额度不在本次变更范围；没有真实 profile、凭据、OS、SDK、UI、网络或服务操作，也没有追加任何真实许可。
