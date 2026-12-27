//! 宿主 UI 注册模型的跨 FFI 类别常量。
//!
//! 受当前 safer_ffi 版本限制，ReprC 结构体内不能内嵌 `Vec`（`String` 为 Opaque），
//! 因此注册表的条目结构保留在 cli-core 内部；跨 FFI 注册原语只传标量 / 字符串，
//! 查询经 `Out<Vec<String>>` 出参回传扁平记录行。本模块只承载动作 / 补全类别的序号。

/// 底部状态栏片段逐帧回调：返回当前帧要追加的片段文本；空串表示本帧无片段。
/// 未注册回调的插件不参与逐帧查询，避免无谓调用。
pub type BottomFragmentFn = unsafe extern "C" fn() -> safer_ffi::String;

/// Dynamic View output component callback: returns current component text lines.
pub type ViewComponentFn = unsafe extern "C" fn() -> safer_ffi::String;

/// 菜单项动作类别：直接执行命令行 / 弹出参数表单。
pub mod ui_action_kind {
    pub const RUN: i32 = 0;
    pub const FORM: i32 = 1;
}

/// 表单字段补全类别（对齐宿主 `FieldKind` 序号）。
pub mod ui_field_kind {
    pub const PLAIN: i32 = 0;
    pub const MEMBER: i32 = 1;
    pub const REMOTE_PATH: i32 = 2;
    pub const LOCAL_PATH: i32 = 3;
    pub const OPTION_KEY: i32 = 4;
    pub const OPTION_VALUE: i32 = 9;
    pub const SUBCOMMAND: i32 = 5;
    pub const PLUGIN: i32 = 6;
    pub const NAMESPACE: i32 = 7;
    pub const NO_COMPLETION: i32 = 8;
    /// 一整条命令：候选为全部顶层命令名（用于 `alias`、`shell` 之类接受命令的参数）。
    pub const COMMAND: i32 = 10;
    /// 多行文本：宿主以带滚动条的多行输入框渲染，Enter 换行（#209 D.3）。
    pub const MULTILINE: i32 = 11;
    /// 当前活动（未移除）View 名（#207）。
    pub const VIEW_ACTIVE: i32 = 12;
    /// 已移除 View 名（`ui view add` 补全目标，#207）。
    pub const VIEW_REMOVED: i32 = 13;
}

/// View 输出区组件类别（#207）。
pub mod ui_view_component_kind {
    /// payload 为 i18n key，查询时按当前语言现译。
    pub const TEXT_KEY: i32 = 0;
    /// payload 为字面文本，原样显示。
    pub const TEXT: i32 = 1;
}
