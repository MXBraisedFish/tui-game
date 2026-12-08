//! Compare API releases and evaluate package API requirements.

use std::fmt;

/// An API release ordered by numeric major and minor components.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct ApiVersion {
  major: u32,
  minor: u32,
}

impl ApiVersion {
  /// Construct an API release from its two numeric components.
  pub const fn new(major: u32, minor: u32) -> Self {
    Self { major, minor }
  }

  /// Return the API release as a decimal number for script and metadata consumers.
  ///
  /// Decimal numbers can lose trailing zeros. Use the release itself for comparisons.
  pub const fn as_float(self) -> f64 {
    let mut digits = self.minor;
    let mut divisor = 10.0;
    while digits >= 10 {
      divisor *= 10.0;
      digits /= 10;
    }
    self.major as f64 + self.minor as f64 / divisor
  }

  /// Evaluate an API requirement against this release.
  ///
  /// Parse grouped expressions first, then adjacent alternatives joined by `||`, then
  /// whitespace-separated requirements. Check the syntax even when the outcome is already known.
  ///
  /// # Errors
  ///
  /// Return an error for malformed requirements, values outside the unsigned 32-bit component
  /// range, or more than 64 nested groups.
  ///
  /// # Examples
  ///
  /// ```rust
  /// use tg_core_version::ApiVersion;
  ///
  /// assert!(ApiVersion::new(2, 10).matches(">=2.9 <3.0").unwrap());
  /// assert!(!ApiVersion::new(2, 1).matches("2.1 || 3.0 >=3.0").unwrap());
  /// ```
  pub fn matches(self, requirement: &str) -> Result<bool, ApiVersionError> {
    let mut parser = Parser {
      rest: requirement.trim_ascii(),
      actual: self,
    };
    let matches = parser.parse_and(0)?;
    if !parser.rest.is_empty() {
      return Err(ApiVersionError("unexpected token or missing whitespace"));
    }
    Ok(matches)
  }
}

impl fmt::Display for ApiVersion {
  fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
    write!(f, "{}.{}", self.major, self.minor)
  }
}

/// A syntax or bounds error in an API requirement.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ApiVersionError(&'static str);

impl fmt::Display for ApiVersionError {
  fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
    f.write_str(self.0)
  }
}

impl std::error::Error for ApiVersionError {}

struct Parser<'a> {
  rest: &'a str,
  actual: ApiVersion,
}

impl Parser<'_> {
  fn parse_and(&mut self, depth: usize) -> Result<bool, ApiVersionError> {
    let mut matches = self.parse_or(depth)?;
    loop {
      let trimmed = self.rest.trim_ascii_start();
      if trimmed.len() == self.rest.len() || trimmed.is_empty() || trimmed.starts_with(')') {
        self.rest = trimmed;
        return Ok(matches);
      }
      self.rest = trimmed;
      matches &= self.parse_or(depth)?;
    }
  }

  fn parse_or(&mut self, depth: usize) -> Result<bool, ApiVersionError> {
    let mut matches = self.parse_atom(depth)?;
    while let Some(after_operator) = self.rest.trim_ascii_start().strip_prefix("||") {
      self.rest = after_operator.trim_ascii_start();
      matches |= self.parse_atom(depth)?;
    }
    Ok(matches)
  }

  fn parse_atom(&mut self, depth: usize) -> Result<bool, ApiVersionError> {
    if let Some(group) = self.rest.strip_prefix('(') {
      if depth == 64 {
        return Err(ApiVersionError("API requirement exceeds 64 nested groups"));
      }
      self.rest = group.trim_ascii_start();
      let matches = self.parse_and(depth + 1)?;
      self.rest = self
        .rest
        .strip_prefix(')')
        .ok_or(ApiVersionError("expected a closing parenthesis"))?;
      return Ok(matches);
    }

    let end = self
      .rest
      .find(|character: char| {
        character.is_ascii_whitespace() || matches!(character, '(' | ')' | '|')
      })
      .unwrap_or(self.rest.len());
    let token = &self.rest[..end];
    self.rest = &self.rest[end..];
    self.compare(token)
  }

  fn compare(&self, token: &str) -> Result<bool, ApiVersionError> {
    let operator_end = token
      .find(|character: char| character.is_ascii_digit() || character == '*')
      .ok_or(ApiVersionError(
        "expected a major.minor version or wildcard",
      ))?;
    let (operator, literal) = token.split_at(operator_end);
    let (major, minor) = if literal == "*" {
      (None, None)
    } else {
      let (major, minor) = literal
        .split_once('.')
        .ok_or(ApiVersionError("expected a major.minor version"))?;
      (parse_component(major)?, parse_component(minor)?)
    };
    let equal = major.is_none_or(|value| self.actual.major == value)
      && minor.is_none_or(|value| self.actual.minor == value);
    match operator {
      "" | "=" => return Ok(equal),
      "!=" => return Ok(!equal),
      ">" | ">=" | "<" | "<=" | "^" | "~" => {}
      _ => return Err(ApiVersionError("invalid API comparison operator")),
    }
    let (Some(major), Some(minor)) = (major, minor) else {
      return Err(ApiVersionError("wildcards require = or !="));
    };
    let expected = ApiVersion::new(major, minor);
    Ok(match operator {
      ">" => self.actual > expected,
      ">=" => self.actual >= expected,
      "<" => self.actual < expected,
      "<=" => self.actual <= expected,
      "^" => self.actual.major == major && self.actual.minor >= minor,
      "~" => self.actual.major == major && self.actual.minor <= minor,
      _ => unreachable!(),
    })
  }
}

fn parse_component(component: &str) -> Result<Option<u32>, ApiVersionError> {
  if component == "*" {
    return Ok(None);
  }
  if component.is_empty() || !component.bytes().all(|byte| byte.is_ascii_digit()) {
    return Err(ApiVersionError("version components must be integers or *"));
  }
  component
    .parse()
    .map(Some)
    .map_err(|_| ApiVersionError("version component exceeds the unsigned 32-bit range"))
}

#[cfg(test)]
mod tests {
  use super::*;

  #[test]
  fn matches_versions_wildcards_comparisons_and_shortcuts() {
    let version = ApiVersion::new(2, 10);
    for requirement in [
      "2.10", "=2.10", "*", "*.*", "2.*", "=*.10", ">2.9", ">=2.10", "<3.0", "<=2.10", "!=2.1",
      "!=3.*", "^2.9", "~2.12",
    ] {
      assert_eq!(version.matches(requirement), Ok(true), "{requirement}");
    }
    for requirement in [
      "2.1", "*.1", "=3.*", ">2.10", ">=2.11", "<2.10", "<=2.9", "!=2.10", "!=2.*", "!=*.*",
      "^2.11", "~2.9", "~3.10",
    ] {
      assert_eq!(version.matches(requirement), Ok(false), "{requirement}");
    }
    let highest_major = ApiVersion::new(u32::MAX, 1);
    assert_eq!(highest_major.matches("^4294967295.1"), Ok(true));
    assert_eq!(ApiVersion::new(2, 0).matches("~2.5"), Ok(true));
    assert_eq!(ApiVersion::new(1, 99).matches("~2.5"), Ok(false));
    assert_eq!(ApiVersion::new(4, 10).to_string(), "4.10");
  }

  #[test]
  fn or_binds_only_adjacent_terms_and_parentheses_group_expressions() {
    let version = ApiVersion::new(2, 1);
    assert_eq!(version.matches("2.1 || 3.0 >=3.0"), Ok(false));
    assert_eq!(version.matches("2.1 || (3.0 >=3.0)"), Ok(true));
    assert_eq!(version.matches("<2.0 3.0 || 2.1"), Ok(false));
    assert_eq!(version.matches("(<2.0 3.0)||2.1"), Ok(true));
    assert_eq!(version.matches(" ( 2.1||3.0 || 4.1 )\t <2.2 "), Ok(true));
  }

  #[test]
  fn invalid_requirements_fail_in_all_branches() {
    let version = ApiVersion::new(2, 1);
    for requirement in [
      "",
      "()",
      "(2.1",
      "2.1)",
      "2",
      "2.1.0",
      "2.",
      ".1",
      "2.+1",
      "2.1 | 3.0",
      "2.1 ||",
      "2.1 || broken",
      "<2.0 broken",
      "2.1(3.0)",
      "==2.1",
      ">1.*",
      "^1.*",
      "~*.2",
      ">= 2.1",
      "4294967296.1",
      "2.4294967296",
    ] {
      assert!(version.matches(requirement).is_err(), "{requirement}");
    }
    assert!(
      version
        .matches(&format!("{}2.1{}", "(".repeat(65), ")".repeat(65)))
        .is_err()
    );
  }
}
