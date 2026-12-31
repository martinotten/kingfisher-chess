use std::cell::RefCell;

use gpui::{Modifiers, TestAppContext, VisualTestContext, px, size};
use kingfisher_app::allow_network::RequestError;
use kingfisher_app::explore_online::{
    ExplorerOpening, GameSpeed, OnlineQuery, PlayerColor, PositionGame, PositionPlayer, Rating,
};
use shakmaty::uci::UciMove;
use shakmaty::{Chess, Color};

use super::*;
use crate::apply_theme::{ThemeSettings, apply_theme, selected_labels};
use crate::translate_text::Language;

type Events = Rc<RefCell<Vec<ExploreOnlineEvent>>>;

struct Fixture<'a> {
    view: Entity<ExploreOnlineView>,
    events: Events,
    visual: &'a mut VisualTestContext,
}

fn open(cx: &mut TestAppContext, source: OnlineSource, state: OnlineState) -> Fixture<'_> {
    cx.update(|cx| {
        apply_theme(cx, ThemeSettings::default(), false);
        Language::English.apply(cx);
    });
    let events = Events::default();
    let sink = Rc::clone(&events);
    let (view, visual) = cx.add_window_view(move |_, cx| {
        let decide = move |event, _: &mut App| sink.borrow_mut().push(event);
        let mut view = ExploreOnlineView::new(OnlineFilter::default(), decide, cx);
        view.show(source, Arc::new(state), cx);
        view
    });
    visual.simulate_accessibility_activation();
    visual.simulate_resize(size(px(420.0), px(900.0)));
    visual.run_until_parked();
    Fixture {
        view,
        events,
        visual,
    }
}

impl Fixture<'_> {
    fn click(&mut self, id: &'static str) {
        let bounds = self.visual.debug_bounds(id).expect(id);
        self.visual
            .simulate_click(bounds.center(), Modifiers::none());
        self.visual.run_until_parked();
    }

    fn shows(&mut self, id: &'static str) -> bool {
        self.visual.debug_bounds(id).is_some()
    }

    fn says(&mut self, text: &str) -> bool {
        self.visual.update(|window, _| window.refresh());
        self.visual.run_until_parked();
        let tree = self
            .visual
            .update(|window, _| window.debug_a11y_tree_json());
        tree.expect("accessibility").contains(text)
    }

    fn last_filter(&self) -> OnlineFilter {
        match self.events.borrow().last() {
            Some(ExploreOnlineEvent::ChangeFilter(filter)) => filter.clone(),
            other => panic!("no filter but {other:?}"),
        }
    }

    fn type_in(&mut self, field: &'static str, text: &str) {
        self.click(field);
        self.visual.simulate_keystrokes("ctrl-a backspace");
        self.visual.simulate_input(text);
        self.visual.run_until_parked();
    }
}

fn asked() -> (OnlineState, u64) {
    let mut state = OnlineState::new();
    let number = state.begin(OnlineQuery {
        source: OnlineSource::Masters,
        position: Chess::new(),
        filter: OnlineFilter::default(),
    });
    (state, number)
}

fn game(id: &str) -> PositionGame {
    let player = |name: &str| PositionPlayer {
        name: name.to_owned(),
        rating: Some(2800),
    };
    PositionGame {
        id: id.to_owned(),
        san: "e4".to_owned(),
        winner: Some(Color::White),
        white: player(if id == "first" { "Carlsen" } else { "Caruana" }),
        black: player("Nakamura"),
        year: Some(2025),
    }
}

fn e4() -> Move {
    let uci: UciMove = "e2e4".parse().unwrap();
    uci.to_move(&Chess::new()).unwrap()
}

fn answered() -> OnlineState {
    let (mut state, number) = asked();
    let answer = OnlinePosition {
        white: 5,
        draws: 3,
        black: 2,
        moves: vec![PositionMove {
            chess_move: e4(),
            san: "e4".to_owned(),
            white: 5,
            draws: 3,
            black: 2,
            average_rating: Some(2700),
        }],
        games: vec![game("first"), game("second")],
        opening: Some(ExplorerOpening {
            eco: "A00".to_owned(),
            name: "Start".to_owned(),
        }),
    };
    state.finish(number, Ok(answer));
    state
}

#[gpui::test]
async fn an_answer_shows_moves_and_games_to_choose_from(cx: &mut TestAppContext) {
    let mut fixture = open(cx, OnlineSource::Masters, answered());
    fixture.click("explore-move-0");
    fixture.click("online-game-1");
    let open_game = |id: &str| ExploreOnlineEvent::OpenGame {
        source: OnlineSource::Masters,
        id: id.to_owned(),
    };
    let expected = [ExploreOnlineEvent::PlayMove(e4()), open_game("second")];
    assert_eq!(*fixture.events.borrow(), expected);
    let games = fixture
        .view
        .read_with(fixture.visual, |view, _| view.games_focus.clone());
    fixture.visual.update(|window, cx| window.focus(&games, cx));
    fixture.visual.simulate_keystrokes("home enter");
    assert_eq!(fixture.events.borrow().last(), Some(&open_game("first")));
}

#[gpui::test]
async fn the_chosen_game_stays_until_another_answer_comes(cx: &mut TestAppContext) {
    let mut fixture = open(cx, OnlineSource::Masters, answered());
    assert!(fixture.says("A00 Start"));
    let games = fixture
        .view
        .read_with(fixture.visual, |view, _| view.games_focus.clone());
    fixture.visual.update(|window, cx| window.focus(&games, cx));
    fixture.visual.simulate_keystrokes("down");
    let show = |fixture: &mut Fixture<'_>, state: OnlineState| {
        fixture.view.update(fixture.visual, |view, cx| {
            view.show(OnlineSource::Masters, Arc::new(state), cx);
        });
        selected_labels(fixture.visual)
    };
    let mut state = answered();
    let chosen = show(&mut fixture, state.clone()).join("\n");
    assert!(
        chosen.contains("Caruana") && !chosen.contains("Carlsen"),
        "{chosen}"
    );
    fixture.visual.simulate_keystrokes("enter");
    let number = state.begin(state.request().unwrap().clone());
    let mut answer = state.visible_answer().unwrap().clone();
    answer.games.swap(0, 1);
    state.finish(number, Ok(answer));
    show(&mut fixture, state);
    fixture.visual.simulate_keystrokes("enter");
    let opened: Vec<_> = fixture
        .events
        .take()
        .into_iter()
        .map(|event| match event {
            ExploreOnlineEvent::OpenGame { id, .. } => id,
            other => panic!("{other:?}"),
        })
        .collect();
    assert_eq!(opened, ["second", "second"], "the first of the new list");
}

#[gpui::test]
async fn old_games_disappear_while_the_next_position_is_asked(cx: &mut TestAppContext) {
    let mut fixture = open(cx, OnlineSource::Masters, answered());
    let mut state = answered();
    state.begin(state.request().unwrap().clone());
    fixture.view.update(fixture.visual, |view, cx| {
        view.show(OnlineSource::Masters, Arc::new(state), cx);
    });
    fixture.visual.run_until_parked();
    assert!(!fixture.shows("online-games"));
    assert!(fixture.shows("explore-move-0") && !fixture.shows("online-working"));
}

#[gpui::test]
async fn waiting_and_failures_are_told(cx: &mut TestAppContext) {
    let (state, number) = asked();
    let mut fixture = open(cx, OnlineSource::Lichess, state.clone());
    assert!(fixture.shows("online-working") && !fixture.shows("online-problem"));
    let failures = [
        (
            RequestError::Offline,
            "online-retry",
            ExploreOnlineEvent::Retry,
        ),
        (
            RequestError::Status(401),
            "online-sign-in",
            ExploreOnlineEvent::SignIn,
        ),
    ];
    for (failure, help, event) in failures {
        let mut state = state.clone();
        state.finish(number, Err(failure.into()));
        fixture.view.update(fixture.visual, |view, cx| {
            view.show(OnlineSource::Lichess, Arc::new(state), cx);
        });
        fixture.visual.run_until_parked();
        assert!(!fixture.shows("online-working") && fixture.shows("online-problem"));
        let words = "Lichess shows these games only";
        assert_eq!(fixture.says(words), help == "online-sign-in");
        fixture.click(help);
        assert_eq!(fixture.events.take(), [event]);
    }
}

#[gpui::test]
async fn only_lichess_games_have_speeds_players_and_ratings(cx: &mut TestAppContext) {
    let mut fixture = open(cx, OnlineSource::Masters, answered());
    assert!(!fixture.shows("online-from-year"));
    fixture.click("online-filter-toggle");
    assert!(fixture.shows("online-from-year") && !fixture.shows("online-speed-0"));
    fixture.view.update(fixture.visual, |view, cx| {
        view.show(OnlineSource::Lichess, Arc::new(answered()), cx);
    });
    fixture.visual.run_until_parked();
    assert!(fixture.shows("online-speed-0") && fixture.shows("online-rating-8"));
    fixture.click("online-filter-toggle");
    assert!(!fixture.shows("online-speed-0"));
}

#[gpui::test]
async fn every_control_of_the_filter_counts_other_games(cx: &mut TestAppContext) {
    let mut fixture = open(cx, OnlineSource::Lichess, answered());
    fixture.click("online-filter-toggle");
    let before = OnlineFilter::default();
    fixture.click("online-speed-2");
    let speeds = fixture.last_filter().speeds;
    let toggled = |old: bool, new: bool| assert_ne!(old, new);
    toggled(
        before.speeds.contains(&GameSpeed::Blitz),
        speeds.contains(&GameSpeed::Blitz),
    );
    fixture.click("online-rating-8");
    let ratings = fixture.last_filter().ratings;
    let highest = Rating::ALL[8];
    toggled(
        before.ratings.contains(&highest),
        ratings.contains(&highest),
    );
    fixture.type_in("online-from-year", "2015");
    assert_eq!(fixture.last_filter().from_year, Some(2015));
    fixture.type_in("online-to-year", "2020");
    assert_eq!(fixture.last_filter().to_year, Some(2020));
    fixture.type_in("online-player", " DrNykterstein ");
    assert_eq!(fixture.last_filter().player, "DrNykterstein");
    assert!(
        !fixture.shows("online-rating-8"),
        "a player has all ratings"
    );
    for (button, color, name) in [
        ("online-player-black", PlayerColor::Black, "Black"),
        ("online-player-white", PlayerColor::White, "White"),
    ] {
        fixture.click(button);
        assert_eq!(fixture.last_filter().color, color);
        let chosen = selected_labels(fixture.visual);
        let sides = chosen
            .iter()
            .filter(|label| ["Black", "White"].contains(&label.as_str()));
        assert_eq!(sides.collect::<Vec<_>>(), [name]);
    }
}

#[gpui::test]
async fn the_filter_speaks_the_chosen_language(cx: &mut TestAppContext) {
    let mut fixture = open(cx, OnlineSource::Lichess, answered());
    fixture.click("online-filter-toggle");
    assert!(fixture.says("From year") && fixture.says("UltraBullet"));
    fixture.visual.update(|_, cx| Language::German.apply(cx));
    for name in ["Ab Jahr", "Bis Jahr", "Lichess-Spieler", "Schnellschach"] {
        assert!(fixture.says(name), "{name}");
    }
    assert!(!fixture.says("From year"));
}

#[gpui::test]
async fn half_typed_values_ask_nothing_and_say_what_is_wrong(cx: &mut TestAppContext) {
    let mut fixture = open(cx, OnlineSource::Lichess, answered());
    fixture.click("online-filter-toggle");
    fixture.type_in("online-to-year", "20");
    fixture.type_in("online-player", "a b");
    assert_eq!(*fixture.events.borrow(), []);
    let name = "A Lichess name has only";
    let years = "Enter four-digit years";
    assert!(
        fixture.says(name) && !fixture.says(years),
        "the name comes first"
    );
    fixture.type_in("online-player", "");
    assert!(!fixture.says(name) && fixture.says(years));
    fixture.type_in("online-to-year", "2020");
    assert!(!fixture.says(name) && !fixture.says(years));
    assert_eq!(fixture.last_filter().to_year, Some(2020));
}
