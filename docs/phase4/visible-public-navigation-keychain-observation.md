# 可见公开诊断中的钥匙串提示

2026-11-26。本人提供的系统弹窗属于临时公开页面诊断程序，标识是 `app.vesivo.diagnostics.visible-public-navigation`。Root 最初只读取该 App 的 AX，未观察到系统弹窗；本人截图补上了这一观察缺口。本人不能确认正常 Vesivo 授权窗口是否曾有同类提示，该问题保留为未知。

诊断只运行一次，无账号、无真实 attempt 参数、无凭据输入。它没有完成公开导航，也没有捕获到可定位的拒绝动作；进程后来已不在，未取得退出码，不能把59秒 watchdog 的设计写成已观察的退出原因。截图和首日志留在私有证据目录，[脱敏收据](../../evidence/phase4/public-visible-navigation-keychain-failure.json)仅绑定摘要，未将截图或原环境路径发布到 Git。

只读 `security` 元数据对照显示：正常宿主环境的默认链存在，搜索项存在，设置查询成功，没有临时签名链路径；按已编译诊断源码设置的私有 HOME/CFFIXED 环境没有默认链、搜索项0。查询没有读取 Item 或秘密，没有新建/删除/解锁/重置链，没有设置默认链/搜索列表/信任。这与截图相符，但元数据不证明 WebKit Item 访问结果或唯一根因，也不能证明正常产品从未弹窗。

正常产品边界另经源和封存字节核对：实际用过的五个 Native 启动器使用正常用户 HOME、没有 CFFIXED_USER_HOME；最终 build7 Info.plist 不含 LSEnvironment。飞书/Codex 的独立 HOME 和配置由其子进程专用，不把临时诊断的整个 Native 私有环境套用到产品。不会为浏览器问题回退外部 SDK 的宿主配置或登录。

A 只读研究官方实现确认：[WebKit 默认 WebCrypto master-key 实现](https://github.com/WebKit/WebKit/blob/main/Source/WebCore/crypto/cocoa/SerializedCryptoKeyWrapCocoa.mm)会使用 bundle 专属的安全项；[UIProcess 回退路径](https://github.com/WebKit/WebKit/blob/main/Source/WebKit/UIProcess/Cocoa/NavigationState.mm)并不因为使用非持久 WebsiteDataStore 就保证完全不接触 Keychain。公开 WK API 未见可注入 KeychainRef 的入口。此研究用于解释诊断限制，不用于证明本机已走过哪个 Item 调用。

不继续私有链 bootstrap：[Security 默认/搜索配置实现](https://github.com/apple-oss-distributions/Security/blob/main/OSX/libsecurity_keychain/lib/StorageManager.cpp)会持久保存并发通知，Dynamic 域不提供可写的进程默认链。私有 HOME 中 getter 为空，不能证明 setter 只影响私有目录；只创建一个私有链也不能让未指定 KeychainRef 的 WebKit 默认查询自动使用它。因此不执行这些设置，更不采用修改宿主后再恢复的办法声称零影响。

该路线已停止。下一步是正常产品内的 Native 内存脱敏分类、可信主窗手动只读取回，不改导航许可，不发真实流程。系统级提示需与 App 内容分开观察；遇到系统弹窗先记录并停下，不能只凭 App AX 未出现来判断没有弹窗。无需点击“还原为默认”。
