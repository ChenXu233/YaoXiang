//! `backends::common::ownership::atomic` 单元测试 — RFC-009 §3.2/§3.3、RFC-024 §2.2。
//!
//! 证明门：原子强/弱计数、最后强持有者恰好析构一次、Weak 升级与最后释放
//! 同一线性化顺序，是任何正确原子共享控制块都必须满足的性质。

use crate::backends::common::ownership::{
    set_atomic_upgrade_hook, AtomicShared, AtomicUpgradeHookPoint, AtomicWeak,
};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Barrier};
use std::time::Duration;

const _: fn() = || {
    fn assert_send_sync<T: Send + Sync>() {}
    assert_send_sync::<AtomicShared<u8>>();
    assert_send_sync::<AtomicWeak<u8>>();
};

struct DropSpy {
    value: i64,
    drops: Arc<AtomicUsize>,
}

impl Drop for DropSpy {
    fn drop(&mut self) {
        self.drops.fetch_add(1, Ordering::SeqCst);
    }
}

#[test]
fn test_atomic_shared_counts_track_every_strong_and_weak_handle() {
    // Arrange
    let first = AtomicShared::new(42);
    let second = first.dup();
    let weak = first.downgrade();
    let second_weak = weak.dup();

    // Act
    let before = first.control_block_counts();
    drop(second);
    drop(first);
    let after_strong = second_weak.control_block_counts();
    drop(weak);
    let after_weak = second_weak.control_block_counts();

    // Assert
    assert_eq!(before, (2, 2), "dup/downgrade 必须分别增加强/弱计数");
    assert_eq!(after_strong, (0, 2), "最后强释放后全部 Weak 必须保留控制块");
    assert_eq!(after_weak, (0, 1), "每个 Weak drop 必须只减少一个弱持有者");
}

#[test]
fn test_atomic_shared_last_drop_destroys_payload_once() {
    // Arrange
    let drops = Arc::new(AtomicUsize::new(0));
    let first = AtomicShared::new(DropSpy {
        value: 42,
        drops: drops.clone(),
    });
    let second = first.dup();

    // Act
    drop(first);
    let after_first = drops.load(Ordering::SeqCst);
    drop(second);

    // Assert
    assert_eq!(after_first, 0, "非最后强句柄 drop 不得销毁载荷");
    assert_eq!(
        drops.load(Ordering::SeqCst),
        1,
        "最后强句柄 drop 必须恰好析构一次"
    );
}

#[test]
fn test_atomic_weak_upgrade_some_keeps_payload_alive() {
    // Arrange
    let shared = AtomicShared::new(42);
    let weak = shared.downgrade();
    let upgraded = weak.upgrade().expect("存活 Weak 必须升级为 Some");

    // Act
    drop(shared);

    // Assert
    assert_eq!(*upgraded.get(), 42, "升级所得强句柄必须保活并读取同一载荷");
    assert_eq!(
        weak.control_block_counts(),
        (1, 1),
        "Some 必须对应一个新的强持有者"
    );
}

#[test]
fn test_atomic_weak_upgrade_none_after_last_strong_drop() {
    // Arrange
    let shared = AtomicShared::new(42);
    let weak = shared.downgrade();
    drop(shared);

    // Act
    let upgraded = weak.upgrade();

    // Assert
    assert!(
        upgraded.is_none(),
        "强计数归零后 Weak upgrade 必须返回 None"
    );
}

#[test]
fn test_atomic_shared_concurrent_dup_drop_preserves_counts() {
    // Arrange
    const WORKERS: usize = 8;
    let shared = Arc::new(AtomicShared::new(7));
    let barrier = Arc::new(Barrier::new(WORKERS));
    let (sender, receiver) = std::sync::mpsc::channel();
    let mut workers = Vec::new();
    for _ in 0..WORKERS {
        let shared = shared.clone();
        let barrier = barrier.clone();
        let sender = sender.clone();
        workers.push(std::thread::spawn(move || {
            barrier.wait();
            let duplicated = shared.dup();
            let value = *duplicated.get();
            drop(duplicated);
            sender.send(value).expect("并发 dup/drop 结果必须发送");
        }));
    }

    // Act
    for _ in 0..WORKERS {
        assert_eq!(
            receiver
                .recv_timeout(Duration::from_secs(5))
                .expect("并发 dup/drop 不得超时"),
            7,
            "每个副本必须读取原载荷"
        );
    }
    for worker in workers {
        worker.join().expect("并发 dup/drop 线程不得 panic");
    }

    // Assert
    assert_eq!(
        shared.control_block_counts(),
        (1, 0),
        "并发副本全部释放后只能保留原强句柄"
    );
}

#[test]
fn test_atomic_weak_concurrent_dup_drop_preserves_counts() {
    // Arrange
    const WORKERS: usize = 8;
    let shared = AtomicShared::new(9);
    let weak = Arc::new(shared.downgrade());
    let barrier = Arc::new(Barrier::new(WORKERS));
    let (sender, receiver) = std::sync::mpsc::channel();
    let mut workers = Vec::new();
    for _ in 0..WORKERS {
        let weak = weak.clone();
        let barrier = barrier.clone();
        let sender = sender.clone();
        workers.push(std::thread::spawn(move || {
            barrier.wait();
            let duplicated = weak.dup();
            let upgraded = duplicated
                .upgrade()
                .expect("原强句柄存活时 Weak 必须可升级");
            let value = *upgraded.get();
            drop(upgraded);
            drop(duplicated);
            sender.send(value).expect("并发 Weak dup/drop 结果必须发送");
        }));
    }

    // Act
    for _ in 0..WORKERS {
        assert_eq!(
            receiver
                .recv_timeout(Duration::from_secs(5))
                .expect("并发 Weak dup/drop 不得超时"),
            9,
            "每个 Weak 副本必须升级到同一载荷"
        );
    }
    for worker in workers {
        worker.join().expect("并发 Weak dup/drop 线程不得 panic");
    }

    // Assert
    assert_eq!(
        shared.control_block_counts(),
        (1, 1),
        "并发 Weak 副本全部释放后只能保留原 Weak"
    );
}

#[test]
fn test_atomic_weak_upgrade_racing_last_release_is_some_or_none_without_double_drop() {
    // Arrange
    let drops = Arc::new(AtomicUsize::new(0));
    let shared = AtomicShared::new(DropSpy {
        value: 84,
        drops: drops.clone(),
    });
    let weak = shared.downgrade();
    let racing_weak = weak.dup();
    let barrier = Arc::new(Barrier::new(2));
    let (sender, receiver) = std::sync::mpsc::channel();
    let racing_barrier = barrier.clone();
    let upgrader = std::thread::spawn(move || {
        racing_barrier.wait();
        sender
            .send(racing_weak.upgrade())
            .expect("upgrade 竞态结果必须发送");
    });

    // Act
    barrier.wait();
    drop(shared);
    let upgraded = receiver
        .recv_timeout(Duration::from_secs(5))
        .expect("upgrade/最后 release 竞态不得超时");
    upgrader.join().expect("upgrade 竞态线程不得 panic");
    match &upgraded {
        Some(strong) => assert_eq!(strong.get().value, 84, "Some 分支必须保活原载荷"),
        None => assert_eq!(
            drops.load(Ordering::SeqCst),
            1,
            "None 分支必须观察到载荷已销毁"
        ),
    }
    drop(upgraded);

    // Assert
    assert_eq!(
        drops.load(Ordering::SeqCst),
        1,
        "任意线性化结果都只能析构载荷一次"
    );
    assert_eq!(
        weak.control_block_counts(),
        (0, 1),
        "竞态结束后控制块只能由剩余 Weak 持有"
    );
}

#[test]
fn test_atomic_weak_upgrade_before_last_release_is_deterministically_some() {
    // Arrange
    let drops = Arc::new(AtomicUsize::new(0));
    let shared = AtomicShared::new(DropSpy {
        value: 84,
        drops: drops.clone(),
    });
    let weak = shared.downgrade();
    let racing_weak = weak.dup();
    let (sender, receiver) = std::sync::mpsc::channel();
    let upgrader = std::thread::spawn(move || {
        set_atomic_upgrade_hook(Some(Arc::new(move |point| {
            if point == AtomicUpgradeHookPoint::After {
                sender.send(()).expect("upgrade-first 同步点必须发送");
            }
        })));
        racing_weak.upgrade()
    });

    // Act
    receiver
        .recv_timeout(Duration::from_secs(5))
        .expect("upgrade-first 同步点不得超时");
    drop(shared);
    let upgraded = upgrader.join().expect("upgrade-first 线程不得 panic");

    // Assert
    let strong = upgraded.expect("upgrade-first 必须返回 Some");
    assert_eq!(strong.get().value, 84, "Some 必须保活原载荷");
    drop(strong);
    assert_eq!(drops.load(Ordering::SeqCst), 1, "载荷必须恰好析构一次");
}

#[test]
fn test_atomic_weak_release_before_upgrade_is_deterministically_none() {
    // Arrange
    let drops = Arc::new(AtomicUsize::new(0));
    let shared = AtomicShared::new(DropSpy {
        value: 84,
        drops: drops.clone(),
    });
    let weak = shared.downgrade();
    let racing_weak = weak.dup();
    let (entered_sender, entered_receiver) = std::sync::mpsc::channel();
    let release_barrier = Arc::new(Barrier::new(2));
    let hook_barrier = release_barrier.clone();
    let upgrader = std::thread::spawn(move || {
        set_atomic_upgrade_hook(Some(Arc::new(move |point| {
            if point == AtomicUpgradeHookPoint::Before {
                entered_sender.send(()).expect("release-first 入口必须发送");
                hook_barrier.wait();
            }
        })));
        racing_weak.upgrade()
    });

    // Act
    entered_receiver
        .recv_timeout(Duration::from_secs(5))
        .expect("release-first 入口不得超时");
    drop(shared);
    assert_eq!(drops.load(Ordering::SeqCst), 1, "release 后载荷必须已析构");
    release_barrier.wait();
    let upgraded = upgrader.join().expect("release-first 线程不得 panic");

    // Assert
    assert!(upgraded.is_none(), "release-first 必须返回 None");
    assert_eq!(drops.load(Ordering::SeqCst), 1, "载荷不得重复析构");
}
