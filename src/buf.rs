//! Recycles the large scratch buffers of image processing.

use std::ops::{Deref, DerefMut};
use std::sync::Mutex;

pub trait Item: Copy + Default + Send + 'static {
    const MAX: usize; // most items to keep waiting
    fn shelf() -> &'static Mutex<Vec<Vec<Self>>>;
}

macro_rules! item {
    ($t:ty, $mb:expr) => {
        impl Item for $t {
            const MAX: usize = ($mb << 20) / std::mem::size_of::<$t>();
            fn shelf() -> &'static Mutex<Vec<Vec<$t>>> {
                static S: Mutex<Vec<Vec<$t>>> = Mutex::new(Vec::new());
                &S
            }
        }
    };
}
item!(u8, 200); // one full capture takes 124 MB
item!(f64, 32);
item!(u32, 16);

/// A slice with undefined contents that goes back on the shelf when dropped.
pub struct Buf<T: Item> {
    v: Vec<T>,
    n: usize,
}

impl<T: Item> Buf<T> {
    pub fn new(n: usize) -> Self {
        let mut s = T::shelf().lock().unwrap();
        let fit = s.iter().enumerate().filter(|(_, v)| v.len() >= n && v.len() <= n + n / 4 + 64).min_by_key(|(_, v)| v.len()).map(|(i, _)| i);
        if let Some(i) = fit {
            return Buf { v: s.swap_remove(i), n };
        }
        drop(s);
        Buf { v: vec![T::default(); n], n }
    }
}

impl<T: Item> Drop for Buf<T> {
    fn drop(&mut self) {
        let v = std::mem::take(&mut self.v);
        if v.is_empty() || v.len() > T::MAX {
            return;
        }
        let mut old = Vec::new();
        if let Ok(mut s) = T::shelf().lock() {
            while s.iter().map(|x| x.len()).sum::<usize>() + v.len() > T::MAX {
                old.push(s.remove(0)); // sizes from earlier captures
            }
            s.push(v);
        }
    }
}

impl<T: Item> Deref for Buf<T> {
    type Target = [T];
    fn deref(&self) -> &[T] {
        &self.v[..self.n]
    }
}
impl<T: Item> DerefMut for Buf<T> {
    fn deref_mut(&mut self) -> &mut [T] {
        &mut self.v[..self.n]
    }
}

/// Frees everything on the shelves.
pub fn release() {
    fn clear<T: Item>() {
        if let Ok(mut s) = T::shelf().lock() {
            *s = Vec::new();
        }
    }
    clear::<u8>();
    clear::<f64>();
    clear::<u32>();
    crate::sys::release();
}
