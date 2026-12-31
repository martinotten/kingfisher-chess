//! Entering the facts about a game: players, event, date and further tags.
//!
//! A field keeps what is typed until it is left or confirmed, so one change
//! of a field is one step to undo.

use gpui::{
    App, AppContext as _, Context, Entity, Focusable, KeyDownEvent, Subscription, WeakEntity,
    Window,
};
use kingfisher_app::edit_game::read_date;
use kingfisher_domain::edit_tree::Edit;
use kingfisher_domain::game_tree::GameTree;

use super::{EditGameView, GamePanel};
use crate::enter_text::TextInputView;
use crate::translate_text::{Language, tr};

/// The tags every game offers, even when they are empty.
pub(super) const COMMON_TAGS: [&str; 8] = [
    "White", "WhiteElo", "Black", "BlackElo", "Event", "Site", "Date", "Round",
];

/// Tags that belong to the start position or are chosen elsewhere.
const OTHER_PLACES: [&str; 4] = ["Result", "SetUp", "FEN", "Variant"];

/// One field with the value the game had when it was last shown.
pub(super) struct TagField {
    pub(super) name: String,
    pub(super) input: Entity<TextInputView>,
    shown: String,
    _left: Subscription,
}

impl TagField {
    /// The new value, when the user typed one.
    fn typed(&self, cx: &App) -> Option<String> {
        let text = self.input.read(cx).text();
        let text = text.trim();
        let text = if self.name.ends_with("Date") {
            read_date(text)
        } else {
            text.to_owned()
        };
        (text != self.shown).then_some(text)
    }
}

/// The fields of the shown game.
pub(super) struct TagFields {
    pub(super) fields: Vec<TagField>,
    pub(super) new_name: Entity<TextInputView>,
    pub(super) new_value: Entity<TextInputView>,
    language: Language,
}

/// The visible name of a tag; tags of other programs keep their own.
pub(super) fn tag_label(language: Language, name: &str) -> Option<&'static str> {
    Some(match name {
        "White" => tr!(language, "edit.tag.white"),
        "WhiteElo" => tr!(language, "edit.tag.white_elo"),
        "Black" => tr!(language, "edit.tag.black"),
        "BlackElo" => tr!(language, "edit.tag.black_elo"),
        "Event" => tr!(language, "edit.tag.event"),
        "Site" => tr!(language, "edit.tag.site"),
        "Date" => tr!(language, "edit.tag.date"),
        "Round" => tr!(language, "edit.tag.round"),
        _ => return None,
    })
}

/// The value of a tag as the user reads it: PGN writes `?` for unknown.
fn shown_value(tree: &GameTree, name: &str) -> String {
    let tag = tree.tags().iter().find(|tag| tag.name == name);
    let value = tag.map_or("", |tag| tag.value.as_str());
    if value.chars().all(|sign| matches!(sign, '?' | '.')) {
        String::new()
    } else {
        value.to_owned()
    }
}

fn field_names(tree: &GameTree) -> Vec<String> {
    let mut names: Vec<String> = COMMON_TAGS.map(str::to_owned).into();
    for tag in tree.tags() {
        if !names.contains(&tag.name) && !OTHER_PLACES.contains(&tag.name.as_str()) {
            names.push(tag.name.clone());
        }
    }
    names
}

type Submit = fn(&mut EditGameView, &mut Context<EditGameView>);

fn text_input(
    label: String,
    placeholder: &'static str,
    submit: Submit,
    cx: &mut Context<EditGameView>,
) -> Entity<TextInputView> {
    let view: WeakEntity<EditGameView> = cx.weak_entity();
    cx.new(|cx| {
        TextInputView::new(cx, placeholder, label, false).on_submit(move |_, _, app| {
            let view = view.clone();
            app.defer(move |app| drop(view.update(app, submit)));
        })
    })
}

impl EditGameView {
    /// Brings the fields in line with the game before they are drawn.
    pub(super) fn sync_tag_fields(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.panel != GamePanel::Info {
            return;
        }
        let Some(tree) = self.snapshot.as_ref().map(|snapshot| snapshot.tree.clone()) else {
            return;
        };
        let language = Language::current(cx);
        let names = field_names(&tree);
        let mut tags = match self.tags.take() {
            Some(tags) if tags.language == language => tags,
            _ => TagFields {
                fields: Vec::new(),
                new_name: text_input(
                    tr!(language, "edit.tag.new_name").to_owned(),
                    tr!(language, "edit.tag.new_name"),
                    Self::add_tag,
                    cx,
                ),
                new_value: text_input(
                    tr!(language, "edit.tag.new_value").to_owned(),
                    tr!(language, "edit.tag.new_value"),
                    Self::add_tag,
                    cx,
                ),
                language,
            },
        };
        let mut old = std::mem::take(&mut tags.fields);
        for name in names {
            let kept = old.iter().position(|field| field.name == name);
            let mut field = match kept {
                Some(index) => old.swap_remove(index),
                None => Self::create_tag_field(name, window, cx),
            };
            let value = shown_value(&tree, &field.name);
            follow_game(&mut field, value, cx);
            tags.fields.push(field);
        }
        self.tags = Some(tags);
    }

    fn create_tag_field(name: String, window: &mut Window, cx: &mut Context<Self>) -> TagField {
        let language = Language::current(cx);
        let label = tag_label(language, &name).map_or_else(|| name.clone(), str::to_owned);
        let placeholder = if name == "Date" {
            tr!(language, "edit.tag.date.placeholder")
        } else {
            ""
        };
        let input = text_input(label, placeholder, Self::finish_tags, cx);
        let focus = input.read(cx).focus_handle(cx);
        let left = cx.on_blur(&focus, window, |view, _, cx| view.finish_tags(cx));
        TagField {
            name,
            input,
            shown: String::new(),
            _left: left,
        }
    }

    /// Takes what was typed into the fields but is not part of the game yet.
    pub fn take_pending_tags(&mut self, cx: &mut Context<Self>) -> Vec<Edit> {
        let Some(tags) = self.tags.as_mut() else {
            return Vec::new();
        };
        let mut edits = Vec::new();
        for field in &mut tags.fields {
            let Some(value) = field.typed(cx) else {
                continue;
            };
            field
                .input
                .update(cx, |input, cx| input.set_text(&value, cx));
            field.shown.clone_from(&value);
            edits.push(Edit::SetTag {
                name: field.name.clone(),
                value,
            });
        }
        edits
    }

    /// Makes typed values part of the game.
    pub(super) fn finish_tags(&mut self, cx: &mut Context<Self>) {
        let edits = self.take_pending_tags(cx);
        if !edits.is_empty() {
            self.update_result(cx, |game| game.apply_all(edits.clone()).map(|_| ()));
        }
    }

    /// Whether the fields for a further tag are filled.
    pub(super) fn can_add_tag(&self, cx: &App) -> bool {
        self.tags.as_ref().is_some_and(|tags| {
            [&tags.new_name, &tags.new_value]
                .iter()
                .all(|input| !input.read(cx).editor().text().trim().is_empty())
        })
    }

    /// Adds the tag the user described.
    pub(super) fn add_tag(&mut self, cx: &mut Context<Self>) {
        if !self.can_add_tag(cx) {
            return;
        }
        let Some(tags) = &self.tags else {
            return;
        };
        let inputs = [tags.new_name.clone(), tags.new_value.clone()];
        let [name, value] = [&inputs[0], &inputs[1]].map(|input| input.read(cx).text());
        let name = name.trim();
        // `white` means the tag that is already there.
        let known = tags.fields.iter().map(|field| field.name.as_str());
        let known = known
            .chain(OTHER_PLACES)
            .find(|known| known.eq_ignore_ascii_case(name));
        let edit = Edit::SetTag {
            name: known.unwrap_or(name).to_owned(),
            value: value.trim().to_owned(),
        };
        self.update_result(cx, |game| game.apply(edit.clone()).map(|_| ()));
        if self.edit_error.is_none() {
            for input in inputs {
                input.update(cx, |input, cx| input.set_text("", cx));
            }
        }
    }

    /// Escape gives up what was typed into a field.
    pub(super) fn handle_tag_key(
        &mut self,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if event.keystroke.key != "escape" || self.panel != GamePanel::Info {
            return false;
        }
        let Some(tags) = &self.tags else {
            return false;
        };
        let focused = |field: &&TagField| field.input.read(cx).focus_handle(cx).is_focused(window);
        let Some(field) = tags.fields.iter().find(focused) else {
            return false;
        };
        let (input, shown) = (field.input.clone(), field.shown.clone());
        input.update(cx, |input, cx| input.set_text(&shown, cx));
        window.focus(&self.list_focus, cx);
        window.prevent_default();
        cx.stop_propagation();
        true
    }
}

/// Shows the value of the game, unless the user is typing another one.
fn follow_game(field: &mut TagField, value: String, cx: &mut App) {
    if field.shown == value {
        return;
    }
    if field.typed(cx).is_none() {
        field
            .input
            .update(cx, |input, cx| input.set_text(&value, cx));
    }
    field.shown = value;
}
