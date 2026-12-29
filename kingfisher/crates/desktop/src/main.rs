//! Desktop entry point that reads configuration, creates adapters and wires everything.

use gpui::QuitMode;
use kingfisher_ui::open_window::open_window;

fn main() {
    let app = gpui_platform::application().with_quit_mode(QuitMode::LastWindowClosed);
    app.run(|cx| {
        cx.spawn(async move |cx| {
            if let Err(error) = open_window(cx).await {
                eprintln!("{error}");
                std::process::exit(1);
            }
        })
        .detach();
        cx.activate(true);
    });
}
