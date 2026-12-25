//! Compile the official English runtime namespaces into static translation slices.

use std::env;
use std::fmt::Write;
use std::fs;
use std::path::Path;

#[path = "src/namespaces.rs"]
mod namespaces;
#[path = "validation.rs"]
mod validation;

use namespaces::{NamespaceKind, RUNTIME_NAMESPACES};

fn read_official(path: &Path, kind: NamespaceKind) -> std::collections::HashMap<String, String> {
  println!("cargo:rerun-if-changed={}", path.display());
  let content = fs::read_to_string(path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
  validation::parse(&content, kind, true).unwrap_or_else(|e| panic!("{}: {e}", path.display()))
}

fn main() {
  println!("cargo:rerun-if-changed=src/namespaces.rs");
  println!("cargo:rerun-if-changed=validation.rs");
  let english = Path::new("../../../assets/language/en_us");
  let mut code = String::from("match ns {\n");
  for &(name, kind) in RUNTIME_NAMESPACES {
    let path = english.join("runtime").join(format!("{name}.json"));
    let mut texts: Vec<_> = read_official(&path, kind).into_iter().collect();
    texts.sort_unstable();
    writeln!(code, "  {name:?} => Some(&[").unwrap();
    for (key, value) in texts {
      writeln!(code, "    ({key:?}, {value:?}),").unwrap();
    }
    code.push_str("  ]),\n");
  }
  code.push_str("  _ => None,\n}\n");
  read_official(
    &english.join("command/build_pack.json"),
    NamespaceKind::PlainText,
  );
  let out = Path::new(&env::var_os("OUT_DIR").unwrap()).join("embedded_en_us.rs");
  fs::write(out, code).unwrap();
}
