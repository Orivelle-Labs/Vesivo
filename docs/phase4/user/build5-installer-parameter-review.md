# Build5 私有安装 operator：参数增量独立审阅

C 只读比较已审 build4 operator SHA `92aac8fd0d5909b21dcf0b7971b05865af684d980fd9a301deea33c9897b12ef` 与主提供的 `.local/phase4-acceptance/install-build5.mjs`，后者 SHA `54af6089ce7b5b2408d9bb8c0e37057007e651c5aa618cba9cf034c3d6dd57d6`、7596 字节、84 行。按精确白名单重建新脚本后逐字相等：candidate-05→06、reviewed-build5-binding、三处 buildNumber、staging 与三个 mount/copy/detach 标签，以及首部说明。其他全部字节不变，未改退出/固定实例、冷备、签名清单、同盘保留旧包/回滚或 finally 清理门。

脚本仍使用原 `owned-build4-upgrade` 冷备 run、`api-codex-data-before-build4` 与 `installed-build3.app`。这符合主声明 build4 从未安装、实际计划从 build3 升至 build5；不是重新拷贝或将 build4 当当前旧包。真正执行时仍必须核对 prepared 的旧 Native 与现场、当前完整冷备 inventory 和专属 build5 binding；C 本次没有查询安装现场或重复读取冷备数据。

主报告初次生成时三处 buildNumber 的 replacement 计数误设 4，before-write assertion 停止，未写脚本/未改变 Applications；改按实际 3 后生成，并由主 syntax-check 通过。此历史保留作者归属，C 没有运行生成器、syntax-check 或 operator，也没有把生成断言失败写为实际安装失败。

范围内 0 个参数增量实质问题。新 binding/candidate-06 尚未生成时不读取、不执行、不提前作产物检查；本记录不证明 build5 已封存、可安装或验收完成。后续须取得它自己的 source/artifact/manifest/native/DMG 精确绑定并作一次有界静态核对，不能沿用 build4 实测摘要。只读输入、替换计数和原范围边界见 `evidence/phase4/ui/build5-installer-parameter-review.json`。
