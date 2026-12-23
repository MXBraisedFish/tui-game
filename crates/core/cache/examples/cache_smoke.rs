//! Run an independent cache scenario through the public API.

use tg_core_cache::RuntimeCache;

fn main() {
  let mut cache = RuntimeCache::with_limits(6, 60);
  for key in 0..4 {
    assert!(cache.insert_owned(10, format!("static:{key}"), key, 10));
    assert_eq!(cache.get(format!("static:{key}").as_str()), Some(&key));
  }
  for key in 0..100 {
    cache.insert_owned(20, format!("dynamic:{key}"), key, 10);
  }
  for key in 0..4 {
    assert_eq!(cache.peek(format!("static:{key}").as_str()), Some(&key));
  }
  assert_eq!(cache.len(), 6);
  assert_eq!(cache.bytes(), 60);
  assert!(cache.stats().evictions > 0);
  assert_eq!(cache.evict_owner(20), 2);
  assert_eq!(cache.len(), 4);
  assert_eq!(cache.bytes(), 40);
  for key in 0..4 {
    assert_eq!(cache.get(format!("static:{key}").as_str()), Some(&key));
  }
  assert_eq!(cache.stats().hits, 8);
  assert_eq!(cache.stats().misses, 0);
  assert_eq!(cache.stats().hit_rate(), 1.0);
  println!(
    "cache ok: {} protected static entries, {} cold evictions, {} bytes, {:.0}% hit rate",
    cache.len(),
    cache.stats().evictions,
    cache.bytes(),
    cache.stats().hit_rate() * 100.0,
  );
}
