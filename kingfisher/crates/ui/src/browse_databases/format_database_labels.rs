use crate::translate_text::{Language, format_number, tr_args};

pub(super) fn format_bytes(language: Language, bytes: u64) -> String {
    let mib = bytes as f64 / (1024.0 * 1024.0);
    if mib >= 1.0 {
        tr_args!(
            language,
            "manage.size.mib",
            "value" => format_number(language, mib, 1)
        )
    } else {
        let kib = (bytes as f64 / 1024.0).max(0.0);
        tr_args!(
            language,
            "manage.size.kib",
            "value" => format_number(language, kib, 1)
        )
    }
}
