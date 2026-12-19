//! 真正原子的共享控制块。

#[cfg(test)]
use std::cell::RefCell;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Weak as ArcWeak};

#[cfg(test)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum AtomicUpgradeHookPoint {
    Before,
    After,
}

#[cfg(test)]
type AtomicUpgradeHook = Arc<dyn Fn(AtomicUpgradeHookPoint) + Send + Sync>;

#[cfg(test)]
thread_local! {
    static ATOMIC_UPGRADE_HOOK: RefCell<Option<AtomicUpgradeHook>> = const { RefCell::new(None) };
}

#[cfg(test)]
pub(crate) fn set_atomic_upgrade_hook(hook: Option<AtomicUpgradeHook>) {
    ATOMIC_UPGRADE_HOOK.with(|current| *current.borrow_mut() = hook);
}

#[cfg(test)]
fn run_atomic_upgrade_hook(point: AtomicUpgradeHookPoint) {
    ATOMIC_UPGRADE_HOOK.with(|current| {
        if let Some(hook) = current.borrow().as_ref() {
            hook(point);
        }
    });
}

/// 一个强句柄对应一个 `Arc`；复制只能经 [`AtomicShared::dup`]。
#[derive(Debug)]
pub(crate) struct AtomicShared<T> {
    inner: Arc<T>,
    weak_handles: Arc<AtomicUsize>,
}

/// 一个弱句柄对应一个 `std::sync::Weak`；不延长载荷寿命。
///
/// `std::sync::Weak::weak_count` 在强计数归零后返回 0，无法表达控制块上仍有
/// 多少 Weak，因此公开计数另由原子元数据承载；生命周期仍完全由 Arc/Weak 决定。
#[derive(Debug)]
pub(crate) struct AtomicWeak<T> {
    inner: ArcWeak<T>,
    weak_handles: Arc<AtomicUsize>,
}

impl<T> Drop for AtomicWeak<T> {
    fn drop(&mut self) {
        let previous = self.weak_handles.fetch_sub(1, Ordering::SeqCst);
        debug_assert!(previous > 0, "atomic weak handle count must not underflow");
    }
}

impl<T> AtomicShared<T> {
    pub(crate) fn new(value: T) -> Self {
        Self {
            inner: Arc::new(value),
            weak_handles: Arc::new(AtomicUsize::new(0)),
        }
    }

    pub(crate) fn dup(&self) -> Self {
        Self {
            inner: Arc::clone(&self.inner),
            weak_handles: Arc::clone(&self.weak_handles),
        }
    }

    pub(crate) fn get(&self) -> &T {
        &self.inner
    }

    pub(crate) fn downgrade(&self) -> AtomicWeak<T> {
        self.weak_handles.fetch_add(1, Ordering::SeqCst);
        AtomicWeak {
            inner: Arc::downgrade(&self.inner),
            weak_handles: Arc::clone(&self.weak_handles),
        }
    }

    #[cfg(test)]
    pub(crate) fn control_block_counts(&self) -> (usize, usize) {
        (
            Arc::strong_count(&self.inner),
            self.weak_handles.load(Ordering::SeqCst),
        )
    }
}

impl<T> AtomicWeak<T> {
    pub(crate) fn dup(&self) -> Self {
        self.weak_handles.fetch_add(1, Ordering::SeqCst);
        Self {
            inner: self.inner.clone(),
            weak_handles: Arc::clone(&self.weak_handles),
        }
    }

    pub(crate) fn upgrade(&self) -> Option<AtomicShared<T>> {
        #[cfg(test)]
        run_atomic_upgrade_hook(AtomicUpgradeHookPoint::Before);
        let upgraded = self.inner.upgrade().map(|inner| AtomicShared {
            inner,
            weak_handles: Arc::clone(&self.weak_handles),
        });
        #[cfg(test)]
        run_atomic_upgrade_hook(AtomicUpgradeHookPoint::After);
        upgraded
    }

    #[cfg(test)]
    pub(crate) fn control_block_counts(&self) -> (usize, usize) {
        (
            self.inner.strong_count(),
            self.weak_handles.load(Ordering::SeqCst),
        )
    }
}
