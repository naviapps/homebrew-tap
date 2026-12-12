use super::*;
use serde_json::json;

fn cask_entry(artifacts: Value) -> Value {
    json!({"artifacts": artifacts})
}

struct Fixture {
    _directory: tempfile::TempDir,
    home: PathBuf,
    runner: PathBuf,
    trash: Vec<String>,
}

impl Fixture {
    fn new() -> Self {
        let directory = tempfile::tempdir().unwrap();
        let physical = directory.path().canonicalize().unwrap();
        let runner = physical.join("runner");
        fs::create_dir(&runner).unwrap();
        let cask = include_str!("../../../../Casks/kiseki.rb");
        let (_, zap) = cask.split_once("zap trash:").unwrap();
        let trash = zap
            .lines()
            .filter_map(|line| line.trim_start().strip_prefix('"')?.split('"').next())
            .map(str::to_owned)
            .collect();
        Self {
            _directory: directory,
            home: physical.join("home"),
            runner,
            trash,
        }
    }

    fn paths(&self) -> FixturePaths {
        FixturePaths::new(&self.home, &self.runner)
    }

    fn run(&self, stage: Stage) -> Result<(), String> {
        self.paths().verify(stage)
    }

    fn seed_from(&self, entry: &Value) -> Result<(), String> {
        let paths = self.paths();
        paths.check_cask(entry)?;
        paths.seed()
    }

    fn seed_trash(&self, trash: &[String]) -> Result<(), String> {
        self.seed_from(&cask_entry(json!([{"zap": [{"trash": trash}]}])))
    }

    fn seed(&self) {
        self.seed_trash(&self.trash).unwrap();
    }

    fn no_seeded_files(&self, paths: &FixturePaths) {
        for fixture in paths.all().map(fixture_file) {
            assert!(!present(&fixture).unwrap(), "created {}", fixture.display());
        }
    }
}

#[test]
fn cleanup_paths_require_one_explicit_list() {
    let fixture = Fixture::new();
    for (info, message) in [
        (
            cask_entry(json!([])),
            "Expected one explicit cask cleanup list",
        ),
        (
            cask_entry(json!([{"zap": []}])),
            "Expected one explicit cask cleanup list",
        ),
        (
            cask_entry(json!([{"zap": [{"trash": "~/Library"}]}])),
            "Cask cleanup paths must be an explicit list",
        ),
        (
            cask_entry(json!([{"zap": [{"trash": [false]}]}])),
            "Cask cleanup paths must be an explicit list",
        ),
    ] {
        assert_eq!(fixture.seed_from(&info).unwrap_err(), message);
        assert!(!present(&fixture.home).unwrap());
    }
}

#[test]
fn exact_reviewed_locations_are_required_before_seeding() {
    let fixture = Fixture::new();
    let paths = fixture.paths();
    let mut many = fixture.trash.clone();
    let first_path = &fixture.trash[0];
    many.push(first_path.clone());
    let with_first_path = |path| {
        let mut trash = fixture.trash.clone();
        trash[0] = path;
        trash
    };
    for trash in [
        vec![],
        fixture.trash[..fixture.trash.len() - 1].to_vec(),
        many,
        with_first_path(fixture.trash[1].clone()),
        with_first_path(first_path.replace("Application Support", "Unrelated")),
        with_first_path(first_path.replace("Application Support", "*")),
        with_first_path(first_path.replace("Library/", "Library/../Library/")),
    ] {
        let error = fixture.seed_trash(&trash).unwrap_err();
        assert!(error.contains("reviewed production paths"), "{error}");
        fixture.no_seeded_files(&paths);
    }
}

#[test]
fn reordered_expanded_paths_seed_production_qa_and_export_fixtures() {
    let fixture = Fixture::new();
    let expected = fixture.paths();
    let mut paths: Vec<_> = expected
        .remove
        .iter()
        .map(|path| path.to_str().unwrap().to_owned())
        .collect();
    paths.reverse();
    fixture.seed_trash(&paths).unwrap();
    for path in expected.all().map(fixture_file) {
        assert_eq!(
            fs::read(&path).unwrap(),
            FIXTURE_CONTENTS,
            "{}",
            path.display()
        );
    }
    for path in [
        fixture
            .home
            .join("Library/Preferences/com.naviapps.Kiseki.plist"),
        fixture
            .home
            .join("Library/Preferences/com.naviapps.Kiseki.plist.QA/nested/fixture"),
        fixture
            .home
            .join("Library/Application Support/com.naviapps.Kiseki/nested/fixture"),
        fixture.runner.join("exported-gestures.kiseki"),
    ] {
        assert!(path.is_file(), "{}", path.display());
    }
    fixture.run(Stage::VerifyUninstall).unwrap();
}

#[test]
fn an_existing_protected_root_prevents_all_fixture_writes() {
    let fixture = Fixture::new();
    let paths = fixture.paths();
    let existing = &paths.keep[paths.keep.len() - 2];
    fs::create_dir_all(existing).unwrap();
    let marker = existing.join("user-data");
    fs::write(&marker, b"existing contents").unwrap();
    let error = fixture.seed_trash(&fixture.trash).unwrap_err();
    assert!(error.contains("Refusing to overwrite"), "{error}");
    assert_eq!(fs::read(marker).unwrap(), b"existing contents");
    fixture.no_seeded_files(&paths);
}

#[cfg(unix)]
#[test]
fn dangling_targets_and_parent_symlinks_are_refused_before_writes() {
    use std::os::unix::fs::symlink;

    let fixture = Fixture::new();
    let paths = fixture.paths();
    let target = paths.remove.last().unwrap();
    fs::create_dir_all(target.parent().unwrap()).unwrap();
    symlink(fixture.runner.join("missing"), target).unwrap();
    let error = fixture.seed_trash(&fixture.trash).unwrap_err();
    assert!(error.contains("Unexpected cask cleanup path"), "{error}");
    assert!(target.is_symlink());
    fixture.no_seeded_files(&paths);

    fs::remove_file(target).unwrap();
    let redirect = paths.remove[0].parent().unwrap();
    let outside = fixture.runner.join("outside");
    fs::create_dir(&outside).unwrap();
    symlink(&outside, redirect).unwrap();
    let error = fixture.seed_trash(&fixture.trash).unwrap_err();
    assert!(error.contains("Unexpected cask cleanup path"), "{error}");
    assert_eq!(outside.read_dir().unwrap().count(), 0);
    fixture.no_seeded_files(&paths);
}

#[test]
fn uninstall_requires_every_fixture_and_preserves_legacy_line_endings() {
    let fixture = Fixture::new();
    let paths = fixture.paths();
    fixture.seed();
    let retained = fixture_file(&paths.keep[0]);
    for bytes in [
        b"Homebrew cleanup fixture\r\n".as_slice(),
        b"Homebrew cleanup fixture\r",
    ] {
        fs::write(&retained, bytes).unwrap();
        fixture.run(Stage::VerifyUninstall).unwrap();
    }
    fs::write(&retained, b"Homebrew cleanup fixture\r\nx").unwrap();
    let error = fixture.run(Stage::VerifyUninstall).unwrap_err();
    assert!(error.contains("Uninstall changed"), "{error}");
    fs::write(&retained, FIXTURE_CONTENTS).unwrap();
    fs::remove_file(fixture_file(&paths.remove[0])).unwrap();
    let error = fixture.run(Stage::VerifyUninstall).unwrap_err();
    assert!(error.contains("Uninstall changed"), "{error}");
}

#[test]
fn zap_requires_production_roots_to_be_absent_and_controls_to_survive() {
    let fixture = Fixture::new();
    let paths = fixture.paths();
    fixture.seed();
    let error = fixture.run(Stage::VerifyZap).unwrap_err();
    assert!(error.contains("Zap left"), "{error}");
    for path in &paths.remove {
        if path.is_dir() {
            fs::remove_dir_all(path).unwrap();
        } else {
            fs::remove_file(path).unwrap();
        }
    }
    fixture.run(Stage::VerifyZap).unwrap();
    fs::write(fixture.runner.join("exported-gestures.kiseki"), b"modified").unwrap();
    let error = fixture.run(Stage::VerifyZap).unwrap_err();
    assert!(error.contains("Zap changed"), "{error}");
}

#[cfg(unix)]
#[test]
fn a_same_content_symlink_is_not_preserved_fixture_data() {
    use std::os::unix::fs::symlink;

    let fixture = Fixture::new();
    fixture.seed();
    let path = fixture_file(&fixture.paths().remove[0]);
    let replacement = fixture.runner.join("replacement");
    fs::write(&replacement, FIXTURE_CONTENTS).unwrap();
    fs::remove_file(&path).unwrap();
    symlink(replacement, path).unwrap();
    let error = fixture.run(Stage::VerifyUninstall).unwrap_err();
    assert!(error.contains("Uninstall changed"), "{error}");
}
