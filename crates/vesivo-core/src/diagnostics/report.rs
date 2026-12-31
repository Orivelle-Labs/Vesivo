use super::*;
use chrono::FixedOffset;

impl Operation {
    fn labels(self) -> (&'static str, &'static str) {
        match self {
            Self::Authorize => ("飞书连接", "飞书授权"),
            Self::Restore => ("飞书连接", "恢复飞书登录"),
            Self::Extend => ("飞书连接", "申请扩展权限"),
            Self::Check => ("飞书连接", "核对飞书登录"),
            Self::SaveMemory => ("记忆", "保存记忆"),
            Self::ManageMemory => ("记忆", "更新记忆"),
            Self::OrganizeMemory => ("记忆", "整理已确认记忆"),
            Self::ResolveMemory => ("记忆", "处理记忆整理建议"),
            Self::DeleteMemory => ("记忆", "删除记忆"),
            Self::Learn => ("学习", "立即学习"),
            Self::Scheduled => ("学习", "定期总结"),
            Self::Conversation => ("学习", "会话总结"),
            Self::Extract => ("任务", "提取任务"),
            Self::Focus => ("关注", "关注分析"),
            Self::FocusRetry => ("关注", "重试关注分析"),
            Self::MessageImage => ("任务", "处理消息图片"),
        }
    }
}
impl Stage {
    fn labels(self) -> (&'static str, &'static str) {
        match self {
            Self::Preparation => ("准备连接", "已就绪"),
            Self::Config => ("检查本机配置", "要求设备绑定"),
            Self::Browser => ("发起网页授权", "已请求打开授权页"),
            Self::Wait => ("等待授权结果", "已开始查询"),
            Self::Exchange => ("换取登录凭据", "组件报告完成"),
            Self::Readback => ("读取本机登录", "已验证 DPoP"),
            Self::Reread => ("再次读取本机登录", "已验证 DPoP"),
            Self::Identity => ("核对本人身份", "已核对"),
            Self::Refresh => ("检查续期结果", "已验证 DPoP"),
            Self::Protection => ("核对请求保护", "已核对"),
            Self::MemoryGlobal => ("提交修改", "在全部会话中使用"),
            Self::MemoryChat => ("提交修改", "仅在指定会话中使用"),
            Self::MemoryEnable => ("提交修改", "启用记忆"),
            Self::MemoryDisable => ("提交修改", "停用记忆"),
            Self::MemoryConfirm => ("提交修改", "确认记忆"),
            Self::MemoryDismiss => ("提交修改", "忽略建议"),
            Self::Revision => ("核对记录版本", "已通过"),
            Self::Retry => ("刷新后重新提交", "已受理"),
            Self::Save => ("写入本机", "已完成"),
            Self::Scope => ("检查处理范围", "已通过"),
            Self::FocusRead => ("读取关注消息", "已读取"),
            Self::FocusRecovery => ("启动时核对关注队列", "已核对"),
            Self::ReadImage => ("读取消息图片", "已读取"),
            Self::Model => ("请求模型", "已返回"),
            Self::Validate => ("校验模型结果", "已通过"),
            Self::Commit => ("更新本机记录", "已完成"),
        }
    }
}
impl Code {
    fn label(self) -> &'static str {
        match self {
            Self::Ok => "已完成",
            Self::Prepared => "已恢复配置",
            Self::Recovered => "刷新后已保存",
            Self::NoChange => "无需更新",
            Self::Cancelled => "已取消",
            Self::Expired => "授权已过期",
            Self::Declined => "未同意授权",
            Self::ChallengeRequired => "待本人安全确认",
            Self::MissingScope => "缺少所需权限",
            Self::BearerIssued => "未取得设备绑定",
            Self::DpopRequired => "未确认设备绑定",
            Self::DpopUnbound => "旧登录未绑定设备",
            Self::DpopReadback => "本机登录核对失败",
            Self::DpopKeyUnavailable | Self::DpopKeyMissing => "设备密钥不可用",
            Self::DpopTokenRejected => "设备证明被拒绝",
            Self::DpopProofFailed => "未生成设备证明",
            Self::DpopClockSyncFailed => "签名时间同步失败",
            Self::DpopConfig | Self::DpopMode => "本机配置未通过校验",
            Self::DpopProvider => "密钥存储不符合要求",
            Self::DpopMetadata => "保护状态不完整",
            Self::DpopBindingMismatch => "设备密钥不匹配",
            Self::IdentityMismatch => "账号不一致",
            Self::StaleRevision => "状态已更新",
            Self::MemoryChanged => "记忆已更新",
            Self::InvalidSummary => "总结未通过校验",
            Self::InvalidTasks => "任务未通过校验",
            Self::InvalidFocus => "分析结果未通过校验",
            Self::ModelService => "模型服务暂时不可用",
            Self::ModelUsage => "模型用量不完整",
            Self::Unsupported => "当前请求不受支持",
            Self::ScopeChanged => "处理范围已变化",
            Self::Network => "网络连接失败",
            Self::Permission => "权限受限",
            Self::RateLimit => "请求受限",
            Self::Protocol => "结果无法核对",
            Self::Storage => "本机存储异常",
            Self::Auth => "登录验证失败",
            Self::Process => "操作已中断",
            Self::Conflict => "状态冲突",
            Self::Validation => "输入校验失败",
            Self::Unknown => "原因未确认",
        }
    }
    fn as_str(self) -> String {
        s(&json!(self)).to_owned()
    }
    // Both the conversation and the exported report use this closed vocabulary.
    // Never display a model response or a transport error as a failure reason.
    pub(super) fn focus_reason(self) -> &'static str {
        match self {
            Self::InvalidFocus => "模型返回的分析结果未通过校验。",
            Self::ScopeChanged | Self::Conflict => "原消息或关注范围已变化。",
            Self::Permission | Self::Expired => "关注已暂停、到期或授权已变化。",
            Self::Network => "网络连接失败或请求超时。",
            Self::ModelService => "模型服务暂时不可用，请稍后重试。",
            Self::ModelUsage => "模型未报告完整用量，请核对模型服务。",
            Self::RateLimit => "请求过于频繁，请稍后重试。",
            Self::Protocol => "无法核对模型或服务返回的结果。",
            Self::Storage => "本机读取或保存消息时出错。",
            Self::Auth => "未能通过身份或模型凭据验证。",
            Self::Process | Self::Cancelled => "本次分析在完成前停止。",
            Self::Unsupported => "当前服务无法处理本次请求。",
            Self::Validation => "消息或请求格式未通过校验。",
            _ => "未能确定中断原因。",
        }
    }
}
impl Record {
    fn explanation(&self) -> (&'static str, &'static str) {
        use Code::*;
        if self.operation == Operation::MessageImage {
            return ("未能处理消息中的图片。", "请在飞书查看原图，来信已保留。");
        }
        if self.operation == Operation::Check && self.code == Auth {
            return (
                "飞书登录暂时不可用。",
                "请重新连接飞书，核对本人账号后继续。",
            );
        }
        if matches!(self.operation, Operation::Focus | Operation::FocusRetry) {
            return match self.code {
                Ok => ("已更新关注动态。", "可在会话的「关注」中查看进展。"),
                NoChange => ("本次没有需要更新的关注动态。", "无需进一步操作。"),
                Permission | Expired | Auth => {
                    (self.code.focus_reason(), "请先核对收信、代理和模型设置。")
                }
                _ => (
                    self.code.focus_reason(),
                    "请核对失败步骤，可在对应群的「关注」中手动重试。",
                ),
            };
        }
        match self.code {
            BearerIssued => (
                "飞书返回了普通凭据（Bearer），不满足设备绑定（DPoP）要求。",
                "可将本次诊断摘要提供给飞书支持，核对凭据签发情况。",
            ),
            DpopRequired => (
                "未能确认登录凭据已绑定本机。",
                "组件没有明确报告凭据类型。请保留本次摘要，核对失败阶段。",
            ),
            DpopReadback => (
                "授权组件已报告成功，本机未能核对登录凭据。",
                "请检查是否使用原账号和原应用。未使用未验证的登录继续请求。",
            ),
            DpopUnbound => ("本机保存的登录没有绑定设备。", "请使用原飞书账号重新授权。"),
            DpopClockSyncFailed => (
                "本机签名时间未能与飞书同步。",
                "请检查本机的日期、时间和网络。",
            ),
            Expired => ("授权在有效期内没有完成。", "可从飞书连接入口重新发起授权。"),
            Declined => ("本人未同意此次授权。", "本次连接已停止。"),
            Prepared => ("已恢复本机配置。", "仍需完成飞书账号授权。"),
            Recovered => (
                "后台状态有更新，刷新后已完成保存。",
                "首次请求未执行。重新核对后只重试了一次。",
            ),
            StaleRevision | MemoryChanged => {
                ("提交时本机记录已更新。", "本次请求未执行，请核对最新内容。")
            }
            InvalidSummary => (
                "模型返回的总结未通过校验。",
                "失败批次未写入新记忆，请核对学习范围后再试。",
            ),
            InvalidTasks => (
                "模型返回的任务未通过校验。",
                "未新增本批待办。可在会话中手动加入任务。",
            ),
            ScopeChanged => (
                "处理期间原始记录或授权范围发生变化。",
                "已停止使用该批结果。",
            ),
            NoChange => ("本次没有需要更新的内容。", "无需进一步操作。"),
            Ok if self.token_type == Some(TokenType::Bearer) => (
                "已核对本人身份，当前登录使用普通凭据（Bearer）。",
                "可在「飞书账号 → 授权详情」查看令牌类型和到期时间。",
            ),
            Ok => match self.operation {
                Operation::Authorize
                | Operation::Restore
                | Operation::Extend
                | Operation::Check => (
                    "已核对设备绑定与本人身份。",
                    "可在飞书账号中查看权限和登录状态。",
                ),
                Operation::Extract => ("提取结果通过校验，待办已更新。", "任务提取不会发送回复。"),
                _ => ("本机处理已完成。", "无需进一步操作。"),
            },
            Cancelled => ("操作已取消。", "已停止本次处理。"),
            _ => (
                self.code.label(),
                "请核对下方处理过程。如需协助，可分享本次诊断摘要。",
            ),
        }
    }
    pub(super) fn view(&self) -> V {
        let (module, task) = self.operation.labels();
        let (lead, text) = self.explanation();
        let warn = !matches!(
            self.code,
            Code::Ok | Code::Prepared | Code::Recovered | Code::NoChange | Code::Cancelled
        );
        let result = self.code.label();
        let title = format!(
            "{task}{}",
            if warn {
                "未完成"
            } else if self.code == Code::Cancelled {
                "已取消"
            } else {
                "已完成"
            }
        );
        let tz =
            FixedOffset::east_opt(self.offset).unwrap_or_else(|| FixedOffset::east_opt(0).unwrap());
        let fmt = |at, pattern: &str| {
            tz.timestamp_millis_opt(at)
                .single()
                .map(|t| t.format(pattern).to_string())
                .unwrap_or_else(|| "—".into())
        };
        let zone = format!("UTC{tz}");
        let date = fmt(self.start_ms, "%Y-%m-%d");
        let at = fmt(self.start_ms, "%H:%M:%S");
        let short = self.id.simple().to_string()[..8].to_ascii_uppercase();
        let number = format!("{}-{}", &short[..4], &short[4..]);
        let cost = if self.elapsed_ms < 1000 {
            format!("{} 毫秒", self.elapsed_ms)
        } else {
            format!("{:.1} 秒", self.elapsed_ms as f64 / 1000.)
        };
        let mut trail = Vec::new();
        let has = |stage| self.steps.iter().any(|p| p.0 == stage);
        for (i, (step, time)) in self.steps.iter().enumerate() {
            let (name, ok) = step.labels();
            let last = i + 1 == self.steps.len();
            let (comment, state) = if last && self.code == Code::BearerIssued {
                ("仅返回 Bearer", "warn")
            } else if last && self.code == Code::Cancelled {
                (result, "off")
            } else if last && warn {
                (result, "warn")
            } else if *step == Stage::Revision && self.initial.is_some() {
                ("尚未执行", "warn")
            } else if *step == Stage::Readback && has(Stage::Reread) {
                ("读到旧登录", "warn")
            } else if *step == Stage::Config && self.preferred {
                ("优先设备绑定", "ok")
            } else if matches!(step, Stage::Readback | Stage::Reread | Stage::Refresh)
                && self.token_type == Some(TokenType::Bearer)
            {
                ("已核对 Bearer", "ok")
            } else if last && self.code == Code::NoChange {
                (result, "ok")
            } else {
                (ok, "ok")
            };
            trail.push((fmt(*time, "%H:%M:%S%.3f"), name, comment, state));
        }
        if warn && has(Stage::Exchange) && !has(Stage::Readback) {
            trail.push(("—".into(), Stage::Readback.labels().0, "未执行", "off"));
        }
        if warn
            && matches!(
                self.operation,
                Operation::Authorize | Operation::Extend | Operation::Restore
            )
            && !has(Stage::Identity)
        {
            trail.push(("—".into(), Stage::Identity.labels().0, "未执行", "off"));
        }
        if matches!(
            self.code,
            Code::InvalidSummary | Code::InvalidTasks | Code::InvalidFocus
        ) {
            trail.push(("—".into(), Stage::Commit.labels().0, "未执行", "off"));
        }
        let env = &self.environment;
        let [major, minor, fix] = env.version;
        let app = if env.build == 0 {
            "开发版".to_owned()
        } else {
            format!("{major}.{minor}.{fix}（构建 {}）", env.build)
        };
        let os = match (env.mac, env.windows_build) {
            (Some([a, b]), None) => format!("macOS {a}.{b}"),
            (None, Some(build)) => format!("Windows（内部版本 {build}）"),
            _ => "系统版本未提供".to_owned(),
        };
        let arch = if env.arm { "arm64" } else { "x86_64" };
        let mut fields = vec![("Vesivo", app), ("运行环境", format!("{os} · {arch}"))];
        let mut code = self.code.as_str();
        if module == "飞书连接" {
            let [a, b, c] = env.cli;
            fields.push(("飞书 CLI", format!("{a}.{b}.{c}")));
            if has(Stage::Exchange) {
                fields.push(("授权方式", "设备授权（分步）".into()));
            }
            if has(Stage::Config) && !matches!(self.code, Code::DpopMode | Code::DpopConfig) {
                fields.push(if self.preferred {
                    ("本机策略", "DPoP · preferred".into())
                } else {
                    ("本机要求", "DPoP · required".into())
                });
            }
            if let Some(token) = self.token_type {
                let name = match token {
                    TokenType::Dpop => "DPoP",
                    TokenType::Bearer => "Bearer",
                };
                fields.push(("登录凭据类型", name.into()));
            }
            if self.code == Code::BearerIssued {
                code = "dpop_required".into();
                fields.push(("组件报告", code.clone()));
                fields.push(("Vesivo 分类", self.code.as_str()));
            }
            if let Some(tag) = self.app_tag {
                fields.push(("本机应用标识", format!("{tag:012X}")));
            }
            let log_id = self
                .feishu_log_id
                .as_deref()
                .filter(|id| has(Stage::Exchange) && valid_feishu_log_id(id));
            fields.push(("飞书请求编号", log_id.unwrap_or("本次未提供").into()));
        }
        if matches!(self.operation, Operation::Focus | Operation::FocusRetry)
            && let Some(status @ 300..=599) = self.model_status
        {
            fields.push(("模型服务", format!("HTTP {status}")));
        }
        if let Some(first) = self.initial {
            fields.push(("首次结果", first.as_str()));
            fields.push(("自动重试", format!("{} 次", u8::from(has(Stage::Retry)))));
        }
        if self.code != Code::BearerIssued {
            fields.push(("结果代码", code.clone()));
        }
        let mut summary =
            format!("本机编号  {number}    {date} {at} ({zone})\n{title} · {cost}\n{lead}\n");
        for (time, name, value, _) in &trail {
            summary.push_str(&format!("\n{time}  {name}  {value}"));
        }
        summary.push('\n');
        for (key, value) in &fields {
            summary.push_str(&format!("\n{key}  {value}"));
        }
        if self.code == Code::BearerIssued {
            summary.push_str("\n\n请核对本次设备授权为何返回 Bearer。");
        }
        json!({"id":self.id,"number":number,"module":module,"task":task,"title":title,"lead":lead,"text":text,"result":result,"warn":warn,"code":code,"date":date,"at":at,"zone":zone,"cost":cost,"fields":fields,"trail":trail,"summary":summary})
    }
}
