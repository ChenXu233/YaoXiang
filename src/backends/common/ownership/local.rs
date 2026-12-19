//! 真正非原子的本地共享控制块。

use std::rc::{Rc, Weak as RcWeak};

/// 一个强句柄对应一个 `Rc`；复制只能经 [`LocalShared::dup`]。
#[derive(Debug)]
pub(crate) struct LocalShared<T> {
    inner: Rc<T>,
}

/// 一个弱句柄对应一个 `std::rc::Weak`；不延长载荷寿命。
#[derive(Debug)]
pub(crate) struct LocalWeak<T> {
    inner: RcWeak<T>,
}

impl<T> LocalShared<T> {
    pub(crate) fn new(value: T) -> Self {
        Self {
            inner: Rc::new(value),
        }
    }

    pub(crate) fn dup(&self) -> Self {
        Self {
            inner: Rc::clone(&self.inner),
        }
    }

    pub(crate) fn get(&self) -> &T {
        &self.inner
    }

    pub(crate) fn downgrade(&self) -> LocalWeak<T> {
        LocalWeak {
            inner: Rc::downgrade(&self.inner),
        }
    }
}

impl<T> LocalWeak<T> {
    pub(crate) fn dup(&self) -> Self {
        Self {
            inner: self.inner.clone(),
        }
    }

    pub(crate) fn upgrade(&self) -> Option<LocalShared<T>> {
        self.inner.upgrade().map(|inner| LocalShared { inner })
    }

    #[cfg(test)]
    pub(crate) fn control_block_counts(&self) -> (usize, usize) {
        (self.inner.strong_count(), self.inner.weak_count())
    }
}
