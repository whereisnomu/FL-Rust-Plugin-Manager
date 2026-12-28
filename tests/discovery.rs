use fl_plugin_manager_rust::discovery::{new_first, Discovery};
use std::cmp::Ordering;

#[test]
fn only_plugins_discovered_in_the_latest_scan_are_marked() {
    let mut discovery = Discovery::default();
    discovery.observe(["old".to_owned()]);
    assert!(!discovery.is_new("old"));
    discovery.observe(["old".to_owned(), "added".to_owned()]);
    assert!(discovery.is_new("added"));
    let mut restored = Discovery::decode(&discovery.encode()).unwrap();
    assert!(restored.is_new("added"));
    restored.refresh(["old".to_owned(), "added".to_owned()]);
    assert!(restored.is_new("added"));
    restored.observe(["old".to_owned()]);
    assert!(!restored.is_new("added"));
    restored.observe(["added".to_owned()]);
    assert!(!restored.is_new("added"));
    restored.observe(["another".to_owned()]);
    assert!(restored.is_new("another"));
    restored.observe(["another".to_owned(), "latest".to_owned()]);
    assert!(!restored.is_new("another"));
    assert!(restored.is_new("latest"));
}

#[test]
fn new_plugins_sort_first_in_both_directions() {
    assert_eq!(
        new_first(true, false, Ordering::Greater, false),
        Ordering::Less
    );
    assert_eq!(
        new_first(true, false, Ordering::Greater, true),
        Ordering::Less
    );
    assert_eq!(
        new_first(false, false, Ordering::Less, true),
        Ordering::Greater
    );
}

#[test]
fn state_round_trips_unicode_and_rejects_corruption() {
    let mut discovery = Discovery::default();
    discovery.observe(["C:/Аудио/старый.vst3".to_owned()]);
    discovery.observe(["C:/Аудио/новый.vst3".to_owned()]);
    let restored = Discovery::decode(&discovery.encode()).unwrap();
    assert!(restored.is_new("C:/Аудио/новый.vst3"));
    assert!(!restored.is_new("C:/Аудио/старый.vst3"));
    assert!(Discovery::decode("discovery-v1\n1\tzz\n").is_none());
    assert!(Discovery::decode("discovery-v1\n1\t61\n0\t61\n").is_none());
}
