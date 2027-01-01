use std::cell::RefCell;
use std::path::PathBuf;

use gpui::{Entity, Modifiers, TestAppContext, VisualTestContext, size};
use kingfisher_app::summarize_player::{PlayerGame, SummarizePlayerError};
use kingfisher_domain::game_tree::Outcome;

use super::*;
use crate::apply_theme::{ThemeSettings, apply_theme};

struct Profile<'a> {
    view: Entity<SummarizePlayerView>,
    visual: &'a mut VisualTestContext,
    events: Rc<RefCell<Vec<SummarizePlayerEvent>>>,
}

impl<'a> Profile<'a> {
    fn open(cx: &'a mut TestAppContext, language: Language, state: Option<PlayerState>) -> Self {
        let events = Rc::new(RefCell::new(Vec::new()));
        let seen = Rc::clone(&events);
        cx.update(|cx| {
            apply_theme(cx, ThemeSettings::default(), false);
            language.apply(cx);
        });
        let (view, visual) = cx.add_window_view(move |_, cx| {
            let mut view = SummarizePlayerView::new(move |event, _| seen.borrow_mut().push(event));
            view.set_state(state, cx);
            view
        });
        let mut profile = Self {
            view,
            visual,
            events,
        };
        profile.visual.simulate_resize(size(px(400.0), px(800.0)));
        profile.visual.simulate_accessibility_activation();
        profile.draw();
        profile
    }

    fn draw(&mut self) {
        self.visual.run_until_parked();
        self.visual.update(|window, _| window.refresh());
        self.visual.run_until_parked();
    }

    fn click(&mut self, id: &'static str) {
        let bounds = self.visual.debug_bounds(id).expect(id);
        self.visual
            .simulate_click(bounds.center(), Modifiers::none());
        self.draw();
    }

    /// Labels of the buttons marked as chosen.
    fn marked(&mut self) -> Vec<String> {
        let tree: serde_json::Value = serde_json::from_str(&self.tree()).expect("json");
        let nodes = tree["nodes"].as_object().expect("nodes").values();
        nodes
            .filter(|node| node["aria"]["selected"] == true)
            .filter_map(|node| node["aria"]["label"].as_str().map(str::to_owned))
            .collect()
    }

    fn tree(&mut self) -> String {
        self.visual
            .update(|window, _| window.debug_a11y_tree_json())
            .expect("a tree")
    }
}

fn game(white: bool, outcome: Outcome) -> PlayerGame {
    PlayerGame {
        white,
        outcome,
        rating: None,
        date: 0,
        speed: Some(Speed::Blitz),
        opening: None,
    }
}

fn state(games: Vec<PlayerGame>) -> PlayerState {
    let mut state = PlayerState::new(PathBuf::from("/tmp/a.duckdb"), "Ada".into());
    state.finish(Ok(games));
    state
}

fn rated(date: i32, rating: u16) -> PlayerGame {
    PlayerGame {
        date,
        rating: Some(rating),
        opening: Some("French Defense"),
        ..game(true, Outcome::WhiteWins)
    }
}

#[gpui::test]
async fn results_ratings_and_openings_are_read_out(cx: &mut TestAppContext) {
    let games = vec![
        rated(20_230_102, 2000),
        rated(20_230_304, 2120),
        rated(20_240_506, 2080),
        PlayerGame {
            opening: Some("Sicilian Defense"),
            ..game(false, Outcome::WhiteWins)
        },
        game(false, Outcome::Draw),
    ];
    let mut profile = Profile::open(cx, Language::English, Some(state(games)));
    let tree = profile.tree();
    for text in [
        "Ada",
        "5 games",
        "Overall: 3 won · 1 drawn · 1 lost, 70%",
        "White: 3 won · 0 drawn · 0 lost, 100%",
        "Black: 0 won · 1 drawn · 1 lost, 25%",
        "Latest 2080 (May 6, 2024) · Best 2120 (March 4, 2023)",
        "French Defense: 3, 100%",
        "Sicilian Defense: 1, 0%",
    ] {
        assert!(tree.contains(text), "{text} is missing in {tree}");
    }
    assert!(profile.visual.debug_bounds("player-rating-curve").is_some());
    // All games are blitz games, so there is nothing to choose.
    assert!(profile.visual.debug_bounds("player-speed-all").is_none());
    profile.click("player-show-games");
    assert_eq!(
        *profile.events.borrow(),
        [SummarizePlayerEvent::ShowGames("Ada".into())]
    );
}

#[gpui::test]
async fn what_is_unknown_is_left_out(cx: &mut TestAppContext) {
    let games = vec![game(true, Outcome::Unknown)];
    let mut profile = Profile::open(cx, Language::German, Some(state(games)));
    let tree = profile.tree();
    assert!(tree.contains("1 Partie"), "{tree}");
    assert!(tree.contains("Gesamt: 0 gewonnen · 0 remis · 0 verloren, –"));
    assert!(tree.contains("Keine Partien mit Wertung."));
    for id in [
        "player-rating-curve",
        "player-openings-white",
        "player-openings-black",
    ] {
        assert!(profile.visual.debug_bounds(id).is_none(), "{id}");
    }

    // One rating of which only the year is known is no curve.
    let one = state(vec![rated(20_230_000, 2000)]);
    let view = profile.view.clone();
    view.update(profile.visual, |view, cx| view.set_state(Some(one), cx));
    profile.draw();
    let tree = profile.tree();
    for text in ["\"Zuletzt 2000 (2023)\"", "\"Höchste 2000 (2023)\""] {
        assert!(tree.contains(text), "{text} is missing in {tree}");
    }
    assert!(profile.visual.debug_bounds("player-rating-curve").is_none());

    let undated = state(vec![rated(0, 2000)]);
    view.update(profile.visual, |view, cx| view.set_state(Some(undated), cx));
    profile.draw();
    let tree = profile.tree();
    assert!(tree.contains("\"Höchste 2000\""), "{tree}");
}

#[gpui::test]
async fn the_speed_is_chosen_when_there_are_several(cx: &mut TestAppContext) {
    let speeds = [
        ("player-speed-bullet", Speed::Bullet),
        ("player-speed-blitz", Speed::Blitz),
        ("player-speed-rapid", Speed::Rapid),
        ("player-speed-classical", Speed::Classical),
        ("player-speed-correspondence", Speed::Correspondence),
    ];
    let games = speeds.map(|(_, speed)| PlayerGame {
        speed: Some(speed),
        ..game(true, Outcome::Draw)
    });
    let mut profile = Profile::open(cx, Language::English, Some(state(games.to_vec())));
    for (id, speed) in speeds {
        profile.click(id);
        let event = SummarizePlayerEvent::ChooseSpeed(Some(speed));
        assert_eq!(profile.events.borrow_mut().pop(), Some(event));
    }
    // With two speeds there is a choice too, and the shown one is marked.
    let mut two = state(games[..2].to_vec());
    two.choose_speed(Some(Speed::Blitz));
    let view = profile.view.clone();
    view.update(profile.visual, |view, cx| view.set_state(Some(two), cx));
    profile.draw();
    assert_eq!(profile.marked(), ["Blitz"]);
    profile.click("player-speed-all");
    let event = SummarizePlayerEvent::ChooseSpeed(None);
    assert_eq!(profile.events.borrow_mut().pop(), Some(event));
}

#[gpui::test]
async fn reading_and_failing_are_said(cx: &mut TestAppContext) {
    let mut profile = Profile::open(cx, Language::English, None);
    assert!(profile.visual.debug_bounds("player-show-games").is_none());
    let mut state = PlayerState::new(PathBuf::from("/tmp/a.duckdb"), "Ada".into());
    let view = profile.view.clone();
    let reading = state.clone();
    view.update(profile.visual, |view, cx| view.set_state(Some(reading), cx));
    profile.draw();
    assert!(profile.tree().contains("Reading the games…"));
    state.finish(Err(SummarizePlayerError::Failed("why".into())));
    view.update(profile.visual, |view, cx| view.set_state(Some(state), cx));
    profile.draw();
    assert!(profile.tree().contains("could not be read"));
    profile.click("player-error-dismiss");
    assert_eq!(*profile.events.borrow(), [SummarizePlayerEvent::Close]);
}
