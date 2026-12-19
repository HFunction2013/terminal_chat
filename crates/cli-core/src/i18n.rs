//! 运行时 i18n 词典与语言解析。
//!
//! 插件在初始化阶段经 `register_i18n_entry` 上报编译期词典条目
//! （key/en/zh-cn/zh-tw/ja）；UI 注册表只存 i18n key，查询时按当前语言现译，
//! 不在注册时固化译文快照。
//!
//! 语言来源：全局选项 `LANGUAGE` 优先（core 内部直读，不经 FFI）；选项缺失或
//! 无法解析时回退进程环境变量（`LANG` → `LC_ALL`），再回退英文。
//!
//! 回退链：`ja -> zh-tw -> zh-cn -> en`；`zh-tw -> zh-cn -> en`；`zh-cn -> en`。

use ::safer_ffi::prelude::*;
use cli_core_types::Result;
use hook_macro::register_hook;
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{LazyLock, Mutex};

/// 支持的语言（内部枚举；序号经 FFI 对外暴露：En=0，ZhCn=1，ZhTw=2，Ja=3）。
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Lang {
    En,
    ZhCn,
    ZhTw,
    Ja,
}

/// 运行时词典条目。
struct DictEntry {
    owner: String,
    en: String,
    zh: String,
    zh_tw: String,
    ja: String,
}

static DICT: LazyLock<Mutex<HashMap<String, DictEntry>>> =
    LazyLock::new(|| Mutex::new(HashMap::new()));

/// 归一化一个 locale 片段：去首尾空白、小写、`_` 归一为 `-`。
fn normalize_locale(s: &str) -> String {
    s.trim().to_ascii_lowercase().replace('_', "-")
}

/// 把 `zh` 开头的标签归类到简体/繁体：脚本子标签（`hans` / `hant`）优先，
/// 其次是区域子标签（`tw` / `hk` / `mo` 视为繁体），都无法判断时按简体。
/// 只看整个主子标签会漏掉 `zh-Hant-TW` 这类“脚本 + 区域”的完整标签。
fn classify_zh(base: &str) -> Lang {
    let mut hant = false;
    let mut hans = false;
    let mut traditional_region = false;
    for subtag in base.split('-').skip(1) {
        match subtag {
            "hant" => hant = true,
            "hans" => hans = true,
            "tw" | "hk" | "mo" => traditional_region = true,
            _ => {}
        }
    }
    if hant || (!hans && traditional_region) { Lang::ZhTw } else { Lang::ZhCn }
}

/// 解析单个语言值：归一化后空串 → `None`；按别名映射到对应语言，其余非空 → `En`。
fn parse_value(v: &str) -> Option<Lang> {
    let v = normalize_locale(v);
    if v.is_empty() {
        return None;
    }
    // 去掉 `.UTF-8` / `@euro` 等编码或修饰后缀，取主子标签。
    let base = v.split('.').next().unwrap_or(&v).split('@').next().unwrap_or(&v);
    let lang = match base {
        b if b == "ja" || b == "ja-jp" => Lang::Ja,
        b if b.starts_with("zh") => classify_zh(b),
        _ => Lang::En,
    };
    Some(lang)
}

/// 解析可含 `:` 分隔优先级列表的 locale 值（如 `LANGUAGE=zh_CN:zh:en_US`）；
/// 取首个非空片段解析，全空 → `None`。
fn parse_locale_list(v: &str) -> Option<Lang> {
    v.split(':').find_map(parse_value)
}

/// Windows：读取用户首选 UI 语言；按别名映射，取不到 → `None`。
#[cfg(windows)]
fn system_preferred_lang() -> Option<Lang> {
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetUserPreferredUILanguages(
            dw_flags: u32,
            num_languages: *mut u32,
            buffer: *mut u16,
            len: *mut u32,
        ) -> i32;
    }
    const MUI_LANGUAGE_NAME: u32 = 0;
    let mut num: u32 = 0;
    let mut len: u32 = 0;
    let ok = unsafe {
        GetUserPreferredUILanguages(MUI_LANGUAGE_NAME, &mut num, std::ptr::null_mut(), &mut len)
    };
    if ok == 0 || num == 0 || len == 0 {
        return None;
    }
    let mut buf = vec![0u16; len as usize];
    let ok = unsafe {
        GetUserPreferredUILanguages(MUI_LANGUAGE_NAME, &mut num, buf.as_mut_ptr(), &mut len)
    };
    if ok == 0 || num == 0 {
        return None;
    }
    let text = String::from_utf16_lossy(&buf);
    // null 分隔的语言列表转成 `:` 优先级列表，取首个非空片段。
    parse_locale_list(&text.replace('\0', ":"))
}

#[cfg(not(windows))]
fn system_preferred_lang() -> Option<Lang> {
    None
}

/// 进程环境语言（OnceLock 缓存）：按 GNU 优先级遍历 `LANGUAGE` → `LC_ALL` →
/// `LC_MESSAGES` → `LANG`；值可含 `:` 列表。POSIX 变量全空时，Windows 回退系统
/// 首选 UI 语言，其余平台回退 `En`。
fn env_lang() -> Lang {
    static ENV: LazyLock<Lang> = LazyLock::new(|| {
        for var in ["LANGUAGE", "LC_ALL", "LC_MESSAGES", "LANG"] {
            if let Ok(v) = std::env::var(var)
                && let Some(lang) = parse_locale_list(&v)
            {
                return lang;
            }
        }
        system_preferred_lang().unwrap_or(Lang::En)
    });
    *ENV
}

/// 当前语言：每次现场解析，不做 OnceLock 缓存；全局选项 `LANGUAGE` 优先，
/// 缺失或无法解析时回退 [`env_lang`]。
pub(crate) fn current_lang() -> Lang {
    if let Some(v) = crate::global_settings::raw_option("LANGUAGE")
        && let Some(lang) = parse_locale_list(&v)
    {
        return lang;
    }
    env_lang()
}

/// 上报一条词典条目；同 owner+key 覆盖；owner 为空串记为 `"host"`。
#[allow(clippy::too_many_arguments)]
pub(crate) fn register_entry(owner: &str, key: &str, en: &str, zh: &str, zh_tw: &str, ja: &str) {
    let owner = if owner.is_empty() { "host" } else { owner };
    let mut dict = DICT.lock().unwrap();
    dict.insert(
        key.to_string(),
        DictEntry {
            owner: owner.to_string(),
            en: en.to_string(),
            zh: zh.to_string(),
            zh_tw: zh_tw.to_string(),
            ja: ja.to_string(),
        },
    );
}

/// 取首个非空候选，全空回退英文。
fn pick<'a>(en: &'a str, candidates: &[&'a str]) -> &'a str {
    for c in candidates {
        if !c.is_empty() {
            return c;
        }
    }
    en
}

/// Last-resort text shown when the dictionary has no usable message at all.
/// The internal translation key is never surfaced to the user.
fn generic_fallback(lang: Lang) -> &'static str {
    match lang {
        Lang::En => "(message unavailable)",
        Lang::ZhCn => "（消息不可用）",
        Lang::ZhTw => "（訊息無法使用）",
        Lang::Ja => "（メッセージが利用できません）",
    }
}

/// 按当前语言翻译；未找到或全部缺译时回退到安全通用文本，绝不回显 key；
/// 其余情况按回退链落到英文基础文案。
pub(crate) fn translate(key: &str) -> String {
    let lang = current_lang();
    let dict = DICT.lock().unwrap();
    let Some(entry) = dict.get(key) else {
        return generic_fallback(lang).to_string();
    };
    let text = match lang {
        Lang::En => entry.en.as_str(),
        Lang::ZhCn => pick(&entry.en, &[&entry.zh]),
        Lang::ZhTw => pick(&entry.en, &[&entry.zh_tw, &entry.zh]),
        Lang::Ja => pick(&entry.en, &[&entry.ja, &entry.zh_tw, &entry.zh]),
    };
    if text.is_empty() { generic_fallback(lang).to_string() } else { text.to_string() }
}

/// 移除归属为 `owner` 的全部词典条目（卸载插件时调用）。
pub(crate) fn unregister_by_owner(owner: &str) {
    DICT.lock().unwrap().retain(|_, e| e.owner != owner);
}

/// 清空全部词典条目（清空插件时调用）。
pub(crate) fn clear_all() {
    DICT.lock().unwrap().clear();
}

/// 上报一条词典条目；归属取当前初始化插件上下文，空归属记为 `host`。
#[register_hook]
fn register_i18n_entry(
    key: &safer_ffi::String,
    en: &safer_ffi::String,
    zh: &safer_ffi::String,
    zh_tw: &safer_ffi::String,
    ja: &safer_ffi::String,
) -> Result {
    let owner = crate::plugins::current_owner().unwrap_or_default();
    register_entry(
        &owner,
        &key.to_string(),
        &en.to_string(),
        &zh.to_string(),
        &zh_tw.to_string(),
        &ja.to_string(),
    );
    Result::success()
}

/// 按当前语言查询译文；未知 key 回退安全通用文本，不回显 key。
#[register_hook]
fn lookup_i18n(key: &safer_ffi::String, out: Out<'_, safer_ffi::String>) -> Result {
    out.write(translate(&key.to_string()).into());
    Result::success()
}

/// 当前语言序号：`En=0`，`ZhCn=1`，`ZhTw=2`，`Ja=3`。
#[register_hook]
fn get_current_lang(out: Out<'_, i32>) -> Result {
    let ord = match current_lang() {
        Lang::En => 0,
        Lang::ZhCn => 1,
        Lang::ZhTw => 2,
        Lang::Ja => 3,
    };
    out.write(ord);
    Result::success()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::mem::ManuallyDrop;
    use std::sync::Mutex;

    /// i18n 测试共享全局 DICT / 选项 MAP，需串行化避免并行互相清空。
    static I18N_TEST_LOCK: Mutex<()> = Mutex::new(());

    #[test]
    fn parse_value_recognizes_chinese_aliases() {
        for zh in ["zh", "zh-cn", "zh-hans", "zh-Hans", "zh_CN.UTF-8", "ZH"] {
            assert_eq!(parse_value(zh), Some(Lang::ZhCn), "{zh}");
        }
        for tw in ["zh-tw", "zh-hant", "zh-hk", "zh-mo", "zh_TW", "zh-HK"] {
            assert_eq!(parse_value(tw), Some(Lang::ZhTw), "{tw}");
        }
        for ja in ["ja-jp", "ja-JP", "ja", "ja_JP.UTF-8"] {
            assert_eq!(parse_value(ja), Some(Lang::Ja), "{ja}");
        }
        for en in ["en", "en_US", "fr", "de_DE.UTF-8"] {
            assert_eq!(parse_value(en), Some(Lang::En), "{en}");
        }
        assert_eq!(parse_value(""), None);
        assert_eq!(parse_value("   "), None);
    }

    #[test]
    fn parse_value_recognizes_script_and_region_subtags() {
        // Windows 的 `GetUserPreferredUILanguages` 返回完整 BCP-47 标签，
        // 繁中系统上是 `zh-Hant-TW` 这类“脚本 + 区域”形式。
        for tw in ["zh-hant-tw", "zh_Hant_HK", "zh-Hant-MO"] {
            assert_eq!(parse_value(tw), Some(Lang::ZhTw), "{tw}");
        }
        for zh in ["zh-hans-cn", "zh-Hans-SG"] {
            assert_eq!(parse_value(zh), Some(Lang::ZhCn), "{zh}");
        }
    }

    #[test]
    fn parse_locale_list_splits_colon_and_normalizes() {
        // 冒号优先级列表取首个非空片段；下划线归一为连字符。
        assert_eq!(parse_locale_list("zh_CN:zh:en_US"), Some(Lang::ZhCn));
        assert_eq!(parse_locale_list("zh-Hans.UTF-8"), Some(Lang::ZhCn));
        assert_eq!(parse_locale_list("zh-TW:zh"), Some(Lang::ZhTw));
        assert_eq!(parse_locale_list("ja_JP:en"), Some(Lang::Ja));
        assert_eq!(parse_locale_list("en_US:zh"), Some(Lang::En));
        assert_eq!(parse_locale_list(":  :"), None);
        assert_eq!(parse_locale_list(""), None);
    }

    #[test]
    fn register_and_translate_picks_language_with_fallbacks() {
        let _guard = I18N_TEST_LOCK.lock().unwrap();
        clear_all();
        // 显式切到英文，避免受进程环境影响。
        set_language("en");
        register_entry("t-owner-a", "ui.hello", "Hello", "你好", "您好", "こんにちは");
        register_entry("t-owner-b", "ui.partial", "OnlyEn", "", "", "");
        register_entry("t-owner-c", "ui.tw_only", "En", "", "繁中", "");

        assert_eq!(translate("ui.hello"), "Hello");
        assert_eq!(translate("ui.partial"), "OnlyEn");
        assert_eq!(translate("ui.unknown"), generic_fallback(Lang::En));

        set_language("zh");
        assert_eq!(translate("ui.hello"), "你好");
        // 缺 zh 回退 en。
        assert_eq!(translate("ui.partial"), "OnlyEn");
        assert_eq!(translate("ui.unknown"), generic_fallback(Lang::ZhCn));

        set_language("zh-tw");
        assert_eq!(translate("ui.hello"), "您好");
        // 缺 zh-tw 回退 zh；未知 key 不落回显 key。
        assert_eq!(translate("ui.unknown"), generic_fallback(Lang::ZhTw));

        set_language("ja-jp");
        assert_eq!(translate("ui.hello"), "こんにちは");
        // ja 缺 → zh-tw → zh → en。
        assert_eq!(translate("ui.tw_only"), "繁中");
        assert_eq!(translate("ui.partial"), "OnlyEn");

        remove_language();
        clear_all();
    }

    #[test]
    fn empty_owner_falls_back_to_host() {
        let _guard = I18N_TEST_LOCK.lock().unwrap();
        clear_all();
        register_entry("", "ui.host", "Host", "宿主", "宿主", "ホスト");
        let dict = DICT.lock().unwrap();
        assert_eq!(dict.get("ui.host").unwrap().owner, "host");
        drop(dict);
        clear_all();
    }

    #[test]
    fn unregister_by_owner_removes_only_owner_entries() {
        let _guard = I18N_TEST_LOCK.lock().unwrap();
        clear_all();
        register_entry("owner-x", "k.x", "X", "甲", "甲", "甲");
        register_entry("owner-y", "k.y", "Y", "乙", "乙", "乙");

        unregister_by_owner("owner-x");
        let dict = DICT.lock().unwrap();
        assert!(!dict.contains_key("k.x"));
        assert!(dict.contains_key("k.y"));
        assert_eq!(dict.get("k.y").unwrap().owner, "owner-y");
        drop(dict);

        clear_all();
        assert!(DICT.lock().unwrap().is_empty());
    }

    #[test]
    fn current_lang_prefers_language_option_then_env() {
        let _guard = I18N_TEST_LOCK.lock().unwrap();
        // 选项缺失时回退 env_lang()（不断言具体取值，避免依赖进程环境）。
        remove_language();
        assert_eq!(current_lang(), env_lang());

        set_language("zh");
        assert_eq!(current_lang(), Lang::ZhCn);
        set_language("zh-Hans");
        assert_eq!(current_lang(), Lang::ZhCn);
        set_language("zh-Hant");
        assert_eq!(current_lang(), Lang::ZhTw);
        set_language("ja-jp");
        assert_eq!(current_lang(), Lang::Ja);
        set_language("ja");
        assert_eq!(current_lang(), Lang::Ja);
        set_language("en_US");
        assert_eq!(current_lang(), Lang::En);

        remove_language();
        assert_eq!(current_lang(), env_lang());
        clear_all();
    }

    #[test]
    fn lookup_hook_round_trips_translation() {
        let _guard = I18N_TEST_LOCK.lock().unwrap();
        clear_all();
        set_language("en");
        register_entry("t-hook", "ui.hook", "Hooked", "钩子", "鉤子", "フック");

        let mut buf: ManuallyDrop<safer_ffi::String> =
            ManuallyDrop::new(safer_ffi::String::from(String::new()));
        unsafe {
            let _ = lookup_i18n(&"ui.hook".into(), Out::from(&mut buf));
        }
        assert_eq!(ManuallyDrop::into_inner(buf).to_string(), "Hooked");

        remove_language();
        clear_all();
    }

    #[test]
    fn missing_key_never_echoes_the_key() {
        let _guard = I18N_TEST_LOCK.lock().unwrap();
        clear_all();
        for lang in [Lang::En, Lang::ZhCn, Lang::ZhTw, Lang::Ja] {
            set_language(match lang {
                Lang::En => "en",
                Lang::ZhCn => "zh",
                Lang::ZhTw => "zh-tw",
                Lang::Ja => "ja-jp",
            });
            let text = translate("definitely.not.registered");
            assert!(!text.contains("definitely"), "key leaked: {text}");
            assert_eq!(text, generic_fallback(lang));
        }
        // An entry whose every string is empty also falls back to the generic text.
        register_entry("t-empty", "ui.empty", "", "", "", "");
        set_language("en");
        assert_eq!(translate("ui.empty"), generic_fallback(Lang::En));
        remove_language();
        clear_all();
    }

    fn set_language(value: &str) {
        crate::global_settings::set_raw_option("LANGUAGE", value);
    }

    fn remove_language() {
        crate::global_settings::remove_raw_option("LANGUAGE");
    }
}
