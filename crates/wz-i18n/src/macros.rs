//! Translation macros for ergonomic i18n usage across the codebase.

/// Translates a key string with optional named or positional variable substitutions.
///
/// # Examples
///
/// ```rust,no_run
/// use wz_i18n::t;
///
/// // Simple key lookup
/// let title = t!("tab.explorer");
///
/// // Named variable interpolation
/// let msg = t!("dump.progress", current = 5, total = 10);
///
/// // Positional variable interpolation
/// let err = t!("error.file_not_found", "Item.wz");
/// ```
#[macro_export]
macro_rules! t {
    ($key:expr) => {
        $crate::translate($key)
    };
    ($key:expr, $($name:ident = $val:expr),+ $(,)?) => {
        $crate::translate_with_named_args(
            $key,
            &[
                $((stringify!($name), &$val.to_string())),+
            ],
        )
    };
    ($key:expr, $($arg:expr),+ $(,)?) => {
        $crate::translate_with_positional_args(
            $key,
            &[
                $(&$arg.to_string()),+
            ],
        )
    };
}
