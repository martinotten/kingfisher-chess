//! Kept results, and the positions and settings they belong to.

use super::*;

#[test]
fn result_cache_is_lru_bounded_and_updates_existing_entries() {
    let mut cache = ResultCache::with_limit(2);
    let key = |name: &str| CacheKey {
        position: start_position(),
        history: Vec::new(),
        engine: id(name),
        settings: SearchSettings::default(),
    };
    let entry = |depth: u32| CacheEntry::new(BTreeMap::from([(1, start_line(1, depth, 0))]), false);
    cache.put(key("a"), entry(1));
    cache.put(key("b"), entry(2));
    assert_eq!(cache.get(&key("a")).unwrap().lines[&1].depth, 1);
    cache.put(key("c"), entry(3));
    assert!(cache.get(&key("b")).is_none());
    assert_eq!(cache.get(&key("a")).unwrap().lines[&1].depth, 1);
    cache.put(
        key("a"),
        CacheEntry::new(BTreeMap::from([(1, start_line(1, 9, 0))]), true),
    );
    assert!(cache.get(&key("a")).unwrap().finished);
    assert_eq!(cache.get(&key("a")).unwrap().lines[&1].depth, 9);
    assert_eq!(ResultCache::with_limit(0).get(&key("a")), None);
}

#[test]
fn default_cache_keeps_the_last_thirty_two_results() {
    let mut cache = ResultCache::new();
    let entry = |depth: u32| CacheEntry::new(BTreeMap::from([(1, start_line(1, depth, 0))]), false);
    for index in 0..32_u32 {
        cache.put(
            CacheKey {
                position: start_position(),
                history: Vec::new(),
                engine: EngineId::new(format!("e{index}")),
                settings: SearchSettings::default(),
            },
            entry(index),
        );
    }
    let key = |name: &str| CacheKey {
        position: start_position(),
        history: Vec::new(),
        engine: EngineId::new(name),
        settings: SearchSettings::default(),
    };
    cache.put(key("extra"), entry(99));
    assert_eq!(CACHE_CAPACITY, 32);
    assert!(cache.get(&key("e0")).is_none());
    assert!(cache.get(&key("e1")).is_some());
    assert!(cache.get(&key("extra")).is_some());
}

#[tokio::test(start_paused = true)]
async fn configurations_serialize_and_plain_value_types_behave() {
    let state = Arc::new(FakeState::default());
    let settings = SearchSettings {
        lines: MultiPv::new(2).unwrap(),
        limit: SearchLimit::Nodes(1_234),
        options: vec![
            combo("Style", "Solid"),
            check("OwnBook", true),
            text("Path", "/tablebase"),
        ],
    };
    let analysis = analysis_with(
        &state,
        vec![config_with_settings("a", settings.clone()), config("b")],
        start_position(),
    );
    let configurations = analysis.configurations();
    assert_eq!(configurations.len(), 2);
    assert_eq!(configurations[0].settings, settings);
    assert_eq!(configurations[1].settings, SearchSettings::default());
    let json = serde_json::to_string(&configurations).unwrap();
    let restored: Vec<EngineConfig> = serde_json::from_str(&json).unwrap();
    assert_eq!(restored, configurations);
    assert_eq!(MultiPv::new(0), None);
    assert_eq!(MultiPv::new(3).unwrap().get(), 3);
    assert_eq!(id("x").as_str(), "x");
    assert_eq!(id("x").to_string(), "x");
    assert_eq!(
        EngineBinary::new("/x"),
        EngineBinary {
            path: PathBuf::from("/x"),
            arguments: Vec::new()
        }
    );
    assert_eq!(
        SearchSettings::default(),
        SearchSettings {
            lines: MultiPv::new(1).unwrap(),
            limit: SearchLimit::Infinite,
            options: Vec::new()
        }
    );
}

#[test]
fn position_path_validates_moves_and_tracks_repetition_history() {
    let start = start_position();
    let empty = path_at(start.clone());
    let looped = path_with(&start, &["g1f3", "g8f6", "f3g1", "f6g8"]);
    assert_eq!(looped.position(), empty.position());
    assert_eq!(looped.history().len(), 4);
    assert!(empty.history().is_empty());
    let other = other_position();
    let other_path = path_at(other.clone());
    assert_eq!(other_path.start(), &other);
    assert!(empty.moves().is_empty());
    let duplicate = PositionPath::new(start.clone(), vec![uci_move(&other_position(), "a1a2")]);
    assert_eq!(duplicate, Err(AnalyseError::IllegalMove));
    let reset = path_with(
        &start,
        &["g1f3", "g8f6", "f3g1", "f6g8", "e2e4", "e7e5", "d2d4"],
    );
    let direct = path_with(&start, &["e2e4", "e7e5", "d2d4"]);
    assert_eq!(reset.position(), direct.position());
    assert!(reset.history().is_empty());
}
