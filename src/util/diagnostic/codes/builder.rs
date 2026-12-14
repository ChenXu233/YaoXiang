//! 通用诊断构建器
//!
//! 支持模板参数化的错误消息构建器，替代 trait-per-error 设计

use crate::util::diagnostic::{Counterexample, Diagnostic, Severity};
use crate::util::i18n::error_lang;
use crate::util::span::Span;
use std::cell::RefCell;
use std::collections::HashMap;

thread_local! {
    /// 当前类型检查 walk 正在访问的节点 span（#324）
    static CURRENT_SPAN: RefCell<Option<Span>> = const { RefCell::new(None) };
}

/// walk 入口挂当前节点 span；返回的 guard Drop 时恢复前值（嵌套安全、早退安全）。
///
/// builder 构造诊断时的 span 解析优先级：显式 `.at()` > 此处上下文自动填 >
/// 都没有则按 `requires_span` 处理（debug panic / release 降级 E8001）。
pub fn push_current_span(span: Span) -> SpanGuard {
    let prev = CURRENT_SPAN.with(|cell| cell.replace(Some(span)));
    SpanGuard { prev }
}

/// 取当前 walk 上下文 span（不在 walk 内时为 None）
pub fn current_span() -> Option<Span> {
    CURRENT_SPAN.with(|cell| *cell.borrow())
}

/// [`push_current_span`] 的作用域句柄
pub struct SpanGuard {
    prev: Option<Span>,
}

impl Drop for SpanGuard {
    fn drop(&mut self) {
        CURRENT_SPAN.with(|cell| *cell.borrow_mut() = self.prev);
    }
}

/// 诊断构建器（支持模板参数）
#[derive(Debug, Clone)]
pub struct DiagnosticBuilder {
    code: &'static str,
    params: Vec<(&'static str, String)>,
    span: Option<Span>,
    related: Vec<Diagnostic>,
    severity: Option<Severity>,
    help_override: Option<String>,
    /// help 改从该 locales 平键渲染（per-call-site 模板，`with_help_key` 登记）。
    ///
    /// 同一错误码在不同发射点可能需要**不同形态**的 help（如 E1010 的
    /// 「缺必需形参」形态带缺失形参名列表，与通用「检查参数数量」不同句）。
    /// 键与错误码条目同住 locales JSON（字符串值，形如 `E1010.missing_named.help`），
    /// 渲染与回退链复用 [`I18nRegistry`] 同一管线——不引入第二套文案机制。
    help_key: Option<&'static str>,
    /// 值来自 locales 平键模板的参数（`param_from_key` 登记）。
    ///
    /// build 时用已收集的 params 渲染该键，结果作为对应 param 的值。用于
    /// E4018 反例段这类「段标题等用户可见文字」——它们必须在 locales 里，
    /// 随 message 同语言渲染，而不是在发射点硬编。
    template_params: Vec<(&'static str, &'static str)>,
    /// 结构化反例（精化/终止性反驳时附带，随 Diagnostic 输出到 JSON / MCP）
    counterexample: Option<Counterexample>,
}

impl DiagnosticBuilder {
    /// 创建新的诊断构建器
    pub fn new(code: &'static str) -> Self {
        Self {
            code,
            params: Vec::new(),
            span: None,
            related: Vec::new(),
            severity: None,
            help_override: None,
            help_key: None,
            template_params: Vec::new(),
            counterexample: None,
        }
    }

    /// 附加结构化反例（约束文本 + 变量赋值列表）。
    pub fn with_counterexample(
        mut self,
        constraint: impl Into<String>,
        assignments: Vec<(String, String)>,
    ) -> Self {
        self.counterexample = Some(Counterexample {
            constraint: constraint.into(),
            assignments,
        });
        self
    }

    /// 覆盖本错误码的默认 help（i18n 里的通用句子）。
    ///
    /// 同一个错误码在不同位置可能需不同的出路提示：如 E1002 的默认 help
    /// 是「使用正确的类型或添加类型转换」，但两个集合/容器类型相加时
    /// 该提示帮不上忙——知道具体是哪两个类型冲突、该怎么写才有用。
    pub fn with_help(
        mut self,
        help: impl Into<String>,
    ) -> Self {
        self.help_override = Some(help.into());
        self
    }

    /// 添加模板参数
    pub fn param(
        mut self,
        key: &'static str,
        value: impl Into<String>,
    ) -> Self {
        self.params.push((key, value.into()));
        self
    }

    /// 登记一个「值来自 locales 平键模板」的参数（issue #469 处 1/处 2 机制）。
    ///
    /// `build` 时用已收集的参数渲染 `template_key`，结果作为 `key` 的参数值。
    /// 用户可见的段标题 / 补充说明（如 E4018 的反例段标题）由此与 message
    /// 同语言渲染，发射点不得硬编任何语言的成品串。
    pub fn param_from_key(
        mut self,
        key: &'static str,
        template_key: &'static str,
    ) -> Self {
        self.template_params.push((key, template_key));
        self
    }

    /// help 改从该 locales 平键模板渲染（同码多 help 形态的 per-site 键）。
    ///
    /// 与 [`Self::with_help`] 的区别：`with_help` 接收**成品串**（发射点语言
    /// 固定）；本方法接收**键**，文案留在 locales、随 `error_lang()` 渲染。
    pub fn with_help_key(
        mut self,
        key: &'static str,
    ) -> Self {
        self.help_key = Some(key);
        self
    }

    /// 设置位置
    #[inline]
    pub fn at(
        mut self,
        span: Span,
    ) -> Self {
        self.span = Some(span);
        self
    }

    /// 添加相关诊断
    #[inline]
    pub fn with_related(
        mut self,
        related: Vec<Diagnostic>,
    ) -> Self {
        self.related = related;
        self
    }

    /// 设置严重级别（默认 Error）
    #[inline]
    pub fn severity(
        mut self,
        severity: Severity,
    ) -> Self {
        self.severity = Some(severity);
        self
    }

    /// 使用 error_lang() 自动获取语言构建 Diagnostic
    pub fn build(&self) -> Diagnostic {
        let i18n = I18nRegistry::new(error_lang());
        let template = i18n
            .get_template(self.code)
            .unwrap_or("Internal error: missing i18n template");

        // param_from_key 登记的参数：用已收集参数渲染 locales 平键模板，
        // 产物并入参数表（校验与渲染都用完整参数表）。同名键后并入者生效
        // （render_str 的参数表按收集序建 HashMap，后者覆盖）——发射点先经
        // 注册表快捷方法传入占位空串、再以 param_from_key 登记同键真值时，
        // 依赖的就是这一次序（issue #509 残留②的 constraint 参数位形态）。
        let mut params = self.params.clone();
        for (key, template_key) in &self.template_params {
            if let Some(rendered) = i18n.render_key(template_key, &self.params) {
                params.push((key, rendered));
            }
        }

        // 在 debug 模式下保持原有行为（会 panic）
        if cfg!(debug_assertions) {
            self.validate_params(template, &params);
        } else {
            // release 下回落：检查缺失参数并返回 E8001 (避免进程崩溃)
            let missing = self.find_missing_params(template, &params);
            if !missing.is_empty() {
                let message = format!(
                    "Internal diagnostic error: missing template parameter(s) for '{}'. template='{}', missing={:?}",
                    self.code, template, missing
                );
                let help = format!(
                    "Please report this issue. Available params: {:?}",
                    params.iter().map(|(k, _)| *k).collect::<Vec<_>>()
                );

                let mut diagnostic =
                    Diagnostic::error("E8001".to_string(), message, help, self.span);

                if !self.related.is_empty() {
                    diagnostic = diagnostic.with_related(self.related.clone());
                }

                return diagnostic;
            }
        }

        // 正常路径：渲染并返回 Diagnostic
        let message = if template.is_empty() {
            // 对于 E1090 等特殊错误码，从 zen_message 获取消息
            i18n.get_zen_message(self.code)
                .unwrap_or_else(|| i18n.render(template, &params))
        } else {
            i18n.render(template, &params)
        };
        let help = match (&self.help_override, &self.help_key) {
            // with_help 成品串覆盖（调用点明确知道自己要什么）优先级最高
            (Some(h), _) => h.clone(),
            // with_help_key：per-call-site 键，文案在 locales（issue #469 处 1）
            (None, Some(key)) => i18n.render_key(key, &params).unwrap_or_default(),
            // 默认：该码在 locales 的 help 模板
            (None, None) => i18n.render_help(self.code, &params),
        };

        // #324：span 强制——显式 .at() > walk 上下文自动填 > 都没有则按模式处理
        // （debug panic 拒绝构造；release 降级 E8001，与上方参数校验同策略）。
        // 降级诊断的 message/help 文案在 locales（`E8001.span_missing.*`，issue
        // #509 残留①）——发射点不硬编成品串；唯一变量参数是诊断码。
        let span = match self.effective_span() {
            Ok(span) => span,
            Err(()) => {
                let code_param = self.code.to_string();
                let message = i18n
                    .render_key(
                        "E8001.span_missing.message",
                        &[("code", code_param.clone())],
                    )
                    // 链上 miss 的兜底串是 dev 面防御（与上方缺参降级路径的英文
                    // 内部串同策略），非用户文案；debug 下 render_key 的护栏先行报错
                    .unwrap_or_else(|| {
                        format!(
                            "E8001: diagnostic {code_param} missing span (compiler bug, see #324)"
                        )
                    });
                if cfg!(debug_assertions) {
                    panic!("{}", message);
                }
                let help = i18n
                    .render_key("E8001.span_missing.help", &[])
                    .unwrap_or_default();
                let mut diagnostic = Diagnostic::error("E8001".to_string(), message, help, None);
                if !self.related.is_empty() {
                    diagnostic = diagnostic.with_related(self.related.clone());
                }
                return diagnostic;
            }
        };

        // 根据 severity 创建诊断（W 前缀警告码缺省 Warning，#321 M2）
        let effective_severity = self.severity.or_else(|| {
            if self.code.starts_with('W') {
                Some(Severity::Warning)
            } else {
                None
            }
        });
        let mut diagnostic = match effective_severity {
            Some(Severity::Warning) => {
                Diagnostic::warning(self.code.to_string(), message, help, span)
            }
            Some(Severity::Info) => Diagnostic::info(self.code.to_string(), message, help, span),
            Some(Severity::Hint) => Diagnostic::hint(self.code.to_string(), message, help, span),
            Some(Severity::Error) | None => {
                Diagnostic::error(self.code.to_string(), message, help, span)
            }
        };

        if !self.related.is_empty() {
            diagnostic = diagnostic.with_related(self.related.clone());
        }
        if let Some(counterexample) = self.counterexample.clone() {
            diagnostic = diagnostic.with_counterexample(counterexample);
        }

        diagnostic
    }

    /// #324：span 解析——显式 `.at()` > walk 上下文自动填 > 都没有且要求 span 时 Err。
    ///
    /// Err 不携带文案：唯一违规形态的变量参数（诊断码）就在 `self.code` 上，
    /// 文案本体在 locales（`E8001.span_missing.message` / `.help`，issue #509
    /// 残留①），由 [`Self::build`] 渲染——debug panic 与 release 降级诊断同源。
    fn effective_span(&self) -> Result<Option<Span>, ()> {
        if let Some(span) = self.span {
            return Ok(Some(span));
        }
        if let Some(span) = current_span() {
            return Ok(Some(span));
        }
        if super::code_requires_span(self.code) {
            Err(())
        } else {
            Ok(None)
        }
    }

    /// 查找模板中缺失的参数
    fn find_missing_params(
        &self,
        template: &str,
        params: &[(&'static str, String)],
    ) -> Vec<String> {
        let param_keys: std::collections::HashSet<&'static str> =
            params.iter().map(|(k, _)| *k).collect();

        let mut chars = template.chars().peekable();
        let mut missing = Vec::new();
        while let Some(c) = chars.next() {
            if c == '{' {
                let mut key = String::new();
                while let Some(&c) = chars.peek() {
                    if c == '}' {
                        chars.next();
                        if !key.is_empty() && !param_keys.contains(key.as_str()) {
                            missing.push(key.clone());
                        }
                        break;
                    }
                    key.push(c);
                    chars.next();
                }
            }
        }
        missing
    }

    /// 验证所有占位符都有对应参数（debug 模式下 panic）
    fn validate_params(
        &self,
        template: &str,
        params: &[(&'static str, String)],
    ) {
        let missing = self.find_missing_params(template, params);
        if !missing.is_empty() {
            panic!(
                "Missing parameter(s) {:?} for error code '{}'. Available: {:?}",
                missing,
                self.code,
                params.iter().map(|(k, _)| *k).collect::<Vec<_>>()
            );
        }
    }
}

/// 单个错误码信息（用于 I18nRegistry）
#[derive(Debug, Clone)]
pub struct ErrorInfo<'a> {
    pub title: &'a str,
    pub help: &'a str,
    pub example: Option<&'a str>,
    pub error_output: Option<&'a str>,
}

/// i18n 展示文案注册表（编译期从 JSON 加载，运行时零查表）
#[derive(Debug, Clone)]
pub struct I18nRegistry {
    /// 本注册表的语言代码（`render_key` 的回退链以此为起点）
    lang: &'static str,
    /// 消息模板（含 {param} 占位符）
    templates: HashMap<&'static str, &'static str>,
    /// 标题
    titles: HashMap<&'static str, &'static str>,
    /// 帮助信息
    helps: HashMap<&'static str, &'static str>,
    /// 示例代码
    examples: HashMap<&'static str, &'static str>,
    /// 错误输出示例
    error_outputs: HashMap<&'static str, &'static str>,
    /// 禅意消息（用于 E1090 彩蛋）
    zen_messages: HashMap<&'static str, &'static str>,
}

/// 将 String 转换为 &'static str
fn to_static_string(s: String) -> &'static str {
    Box::leak(s.into_boxed_str())
}

/// 加载 i18n 数据（从统一 locale 加载器的 ErrorEntry 构建）
fn build_registry(lang: &str) -> I18nRegistry {
    let mut templates = HashMap::new();
    let mut titles = HashMap::new();
    let mut helps = HashMap::new();
    let mut examples = HashMap::new();
    let mut error_outputs = HashMap::new();
    let mut zen_messages = HashMap::new();

    if let Some(entries) = crate::util::i18n::error_entries(lang) {
        for (code, info) in entries {
            let code_static: &'static str = to_static_string(code.clone());
            if let Some(tmpl) = &info.template {
                templates.insert(code_static, to_static_string(tmpl.clone()));
            }
            titles.insert(code_static, to_static_string(info.title.clone()));
            helps.insert(code_static, to_static_string(info.help.clone()));

            if let Some(ex) = &info.example {
                examples.insert(code_static, to_static_string(ex.clone()));
            }
            if let Some(out) = &info.error_output {
                error_outputs.insert(code_static, to_static_string(out.clone()));
            }
            if let Some(zen) = &info.zen_message {
                zen_messages.insert(code_static, to_static_string(zen.clone()));
            }
        }
    }

    I18nRegistry {
        lang: to_static_string(lang.to_string()),
        templates,
        titles,
        helps,
        examples,
        error_outputs,
        zen_messages,
    }
}

/// 沿回退链查找第一个命中的注册表（#325：bot 异步补齐窗口期输出仍可读）
fn chain_lookup<'a, T>(
    chain: &[&'a I18nRegistry],
    f: impl Fn(&'a I18nRegistry) -> Option<T>,
) -> Option<T> {
    chain.iter().find_map(|r| f(r))
}

impl I18nRegistry {
    /// key 级回退链：请求语言 → en → zh（zh 为构建期门槛保证齐全的人工源）
    fn fallbacks(&self) -> Vec<&Self> {
        let en = Self::new("en");
        let zh = Self::new("zh");
        let mut chain = vec![self];
        if !std::ptr::eq(self, en) {
            chain.push(en);
        }
        if !std::ptr::eq(self, zh) && !std::ptr::eq(en, zh) {
            chain.push(zh);
        }
        chain
    }

    /// 根据语言代码获取注册表（从统一 locale 加载器读取，与 MSG 翻译同源）
    pub fn new(lang: &str) -> &'static Self {
        use std::collections::HashMap;
        use std::sync::LazyLock;

        static REGISTRIES: LazyLock<HashMap<String, I18nRegistry>> = LazyLock::new(|| {
            let mut map = HashMap::new();
            for lang in crate::util::i18n::available_langs() {
                let registry = build_registry(lang);
                map.insert(lang.to_string(), registry);
            }
            map
        });

        REGISTRIES
            .get(lang)
            .or_else(|| REGISTRIES.get("zh"))
            .or_else(|| REGISTRIES.get("en"))
            .expect("No i18n registry found")
    }

    /// 获取错误信息
    pub fn get_info(
        &self,
        code: &str,
    ) -> Option<ErrorInfo<'_>> {
        chain_lookup(&self.fallbacks(), |r| {
            let title = r.titles.get(code)?;
            Some(ErrorInfo {
                title,
                help: r.helps.get(code).copied().unwrap_or(""),
                example: r.examples.get(code).copied(),
                error_output: r.error_outputs.get(code).copied(),
            })
        })
    }

    /// 获取消息模板（含 {param} 占位符）
    pub fn get_template(
        &self,
        code: &str,
    ) -> Option<&'static str> {
        chain_lookup(&self.fallbacks(), |r| r.templates.get(code).copied())
    }

    /// 获取标题
    pub fn get_title(
        &self,
        code: &str,
    ) -> String {
        chain_lookup(&self.fallbacks(), |r| r.titles.get(code).copied())
            .map(|s| s.to_string())
            .unwrap_or_else(|| code.to_string())
    }

    /// 获取帮助信息
    pub fn get_help(
        &self,
        code: &str,
    ) -> String {
        chain_lookup(&self.fallbacks(), |r| r.helps.get(code).copied())
            .map(|s| s.to_string())
            .unwrap_or_default()
    }

    /// 获取示例代码
    pub fn get_example(
        &self,
        code: &str,
    ) -> Option<String> {
        chain_lookup(&self.fallbacks(), |r| r.examples.get(code).copied()).map(|s| s.to_string())
    }

    /// 获取错误输出示例
    pub fn get_error_output(
        &self,
        code: &str,
    ) -> Option<String> {
        chain_lookup(&self.fallbacks(), |r| r.error_outputs.get(code).copied())
            .map(|s| s.to_string())
    }

    /// 获取禅意消息（用于 E1090 彩蛋）
    pub fn get_zen_message(
        &self,
        code: &str,
    ) -> Option<String> {
        self.zen_messages.get(code).map(|s| s.to_string())
    }

    /// 渲染模板（编译期完成，运行时零开销）
    pub fn render(
        &self,
        template: &'static str,
        params: &[(&'static str, String)],
    ) -> String {
        Self::render_str(template, params)
    }

    /// 渲染 locales 平键模板（per-call-site 键，如 `E1010.missing_named.help`）。
    ///
    /// 键与错误码条目同住 locale JSON（字符串值），加载与渲染复用同一管线；
    /// 回退方向与错误码条目的 `Self::fallbacks` 一致（请求语言 → en → zh）。
    /// 键在整条回退链上都不存在时返回 `None`（调用方按缺参策略兜底）。
    ///
    /// #509 残留⑤护栏：本方法的键都是发射点的 `'static` 字面量，六个 locale
    /// 文件的键集已机械对账（codes/tests 的键集对账测试）——整条链 miss 说明
    /// 键拼错或键集漂移，help 会静默置空省略、与 message 缺参的 debug panic
    /// 策略不对称。debug 下此情形直接断言失败，让漂移在测试期暴露。
    pub fn render_key(
        &self,
        key: &str,
        params: &[(&'static str, String)],
    ) -> Option<String> {
        let mut found = None;
        for lang in [self.lang, "en", "zh"] {
            if let Some(template) = crate::util::i18n::translation_for(lang, key) {
                found = Some(Self::render_str(&template, params));
                break;
            }
        }
        debug_assert!(
            found.is_some(),
            "per-site 键 '{key}' 在整条回退链（{} → en → zh）上都不存在：help 将静默置空省略。键是发射点 'static 字面量且六文件键集已机械对账，整链 miss = 键拼错或键集漂移（issue #469 机制 / #509 残留⑤护栏）",
            self.lang
        );
        found
    }

    /// 模板渲染算法（参数占位 `{key}` 替换，缺参占位符保留原样）。
    ///
    /// [`Self::render`] 与 [`Self::render_key`] 共用；独立成关联函数是因为
    /// `render_key` 的模板来自运行时查询（`String`，非 `'static`）。
    pub fn render_str(
        template: &str,
        params: &[(&'static str, String)],
    ) -> String {
        let mut result = String::with_capacity(template.len() + 64);
        let mut chars = template.chars().peekable();
        let param_map: HashMap<&str, &str> = params.iter().map(|(k, v)| (*k, v.as_str())).collect();

        while let Some(c) = chars.next() {
            if c == '{' {
                let mut key = String::new();
                while let Some(&c) = chars.peek() {
                    if c == '}' {
                        chars.next();
                        if let Some(value) = param_map.get(key.as_str()) {
                            result.push_str(value);
                        } else {
                            // 占位符不存在时保留原样
                            result.push('{');
                            result.push_str(&key);
                            result.push('}');
                        }
                        break;
                    }
                    key.push(c);
                    chars.next();
                }
            } else {
                result.push(c);
            }
        }
        result
    }

    /// 渲染帮助信息
    pub fn render_help(
        &self,
        code: &str,
        params: &[(&'static str, String)],
    ) -> String {
        if let Some(help) = chain_lookup(&self.fallbacks(), |r| r.helps.get(code).copied()) {
            self.render(help, params)
        } else {
            String::new()
        }
    }
}

#[cfg(test)]
mod fallback_tests {
    use super::*;
    use std::collections::HashMap;

    /// 构造仅含指定 (code, template) 条目的注册表（title 取 code 自身便于断言）
    fn registry_with(entries: &[(&'static str, &'static str)]) -> I18nRegistry {
        let mut templates = HashMap::new();
        let mut titles = HashMap::new();
        for (code, tpl) in entries {
            templates.insert(*code, *tpl);
            titles.insert(*code, *code);
        }
        I18nRegistry {
            lang: "zh",
            templates,
            titles,
            helps: HashMap::new(),
            examples: HashMap::new(),
            error_outputs: HashMap::new(),
            zen_messages: HashMap::new(),
        }
    }

    #[test]
    fn test_chain_lookup_falls_back_to_next_registry() {
        let en = registry_with(&[("E9000", "en E9000")]);
        let zh = registry_with(&[("E9000", "zh E9000"), ("E9001", "zh E9001")]);
        let chain = [&en, &zh];

        // 命中链首：不回退
        assert_eq!(
            chain_lookup(&chain, |r| r.templates.get("E9000").copied()),
            Some("en E9000")
        );
        // 链首缺失：回退到下一级
        assert_eq!(
            chain_lookup(&chain, |r| r.templates.get("E9001").copied()),
            Some("zh E9001")
        );
        // 全链缺失：None（上层决定缺省值）
        assert_eq!(
            chain_lookup(&chain, |r| r.templates.get("E9999").copied()),
            None
        );
    }

    #[test]
    fn test_fallbacks_dedup_real_registries() {
        // ja/ja 回退链 = [ja, en, zh] 三级
        let ja = I18nRegistry::new("ja");
        assert_eq!(ja.fallbacks().len(), 3);
        // zh 自身即链尾，不重复入链
        let zh = I18nRegistry::new("zh");
        assert_eq!(zh.fallbacks().len(), 2);
        // en 在链中只出现一次
        let en = I18nRegistry::new("en");
        assert_eq!(en.fallbacks().len(), 2);
    }

    #[test]
    fn test_real_registry_fallback_template_readable() {
        // 真实注册表：所有码在 zh 齐全（构建期门槛保证），任意语言查询都能取到模板
        let ja = I18nRegistry::new("ja");
        assert!(
            ja.get_template("E1001").is_some(),
            "E1001 模板经回退链应可读"
        );
    }
}

#[cfg(test)]
mod span_enforcement_tests {
    use super::*;
    use crate::util::diagnostic::ErrorCodeDefinition;
    use crate::util::span::Position;

    fn test_span() -> Span {
        Span::new(Position::new(1, 1), Position::new(1, 5))
    }

    #[test]
    #[should_panic(expected = "missing span")]
    fn test_required_span_panics_without_context() {
        // E1002 非豁免码：无显式 .at() 且不在 walk 上下文 → 拒绝构造。
        // panic 文案经 locales 渲染（#509 残留①：文案不在发射点硬编）——
        // 钉住 en 使断言与环境语言配置无关（先例：arg_binding.rs 同款写法）。
        crate::util::i18n::set_lang_from_string("en".to_string());
        let _ = ErrorCodeDefinition::type_mismatch("Int", "String").build();
    }

    #[test]
    fn test_exempt_code_builds_without_span() {
        // E8001 豁免：无上下文可直接构造
        let diag = ErrorCodeDefinition::internal_error("boom").build();
        assert!(diag.span.is_none());
    }

    #[test]
    fn test_walk_context_autofills_span() {
        let span = test_span();
        let guard = push_current_span(span);
        let diag = ErrorCodeDefinition::type_mismatch("Int", "String").build();
        drop(guard);
        assert_eq!(diag.span, Some(span), "walk 上下文应自动填入 span");
    }

    #[test]
    fn test_explicit_at_overrides_context() {
        let ctx_span = test_span();
        let explicit = Span::new(Position::new(9, 9), Position::new(9, 12));
        let guard = push_current_span(ctx_span);
        let diag = ErrorCodeDefinition::type_mismatch("Int", "String")
            .at(explicit)
            .build();
        drop(guard);
        assert_eq!(diag.span, Some(explicit), "显式 .at() 应优先于上下文");
    }

    #[test]
    fn test_guard_nesting_restores_previous() {
        let outer = test_span();
        let inner = Span::new(Position::new(5, 5), Position::new(5, 8));

        let g1 = push_current_span(outer);
        assert_eq!(current_span(), Some(outer));
        {
            let g2 = push_current_span(inner);
            assert_eq!(current_span(), Some(inner));
            drop(g2);
        }
        assert_eq!(current_span(), Some(outer), "内层 drop 应恢复外层");
        drop(g1);
        assert_eq!(current_span(), None, "最外层 drop 应清空上下文");
    }
}
