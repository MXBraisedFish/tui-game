/// A generic route history stack for a single navigation region.
///
/// Routes are pushed onto the top of the stack and popped in LIFO order.
///
/// # Examples
///
/// ```rust
/// use tg_core_ui_nav::RouteStack;
///
/// let mut routes = RouteStack::with_root("home");
/// routes.push("settings");
/// routes.push("key_bindings");
/// assert_eq!(routes.current(), Some(&"key_bindings"));
/// assert_eq!(routes.pop_keeping_root(), Some("key_bindings"));
/// assert_eq!(routes.pop_to(|r| *r == "home"), vec!["settings"]);
/// assert_eq!(routes.pop_keeping_root(), None);
/// assert_eq!(routes.as_slice(), &["home"]);
/// ```
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RouteStack<R> {
  routes: Vec<R>,
}

impl<R> Default for RouteStack<R> {
  fn default() -> Self {
    Self::new()
  }
}

impl<R> RouteStack<R> {
  /// Create an empty route stack.
  pub fn new() -> Self {
    Self { routes: Vec::new() }
  }

  /// Create a route stack initialized with a single root route.
  pub fn with_root(root: R) -> Self {
    Self { routes: vec![root] }
  }

  /// Push a new route onto the top of the stack.
  pub fn push(&mut self, route: R) {
    self.routes.push(route);
  }

  /// Pop and return the top route, or `None` if the stack is empty.
  pub fn pop(&mut self) -> Option<R> {
    self.routes.pop()
  }

  /// Pop and return the top route only if at least one root route remains beneath it.
  ///
  /// Return `None` when the stack is empty or has a depth of `1`.
  pub fn pop_keeping_root(&mut self) -> Option<R> {
    if self.routes.len() > 1 {
      self.routes.pop()
    } else {
      None
    }
  }

  /// Replace the top route and return the displaced route.
  ///
  /// If the stack is empty, push `route` as the new top and return `None`.
  pub fn replace(&mut self, route: R) -> Option<R> {
    if let Some(top) = self.routes.last_mut() {
      Some(std::mem::replace(top, route))
    } else {
      self.routes.push(route);
      None
    }
  }

  /// Clear all existing routes and set `route` as the sole root entry.
  pub fn reset(&mut self, route: R) {
    self.routes.clear();
    self.routes.push(route);
  }

  /// Unwind routes above the nearest top-most route satisfying `predicate`.
  ///
  /// Return the popped routes in LIFO unwind order (top-most first). If no route in the
  /// stack satisfies `predicate`, leave the stack unchanged and return an empty vector.
  pub fn pop_to(&mut self, predicate: impl FnMut(&R) -> bool) -> Vec<R> {
    let Some(target) = self.routes.iter().rposition(predicate) else {
      return Vec::new();
    };
    let mut popped = self.routes.split_off(target + 1);
    popped.reverse();
    popped
  }

  /// Return a reference to the current top route, if any.
  pub fn current(&self) -> Option<&R> {
    self.routes.last()
  }

  /// Return the number of routes currently on the stack.
  pub fn depth(&self) -> usize {
    self.routes.len()
  }

  /// Return whether the stack contains no routes.
  pub fn is_empty(&self) -> bool {
    self.routes.is_empty()
  }

  /// Return the routes from bottom (root) to top (current).
  pub fn as_slice(&self) -> &[R] {
    &self.routes
  }
}

#[cfg(test)]
mod tests {
  use super::RouteStack;

  #[test]
  fn push_pop_replace_reset_and_keep_root() {
    let mut stack = RouteStack::new();
    assert!(stack.is_empty());
    assert_eq!(stack.depth(), 0);
    assert_eq!(stack.current(), None);
    assert_eq!(stack.pop(), None);
    assert_eq!(stack.pop_keeping_root(), None);

    // Replace on empty stack pushes the route and returns None.
    assert_eq!(stack.replace("home"), None);
    assert_eq!(stack.as_slice(), &["home"]);
    assert_eq!(stack.pop_keeping_root(), None);

    stack.push("settings");
    assert_eq!(stack.replace("display"), Some("settings"));
    assert_eq!(stack.as_slice(), &["home", "display"]);
    assert_eq!(stack.pop_keeping_root(), Some("display"));
    assert_eq!(stack.as_slice(), &["home"]);

    stack.push("a");
    stack.push("b");
    stack.reset("fresh_root");
    assert_eq!(stack.as_slice(), &["fresh_root"]);
    assert_eq!(stack.pop(), Some("fresh_root"));
    assert!(stack.is_empty());
  }

  #[test]
  fn pop_to_unwinds_nearest_match_and_keeps_stack_on_miss() {
    let mut stack = RouteStack::with_root("home");
    stack.push("settings");
    stack.push("mods");
    stack.push("settings");
    stack.push("detail");

    // Matches nearest top-most "settings" at index 3, unwinding only "detail".
    assert_eq!(stack.pop_to(|r| *r == "settings"), vec!["detail"]);
    assert_eq!(stack.as_slice(), &["home", "settings", "mods", "settings"]);

    // Missing target leaves stack intact.
    assert!(stack.pop_to(|r| *r == "unknown").is_empty());
    assert_eq!(stack.depth(), 4);

    // Unwinding to "home" returns popped routes in LIFO order.
    assert_eq!(
      stack.pop_to(|r| *r == "home"),
      vec!["settings", "mods", "settings"]
    );
    assert_eq!(stack.as_slice(), &["home"]);
  }
}
