# B 对锁定依赖通知的独立审查

2026-11-24，审查人 `upgrade_connection_agent_B`，非作者。初审 C 固定 `5ef91cf7a40f8b85159cbfff53794cb0294beaf8`，窄修复核 `86cadd5`。范围是 notices 生成器、依赖许可锁、11份补文、6个必要测试的来源、通知文档/收据和精确 `.gitattributes` 规则；client 字节相对已审 `8ea407a` 未变，没有重复UI或业务检查。

## 实际发现与关闭

**B-N-01**：初始代码没有将缓存 `Cargo.toml` 与已校验的原始 `.crate` 核对，也没有比较通知锁已保存的 authors/repository。B独立创建项目内合成crate/npm fixture，在原始archive仍等于Cargo.lock checksum、许可证与通知锁原文不变时，只修改缓存manifest及对应metadata作者/仓库，旧生成器仍成功输出替换值为 `Published authors` / Repository。该首负面结果不是法律判断，而是实际来源绑定缺口；4个原测试通过不能关闭它。

86cadd5 新增缓存manifest对归档原件逐字节核验，并严格比较锁内authors、repository、upstream，包括空数组和null。B独立只运行新增两个目标用例，2/2通过；另用自己的原最小复现重放：原合法fixture接受，修改缓存作者/仓库后在原archive仍匹配的条件下准确拒绝。该发现关闭；复现的旧负面/修复后结果保留于B worktree `.local/phase4-test/notice-metadata-review-reproduction.json`。当前所审源码范围未关闭阻塞0。

## 实际核对范围

- 初审独立运行原4个notice例4/4，覆盖确定性/项目内输出、缺失必要通知不覆盖旧输出、摘要篡改拒绝、同时替换缓存notice与其锁仍被原始crate拒绝。修复后只新增2例及B复现，不累加或冒称重新跑过其他套件。
- 逐段源审生产npm根/可达图与包名/版本/license/resolved/integrity核对、macOS arm64 locked offline Cargo图和原始archive checksum、许可证/VCS/manifest对应归档原文、通知清单精确匹配、补文摘要与角色、selectors原始源码头3行提取、输出路径/普通文件/原子替换与失败保留。
- 独立核对修复后15项源码/锁/指南/补文/测试摘要对应实际文件；实际锁有npm56、Cargo307、630份按包引用（586包内＋44次补文引用，共11份不同补文）。生成文本3142504字节，SHA-256 `7ee5399b8bab900093df1bb0806cd6521b15b9ba4259fa36506571313fd3d7f4`，与作者及主的实际生成收据相同。B没有再执行完整实际依赖生成或重新下载网络来源。
- 补文角色与原文区分明确：上游原始notice、license和selectors notice excerpt，与独立标注的SPDX canonical terms分开。标准MIT模板版权占位不冒称依赖实际版权；发布作者/仓库在修复后受原始manifest和审阅锁双重绑定。
- `.gitattributes` 只有官方MPL原文单个精确路径的 `-whitespace`，理由是保留该原文已有尾空格及SHA；没有关闭其他源码或资源检查。11份补文摘要保持。生成器只读项目依赖/缓存及许可文本，只写指定项目通知文件，不接触或重分发外部ChatGPT/Codex程序。
- 生成文本没有本机绝对根路径、凭据标志或真实用户数据；公开作者/地址按原文保留。CLI不联网、不签名、不访问Keychain、不启动应用或SDK。指南只新增真实通知位置，未扩大支持/权限或声称发行通过。

本记录是固定源码及列出的合成/摘要检查，不是法律合规结论、独立联网重验所有上游，也不证明正式签名、公证、干净安装或最终原生验收。
