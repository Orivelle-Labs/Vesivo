# 原生pin-only增量独立窄审

2026-11-25，C 非作者审阅 A 固定 `6cfa468ea72ea9cb1b67051723a09aec7e4bec3f`，仅核原生材料位置调整与公开收据。结论：该范围0实质问题。

`worker.rs` 只删除公开DER的 `include_bytes!` 及其SHA重算，增加职责说明，并把对应既有测试改名/移除已不适用的DER断言。schema4/phase4/protocol2仍由 `SelfSignedSigner` 精确四字段反序列化（拒未知字段），要求self-signed、非空subject、64/40位摘要，并逐值匹配编译内config pin；版本/build/bundle/source/upstream锁检查不变。不存在读旁证书或磁盘config/PATH的回退。

原四字段错配/缺失/未知字段、schema/phase/protocol等负例完整保留；schema3/4与DeveloperID/self-signed混用仍拒绝，各自合法正例仍在。其他资源集合/目录/执行位、编译manifest/磁盘副本、有界无链接读取、Keychain/Codex代码无差异。

源blob SHA `cde463a849d291d035405e444e678f0b053834d8b10852856fd7b0a1da21540a` 与A公开收据一致。A拥有的执行证据是两个既有目标各1/1通过，没有把它写成重新跑完整92项；C未重跑测试，也未读私有日志。

实际CMS/嵌入证书真实性核验仍由主发行工具承担。此审阅不替代该工具或真正签名产物验收，不是材料迁移、私钥/Git对象审计、真实运行或6/7/8证明。C未读取Download/私钥/P12/密码，未操作Keychain、签名、安装或启动App。当前根config/DER删除及主pin-only工具集成由主落实。

本记录没有自审C的gate源；C的 `dba6142` 另由主/A非作者审阅。对应机器记录见 `evidence/phase4/ui/independent-native-pin-only.json`。
