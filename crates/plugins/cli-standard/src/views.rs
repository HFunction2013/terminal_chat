//! View 注册（#207）：把 cli-standard 的当前布局登记为 View `main`。
//!
//! 调用 `register_view` 后，本插件随后登记的菜单 / 表单 / 侧栏 / 底部片段
//! 自动归属 `main`；其他插件可调用 `attach_view("main")` 向该 View 追加内容。

use libloading::Library;

/// 向 cli-core 注册 `main` View。标题存 i18n key，查询时现译。
pub fn register_views(lib: &Library) {
    cli_core_macros::load_core_symbols!(lib, register_view);
    let _ = register_view(&"main".into(), &"std.view.main".into());
}
