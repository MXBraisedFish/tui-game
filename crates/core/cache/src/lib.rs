//! Bounded in-memory caching with scan-resistant segmented LRU eviction.
//!
//! New entries enter probation; a hit promotes an entry to the protected segment. Both protected
//! entry and byte targets use the configured ratio. Overflow demotes the oldest protected entries
//! to probation, whose oldest entries are evicted first when a global limit is exceeded.
//!
//! Byte limits account for caller-supplied entry weights, not allocator overhead, cloned keys, or
//! retained slot/hash-table capacity. Supply weights that include the key and value allocations
//! relevant to the caller. No files, devices, threads, clocks, or external dependencies are used.
//!
//! # Examples
//!
//! ```rust
//! use tg_core_cache::RuntimeCache;
//!
//! let mut cache = RuntimeCache::with_limits(4, 64);
//! assert!(cache.insert_owned(7, String::from("label"), String::from("Ready"), 10));
//! assert_eq!(cache.get("label").map(String::as_str), Some("Ready"));
//! for index in 0..100 {
//!     cache.insert(format!("score:{index}"), index.to_string(), 8);
//! }
//! assert!(cache.peek("label").is_some());
//! assert_eq!(cache.evict_owner(7), 1);
//! assert_eq!(cache.stats().hits, 1);
//! ```

#![forbid(unsafe_code)]

use std::borrow::Borrow;
use std::collections::HashMap;
use std::hash::Hash;

/// An entry ownership identifier; zero denotes globally shared entries.
///
/// Nonzero identifiers denote caller-defined page or session ownership. Reclaim any owner,
/// including zero, with [`RuntimeCache::evict_owner`].
///
/// # Examples
///
/// ```rust
/// use tg_core_cache::{CacheOwnerId, RuntimeCache};
/// let owner: CacheOwnerId = 42;
/// let mut cache = RuntimeCache::with_limits(4, 64);
/// cache.insert_owned(owner, "page", 1, 8);
/// assert_eq!(cache.evict_owner(owner), 1);
/// ```
pub type CacheOwnerId = u64;

/// Global limits and protected-segment targets for a runtime cache.
///
/// # Fields
///
/// * `max_entries` - The maximum number of resident entries.
/// * `max_bytes` - The maximum sum of caller-supplied entry weights.
/// * `protected_ratio_percent` - The protected share of each limit, clamped during construction.
///
/// # Examples
///
/// ```rust
/// use tg_core_cache::{CacheConfig, RuntimeCache};
/// let config = CacheConfig { max_entries: 8, max_bytes: 1024, protected_ratio_percent: 75 };
/// let cache = RuntimeCache::<String, usize>::new(config);
/// assert_eq!(cache.config(), &config);
/// ```
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct CacheConfig {
  /// The maximum resident entry count; zero disables admission.
  pub max_entries: usize,
  /// The maximum resident byte weight; zero disables admission.
  pub max_bytes: usize,
  /// The protected percentage of both limits, normalized to `10..=90` by the cache.
  pub protected_ratio_percent: u8,
}

impl Default for CacheConfig {
  /// Return limits of 1,024 entries, 8 MiB of entry weights, and a 75% protected share.
  ///
  /// # Examples
  ///
  /// ```rust
  /// use tg_core_cache::CacheConfig;
  /// assert_eq!(CacheConfig::default().protected_ratio_percent, 75);
  /// ```
  fn default() -> Self {
    Self {
      max_entries: 1024,
      max_bytes: 8 * 1024 * 1024,
      protected_ratio_percent: 75,
    }
  }
}

/// A snapshot of cumulative lookups and current cache occupancy.
///
/// Counters saturate at [`u64::MAX`]. Only automatic capacity eviction increments `evictions`;
/// explicit removal, owner reclamation, replacement, and clearing do not. Clearing preserves the
/// cumulative counters. `get` and `get_or_insert_with` count lookups; `peek` and insertion do not.
///
/// # Fields
///
/// * `hits` - The number of successful counted lookups.
/// * `misses` - The number of unsuccessful counted lookups.
/// * `evictions` - The number of entries removed to satisfy global limits.
/// * `entries` - The current resident entry count.
/// * `bytes` - The current sum of resident entry weights.
///
/// # Examples
///
/// ```rust
/// use tg_core_cache::RuntimeCache;
/// let mut cache = RuntimeCache::with_limits(2, 32);
/// cache.insert("a", 1, 8);
/// cache.get("a");
/// cache.get("missing");
/// let stats = cache.stats();
/// assert_eq!((stats.hits, stats.misses, stats.entries, stats.bytes), (1, 1, 1, 8));
/// ```
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct CacheStats {
  /// The cumulative successful lookup count.
  pub hits: u64,
  /// The cumulative unsuccessful lookup count.
  pub misses: u64,
  /// The cumulative automatic capacity eviction count.
  pub evictions: u64,
  /// The number of resident entries.
  pub entries: usize,
  /// The sum of resident entry weights in bytes.
  pub bytes: usize,
}

impl CacheStats {
  /// Return the successful lookup fraction, or zero when no lookups have occurred.
  ///
  /// # Examples
  ///
  /// ```rust
  /// use tg_core_cache::CacheStats;
  /// let stats = CacheStats { hits: 3, misses: 1, ..CacheStats::default() };
  /// assert_eq!(stats.hit_rate(), 0.75);
  /// assert_eq!(CacheStats::default().hit_rate(), 0.0);
  /// ```
  pub fn hit_rate(&self) -> f64 {
    let lookups = self.hits as f64 + self.misses as f64;
    if lookups == 0.0 {
      0.0
    } else {
      self.hits as f64 / lookups
    }
  }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Segment {
  Probation,
  Protected,
}

#[derive(Default)]
struct RecencyList {
  head: Option<usize>,
  tail: Option<usize>,
  entries: usize,
  // Wider counters allow a pending insertion to exceed usize::MAX before eviction restores
  // the configured usize limit. Public occupancy is always within that limit.
  bytes: u128,
}

struct Entry<K, V> {
  key: K,
  value: V,
  owner: CacheOwnerId,
  byte_size: usize,
  hit_count: u64,
  segment: Segment,
  previous: Option<usize>,
  next: Option<usize>,
}

struct Slot<K, V> {
  entry: Option<Entry<K, V>>,
  next_free: Option<usize>,
}

/// A bounded, ownership-aware segmented LRU cache backed by reusable indexed slots.
///
/// Hash lookup and individual unlink/eviction operations take expected O(1) time. Rebalancing can
/// demote or evict multiple entries when a byte weight changes; owner reclamation scans allocated
/// slots. Slots and hash capacity are retained for reuse, with at most one transient extra slot
/// beyond `max_entries`. Insertion alone never promotes a new key, so one-use scans cannot displace
/// entries that remain within the protected entry and byte targets.
///
/// Only insertion methods require `K: Clone`, since the map and slot each retain a key. Read and
/// removal methods accept borrowed keys without allocation. Keys must preserve their equality and
/// hash while resident, as required by [`HashMap`]. The cache provides no synchronization or TTL.
///
/// # Examples
///
/// ```rust
/// use tg_core_cache::RuntimeCache;
/// let mut cache = RuntimeCache::with_limits(2, 16);
/// cache.insert(String::from("a"), 10, 8);
/// assert_eq!(cache.get("a"), Some(&10));
/// assert_eq!(cache.remove("a"), Some(10));
/// assert!(cache.is_empty());
/// ```
pub struct RuntimeCache<K: Eq + Hash, V> {
  config: CacheConfig,
  index: HashMap<K, usize>,
  slots: Vec<Slot<K, V>>,
  free_head: Option<usize>,
  probation: RecencyList,
  protected: RecencyList,
  hits: u64,
  misses: u64,
  evictions: u64,
}

impl<K: Eq + Hash, V> RuntimeCache<K, V> {
  /// Create an empty cache and clamp its protected ratio to `10..=90`.
  ///
  /// Protected targets are the configured percentage of entries and bytes, rounded down with a
  /// minimum of one each. Either zero global limit disables admission. Storage grows on demand.
  ///
  /// # Examples
  ///
  /// ```rust
  /// use tg_core_cache::{CacheConfig, RuntimeCache};
  /// let cache = RuntimeCache::<u32, u32>::new(CacheConfig {
  ///     protected_ratio_percent: 255, ..CacheConfig::default()
  /// });
  /// assert_eq!(cache.config().protected_ratio_percent, 90);
  /// ```
  pub fn new(mut config: CacheConfig) -> Self {
    config.protected_ratio_percent = config.protected_ratio_percent.clamp(10, 90);
    Self {
      config,
      index: HashMap::new(),
      slots: Vec::new(),
      free_head: None,
      probation: RecencyList::default(),
      protected: RecencyList::default(),
      hits: 0,
      misses: 0,
      evictions: 0,
    }
  }

  /// Create an empty cache with the supplied limits and the default protected ratio.
  ///
  /// # Examples
  ///
  /// ```rust
  /// use tg_core_cache::RuntimeCache;
  /// let cache = RuntimeCache::<u32, u32>::with_limits(4, 128);
  /// assert_eq!(cache.config().max_bytes, 128);
  /// ```
  pub fn with_limits(max_entries: usize, max_bytes: usize) -> Self {
    Self::new(CacheConfig {
      max_entries,
      max_bytes,
      ..CacheConfig::default()
    })
  }

  /// Return the normalized, immutable cache configuration.
  ///
  /// # Examples
  ///
  /// ```rust
  /// use tg_core_cache::RuntimeCache;
  /// let cache = RuntimeCache::<u32, u32>::with_limits(4, 128);
  /// assert_eq!(cache.config().max_entries, 4);
  /// ```
  pub fn config(&self) -> &CacheConfig {
    &self.config
  }

  /// Return the resident entry count.
  ///
  /// # Examples
  ///
  /// ```rust
  /// use tg_core_cache::RuntimeCache;
  /// let mut cache = RuntimeCache::with_limits(2, 16);
  /// cache.insert("a", 1, 8);
  /// assert_eq!(cache.len(), 1);
  /// ```
  pub fn len(&self) -> usize {
    self.index.len()
  }

  /// Return whether the cache contains no entries.
  ///
  /// # Examples
  ///
  /// ```rust
  /// use tg_core_cache::RuntimeCache;
  /// assert!(RuntimeCache::<u32, u32>::with_limits(2, 16).is_empty());
  /// ```
  pub fn is_empty(&self) -> bool {
    self.index.is_empty()
  }

  /// Return the exact sum of resident entry byte weights.
  ///
  /// # Examples
  ///
  /// ```rust
  /// use tg_core_cache::RuntimeCache;
  /// let mut cache = RuntimeCache::with_limits(2, 16);
  /// cache.insert("a", 1, 7);
  /// assert_eq!(cache.bytes(), 7);
  /// ```
  pub fn bytes(&self) -> usize {
    let bytes = self.probation.bytes + self.protected.bytes;
    debug_assert!(bytes <= self.config.max_bytes as u128);
    bytes as usize
  }

  /// Return cumulative lookup counters and current occupancy without changing recency.
  ///
  /// # Examples
  ///
  /// ```rust
  /// use tg_core_cache::RuntimeCache;
  /// let mut cache = RuntimeCache::<u32, u32>::with_limits(2, 16);
  /// cache.get(&1);
  /// assert_eq!(cache.stats().misses, 1);
  /// ```
  pub fn stats(&self) -> CacheStats {
    CacheStats {
      hits: self.hits,
      misses: self.misses,
      evictions: self.evictions,
      entries: self.len(),
      bytes: self.bytes(),
    }
  }

  /// Return a borrowed value, count the lookup, and promote or refresh a hit.
  ///
  /// # Examples
  ///
  /// ```rust
  /// use tg_core_cache::RuntimeCache;
  /// let mut cache = RuntimeCache::with_limits(2, 16);
  /// cache.insert(String::from("a"), 1, 8);
  /// assert_eq!(cache.get("a"), Some(&1));
  /// assert_eq!(cache.stats().hits, 1);
  /// ```
  pub fn get<Q: Eq + Hash + ?Sized>(&mut self, key: &Q) -> Option<&V>
  where
    K: Borrow<Q>,
  {
    let Some(index) = self.index.get(key).copied() else {
      self.misses = self.misses.saturating_add(1);
      return None;
    };
    self.hits = self.hits.saturating_add(1);
    self.touch(index);
    Some(&self.entry(index).value)
  }

  /// Return a borrowed value without updating statistics or recency.
  ///
  /// # Examples
  ///
  /// ```rust
  /// use tg_core_cache::RuntimeCache;
  /// let mut cache = RuntimeCache::with_limits(2, 16);
  /// cache.insert(String::from("a"), 1, 8);
  /// assert_eq!(cache.peek("a"), Some(&1));
  /// assert_eq!(cache.stats().hits, 0);
  /// ```
  pub fn peek<Q: Eq + Hash + ?Sized>(&self, key: &Q) -> Option<&V>
  where
    K: Borrow<Q>,
  {
    self.index.get(key).map(|&index| &self.entry(index).value)
  }

  /// Insert a globally shared entry and return whether it remains resident after eviction.
  ///
  /// Use [`Self::insert_owned`] to associate a nonzero owner. A disabled cache or an entry larger
  /// than the byte limit is rejected without changing existing entries, including a same-key entry.
  /// A valid new entry can evict itself if protected entries leave insufficient room.
  ///
  /// # Arguments
  ///
  /// * `key` - The lookup key, cloned once for slot-side removal.
  /// * `value` - The cached value.
  /// * `byte_size` - The caller-supplied total entry weight.
  ///
  /// # Examples
  ///
  /// ```rust
  /// use tg_core_cache::RuntimeCache;
  /// let mut cache = RuntimeCache::with_limits(2, 16);
  /// assert!(cache.insert("a", 1, 8));
  /// assert!(!cache.insert("large", 2, 17));
  /// assert_eq!(cache.peek("a"), Some(&1));
  /// ```
  pub fn insert(&mut self, key: K, value: V, byte_size: usize) -> bool
  where
    K: Clone,
  {
    self.store(0, key, value, byte_size).is_some()
  }

  /// Insert an owned entry and return whether it remains resident after eviction.
  ///
  /// New keys enter probation. A same-key replacement updates its value, weight, and owner, then
  /// refreshes its heat as a hit would, without changing lookup counters. Oversized entries and
  /// disabled admission leave all existing entries unchanged. Capacity eviction prefers probation
  /// tails, including the inserted entry itself, before any protected tail.
  ///
  /// # Arguments
  ///
  /// * `owner` - The caller-defined owner, or zero for shared data.
  /// * `key` - The lookup key, cloned once for each newly resident key.
  /// * `value` - The replacement or new cached value.
  /// * `byte_size` - The caller-supplied total entry weight.
  ///
  /// # Examples
  ///
  /// ```rust
  /// use tg_core_cache::RuntimeCache;
  /// let mut cache = RuntimeCache::with_limits(2, 16);
  /// cache.insert_owned(1, "a", 1, 4);
  /// cache.insert_owned(2, "a", 2, 8);
  /// assert_eq!(cache.evict_owner(1), 0);
  /// assert_eq!(cache.bytes(), 8);
  /// assert_eq!(cache.evict_owner(2), 1);
  /// ```
  pub fn insert_owned(&mut self, owner: CacheOwnerId, key: K, value: V, byte_size: usize) -> bool
  where
    K: Clone,
  {
    self.store(owner, key, value, byte_size).is_some()
  }

  /// Return a counted hit, or create and insert a shared entry on a counted miss.
  ///
  /// Do not execute `create` on hits, disabled admission, or an oversized weight. Return `None` if
  /// the entry cannot remain resident; a created value may be dropped if it evicts itself to protect
  /// the hot segment. The closure runs before any cache mutation other than the miss counter.
  ///
  /// # Arguments
  ///
  /// * `key` - The owned lookup key.
  /// * `byte_size` - The caller-supplied total entry weight, ignored on a hit.
  /// * `create` - The value constructor, executed at most once.
  ///
  /// # Examples
  ///
  /// ```rust
  /// use tg_core_cache::RuntimeCache;
  /// let mut cache = RuntimeCache::with_limits(2, 16);
  /// assert_eq!(cache.get_or_insert_with("a", 8, || 42), Some(&42));
  /// assert_eq!(cache.get_or_insert_with("a", 8, || panic!("hit")), Some(&42));
  /// assert_eq!((cache.stats().hits, cache.stats().misses), (1, 1));
  /// ```
  pub fn get_or_insert_with<F>(&mut self, key: K, byte_size: usize, create: F) -> Option<&V>
  where
    K: Clone,
    F: FnOnce() -> V,
  {
    if let Some(index) = self.index.get(&key).copied() {
      self.hits = self.hits.saturating_add(1);
      self.touch(index);
      return Some(&self.entry(index).value);
    }
    self.misses = self.misses.saturating_add(1);
    if !self.admits(byte_size) {
      return None;
    }
    let index = self.store(0, key, create(), byte_size)?;
    Some(&self.entry(index).value)
  }

  /// Remove a key and return its value without counting a capacity eviction.
  ///
  /// # Examples
  ///
  /// ```rust
  /// use tg_core_cache::RuntimeCache;
  /// let mut cache = RuntimeCache::with_limits(2, 16);
  /// cache.insert(String::from("a"), 1, 8);
  /// assert_eq!(cache.remove("a"), Some(1));
  /// assert_eq!(cache.bytes(), 0);
  /// ```
  pub fn remove<Q: Eq + Hash + ?Sized>(&mut self, key: &Q) -> Option<V>
  where
    K: Borrow<Q>,
  {
    let index = self.index.get(key).copied()?;
    Some(self.remove_index(index).value)
  }

  /// Remove every entry belonging to `owner` and return the number removed.
  ///
  /// Scan allocated slots in O(slot capacity) time without a temporary key collection. Owner zero
  /// is reclaimable too. Other owners, lookup counters, and the eviction counter remain unchanged.
  ///
  /// # Examples
  ///
  /// ```rust
  /// use tg_core_cache::RuntimeCache;
  /// let mut cache = RuntimeCache::with_limits(4, 32);
  /// cache.insert_owned(1, "a", 1, 8);
  /// cache.insert_owned(2, "b", 2, 8);
  /// assert_eq!(cache.evict_owner(1), 1);
  /// assert_eq!(cache.peek("b"), Some(&2));
  /// ```
  pub fn evict_owner(&mut self, owner: CacheOwnerId) -> usize {
    let mut removed = 0;
    for index in 0..self.slots.len() {
      if self.slots[index]
        .entry
        .as_ref()
        .is_some_and(|entry| entry.owner == owner)
      {
        self.remove_index(index);
        removed += 1;
      }
    }
    removed
  }

  /// Drop all entries and reset occupancy while retaining allocations and cumulative counters.
  ///
  /// # Examples
  ///
  /// ```rust
  /// use tg_core_cache::RuntimeCache;
  /// let mut cache = RuntimeCache::with_limits(2, 16);
  /// cache.insert("a", 1, 8);
  /// cache.get("a");
  /// cache.clear();
  /// assert!(cache.is_empty());
  /// assert_eq!(cache.bytes(), 0);
  /// assert_eq!(cache.stats().hits, 1);
  /// ```
  pub fn clear(&mut self) {
    self.index.clear();
    self.slots.clear();
    self.free_head = None;
    self.probation = RecencyList::default();
    self.protected = RecencyList::default();
  }

  fn admits(&self, byte_size: usize) -> bool {
    self.config.max_entries != 0 && self.config.max_bytes != 0 && byte_size <= self.config.max_bytes
  }

  fn entry(&self, index: usize) -> &Entry<K, V> {
    self.slots[index]
      .entry
      .as_ref()
      .expect("resident cache slot")
  }

  fn entry_mut(&mut self, index: usize) -> &mut Entry<K, V> {
    self.slots[index]
      .entry
      .as_mut()
      .expect("resident cache slot")
  }

  fn list_mut(&mut self, segment: Segment) -> &mut RecencyList {
    match segment {
      Segment::Probation => &mut self.probation,
      Segment::Protected => &mut self.protected,
    }
  }

  fn unlink(&mut self, index: usize) {
    let entry = self.entry(index);
    let (previous, next, segment, byte_size) =
      (entry.previous, entry.next, entry.segment, entry.byte_size);
    if let Some(previous) = previous {
      self.entry_mut(previous).next = next;
    } else {
      self.list_mut(segment).head = next;
    }
    if let Some(next) = next {
      self.entry_mut(next).previous = previous;
    } else {
      self.list_mut(segment).tail = previous;
    }
    let list = self.list_mut(segment);
    list.entries -= 1;
    list.bytes -= byte_size as u128;
  }

  fn push_front(&mut self, index: usize, segment: Segment) {
    let head = self.list_mut(segment).head;
    let entry = self.entry_mut(index);
    entry.segment = segment;
    entry.previous = None;
    entry.next = head;
    let byte_size = entry.byte_size;
    if let Some(head) = head {
      self.entry_mut(head).previous = Some(index);
    } else {
      self.list_mut(segment).tail = Some(index);
    }
    let list = self.list_mut(segment);
    list.head = Some(index);
    list.entries += 1;
    list.bytes += byte_size as u128;
  }

  fn touch(&mut self, index: usize) {
    self.unlink(index);
    let entry = self.entry_mut(index);
    entry.hit_count = entry.hit_count.saturating_add(1);
    self.push_front(index, Segment::Protected);
    self.balance_protected();
  }

  fn balance_protected(&mut self) {
    let ratio = u128::from(self.config.protected_ratio_percent);
    let entry_target = (self.config.max_entries as u128 * ratio / 100).max(1);
    let byte_target = (self.config.max_bytes as u128 * ratio / 100).max(1);
    while self.protected.entries as u128 > entry_target || self.protected.bytes > byte_target {
      let index = self
        .protected
        .tail
        .expect("nonempty oversized protected segment");
      self.unlink(index);
      self.push_front(index, Segment::Probation);
    }
  }

  fn remove_index(&mut self, index: usize) -> Entry<K, V> {
    self.unlink(index);
    let slot = &mut self.slots[index];
    let entry = slot.entry.take().expect("resident cache slot");
    self.index.remove(&entry.key);
    slot.next_free = self.free_head;
    self.free_head = Some(index);
    entry
  }

  fn store(&mut self, owner: CacheOwnerId, key: K, value: V, byte_size: usize) -> Option<usize>
  where
    K: Clone,
  {
    if !self.admits(byte_size) {
      return None;
    }
    let index = if let Some(index) = self.index.get(&key).copied() {
      self.unlink(index);
      let entry = self.entry_mut(index);
      entry.value = value;
      entry.owner = owner;
      entry.byte_size = byte_size;
      entry.hit_count = entry.hit_count.saturating_add(1);
      self.push_front(index, Segment::Protected);
      index
    } else {
      let entry = Entry {
        key: key.clone(),
        value,
        owner,
        byte_size,
        hit_count: 0,
        segment: Segment::Probation,
        previous: None,
        next: None,
      };
      let index = if let Some(index) = self.free_head {
        self.free_head = self.slots[index].next_free;
        self.slots[index] = Slot {
          entry: Some(entry),
          next_free: None,
        };
        index
      } else {
        let index = self.slots.len();
        self.slots.push(Slot {
          entry: Some(entry),
          next_free: None,
        });
        index
      };
      self.index.insert(key, index);
      self.push_front(index, Segment::Probation);
      index
    };
    self.balance_protected();
    while self.len() > self.config.max_entries
      || self.probation.bytes + self.protected.bytes > self.config.max_bytes as u128
    {
      let victim = self
        .probation
        .tail
        .or(self.protected.tail)
        .expect("nonempty oversized cache");
      self.remove_index(victim);
      self.evictions = self.evictions.saturating_add(1);
    }
    self.slots[index].entry.is_some().then_some(index)
  }
}

#[cfg(test)]
mod tests;
