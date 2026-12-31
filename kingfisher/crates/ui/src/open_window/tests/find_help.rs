//! Finding the data folder and the page of the program from the settings.

use super::*;

#[gpui::test]
async fn the_settings_lead_to_the_data_and_to_the_project(cx: &mut TestAppContext) {
    let harness = Harness::new();
    let (_handle, mut visual) = change_settings::settings_page(cx, &harness).await;
    change_settings::click(&mut visual, &harness, "settings-section-about");
    assert!(a11y(&mut visual).contains(&harness.dir.display().to_string()));
    change_settings::click(&mut visual, &harness, "settings-project-change");
    let page = visual.opened_url();
    assert_eq!(
        page.as_deref(),
        Some("https://github.com/martinotten/kingfisher-chess")
    );
    change_settings::click(&mut visual, &harness, "settings-data-change");
    assert_eq!(visual.opened_path(), Some(harness.dir.clone()));
}
