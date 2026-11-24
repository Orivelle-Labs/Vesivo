# 锁定依赖的许可证与通知准备

本增量从 `8ea407a` 继续，由主明确移交 `tools/phase4/notices.mjs`、`config/third-party-license-lock.json`、`config/licenses/`。其余根发行文件不在本切片修改。它准备通知文本，不签名、公证、安装或连接真实服务，不作法律合规结论。

## 生成与信任边界

```sh
node tools/phase4/notices.mjs --out .local/phase4-notices/THIRD-PARTY-NOTICES.txt
```

脚本只读实际 `package-lock.json` 的生产图谱和匹配的 `node_modules`，以及下述固定目标的 Cargo 可达图（含构建依赖）。使用项目 `.local/cargo-home`，不联网、不安装依赖、不修改全局工具或缓存：

```sh
cargo metadata --offline --locked --filter-platform aarch64-apple-darwin --format-version 1 --manifest-path src-tauri/Cargo.toml
```

Cargo 命令由脚本设置项目内 `CARGO_HOME`、`CARGO_TARGET_DIR`、`TMPDIR`、Clang 缓存及进程级 `DEVELOPER_DIR`。macOS 过滤避免为无关 Android/其他平台解析未缓存依赖。输出不带当前日期或本机路径，因此相同锁和实际输入生成相同文本。

- npm 根依赖、可达生产包、实际包名/版本/声明许可及 archive 来源/integrity 必须与 npm 锁一致；可选开发 peer 不作为生产依赖。每包保留锁定版本及来源引用。
- Cargo 每个 registry 包的原始 `.crate` SHA-256 必须等于 `Cargo.lock` checksum；其实际 `Cargo.toml`、许可证/NOTICE 和 VCS 元数据再与该归档内原文件逐字节比较。输出所用作者、仓库和上游来源也必须匹配审阅锁中的显式值，包括空数组与 null。来源归档保留在项目缓存，不随包分发。当前缓存没有 `.cargo-checksum.json`，未为此伪造该文件。
- 包内所有匹配许可证/版权/NOTICE 文件包括嵌套第三方通知进入清单，如 ring、Unicode 和 SQLite 附带通知；`copying.rs` 等普通源码不会被当作许可证。实际清单与锁不同、内容摘要不符、空文本或必要通知缺失均失败，不自动刷新信任锁。
- 补充文本必须来自锁内记录的官方不可变 Git revision URL，逐份校验 SHA-256。缺失/篡改时停止，不用通用模板冒称上游原文件。
- 生成完全成功后才原子替换指定的项目内输出；失败保留既有文件。输出不包含源码树、工作库、凭据或绝对本机路径。原始许可证里的公开作者及地址按原文保留。

## 上游缺文件的准确处理

`config/third-party-license-lock.json` 记录每份文本的路径、SHA-256 和来源角色；`config/licenses/` 有11份补充文件：

|来源|固定依据与保留内容|
|---|---|
|`@vue/devtools-api` 6.6.4|npm 官方版本元数据的 gitHead `df6ab6bb7791a7a525a97990de73b3ea5e9a1941`，官方旧仓库现重定向到 [vuejs/devtools-v6](https://github.com/vuejs/devtools-v6/tree/df6ab6bb7791a7a525a97990de73b3ea5e9a1941)。补原始 LICENSE，含上游真实版权声明；不复用其他 Vue 版本的文件|
|`alloc-stdlib` 0.3.0|包内 VCS 指向 `0a81fd6928ea3b33c8cd484aa4575d50ffb98012`；补 [Dropbox 官方原始 LICENSE](https://github.com/dropbox/rust-alloc-no-stdlib/blob/0a81fd6928ea3b33c8cd484aa4575d50ffb98012/LICENSE)|
|objc2 家族12个包|保留各自包内 VCS 所指的4个精确 revision 的原始 `LICENSE.md` notice，包括 Apple SDK 来源说明；保留各包发布的作者元数据。上游 notice 只有 MIT/Zlib/Apache 授权选择及链接，没有完整标准条款，因此将标准条款另列为 canonical terms|
|`selectors` 0.38.0|固定 [原始未修改来源](https://github.com/servo/stylo/tree/572ecba2d1600e7c3d490586692a209faf703baa/selectors)；保留 `lib.rs` 第1–3行原始 MPL notice，核对完整源码 SHA 及原始 crate 中相同文件，仅输出 notice，不输出源码正文|
|标准条款|MIT、Apache-2.0、Zlib、MPL-2.0 原文来自 [SPDX 官方 license-list-data v3.27.0 固定提交](https://github.com/spdx/license-list-data/tree/d46e94e2c78ceede1cfc63cfa0396472d2798d4c/text)。单独标注来源和用途；MIT 模板中的版权占位内容不是依赖本身的版权主体，不据它虚构项目版权|

通知给各 Rust 包列出固定版本 crate 下载 URL、Cargo.lock checksum、可得的精确上游 revision 和未修改源码链接；MPL 相关来源明确指向原始 selectors 源码。完整生产/链接组件义务及实际首发产物仍须随总发行审查，不由此工具自行下结论。

## 实际验证和来源

当前6项有目的的合成回归在 `test/phase4/ui/notices.test.mjs`：原4项覆盖确定性及项目内输出、缺失必要许可失败且保留旧输出、许可证锁摘要篡改拒绝、同时替换缓存 notice 与 notice 锁仍被原始 crate archive 拒绝；独立发现后另加缓存 Cargo.toml 变化拒绝及作者/仓库 metadata 对锁中显式空值的核对。6/6通过，没有读取真实用户数据。

实际项目图谱生成通过：npm56包、Cargo307包；630份按包通知引用，其中586份来自实际包文件，44次引用11份补充文件。重复条款按包保留，不将630误称630个不同组件或不同许可证种类。输出路径、摘要和源码/锁/补充文本摘要见 `evidence/phase4/ui/notices.json`。

首次受限沙箱不能解析官方 GitHub；工具批准后只读下载公开来源。旧 `vuejs/devtools` 中的 Vue6 revision 查询失败，按 npm 官方 repository 重定向到 `devtools-v6` 后取得原文件。一次未使用的 Mozilla 网站仓库树查询失败，没有把失败内容加入补充文件。首次实际生成曾因任意20字符下限错误拒绝非空的 `LICENSE.spdx` 声明；已改为拒绝空/非文本且保留全部实际文件、清单与摘要约束，随后通过。首失败记录在项目私有 `.local/phase4-notices/first-generation-failure.json`，未输出半份通知。

官方 SPDX MPL 文本第38行原有一个尾随空格；为保留锁定的上游原始字节及 SHA，主另明确移交 `.gitattributes` 中仅针对 `config/licenses/spdx-3.27.0-MPL-2.0.txt` 的 `-whitespace` 规则并附原因。其他文件检查保持，未改写标准许可文本或放宽产品源码、资源/摘要校验。

用户指南仅增加实际通知文件位置 `Contents/Resources/THIRD-PARTY-NOTICES.txt`，界面代码和样式未变，未重复运行原 UI/模型/账号验证。此前 UI 收据仍保留原 `607cbe3` / `8ea407a` 来源；本次指南摘要单列在 notices 收据中。此处是作者验证，独立审查由 B/主另行拥有。

## 独立来源发现与修复

B 对固定 `5ef91cf` 的最小合成复现表明：原始 archive/checksum 未变时，改缓存 Cargo.toml 及 metadata 的作者/仓库，原生成器仍会采用替换值；notice 锁虽保留原值，却没有比较这些字段。该首负面结果由 B 独立记录保留，不能用成功生成完整许可证来掩盖来源缺口。

修复给 Cargo.toml 增加对原始 archive 的逐字节核对，并精确比较锁内 authors、repository、upstream。新增两项回归与实际完整依赖生成通过，正常通知仍为相同630份引用及相同最终 SHA；只更新生成器/验证来源，不改写原文或重跑界面/业务。修复的非作者复核状态另由 B/主记录。
