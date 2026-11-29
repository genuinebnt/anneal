"""Examples split into a crate: the shared reader (split_meta.py) and every tool that lists examples.

    cd cookbook && python3 -m unittest test_split_meta
"""
import contextlib, io, os, pathlib, shutil, subprocess, sys, tempfile, unittest

HERE = pathlib.Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))
import split_meta  # noqa: E402

LIB = "//! CAPSTONE 7 (compilers): a stack calculator.\n//! LEVEL: capstone\n//! Use in: calculators.   Run: cargo run -p cb-calc\n\nmod ops;\n"


class Folder(unittest.TestCase):
    def setUp(self):
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        self.root = pathlib.Path(folder.name)

    def write(self, path, text):
        p = self.root / path
        p.parent.mkdir(parents=True, exist_ok=True)
        p.write_text(text)

    def crate(self, folder, table):
        self.write(f"crates/{folder}/Cargo.toml", f'[package]\nname = "{folder}"\n\n{table}')


class Reader(Folder):
    def test_any_valid_toml_is_read(self):
        # each of these once made a regular-expression reader drop the crate without a word
        self.crate("cb-a", '[package.metadata.cookbook]\n\nexample = "a"\nchapter = "c"\n')
        self.crate("cb-b", "[package.metadata.cookbook]  # split\nexample = 'b'\nchapter = 'c'\n")
        self.crate("cb-c", '[package.metadata]\ncookbook = { example = "c", chapter = "c" }\n')
        self.crate("cb-d", '[package.metadata.cookbook]\nexample = "d"\nchapter = "c"')  # no newline at the end
        self.crate("cb-plain", '[dependencies]\n')
        self.assertEqual(split_meta.split_crates(self.root), {n: ("c", f"crates/cb-{n}") for n in "abcd"})

    def test_an_incomplete_table_is_an_error_not_a_missing_crate(self):
        self.crate("cb-a", '[package.metadata.cookbook]\nexample = "a"\n')
        with self.assertRaisesRegex(ValueError, "chapter"):
            split_meta.split_crates(self.root)

    def test_exit_code_and_overflow_checks_are_listed_for_check_sh(self):
        self.crate("cb-a", '[package.metadata.cookbook]\nexample = "a"\nchapter = "c"\nexpect_exit = 2\noverflow_checks = true\n')
        self.crate("cb-b", '[package.metadata.cookbook]\nexample = "b"\nchapter = "c"\n')
        out = subprocess.run([sys.executable, str(HERE / "split_meta.py"), str(self.root)], capture_output=True, text=True, check=True).stdout
        self.assertEqual(out.splitlines(), ["a c crates/cb-a 2 true", "b c crates/cb-b 0 false"])
        self.crate("cb-b", '[package.metadata.cookbook]\nexample = "b"\nchapter = "c"\nexpect-exit = 2\n')
        with self.assertRaisesRegex(ValueError, "unknown keys"):
            split_meta.split_crates(self.root)

    def test_expect_exit_must_be_a_number_not_a_bool(self):
        self.crate("cb-a", '[package.metadata.cookbook]\nexample = "a"\nchapter = "c"\nexpect_exit = true\n')
        with self.assertRaisesRegex(ValueError, "expect_exit"):
            split_meta.split_crates(self.root)

    def test_two_crates_may_not_claim_one_example(self):
        self.crate("cb-a", '[package.metadata.cookbook]\nexample = "a"\nchapter = "c"\n')
        self.crate("cb-b", '[package.metadata.cookbook]\nexample = "a"\nchapter = "c"\n')
        with self.assertRaisesRegex(ValueError, "two crates"):
            split_meta.split_crates(self.root)


class Layout(Folder):
    def test_a_split_example_is_listed_in_its_chapter_under_its_old_name(self):
        import layout
        self.write("examples/capstones/queue.rs", "//! CAPSTONE 1 (compilers): a queue.\n//! LEVEL: capstone\n")
        self.crate("cb-calc", "[package.metadata.cookbook]\nexample = 'calc'  # old name\nchapter = 'capstones'\n")
        self.write("crates/cb-calc/src/lib.rs", LIB)
        cwd = os.getcwd()
        os.chdir(self.root)
        self.addCleanup(os.chdir, cwd)
        files = layout.all_files()
        self.assertEqual(files, ["examples/capstones/queue.rs", "crates/cb-calc/src/lib.rs"])
        d = layout.parse(files[1])
        self.assertEqual((d["name"], d["id"], d["level"], layout.chapter_of(d)), ("calc", "c07", "capstone", "capstones"))
        self.assertEqual((d["href"], d["file"]), ("crates/cb-calc/", "../../crates/cb-calc/"))
        plain = layout.parse(files[0])
        self.assertEqual((plain["href"], layout.chapter_of(plain)), ("examples/capstones/queue.rs", "capstones"))


class Study(Folder):
    """./study.sh <name> [--blank] on a split example: study_crate.py."""

    def test_the_copy_builds_alone_with_workspace_dependencies_written_out(self):
        import study_crate
        self.write("Cargo.toml", '[workspace]\nmembers = ["crates/*"]\n\n[workspace.dependencies]\n'
                   'serde = { version = "1", features = ["derive"] }\nlibc = "0.2"\n')
        self.crate("cb-calc", "[package.metadata.cookbook]\nexample = 'calc'\nchapter = 'capstones'\n\n"
                   "[dependencies]\nserde = { workspace = true, features = ['rc'] }\nlibc.workspace = true\n")
        self.write("crates/cb-calc/src/lib.rs", LIB)
        self.write("crates/cb-calc/src/ops.rs", "pub fn add(a: u8, b: u8) -> u8 {\n    a + b // }\n}\n#[cfg(test)]\nmod tests {\n    #[test]\n    fn adds() { assert_eq!(super::add(1, 2), 3); }\n}\n")
        self.write("crates/cb-calc/tests/t.rs", "fn helper() -> u8 { 1 }\n")
        blanked = study_crate.scratch_copy(self.root, "calc", self.root / "mine", blank=True)
        import tomllib
        made = tomllib.loads((self.root / "mine/Cargo.toml").read_text())
        self.assertEqual(made["package"]["name"], "calc_mine")
        self.assertEqual(made["dependencies"], {"serde": {"version": "1", "features": ["derive", "rc"]}, "libc": {"version": "0.2"}})
        self.assertNotIn("cookbook", made["package"].get("metadata", {}))
        self.assertEqual(made["workspace"], {})
        self.assertEqual(blanked, ["src/ops.rs"])
        ops = (self.root / "mine/src/ops.rs").read_text()
        self.assertIn('pub fn add(a: u8, b: u8) -> u8 { todo!("write me") }', ops)
        self.assertIn("fn adds() { assert_eq!(super::add(1, 2), 3); }", ops, "tests are kept")
        self.assertEqual((self.root / "mine/src/lib.rs").read_text(), LIB)
        self.assertEqual((self.root / "mine/tests/t.rs").read_text(), "fn helper() -> u8 { 1 }\n")
        with self.assertRaises(SystemExit):
            study_crate.scratch_copy(self.root, "calc", self.root / "mine")

    def test_blank_keeps_checks_study_keep_const_fn_and_impl_trait(self):
        import study_crate
        self.write("Cargo.toml", '[workspace]\nmembers = ["crates/*"]\n')
        self.crate("cb-calc", "[package.metadata.cookbook]\nexample = 'calc'\nchapter = 'capstones'\n"
                   "study_keep = ['src/demos.rs']\n")
        self.write("crates/cb-calc/src/lib.rs", LIB)
        self.write("crates/cb-calc/src/checks/model.rs", "pub fn check() { assert!(true); }\n")
        self.write("crates/cb-calc/src/demos.rs", "pub fn demo() -> u8 { 1 }\n")
        self.write("crates/cb-calc/src/ops.rs", "pub const fn one() -> u8 { 1 }\n"
                   "pub fn evens() -> impl Iterator<Item = u8> { (0..9).step_by(2) }\n"
                   "pub fn two() -> u8 { 2 }\n")
        blanked = study_crate.scratch_copy(self.root, "calc", self.root / "mine", blank=True)
        self.assertEqual(blanked, ["src/ops.rs"])
        ops = (self.root / "mine/src/ops.rs").read_text()
        self.assertIn("pub const fn one() -> u8 { 1 }", ops)
        self.assertIn("{ (0..9).step_by(2) }", ops)
        self.assertIn('pub fn two() -> u8 { todo!("write me") }', ops)
        self.assertEqual((self.root / "mine/src/checks/model.rs").read_text(), "pub fn check() { assert!(true); }\n")

    def test_study_keep_must_name_files_that_exist(self):
        self.crate("cb-calc", "[package.metadata.cookbook]\nexample = 'calc'\nchapter = 'capstones'\n"
                   "study_keep = ['src/nope.rs']\n")
        with self.assertRaisesRegex(ValueError, "do not exist"):
            split_meta.metadata(self.root / "crates/cb-calc")


class Generated(unittest.TestCase):
    """index.py (and the courses.py and paths.py it runs) on a copy of the real cookbook: the split example keeps its
    rows, and they link to its crate."""

    @classmethod
    def setUpClass(cls):
        folder = tempfile.TemporaryDirectory()
        cls.addClassCleanup(folder.cleanup)
        cls.root = pathlib.Path(folder.name)
        for f in HERE.glob("*.py"):
            shutil.copy(f, cls.root)
        shutil.copytree(HERE / "examples", cls.root / "examples", ignore=shutil.ignore_patterns("scratch", "*.md"))
        for crate in (HERE / "crates").iterdir():
            if not crate.is_dir():
                continue
            # The manifest, README and src/ (split_meta checks that `study_keep` files exist).
            for name in ("Cargo.toml", "README.md"):
                if (crate / name).exists():
                    (cls.root / "crates" / crate.name).mkdir(parents=True, exist_ok=True)
                    shutil.copy(crate / name, cls.root / "crates" / crate.name / name)
            if (crate / "src").is_dir():
                shutil.copytree(crate / "src", cls.root / "crates" / crate.name / "src")
        subprocess.run([sys.executable, "index.py"], cwd=cls.root, check=True, capture_output=True)
        cls.split = split_meta.split_crates(HERE)
        assert cls.split, "the cookbook has at least one split example"

    def read(self, path):
        return (self.root / path).read_text()

    def test_index_and_chapter_readme_link_the_crate(self):
        for name, (chapter, crate) in self.split.items():
            self.assertIn(f"[`{name}`]({crate}/)", self.read("INDEX.md"))
            readme = self.read(f"examples/{chapter}/README.md")
            self.assertIn(f"[`{name}`](../../{crate}/)", readme)
            self.assertIn("cargo run --release -p <crate>", readme)

    def test_paths_list_it_in_its_chapter_and_link_the_crate(self):
        for name, (chapter, crate) in self.split.items():
            self.assertIn(f"[`{name}`](../../{crate}/)", self.read(f"paths/folders/{chapter}.md"))

    def test_courses_mark_it_as_written_and_link_the_crate(self):
        cwd = os.getcwd()
        os.chdir(self.root)
        self.addCleanup(os.chdir, cwd)
        sys.modules.pop("courses", None)
        with contextlib.redirect_stdout(io.StringIO()):
            import courses
        for name, (_, crate) in self.split.items():
            self.assertEqual(courses.mark([name]), f"[`{name}`](../{crate}/) ✅")

    def test_no_link_points_at_a_file_that_is_gone(self):
        for name, (chapter, _) in self.split.items():
            self.assertFalse((HERE / f"examples/{chapter}/{name}.rs").exists(), "a split example's file is deleted")
            for md in list(self.root.glob("*.md")) + list(self.root.glob("**/*.md")):
                self.assertNotIn(f"{name}.rs)", md.read_text(), md)


if __name__ == "__main__":
    unittest.main()
