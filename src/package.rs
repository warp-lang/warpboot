//! A package: the directory a revision is computed over ([files.md] §3).
//!
//! A revision identifies a state of the whole tree ([identity.md] §6), so it
//! needs a state to identify: every `.warp` file under one root, each becoming
//! the module its path names, each item carrying the ID of the record that names
//! it, or the birth it would be registered with when no record does ([identity.md]
//! §4). Reading never writes, and a module that cannot be read contributes its
//! diagnostics and no items rather than a guess at what it meant. A live record
//! that names no item of its own is `WARP-E0508`, and a package that holds one
//! reads nothing further: [`Package::problems`] is what it reports instead of a
//! tree.
//!
//! [files.md]: https://github.com/warp-lang/warp/blob/main/docs/files.md
//! [identity.md]: https://github.com/warp-lang/warp/blob/main/docs/identity.md

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use crate::diagnostic::Diagnostic;
use crate::files;
use crate::identity;
use crate::lexer;
use crate::parser;
use crate::records::{Disagreement, Held, Record, Registry};
use crate::tree::Item;

pub use crate::files::MANIFEST;

/// Every package a location names ([files.md] §3).
///
/// A single file is a package of one. A location with a manifest at or above it
/// is that one package. A directory with no manifest above it names a package
/// for every `.warp` file beneath it: each such file is its own package root, so
/// its module path is its stem rather than its path from the directory the
/// client named, and a tree of examples is eleven packages rather than one.
///
/// [files.md]: https://github.com/warp-lang/warp/blob/main/docs/files.md
pub fn read_location(path: &Path) -> io::Result<Vec<Package>> {
    if path.is_file() || files::package_root(path).is_some() {
        return Ok(vec![Package::read(path)?]);
    }

    files::collect(path)?
        .into_iter()
        .map(|file| Package::read(&file))
        .collect()
}

/// One package, as a client at one path sees it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Package {
    root: PathBuf,
    name: String,
    modules: Vec<Module>,
    problems: Vec<Disagreement>,
}

/// One module, which is one file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Module {
    /// The module path, from the file's location ([files.md] §2).
    pub path: String,
    /// The file, relative to the package root, with `/`.
    pub file: String,
    /// Its items, in source order, each with its ID and digest.
    pub items: Vec<Assigned>,
    /// What is wrong with the file: why it did not become a tree, or a problem
    /// about the file itself rather than one of its items.
    pub problems: Vec<Diagnostic>,
}

/// One item, named by the identity rules rather than by its position.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Assigned {
    /// Its `w1:` ID.
    pub id: String,
    /// Its `sha256:` digest ([identity.md] §5).
    pub digest: String,
    /// Whether the package's `ids/` already holds its record.
    pub registered: bool,
    /// The record that gives the item its ID ([identity.md] §3).
    pub record: Record,
    /// The item itself.
    pub item: Item,
}

impl Package {
    /// Reads every module under `path`.
    ///
    /// `path` is a package root, or a single file, which is then its own
    /// package with the file's stem as its name and module path ([files.md] §3).
    /// A single file is a package of one file: its siblings are not its modules,
    /// and it holds no `ids/`, because a package of one has no directory to keep
    /// records in. A path a client named may be neither a root nor a file, which
    /// is what [`read_location`] settles; this reads the one package `path`
    /// names as a root of its own.
    ///
    /// [files.md]: https://github.com/warp-lang/warp/blob/main/docs/files.md
    pub fn read(path: &Path) -> io::Result<Self> {
        let (root, name, single) = locate(path)?;
        let registry = match &single {
            Some(_) => Registry::default(),
            None => Registry::read(&root)?,
        };
        let found = match &single {
            Some(_) => vec![path.to_path_buf()],
            None => files::collect(&root)?,
        };

        let mut modules = Vec::new();
        for file in found {
            let shown = files::display_path(&root, &file);
            let module_path = match &single {
                Some(stem) => stem.clone(),
                None => files::module_path(&shown),
            };

            let bytes = fs::read(&file)
                .map_err(|error| io::Error::new(error.kind(), format!("{shown}: {error}")))?;
            let (tree, problems) = read_tree(&shown, &module_path, &bytes);
            let items = match tree {
                Some(tree) => {
                    let assigned = registry.assign(&module_path, &tree.items);
                    assigned
                        .into_iter()
                        .zip(tree.items)
                        .map(|(assigned, item)| Assigned {
                            id: assigned.id,
                            digest: identity::item_digest(&item),
                            registered: assigned.registered,
                            record: assigned.record,
                            item,
                        })
                        .collect()
                }
                None => Vec::new(),
            };

            modules.push(Module {
                path: module_path,
                file: shown,
                items,
                problems,
            });
        }

        modules.sort_by(|left, right| left.path.cmp(&right.path));

        let problems = registry.disagreements(&held_of(&modules));
        if !problems.is_empty() {
            for module in &mut modules {
                module.items.clear();
            }
        }

        Ok(Self {
            root,
            name,
            modules,
            problems,
        })
    }

    /// Every live record that disagrees with the tree ([identity.md] §4).
    ///
    /// A package that holds one holds no items: reading stops at the
    /// disagreement rather than guessing which of the record and the text is
    /// right, and the two readings are opposite repairs.
    pub fn problems(&self) -> &[Disagreement] {
        &self.problems
    }

    /// The package root.
    pub fn root(&self) -> &Path {
        &self.root
    }

    /// The package name, which a revision covers ([identity.md] §6).
    pub fn name(&self) -> &str {
        &self.name
    }

    /// The modules, sorted by path.
    pub fn modules(&self) -> &[Module] {
        &self.modules
    }

    /// The revision of this state ([identity.md] §6).
    pub fn revision(&self) -> String {
        let modules: Vec<(String, Vec<(String, String)>)> = self
            .modules
            .iter()
            .map(|module| {
                let items = module
                    .items
                    .iter()
                    .map(|assigned| (assigned.id.clone(), assigned.digest.clone()))
                    .collect();
                (module.path.clone(), items)
            })
            .collect();

        identity::revision(&self.name, &modules)
    }

    /// The module a path names, if the package has one.
    pub fn module(&self, path: &str) -> Option<&Module> {
        self.modules.iter().find(|module| module.path == path)
    }

    /// The item an ID names, and the module it is in.
    pub fn item(&self, id: &str) -> Option<(&Module, &Assigned)> {
        self.modules.iter().find_map(|module| {
            module
                .items
                .iter()
                .find(|assigned| assigned.id == id)
                .map(|assigned| (module, assigned))
        })
    }

    /// Every item with no record yet, which a patch would register.
    pub fn unregistered(&self) -> Vec<(&Module, &Assigned)> {
        self.modules
            .iter()
            .flat_map(|module| {
                module
                    .items
                    .iter()
                    .filter(|assigned| !assigned.registered)
                    .map(move |assigned| (module, assigned))
            })
            .collect()
    }
}

/// Every item the modules hold, as the disagreement check reads them.
fn held_of(modules: &[Module]) -> Vec<Held<'_>> {
    modules
        .iter()
        .flat_map(|module| {
            module.items.iter().map(move |assigned| Held {
                module: &module.path,
                kind: identity::Kind::of(&assigned.item),
                name: assigned.item.name(),
                id: &assigned.id,
            })
        })
        .collect()
}

/// The root, the package name, and the stem when `path` is a single file.
fn locate(path: &Path) -> io::Result<(PathBuf, String, Option<String>)> {
    if path.is_file() {
        let stem = path
            .file_stem()
            .map(|stem| stem.to_string_lossy().into_owned())
            .unwrap_or_default();
        let root = path
            .parent()
            .filter(|parent| !parent.as_os_str().is_empty())
            .map_or_else(|| PathBuf::from("."), Path::to_path_buf);
        return Ok((root, stem.clone(), Some(stem)));
    }

    let root = path.to_path_buf();
    let name = match manifest_name(&root)? {
        Some(name) => name,
        None => directory_name(&root)?,
    };
    Ok((root, name, None))
}

/// The package name a manifest declares, if it declares one.
fn manifest_name(root: &Path) -> io::Result<Option<String>> {
    let path = root.join(MANIFEST);
    if !path.is_file() {
        return Ok(None);
    }

    let text = fs::read_to_string(path)?;
    Ok(text.lines().find_map(|line| {
        let line = line.trim();
        if line.starts_with('#') {
            return None;
        }
        let (key, value) = line.split_once('=')?;
        if key.trim() != "name" {
            return None;
        }
        let value = value.trim();
        value
            .strip_prefix('"')
            .and_then(|rest| rest.strip_suffix('"'))
            .map(str::to_owned)
    }))
}

/// The name a directory gives a package that declares none.
fn directory_name(root: &Path) -> io::Result<String> {
    let absolute = fs::canonicalize(root)?;
    Ok(absolute
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_else(|| "package".to_owned()))
}

/// A file's tree, or the diagnostics that stopped it becoming one.
///
/// `path` is the module path the file's location derives, which its declaration
/// must equal ([files.md] §2). A file that disagrees keeps the items it has:
/// they are the items of the module its location names, and the disagreement is
/// the declaration's.
///
/// [files.md]: https://github.com/warp-lang/warp/blob/main/docs/files.md
fn read_tree(file: &str, path: &str, bytes: &[u8]) -> (Option<crate::tree::File>, Vec<Diagnostic>) {
    let problems = files::check(file, bytes);
    if !problems.is_empty() {
        return (None, problems);
    }

    let Ok(source) = std::str::from_utf8(bytes) else {
        return (None, problems);
    };
    let (tokens, lexical) = lexer::lex(file, source);
    if !lexical.is_empty() {
        return (None, lexical);
    }

    let (tree, mut diagnostics) = parser::parse(file, source, &tokens);
    diagnostics.extend(files::mismatch(file, path, &tokens, &tree));
    (Some(tree), diagnostics)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::identity::Kind;
    use crate::records::Record;

    /// A throwaway package under the system temp directory.
    struct Tree {
        root: PathBuf,
    }

    impl Tree {
        fn new(name: &str) -> Self {
            let root = std::env::temp_dir()
                .join(format!("warpboot-package-{name}-{}", std::process::id()));
            let _ = fs::remove_dir_all(&root);
            fs::create_dir_all(&root).expect("the temp root is writable");
            Self { root }
        }

        fn write(&self, relative: &str, contents: &str) {
            let path = self.root.join(relative);
            fs::create_dir_all(path.parent().expect("a file has a directory"))
                .expect("the file's directory is writable");
            fs::write(path, contents).expect("the file is writable");
        }

        fn read(&self) -> Package {
            Package::read(&self.root).expect("the package reads")
        }
    }

    impl Drop for Tree {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.root);
        }
    }

    const ONE: &str = "module a\n\nfn one() -> Int {\n    1\n}\n";
    const BOTH: &str = "module a\n\nfn one() -> Int {\n    1\n}\n\nfn two() -> Int {\n    2\n}\n";
    const REVERSED: &str =
        "module a\n\nfn two() -> Int {\n    2\n}\n\nfn one() -> Int {\n    1\n}\n";

    #[test]
    fn a_directory_is_made_of_the_modules_its_paths_name() {
        let tree = Tree::new("modules");
        tree.write("warp.toml", "name = \"header\"\n");
        tree.write("a.warp", ONE);
        tree.write("b/c.warp", "module b::c\n");

        let package = tree.read();
        assert_eq!(package.name(), "header");
        let paths: Vec<&str> = package
            .modules()
            .iter()
            .map(|module| module.path.as_str())
            .collect();
        assert_eq!(paths, ["a", "b::c"]);
        assert_eq!(package.modules()[1].file, "b/c.warp");
        assert!(package.modules()[1].items.is_empty());
    }

    #[test]
    fn a_directory_a_caller_names_is_read_as_a_package() {
        let tree = Tree::new("unnamed");
        tree.write("pkg/a.warp", ONE);

        let package = Package::read(&tree.root.join("pkg")).expect("the package reads");
        assert_eq!(package.name(), "pkg");
        assert_eq!(package.modules()[0].path, "a");
    }

    #[test]
    fn a_directory_with_no_manifest_above_it_names_a_package_per_file() {
        let tree = Tree::new("examples");
        tree.write(
            "examples/arithmetic/arithmetic.warp",
            "module arithmetic\n\nfn one() -> Int {\n    1\n}\n",
        );
        tree.write("examples/hello/hello.warp", "module hello\n");

        let packages = read_location(&tree.root.join("examples")).expect("the location reads");

        let names: Vec<&str> = packages.iter().map(Package::name).collect();
        assert_eq!(names, ["arithmetic", "hello"], "one package per file");
        assert_eq!(
            packages[0].modules()[0].path,
            "arithmetic",
            "the module path is the stem, not the path from the directory named"
        );
        assert_eq!(packages[0].modules()[0].file, "arithmetic.warp");
        assert_eq!(packages[0].modules()[0].items.len(), 1);
        assert!(packages.iter().all(|package| package.modules().len() == 1));
    }

    #[test]
    fn a_file_with_no_manifest_above_it_is_its_own_package() {
        let tree = Tree::new("one-of-many");
        tree.write(
            "examples/arithmetic/arithmetic.warp",
            "module arithmetic\n\nfn one() -> Int {\n    1\n}\n",
        );

        let path = tree.root.join("examples/arithmetic/arithmetic.warp");
        let packages = read_location(&path).expect("the file reads");

        assert_eq!(packages.len(), 1);
        assert_eq!(packages[0].name(), "arithmetic");
        assert_eq!(packages[0].modules()[0].path, "arithmetic");
    }

    #[test]
    fn a_single_file_is_its_own_package() {
        let tree = Tree::new("single");
        tree.write(
            "header.warp",
            "module header\n\nfn parse() -> Int {\n    0\n}\n",
        );

        let package =
            Package::read(&tree.root.join("header.warp")).expect("the file is its own package");
        assert_eq!(package.name(), "header");
        assert_eq!(package.modules().len(), 1);
        assert_eq!(package.modules()[0].path, "header");
        assert_eq!(package.modules()[0].file, "header.warp");
        assert_eq!(package.modules()[0].items.len(), 1);
    }

    #[test]
    fn a_single_file_does_not_take_its_directory_for_modules() {
        let tree = Tree::new("single-siblings");
        tree.write("header.warp", "module header\n");
        tree.write(
            "other.warp",
            "module other\n\nfn one() -> Int {\n    1\n}\n",
        );
        tree.write(
            "ids/aaaaaaaaaaaaaaaaaaaaaaaaaa.id",
            "{\"kind\":\"function\",\"birth_module\":\"other\",\"birth_name\":\"one\",\"ordinal\":0,\"module\":\"other\",\"name\":\"one\",\"retired\":false}\n",
        );

        let package =
            Package::read(&tree.root.join("header.warp")).expect("the file is its own package");

        assert_eq!(package.modules().len(), 1, "a sibling is not a module");
        assert_eq!(package.modules()[0].path, "header");
        assert!(
            package.problems().is_empty(),
            "a package of one holds no records: {:?}",
            package.problems()
        );
    }

    #[test]
    fn the_revision_is_the_one_identity_computes() {
        let tree = Tree::new("revision");
        tree.write("warp.toml", "name = \"header\"\n");
        tree.write("a.warp", ONE);
        tree.write("b.warp", "module b\n");

        let package = tree.read();
        let modules: Vec<(String, Vec<(String, String)>)> = package
            .modules()
            .iter()
            .map(|module| {
                (
                    module.path.clone(),
                    module
                        .items
                        .iter()
                        .map(|assigned| (assigned.id.clone(), assigned.digest.clone()))
                        .collect(),
                )
            })
            .collect();

        assert_eq!(package.revision(), identity::revision("header", &modules));
        assert!(package.revision().starts_with("sha256:"));
    }

    #[test]
    fn a_move_inside_a_file_does_not_change_the_revision_but_an_edit_does() {
        let ordered = Tree::new("ordered");
        ordered.write("a.warp", BOTH);
        let reversed = Tree::new("reversed");
        reversed.write("a.warp", REVERSED);
        let edited = Tree::new("edited");
        edited.write(
            "a.warp",
            "module a\n\nfn one() -> Int {\n    1\n}\n\nfn two() -> Int {\n    3\n}\n",
        );

        // The two packages are named by different directories, so both sides of
        // the comparison are renamed to the package name under test.
        let before = ordered.read();
        let after = reversed.read();
        let changed = edited.read();

        assert_ne!(before.name(), after.name());
        let same = |left: &Package, right: &Package| {
            identity::revision("a", &modules_of(left))
                == identity::revision("a", &modules_of(right))
        };

        assert!(same(&before, &after), "a move is not a change");
        assert!(!same(&before, &changed), "an edit is");
    }

    fn modules_of(package: &Package) -> Vec<(String, Vec<(String, String)>)> {
        package
            .modules()
            .iter()
            .map(|module| {
                (
                    module.path.clone(),
                    module
                        .items
                        .iter()
                        .map(|assigned| (assigned.id.clone(), assigned.digest.clone()))
                        .collect(),
                )
            })
            .collect()
    }

    #[test]
    fn a_recorded_id_is_used_and_reading_writes_nothing() {
        let tree = Tree::new("records");
        tree.write(
            "a.warp",
            "module a\n\nfn parse_header() -> Int {\n    0\n}\n",
        );

        let before = tree.read();
        let assigned = &before.modules()[0].items[0];
        assert!(!assigned.registered);
        let derived = assigned.id.clone();

        let record = Record {
            kind: Kind::Function,
            birth_module: "a".to_owned(),
            birth_name: "parse_header".to_owned(),
            ordinal: 0,
            module: "a".to_owned(),
            name: "parse_header".to_owned(),
            retired: false,
        };
        Registry::write(&tree.root, &derived, &record).expect("the record is writable");

        let after = tree.read();
        assert_eq!(after.modules()[0].items[0].id, derived);
        assert!(after.modules()[0].items[0].registered);
        assert!(after.unregistered().is_empty());
        assert_eq!(
            after.revision(),
            before.revision(),
            "a record is not a change"
        );
    }

    #[test]
    fn an_item_is_found_by_its_id() {
        let tree = Tree::new("find");
        tree.write("a.warp", BOTH);

        let package = tree.read();
        let id = package.modules()[0].items[1].id.clone();
        let (module, assigned) = package.item(&id).expect("the item exists");

        assert_eq!(module.path, "a");
        assert_eq!(assigned.item.name(), "two");
        assert!(package.item("w1:00000000000000000000000000").is_none());
    }

    #[test]
    fn a_file_that_is_not_text_is_reported_and_holds_no_items() {
        let tree = Tree::new("not-text");
        tree.write("a.warp", "module a\n");
        fs::write(tree.root.join("b.warp"), b"module b\n\xff").expect("the file is writable");

        let package = tree.read();
        let module = package.module("b").expect("the module is still listed");

        assert!(module.items.is_empty());
        assert_eq!(module.problems[0].code, "WARP-E0009");
    }

    #[test]
    fn a_file_that_does_not_parse_keeps_the_items_it_recovered() {
        let tree = Tree::new("recovered");
        tree.write(
            "a.warp",
            "module a\n\nfn one() -> Int {\n    1\n}\n\nfn two( -> Int {\n}\n",
        );

        let package = tree.read();
        let module = package.module("a").expect("the module is listed");

        assert!(!module.problems.is_empty());
        assert_eq!(module.items.len(), 1, "`one` parsed");
        assert_eq!(module.items[0].item.name(), "one");
    }
}
