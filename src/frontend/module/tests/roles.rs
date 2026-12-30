//! `roles.rs` 的单元测试（自源文件中 `mod tests` 迁出）

use super::*;

#[test]
fn no_project_root_yields_script() {
    let role = classify(Path::new("/x/main.yx"), None, None, None, false, true);
    assert_eq!(role, FileRole::Script, "无 manifest 上下文应旁路为 Script");
}

#[test]
fn explicit_bin_wins_over_test_path() {
    let root = Path::new("/proj");
    let bin_file = canonical(&root.join("tests/tool.yx"));
    let surfaces = ExplicitSurfaces {
        bins: HashSet::from([bin_file.clone()]),
        libs: HashSet::new(),
    };
    let role = classify(&bin_file, Some(root), Some(&surfaces), None, false, false);
    assert_eq!(role, FileRole::Bin, "显式 Bin 不被 Test 覆盖");
}

#[test]
fn test_dir_overrides_inferred_lib() {
    let root = Path::new("/proj");
    let test_file = canonical(&root.join("tests/util_test.yx"));
    let role = classify(
        &test_file,
        Some(root),
        Some(&ExplicitSurfaces::default()),
        None,
        true,
        false,
    );
    assert_eq!(role, FileRole::Test, "tests/ 下即使被 use 也是 Test");
}

#[test]
fn test_suffix_convention() {
    let root = Path::new("/proj");
    let test_file = canonical(&root.join("src/ops_test.yx"));
    let role = classify(
        &test_file,
        Some(root),
        Some(&ExplicitSurfaces::default()),
        None,
        false,
        true,
    );
    assert_eq!(
        role,
        FileRole::Test,
        "*_test.yx 命名约定命中 Test（含 main 也不例外）"
    );
}

#[test]
fn explicit_lib_beats_inference() {
    let root = Path::new("/proj");
    let lib_file = canonical(&root.join("src/lib.yx"));
    let surfaces = ExplicitSurfaces {
        bins: HashSet::new(),
        libs: HashSet::from([lib_file.clone()]),
    };
    let role = classify(&lib_file, Some(root), Some(&surfaces), None, false, true);
    assert_eq!(role, FileRole::Lib, "显式 [lib] 文件即使无人 use 也是 Lib");
}

#[test]
fn used_by_other_infers_lib() {
    let root = Path::new("/proj");
    let file = canonical(&root.join("src/util.yx"));
    let role = classify(
        &file,
        Some(root),
        Some(&ExplicitSurfaces::default()),
        None,
        true,
        false,
    );
    assert_eq!(role, FileRole::Lib, "被其他文件 use 推断为 Lib");
}

#[test]
fn main_without_use_infers_bin() {
    let root = Path::new("/proj");
    let file = canonical(&root.join("src/main.yx"));
    let role = classify(
        &file,
        Some(root),
        Some(&ExplicitSurfaces::default()),
        None,
        false,
        true,
    );
    assert_eq!(role, FileRole::Bin, "含 main 且无人 use 推断为 Bin");
}

#[test]
fn plain_internal_file() {
    let root = Path::new("/proj");
    let file = canonical(&root.join("src/helper.yx"));
    let role = classify(
        &file,
        Some(root),
        Some(&ExplicitSurfaces::default()),
        None,
        false,
        false,
    );
    assert_eq!(role, FileRole::Internal);
}

#[test]
fn used_main_file_is_lib_not_bin() {
    let root = Path::new("/proj");
    let file = canonical(&root.join("src/main.yx"));
    let role = classify(
        &file,
        Some(root),
        Some(&ExplicitSurfaces::default()),
        None,
        true,
        true,
    );
    assert_eq!(role, FileRole::Lib, "被 use 优先于含 main（RFC 推断顺序）");
}

#[test]
fn surfaces_collect_run_main_and_exports() {
    let root = Path::new("/proj");
    let views = TargetViews {
        bins: vec!["src/cli.yx".to_string(), "src/main.yx".to_string()],
        libs: vec!["src/foo.yx".to_string()],
    };
    let surfaces = explicit_surfaces(&views, root);
    assert!(surfaces.bins.contains(&canonical(&root.join("src/cli.yx"))));
    assert!(surfaces
        .bins
        .contains(&canonical(&root.join("src/main.yx"))));
    assert!(surfaces.libs.contains(&canonical(&root.join("src/foo.yx"))));
}

#[test]
fn import_surface_exports_over_lib_over_none() {
    let dep = Path::new("/vendor/dep-0.1.0");
    // exports 非空 → 面 = exports 值（lib.path 不并入）
    let surface = import_surface_views(dep, &["src/dep.yx".to_string()], Some("src/lib.yx"))
        .expect("exports 存在应有面");
    assert!(surface.contains(&canonical(&dep.join("src/dep.yx"))));
    assert!(!surface.contains(&canonical(&dep.join("src/lib.yx"))));

    // exports 空 → lib 单文件面
    let surface = import_surface_views(dep, &[], Some("src/lib.yx")).expect("lib 存在应有面");
    assert!(surface.contains(&canonical(&dep.join("src/lib.yx"))));

    // 都没有 → None（全放行）
    assert!(
        import_surface_views(dep, &[], None).is_none(),
        "无声明面应全放行"
    );
}
