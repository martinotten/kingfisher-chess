//! Builds compact VALUES lists for id lookups.

pub(super) fn sql_values(ids: impl IntoIterator<Item = u32>) -> String {
    ids.into_iter()
        .map(|id| format!("({id})"))
        .collect::<Vec<_>>()
        .join(",")
}
