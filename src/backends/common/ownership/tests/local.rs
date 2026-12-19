//! `backends::common::ownership::local` 单元测试 — RFC-009 §3.2/§3.3。
//!
//! 证明门：强句柄分别释放、最后强持有者恰好 destroy 一次，以及 Weak 的
//! Some/None 与保活关系，是任何正确的非原子共享控制块都必须满足的性质。

use crate::backends::common::ownership::{LocalShared, LocalWeak};
#[cfg(not(target_arch = "wasm32"))]
use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;
use std::rc::Rc;
#[cfg(not(target_arch = "wasm32"))]
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

// 编译期证明门：Rc 控制块的 LocalShared/LocalWeak 既不是 Send 也不是 Sync。
// 若有人换成 Arc<u8>，Send/Sync 的重叠 impl 会让这里产生二义性并拒绝编译。
const _: fn() = || {
    trait AmbiguousIfTaskSafe<A> {
        fn marker() {}
    }
    impl<T: ?Sized> AmbiguousIfTaskSafe<()> for T {}
    impl<T: ?Sized + Send> AmbiguousIfTaskSafe<u8> for T {}
    impl<T: ?Sized + Sync> AmbiguousIfTaskSafe<u16> for T {}
    let _ = <LocalShared<u8> as AmbiguousIfTaskSafe<_>>::marker;
    let _ = <LocalWeak<u8> as AmbiguousIfTaskSafe<_>>::marker;
};

#[cfg(not(target_arch = "wasm32"))]
static TRACKING_ENABLED: AtomicBool = AtomicBool::new(false);
#[cfg(not(target_arch = "wasm32"))]
static LAST_ALLOCATED: AtomicUsize = AtomicUsize::new(0);
#[cfg(not(target_arch = "wasm32"))]
static LAST_DEALLOCATED: AtomicUsize = AtomicUsize::new(0);

#[cfg(not(target_arch = "wasm32"))]
thread_local! {
    static TRACK_THIS_THREAD: Cell<bool> = const { Cell::new(false) };
}

#[cfg(not(target_arch = "wasm32"))]
struct TrackingAllocator;

// 只转发 System；仅在测试线程的短作用域记录地址，不改变分配行为。
#[cfg(not(target_arch = "wasm32"))]
unsafe impl GlobalAlloc for TrackingAllocator {
    unsafe fn alloc(
        &self,
        layout: Layout,
    ) -> *mut u8 {
        let pointer = unsafe { System.alloc(layout) };
        if is_tracking() {
            LAST_ALLOCATED.store(pointer as usize, Ordering::SeqCst);
        }
        pointer
    }

    unsafe fn alloc_zeroed(
        &self,
        layout: Layout,
    ) -> *mut u8 {
        let pointer = unsafe { System.alloc_zeroed(layout) };
        if is_tracking() {
            LAST_ALLOCATED.store(pointer as usize, Ordering::SeqCst);
        }
        pointer
    }

    unsafe fn realloc(
        &self,
        pointer: *mut u8,
        layout: Layout,
        new_size: usize,
    ) -> *mut u8 {
        let replacement = unsafe { System.realloc(pointer, layout, new_size) };
        if is_tracking() {
            LAST_ALLOCATED.store(replacement as usize, Ordering::SeqCst);
        }
        replacement
    }

    unsafe fn dealloc(
        &self,
        pointer: *mut u8,
        layout: Layout,
    ) {
        if is_tracking() {
            LAST_DEALLOCATED.store(pointer as usize, Ordering::SeqCst);
        }
        unsafe { System.dealloc(pointer, layout) };
    }
}

#[cfg(not(target_arch = "wasm32"))]
#[global_allocator]
static CONTROL_BLOCK_ALLOCATOR: TrackingAllocator = TrackingAllocator;

#[cfg(not(target_arch = "wasm32"))]
fn is_tracking() -> bool {
    TRACKING_ENABLED.load(Ordering::SeqCst)
        && TRACK_THIS_THREAD.try_with(Cell::get).unwrap_or(false)
}

#[cfg(not(target_arch = "wasm32"))]
struct TrackingGuard;

#[cfg(not(target_arch = "wasm32"))]
impl Drop for TrackingGuard {
    fn drop(&mut self) {
        TRACKING_ENABLED.store(false, Ordering::SeqCst);
        let _ = TRACK_THIS_THREAD.try_with(|tracking| tracking.set(false));
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn with_tracking<T>(operation: impl FnOnce() -> T) -> T {
    let _ = TRACK_THIS_THREAD.try_with(|tracking| tracking.set(true));
    TRACKING_ENABLED.store(true, Ordering::SeqCst);
    let _guard = TrackingGuard;
    operation()
}

struct DropSpy {
    drops: Rc<Cell<usize>>,
}

impl Drop for DropSpy {
    fn drop(&mut self) {
        self.drops.set(self.drops.get() + 1);
    }
}

#[test]
fn test_local_shared_last_drop_destroys_payload_once() {
    // Arrange
    let drops = Rc::new(Cell::new(0));
    let first = LocalShared::new(DropSpy {
        drops: drops.clone(),
    });
    let second = first.dup();

    // Act
    drop(first);
    let after_first = drops.get();
    drop(second);

    // Assert
    assert_eq!(after_first, 0, "非最后强句柄 drop 不得销毁载荷");
    assert_eq!(drops.get(), 1, "最后强句柄 drop 必须恰好销毁载荷一次");
}

#[test]
fn test_local_weak_upgrade_some_keeps_payload_alive() {
    // Arrange
    let drops = Rc::new(Cell::new(0));
    let shared = LocalShared::new(DropSpy {
        drops: drops.clone(),
    });
    let weak = shared.downgrade();
    let upgraded = weak.upgrade().expect("存活 Weak 必须升级为 Some");

    // Act
    drop(shared);

    // Assert
    assert_eq!(drops.get(), 0, "升级所得强句柄必须在原持有者释放后保活载荷");
    drop(upgraded);
    assert_eq!(drops.get(), 1, "升级所得最后强句柄释放后必须销毁载荷");
}

#[test]
fn test_local_weak_upgrade_none_after_last_strong_drop() {
    // Arrange
    let shared = LocalShared::new(42);
    let weak = shared.downgrade();

    // Act
    drop(shared);
    let upgraded = weak.upgrade();

    // Assert
    assert!(
        upgraded.is_none(),
        "强计数归零后 Weak upgrade 必须返回 None"
    );
}

#[test]
#[cfg(not(target_arch = "wasm32"))]
fn test_local_weak_last_drop_deallocates_actual_control_block() {
    // Arrange：记录 RcBox 的真实分配地址；随后只保留一个 Weak。
    LAST_ALLOCATED.store(0, Ordering::SeqCst);
    let shared = with_tracking(|| LocalShared::new(0u8));
    let allocated = LAST_ALLOCATED.load(Ordering::SeqCst);
    let weak = shared.downgrade();
    drop(shared);
    LAST_DEALLOCATED.store(0, Ordering::SeqCst);

    // Act：最后 Weak 的 drop 必须释放同一 RcBox，而不只是删除元数据。
    with_tracking(|| drop(weak));
    let deallocated = LAST_DEALLOCATED.load(Ordering::SeqCst);

    // Assert
    assert_ne!(allocated, 0, "Rc 构造必须产生可跟踪的控制块分配");
    assert_eq!(
        deallocated, allocated,
        "最后 Weak drop 必须解配同一个实际 RcBox 地址"
    );
}
