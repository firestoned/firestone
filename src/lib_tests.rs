// Copyright (c) 2026 Erick Bourgeois, firestoned
// SPDX-License-Identifier: Apache-2.0

use super::*;
use crate::testing::BOOKS;

struct Dir(std::path::PathBuf);

impl Dir {
    fn new(test: &str) -> Self {
        let dir = std::env::temp_dir().join(format!("firestone-{}-lib-{test}", std::process::id()));
        _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("books.yaml"), BOOKS).unwrap();
        Self(dir)
    }

    /// Run a generator on the books. `@` is this directory.
    fn generate(&self, line: &str) -> std::result::Result<String, Failure> {
        let dir = self.0.to_str().unwrap();
        let line = format!("generate -t T -d D -v 1 -r @/books.yaml {line}");
        let args: Vec<String> = line.split(' ').map(|arg| arg.replace('@', dir)).collect();
        let mut out = Vec::new();
        run(&args, &mut out).map(|()| String::from_utf8(out).unwrap())
    }

    fn read(&self, name: &str) -> String {
        std::fs::read_to_string(self.0.join(name)).unwrap()
    }
}

impl Drop for Dir {
    fn drop(&mut self) {
        _ = std::fs::remove_dir_all(&self.0);
    }
}

#[test]
fn output_goes_to_stdout_or_a_file() {
    let dir = Dir::new("output");
    let printed = dir.generate("openapi").unwrap();
    assert!(
        printed.starts_with("openapi:") || printed.contains("\nopenapi:"),
        "{printed}"
    );
    assert_eq!(dir.generate("openapi -O @/openapi.yaml").unwrap(), "");
    assert_eq!(dir.read("openapi.yaml"), printed);
}

#[test]
fn modules_need_a_directory() {
    let dir = Dir::new("modules");
    let cli = "cli --pkg p --client-pkg c -l rust --as-modules";
    assert!(matches!(dir.generate(cli), Err(Failure::Usage(_))));
    dir.generate(&format!("{cli} -o @/new/dir")).unwrap();
    assert!(dir.read("new/dir/books.rs").contains("BooksCommands"));
    assert!(dir.read("new/dir/Cargo.toml").contains("[package]"));
}

#[test]
fn a_template_of_your_own() {
    let dir = Dir::new("template");
    std::fs::write(
        dir.0.join("mine.jinja2"),
        "{% for rsrc in rsrcs %}{{ rsrc.name }}{% endfor %}",
    )
    .unwrap();
    for command in ["cli --pkg p --client-pkg c", "streamlit"] {
        assert_eq!(
            dir.generate(&format!("{command} --template @/mine.jinja2"))
                .unwrap(),
            "books\n"
        );
        assert!(
            dir.generate(&format!("{command} --template @/gone.jinja2"))
                .is_err()
        );
    }
}

#[test]
fn column_mappings() {
    let dir = Dir::new("columns");
    std::fs::write(
        dir.0.join("columns.yaml"),
        "books: [name, '{{ CARGO_PKG_NAME }}']",
    )
    .unwrap();
    let from_file = columns(&format!("@{}", dir.0.join("columns.yaml").display())).unwrap();
    assert_eq!(
        from_file,
        map! {"books" => vec!["name", env!("CARGO_PKG_NAME")]}
    );
    assert_eq!(columns("{\"a\": []}").unwrap().keys(), ["a"]);
    assert!(columns("[1]").is_err() && columns("{").is_err() && columns("@/gone/x").is_err());
}

#[test]
fn a_scaffold_is_kept_unless_forced() {
    let dir = Dir::new("scaffold");
    let edit = |name: &str| std::fs::write(dir.0.join("out").join(name), "mine").unwrap();
    dir.generate("server -o @/out").unwrap();
    edit("src/backend.rs");
    edit("src/handlers.rs");
    dir.generate("server -o @/out").unwrap();
    assert_eq!(dir.read("out/src/backend.rs"), "mine");
    assert_ne!(dir.read("out/src/handlers.rs"), "mine");
    dir.generate("server -o @/out --force").unwrap();
    assert_ne!(dir.read("out/src/backend.rs"), "mine");
}

#[test]
fn no_rules_is_no_package() {
    let dir = Dir::new("no-rules");
    dir.generate("--debug")
        .expect_err("it is not an option of generate");
    dir.generate("validations -o @/out").unwrap();
    assert!(!dir.0.join("out").exists());
}

#[test]
fn what_cannot_be_read_or_written() {
    let dir = Dir::new("cannot");
    assert!(matches!(
        dir.generate("openapi -O @/no/such/dir"),
        Err(Failure::Failed(_))
    ));
    assert!(matches!(
        dir.generate("server -o @/books.yaml"),
        Err(Failure::Failed(_))
    ));
    std::fs::remove_file(dir.0.join("books.yaml")).unwrap();
    assert!(matches!(dir.generate("openapi"), Err(Failure::Failed(_))));
}

#[test]
fn help_and_mistakes() {
    let mut out = Vec::new();
    run(&[], &mut out).unwrap();
    assert!(out.starts_with(b"Usage"));
    assert!(matches!(
        run(&["nope".to_owned()], &mut out),
        Err(Failure::Usage(_))
    ));
}
