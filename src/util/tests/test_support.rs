//! `test_support.rs` 的单元测试（自源文件中 `mod tests` 迁出）

use super::*;

/// 子进程助手的完整测试路径（libtest `--exact` 用）
const CHILD_HELPER: &str = "util::test_support::tests::test_exclusive_lock_child_process_helper";

/// 子进程助手：被同文件的两条跨进程判据以 `--exact` 唤起，只做「取锁 → 退出」。
/// 在常规套件里也会被执行一次（无并发者时立即拿到锁，成本可忽略）。
#[test]
fn test_exclusive_lock_child_process_helper() {
    // Arrange
    let name = std::env::var("YX_TEST_LOCK_NAME")
        .unwrap_or_else(|_| format!("selftest_child_{}", std::process::id()));

    // Act
    let guard = exclusive_lock(&name);

    // Assert
    assert!(
        guard.path().is_file(),
        "子进程也应落地锁文件：{}",
        guard.path().display()
    );
}

/// 判据 ② 的路径面：锁文件落在共享 `target/test-budget/`，命名为 `<test-name>.lock`，
/// 且释放后可立刻重新获得（无残留）。
#[test]
fn test_exclusive_lock_uses_shared_target_lock_file() {
    // Arrange
    let name = format!("selftest_acquire_{}", std::process::id());

    // Act
    let guard = exclusive_lock(&name);
    let path = guard.path().to_path_buf();
    let waited = guard.waited();
    drop(guard);
    let again = exclusive_lock(&name);

    // Assert
    assert!(
        path.is_file(),
        "锁文件应落盘且路径形如 target/test-budget/<name>.lock：{}",
        path.display()
    );
    assert!(
        path.to_string_lossy()
            .replace('\\', "/")
            .contains("/target/test-budget/"),
        "锁文件必须位于共享 target/test-budget/ 下：{}",
        path.display()
    );
    assert!(
        path.to_string_lossy().ends_with(&format!("{name}.lock")),
        "锁文件必须以 <test-name>.lock 命名：{}",
        path.display()
    );
    assert_eq!(again.test_name(), name, "守卫应回报原始测试名");
    assert!(
        waited < Duration::from_secs(1),
        "无并发者时不应等待，实际 waited {:?}",
        waited
    );
    assert!(
        again.waited() < Duration::from_secs(1),
        "释放后重新获取应立即可得，实际 waited {:?}",
        again.waited()
    );
}

/// 判据 ② 的跨进程面：父进程持锁时，子进程必须先 `blocked`、等父进程放手后
/// `held`（打印 waited Xs）。2 s 持有窗口远大于进程启动开销，避免假阴性。
#[test]
fn test_exclusive_lock_second_process_blocks_then_reports_held() {
    // Arrange
    let name = format!("selftest_two_process_{}", std::process::id());
    let parent = exclusive_lock(&name);
    let exe = std::env::current_exe().expect("应当能取到本测试二进制路径");

    // Act
    let child = std::process::Command::new(&exe)
        .args(["--exact", CHILD_HELPER, "--test-threads=1", "--nocapture"])
        .env("YX_TEST_LOCK_NAME", &name)
        .env("YX_TEST_LOCK_TIMEOUT", "60")
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .expect("应当能唤起本测试二进制的子进程");
    std::thread::sleep(Duration::from_secs(2));
    drop(parent);
    let output = child.wait_with_output().expect("子进程应当正常结束");

    // Assert
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        output.status.success(),
        "子进程拿到锁后应成功退出，实际状态 {:?}，stderr：{stderr}",
        output.status
    );
    assert!(
        stderr.contains("blocked on"),
        "子进程应先报 blocked（证明真的撞上父进程的锁）：{stderr}"
    );
    assert!(stderr.contains("held"), "子进程拿到锁后应报 held：{stderr}");
    assert!(
        stderr.contains("waited"),
        "子进程应打印 waited Xs：{stderr}"
    );
    assert!(
        stderr.contains(&format!("{name}.lock")),
        "子进程应打印锁路径（含 <test-name>.lock）：{stderr}"
    );
    // 观测面：把子进程的 held/blocked 行转写到本进程 stderr —— 加 --nocapture
    // 时，这两行就是「两个并发进程争抢同一把锁（一个 held、另一个 blocked）」的
    // 可核证据，而不是只存在于断言里的字串。
    for line in stderr.lines().filter(|l| l.contains("[test-support]")) {
        note(line);
    }
}

/// 判据 ② 的失败面：等到截止时间必须 panic（带锁路径与并发提示），
/// 不得静默跳过、不得降级为 defer。
#[test]
fn test_exclusive_lock_timeout_panics_with_path_and_concurrency_hint() {
    // Arrange
    let name = format!("selftest_timeout_{}", std::process::id());
    let parent = exclusive_lock(&name);
    let exe = std::env::current_exe().expect("应当能取到本测试二进制路径");

    // Act
    let output = std::process::Command::new(&exe)
        .args(["--exact", CHILD_HELPER, "--test-threads=1", "--nocapture"])
        .env("YX_TEST_LOCK_NAME", &name)
        .env("YX_TEST_LOCK_TIMEOUT", "0")
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .output()
        .expect("应当能唤起本测试二进制的子进程");
    drop(parent);

    // Assert
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        !output.status.success(),
        "超时必须让子进程失败（panic），实际状态 {:?}，stderr：{stderr}",
        output.status
    );
    assert!(stderr.contains("等待独占锁超时"), "应报超时：{stderr}");
    assert!(
        stderr.contains(&format!("{name}.lock")),
        "超时消息必须打印锁路径：{stderr}"
    );
    assert!(
        stderr.contains("并发提示"),
        "超时消息必须打印并发提示：{stderr}"
    );
    // 观测面：把子进程的 panic 行转写到本进程 stderr（--nocapture 时可见锁路径与提示）
    for line in stderr
        .lines()
        .filter(|l| l.contains("[test-support]") || l.contains("等待独占锁超时"))
    {
        note(line);
    }
}
