//! Exercise public behavior, recency order, and intrusive-list accounting invariants.

use super::*;
use std::cell::Cell;
use std::collections::{HashSet, VecDeque};
use std::fmt::Debug;
use std::rc::Rc;

fn assert_invariants<K: Eq + Hash + Debug, V>(cache: &RuntimeCache<K, V>) {
  let mut occupied = HashSet::new();
  for (segment, list) in [
    (Segment::Probation, &cache.probation),
    (Segment::Protected, &cache.protected),
  ] {
    let mut current = list.head;
    let mut previous = None;
    let mut bytes = 0u128;
    let mut entries = 0;
    while let Some(index) = current {
      assert!(occupied.insert(index), "cycle or multiply linked slot");
      let entry = cache.entry(index);
      assert_eq!(entry.segment, segment);
      assert_eq!(entry.previous, previous);
      assert_eq!(cache.index.get(&entry.key), Some(&index));
      bytes += entry.byte_size as u128;
      entries += 1;
      previous = current;
      current = entry.next;
    }
    assert_eq!(previous, list.tail);
    assert_eq!(bytes, list.bytes);
    assert_eq!(entries, list.entries);
  }
  assert_eq!(occupied.len(), cache.len());
  let mut vacant = HashSet::new();
  let mut current = cache.free_head;
  while let Some(index) = current {
    assert!(vacant.insert(index), "cycle in free list");
    assert!(!occupied.contains(&index));
    assert!(cache.slots[index].entry.is_none());
    current = cache.slots[index].next_free;
  }
  assert_eq!(occupied.len() + vacant.len(), cache.slots.len());
  let bytes: usize = cache
    .slots
    .iter()
    .filter_map(|slot| slot.entry.as_ref())
    .map(|e| e.byte_size)
    .sum();
  assert_eq!(cache.bytes(), bytes);
  assert_eq!(cache.stats().entries, occupied.len());
  assert_eq!(cache.stats().bytes, bytes);
  assert!(cache.len() <= cache.config.max_entries);
  assert!(bytes <= cache.config.max_bytes);
  assert!(cache.slots.len() <= cache.config.max_entries.saturating_add(1));
  let ratio = u128::from(cache.config.protected_ratio_percent);
  assert!(
    cache.protected.entries as u128 <= (cache.config.max_entries as u128 * ratio / 100).max(1)
  );
  assert!(cache.protected.bytes <= (cache.config.max_bytes as u128 * ratio / 100).max(1));
}

#[test]
fn basic_lookups_borrowed_keys_and_hit_rate_are_exact() {
  let mut cache = RuntimeCache::with_limits(4, 100);
  assert!(cache.is_empty());
  assert_eq!(cache.stats().hit_rate(), 0.0);
  assert!(cache.insert(String::from("label"), String::from("ready"), 10));
  assert_eq!(cache.peek("label").map(String::as_str), Some("ready"));
  assert_eq!(
    cache.stats(),
    CacheStats {
      entries: 1,
      bytes: 10,
      ..CacheStats::default()
    }
  );
  assert_eq!(cache.get("label").map(String::as_str), Some("ready"));
  assert_eq!(cache.get("missing"), None);
  assert_eq!(cache.stats().hit_rate(), 0.5);
  assert_eq!(cache.remove("label"), Some(String::from("ready")));
  assert_eq!(cache.remove("label"), None);
  assert_invariants(&cache);
}

#[test]
fn defaults_and_protected_ratio_clamping_are_stable() {
  assert_eq!(
    CacheConfig::default(),
    CacheConfig {
      max_entries: 1024,
      max_bytes: 8 * 1024 * 1024,
      protected_ratio_percent: 75,
    }
  );
  for (input, expected) in [(0, 10), (9, 10), (10, 10), (75, 75), (90, 90), (255, 90)] {
    let cache = RuntimeCache::<u32, u32>::new(CacheConfig {
      max_entries: 1,
      max_bytes: 1,
      protected_ratio_percent: input,
    });
    assert_eq!(cache.config().protected_ratio_percent, expected);
  }
}

#[test]
fn entry_limit_evicts_the_oldest_probation_entry() {
  let mut cache = RuntimeCache::with_limits(2, 100);
  for key in [1, 2, 3] {
    assert!(cache.insert(key, key, 1));
    assert_invariants(&cache);
  }
  assert_eq!(cache.peek(&1), None);
  assert_eq!(cache.peek(&2), Some(&2));
  assert_eq!(cache.peek(&3), Some(&3));
  assert_eq!(cache.stats().evictions, 1);
}

#[test]
fn byte_limit_can_evict_multiple_cold_entries() {
  let mut cache = RuntimeCache::with_limits(10, 10);
  for key in 0..3 {
    cache.insert(key, key, 3);
  }
  assert!(cache.insert(3, 3, 8));
  assert_eq!(cache.len(), 1);
  assert_eq!(cache.bytes(), 8);
  assert_eq!(cache.stats().evictions, 3);
  assert_eq!(cache.peek(&3), Some(&3));
  assert_invariants(&cache);
}

#[test]
fn disabled_limits_reject_even_zero_weight_entries() {
  for (entries, bytes) in [(0, 100), (100, 0), (0, 0)] {
    let mut cache = RuntimeCache::with_limits(entries, bytes);
    assert!(!cache.insert(1, 1, 0));
    assert!(!cache.insert_owned(7, 1, 1, 0));
    assert_eq!(
      cache.get_or_insert_with(1, 0, || panic!("disabled constructor")),
      None
    );
    assert_eq!(cache.stats().misses, 1);
    assert!(cache.slots.is_empty());
    assert_invariants(&cache);
  }
}

#[test]
fn oversized_insertion_does_not_mutate_existing_hot_entries() {
  let mut cache = RuntimeCache::with_limits(4, 20);
  cache.insert_owned(7, String::from("hot"), 1, 5);
  cache.get("hot");
  let before = cache.stats();
  let index = cache.index["hot"];
  assert!(!cache.insert(String::from("other"), 2, 21));
  assert!(!cache.insert_owned(8, String::from("hot"), 3, 21));
  assert_eq!(cache.stats(), before);
  assert_eq!(cache.peek("hot"), Some(&1));
  assert_eq!(cache.entry(index).owner, 7);
  assert_eq!(cache.entry(index).hit_count, 1);
  assert_eq!(cache.entry(index).segment, Segment::Protected);
  assert_invariants(&cache);
}

#[test]
fn one_time_dynamic_text_scans_preserve_every_protected_hot_key() {
  let mut cache = RuntimeCache::with_limits(8, 80);
  for key in 0..6 {
    cache.insert_owned(1, format!("static:{key}"), key, 10);
    cache.get(format!("static:{key}").as_str());
  }
  for key in 0..10_000 {
    cache.insert_owned(2, format!("timer:{key}"), key, 10);
    assert_invariants(&cache);
  }
  for key in 0..6 {
    assert_eq!(cache.peek(format!("static:{key}").as_str()), Some(&key));
  }
  assert_eq!(cache.protected.entries, 6);
  assert_eq!(cache.protected.bytes, 60);
  assert_eq!(cache.len(), 8);
  assert_eq!(cache.stats().evictions, 9_998);
}

#[test]
fn a_cold_entry_can_evict_itself_instead_of_a_hot_entry() {
  let mut cache = RuntimeCache::with_limits(4, 100);
  cache.insert("hot", 1, 60);
  cache.get("hot");
  assert!(!cache.insert("large-cold", 2, 80));
  assert_eq!(cache.peek("hot"), Some(&1));
  assert_eq!(cache.bytes(), 60);
  assert_eq!(cache.stats().evictions, 1);
  assert_eq!(cache.get_or_insert_with("large-cold", 80, || 3), None);
  assert_eq!(cache.peek("hot"), Some(&1));
  assert_invariants(&cache);
}

#[test]
fn protected_recency_and_entry_target_control_demotion() {
  let mut cache = RuntimeCache::new(CacheConfig {
    max_entries: 4,
    max_bytes: 100,
    protected_ratio_percent: 50,
  });
  for key in [1, 2] {
    cache.insert(key, key, 1);
    cache.get(&key);
  }
  cache.get(&1);
  let index = cache.index[&1];
  assert_eq!(cache.entry(index).hit_count, 2);
  cache.insert(3, 3, 1);
  cache.get(&3);
  assert_eq!(cache.entry(cache.protected.head.unwrap()).key, 3);
  assert_eq!(cache.entry(cache.protected.tail.unwrap()).key, 1);
  assert_eq!(cache.entry(cache.probation.head.unwrap()).key, 2);
  cache.insert(4, 4, 1);
  cache.insert(5, 5, 1);
  assert_eq!(cache.peek(&2), None);
  assert_eq!(cache.peek(&1), Some(&1));
  assert_eq!(cache.peek(&3), Some(&3));
  assert_invariants(&cache);
}

#[test]
fn protected_byte_target_demotes_before_the_entry_target_is_reached() {
  let mut cache = RuntimeCache::new(CacheConfig {
    max_entries: 10,
    max_bytes: 100,
    protected_ratio_percent: 50,
  });
  for key in [1, 2, 3] {
    cache.insert(key, key, 20);
    cache.get(&key);
  }
  assert_eq!(cache.protected.entries, 2);
  assert_eq!(cache.protected.bytes, 40);
  assert_eq!(cache.entry(cache.probation.head.unwrap()).key, 1);
  cache.insert(4, 4, 50);
  assert_eq!(cache.peek(&1), None);
  assert_eq!(cache.peek(&2), Some(&2));
  assert_eq!(cache.peek(&3), Some(&3));
  assert_invariants(&cache);
}

#[test]
fn large_hot_entries_are_demoted_when_their_weight_exceeds_the_target() {
  let mut cache = RuntimeCache::with_limits(4, 100);
  cache.insert("large", 1, 80);
  assert_eq!(cache.get("large"), Some(&1));
  assert_eq!(cache.protected.entries, 0);
  assert_eq!(cache.probation.bytes, 80);
  assert_invariants(&cache);
}

#[test]
fn peek_preserves_cold_recency_and_does_not_promote() {
  let mut cache = RuntimeCache::with_limits(2, 100);
  cache.insert(1, 1, 1);
  cache.insert(2, 2, 1);
  let before = cache.stats();
  assert_eq!(cache.peek(&1), Some(&1));
  assert_eq!(cache.peek(&9), None);
  assert_eq!(cache.stats(), before);
  cache.insert(3, 3, 1);
  assert_eq!(cache.peek(&1), None);
  assert_eq!(cache.protected.entries, 0);
  assert_invariants(&cache);
}

#[test]
fn overwriting_keys_updates_weights_owners_and_heat_exactly() {
  let mut cache = RuntimeCache::with_limits(4, 100);
  cache.insert_owned(1, "a", 1, 10);
  cache.insert_owned(2, "b", 2, 20);
  let index = cache.index["a"];
  assert!(cache.insert_owned(3, "a", 3, 35));
  assert_eq!((cache.len(), cache.bytes()), (2, 55));
  assert_eq!(cache.entry(index).owner, 3);
  assert_eq!(cache.entry(index).segment, Segment::Protected);
  assert_eq!(cache.entry(index).hit_count, 1);
  assert!(cache.insert("a", 4, 5));
  assert_eq!(cache.entry(index).owner, 0);
  assert_eq!(cache.entry(index).hit_count, 2);
  assert_eq!((cache.len(), cache.bytes()), (2, 25));
  assert_eq!(cache.peek("a"), Some(&4));
  assert_eq!(cache.stats().hits, 0);
  assert_eq!(cache.stats().evictions, 0);
  assert_eq!(cache.evict_owner(3), 0);
  assert_invariants(&cache);
}

#[test]
fn growing_a_protected_replacement_rebalances_both_byte_ledgers() {
  let mut cache = RuntimeCache::with_limits(6, 100);
  for key in 1..=3 {
    cache.insert(key, key, 20);
    cache.get(&key);
  }
  assert!(cache.insert_owned(9, 1, 10, 70));
  assert_eq!(cache.peek(&2), None);
  assert_eq!(cache.peek(&3), Some(&3));
  assert_eq!(cache.peek(&1), Some(&10));
  assert_eq!(cache.protected.bytes, 70);
  assert_eq!(cache.probation.bytes, 20);
  assert_eq!(cache.stats().evictions, 1);
  assert_invariants(&cache);
}

#[test]
fn owner_reclamation_spans_segments_and_preserves_other_owners() {
  let mut cache = RuntimeCache::with_limits(8, 100);
  cache.insert_owned(7, "hot", 1, 10);
  cache.get("hot");
  cache.insert_owned(7, "cold", 2, 20);
  cache.insert_owned(8, "other", 3, 30);
  cache.insert("shared", 4, 5);
  let counters = cache.stats();
  assert_eq!(cache.evict_owner(7), 2);
  assert_eq!(cache.evict_owner(7), 0);
  assert_eq!(cache.evict_owner(99), 0);
  assert_eq!(cache.peek("hot"), None);
  assert_eq!(cache.peek("cold"), None);
  assert_eq!(cache.peek("other"), Some(&3));
  assert_eq!(cache.peek("shared"), Some(&4));
  assert_eq!((cache.len(), cache.bytes()), (2, 35));
  assert_eq!(cache.stats().hits, counters.hits);
  assert_eq!(cache.stats().evictions, 0);
  assert_eq!(cache.evict_owner(0), 1);
  assert_eq!(cache.bytes(), 30);
  assert_invariants(&cache);
}

#[test]
fn removal_unlinks_heads_middle_tails_and_reuses_slots() {
  let mut cache = RuntimeCache::with_limits(8, 100);
  for key in 0..6 {
    cache.insert(key, key, 1);
    if key < 3 {
      cache.get(&key);
    }
  }
  let slot_count = cache.slots.len();
  for key in [1, 2, 0, 4, 5, 3] {
    let index = cache.index[&key];
    assert_eq!(cache.remove(&key), Some(key));
    assert_eq!(cache.free_head, Some(index));
    assert_invariants(&cache);
  }
  for key in 10..16 {
    cache.insert(key, key, 1);
    assert_invariants(&cache);
  }
  assert_eq!(cache.slots.len(), slot_count);
}

struct DropValue(Rc<Cell<usize>>);

impl Drop for DropValue {
  fn drop(&mut self) {
    self.0.set(self.0.get() + 1);
  }
}

#[test]
fn removal_clear_and_cache_drop_release_values_exactly_once() {
  let drops = Rc::new(Cell::new(0));
  let mut created = 0;
  {
    let mut cache = RuntimeCache::with_limits(4, 20);
    for round in 0..20 {
      for key in 0..10 {
        cache.insert_owned(key % 2, key, DropValue(drops.clone()), 5);
        created += 1;
        assert_invariants(&cache);
      }
      drop(cache.remove(&9));
      cache.evict_owner(0);
      cache.get(&8);
      let counters = cache.stats();
      cache.clear();
      assert_eq!(
        cache.stats(),
        CacheStats {
          entries: 0,
          bytes: 0,
          ..counters
        }
      );
      assert_eq!(drops.get(), created, "clear round {round}");
      assert_invariants(&cache);
    }
    cache.insert(0, DropValue(drops.clone()), 1);
    created += 1;
    cache.insert(0, DropValue(drops.clone()), 1);
    created += 1;
    cache.insert(1, DropValue(drops.clone()), 21);
    created += 1;
    assert_eq!(drops.get(), created - 1);
  }
  assert_eq!(drops.get(), created);
}

#[test]
fn get_or_insert_is_lazy_and_counts_exactly_one_lookup() {
  let mut cache = RuntimeCache::with_limits(4, 100);
  let calls = Cell::new(0);
  assert_eq!(
    cache.get_or_insert_with(String::from("a"), 10, || {
      calls.set(calls.get() + 1);
      42
    }),
    Some(&42)
  );
  assert_eq!(
    cache.get_or_insert_with(String::from("a"), usize::MAX, || panic!("hit")),
    Some(&42)
  );
  assert_eq!(
    cache.get_or_insert_with(String::from("large"), 101, || panic!("oversized")),
    None
  );
  assert_eq!(calls.get(), 1);
  assert_eq!((cache.stats().hits, cache.stats().misses), (1, 2));
  assert_eq!(cache.protected.entries, 1);
  assert_invariants(&cache);
}

#[test]
fn a_panicking_constructor_leaves_entries_and_lists_unchanged() {
  let mut cache = RuntimeCache::with_limits(4, 100);
  cache.insert("a", 1, 5);
  let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
    cache.get_or_insert_with("new", 10, || panic!("construction failed"));
  }));
  assert!(result.is_err());
  assert_eq!(cache.peek("a"), Some(&1));
  assert_eq!(
    (cache.len(), cache.bytes(), cache.stats().misses),
    (1, 5, 1)
  );
  assert_invariants(&cache);
}

#[test]
fn maximal_weights_do_not_overflow_before_eviction() {
  let mut cache = RuntimeCache::with_limits(usize::MAX, usize::MAX);
  assert!(cache.insert(1, 1, usize::MAX));
  assert_eq!(cache.bytes(), usize::MAX);
  assert!(cache.insert(2, 2, usize::MAX));
  assert_eq!(cache.peek(&1), None);
  assert_eq!(cache.bytes(), usize::MAX);
  assert!(cache.insert(2, 3, usize::MAX));
  assert_eq!(cache.peek(&2), Some(&3));
  assert_eq!(cache.bytes(), usize::MAX);
  assert_invariants(&cache);
}

#[test]
fn zero_weight_entries_still_obey_entry_limits() {
  let mut cache = RuntimeCache::with_limits(1, 1);
  cache.insert(1, 1, 0);
  cache.get(&1);
  assert!(!cache.insert(2, 2, 0));
  assert_eq!(cache.peek(&1), Some(&1));
  assert_eq!((cache.len(), cache.bytes()), (1, 0));
  assert_invariants(&cache);
}

#[test]
fn counters_and_per_entry_heat_saturate_without_overflow() {
  let mut cache = RuntimeCache::with_limits(2, 100);
  cache.insert(1, 1, 1);
  cache.hits = u64::MAX;
  cache.misses = u64::MAX;
  cache.evictions = u64::MAX;
  cache.entry_mut(cache.index[&1]).hit_count = u64::MAX;
  cache.get(&1);
  cache.get(&9);
  cache.insert(2, 2, 1);
  cache.insert(3, 3, 1);
  assert_eq!(cache.stats().hits, u64::MAX);
  assert_eq!(cache.stats().misses, u64::MAX);
  assert_eq!(cache.stats().evictions, u64::MAX);
  assert_eq!(cache.stats().hit_rate(), 0.5);
  assert_eq!(cache.entry(cache.index[&1]).hit_count, u64::MAX);
  assert_invariants(&cache);
}

#[derive(Eq, Hash, PartialEq)]
struct NonCloneKey(String);

impl Borrow<str> for NonCloneKey {
  fn borrow(&self) -> &str {
    &self.0
  }
}

#[test]
fn construction_queries_and_removal_do_not_require_clone() {
  let mut cache: RuntimeCache<NonCloneKey, usize> = RuntimeCache::with_limits(4, 100);
  assert_eq!(cache.get("missing"), None);
  assert_eq!(cache.peek("missing"), None);
  assert_eq!(cache.remove("missing"), None);
  assert_eq!(cache.evict_owner(1), 0);
  cache.clear();
}

#[derive(Clone, Debug, Eq, PartialEq)]
struct CollisionKey(u32);

impl Hash for CollisionKey {
  fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
    0u8.hash(state);
  }
}

#[test]
fn hash_collisions_preserve_key_identity_and_eviction_order() {
  let mut cache = RuntimeCache::with_limits(4, 100);
  for key in 0..4 {
    cache.insert(CollisionKey(key), key, 1);
  }
  cache.get(&CollisionKey(0));
  cache.insert(CollisionKey(4), 4, 1);
  assert_eq!(cache.peek(&CollisionKey(0)), Some(&0));
  assert_eq!(cache.peek(&CollisionKey(1)), None);
  assert_eq!(cache.remove(&CollisionKey(2)), Some(2));
  assert_invariants(&cache);
}

struct ModelEntry {
  value: u32,
  owner: u64,
  bytes: usize,
}

struct Model {
  entries: HashMap<u32, ModelEntry>,
  cold: VecDeque<u32>,
  hot: VecDeque<u32>,
  config: CacheConfig,
}

impl Model {
  fn bytes(&self, keys: &VecDeque<u32>) -> usize {
    keys.iter().map(|key| self.entries[key].bytes).sum()
  }

  fn touch(&mut self, key: u32) {
    self.cold.retain(|item| *item != key);
    self.hot.retain(|item| *item != key);
    self.hot.push_front(key);
    self.balance();
  }

  fn balance(&mut self) {
    let ratio = usize::from(self.config.protected_ratio_percent);
    while self.hot.len() > (self.config.max_entries * ratio / 100).max(1)
      || self.bytes(&self.hot) > (self.config.max_bytes * ratio / 100).max(1)
    {
      self.cold.push_front(self.hot.pop_back().unwrap());
    }
  }

  fn insert(&mut self, key: u32, value: u32, owner: u64, bytes: usize) -> bool {
    if bytes > self.config.max_bytes {
      return false;
    }
    let replaced = self
      .entries
      .insert(
        key,
        ModelEntry {
          value,
          owner,
          bytes,
        },
      )
      .is_some();
    if replaced {
      self.touch(key);
    } else {
      self.cold.push_front(key);
    }
    while self.entries.len() > self.config.max_entries
      || self
        .entries
        .values()
        .map(|entry| entry.bytes)
        .sum::<usize>()
        > self.config.max_bytes
    {
      let victim = self
        .cold
        .pop_back()
        .or_else(|| self.hot.pop_back())
        .unwrap();
      self.entries.remove(&victim);
    }
    self.entries.contains_key(&key)
  }

  fn remove(&mut self, key: u32) -> Option<u32> {
    self.cold.retain(|item| *item != key);
    self.hot.retain(|item| *item != key);
    self.entries.remove(&key).map(|entry| entry.value)
  }
}

#[test]
fn mixed_operations_match_a_simple_reference_model_and_all_ledgers() {
  for ratio in [10, 50, 75, 90] {
    let config = CacheConfig {
      max_entries: 8,
      max_bytes: 80,
      protected_ratio_percent: ratio,
    };
    let mut cache = RuntimeCache::new(config);
    let mut model = Model {
      entries: HashMap::new(),
      cold: VecDeque::new(),
      hot: VecDeque::new(),
      config,
    };
    let mut state = 7u64;
    for step in 0..5_000 {
      state = state.wrapping_mul(6364136223846793005).wrapping_add(1);
      let key = ((state >> 32) % 24) as u32;
      let bytes = ((state >> 16) % 100) as usize;
      let owner = (state >> 40) % 4;
      match (state >> 48) % 10 {
        0..=4 => assert_eq!(
          cache.insert_owned(owner, key, step, bytes),
          model.insert(key, step, owner, bytes)
        ),
        5 => {
          let expected = model.entries.get(&key).map(|entry| entry.value);
          if expected.is_some() {
            model.touch(key);
          }
          assert_eq!(cache.get(&key).copied(), expected);
        }
        6 => assert_eq!(cache.remove(&key), model.remove(key)),
        7 => {
          let keys: Vec<_> = model
            .entries
            .iter()
            .filter(|(_, entry)| entry.owner == owner)
            .map(|(&key, _)| key)
            .collect();
          assert_eq!(cache.evict_owner(owner), keys.len());
          for key in keys {
            model.remove(key);
          }
        }
        8 => {
          let actual = cache.get_or_insert_with(key, bytes, || step).copied();
          let expected = if let Some(value) = model.entries.get(&key).map(|entry| entry.value) {
            model.touch(key);
            Some(value)
          } else {
            model.insert(key, step, 0, bytes).then_some(step)
          };
          assert_eq!(actual, expected);
        }
        _ if step % 31 == 0 => {
          cache.clear();
          model.entries.clear();
          model.cold.clear();
          model.hot.clear();
        }
        _ => assert_eq!(
          cache.peek(&key).copied(),
          model.entries.get(&key).map(|entry| entry.value)
        ),
      }
      assert_invariants(&cache);
      assert_eq!(cache.len(), model.entries.len());
      for key in 0..24 {
        assert_eq!(
          cache.peek(&key).copied(),
          model.entries.get(&key).map(|entry| entry.value)
        );
      }
      assert_eq!(
        cache.bytes(),
        model.entries.values().map(|entry| entry.bytes).sum()
      );
    }
  }
}
