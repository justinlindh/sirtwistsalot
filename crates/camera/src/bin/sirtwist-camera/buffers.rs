//! Memory that the camera writes to and this program reads from.
//!
//! Memory that the camera library gives out by itself isn't kept in the processor's cache on the Pi, and reading
//! it takes many times longer. So this asks the system for it, as Raspberry Pi's own programs do.

#![allow(unsafe_code)]

use std::ffi::c_void;
use std::fs::File;
use std::io;
use std::os::fd::{AsFd, FromRawFd, OwnedFd};
use std::ptr;

use rustix::fs::{MemfdFlags, ftruncate, memfd_create};
use rustix::ioctl::{Setter, Updater, ioctl, opcode};
use rustix::mm::{MapFlags, ProtFlags, mmap, munmap};

/// The first is Raspberry Pi's name for the right one on each model.
const HEAPS: [&str; 3] = ["/dev/dma_heap/vidbuf_cached", "/dev/dma_heap/linux,cma", "/dev/dma_heap/system"];

/// `struct dma_heap_allocation_data` of linux/dma-heap.h.
#[repr(C)]
struct Allocation {
    len: u64,
    fd: u32,
    fd_flags: u32,
    heap_flags: u64,
}

const ALLOCATE: rustix::ioctl::Opcode = opcode::read_write::<Allocation>(b'H', 0);
/// Of linux/dma-buf.h, with its flags.
const SYNC: rustix::ioctl::Opcode = opcode::write::<u64>(b'b', 0);
const READ_BEGINS: u64 = 1;
const READ_ENDS: u64 = 1 | 1 << 2;

pub struct Buffer {
    fd: OwnedFd,
    at: *mut c_void,
    len: usize,
}

impl Buffer {
    pub fn new(len: usize) -> io::Result<Self> {
        let fd = match HEAPS.iter().find_map(|path| File::options().read(true).write(true).open(path).ok()) {
            Some(heap) => from_heap(&heap, len)?,
            None => {
                // Only cameras made of software can write to this.
                let fd = memfd_create("camera-buffer", MemfdFlags::CLOEXEC)?;
                ftruncate(&fd, len as u64)?;
                fd
            }
        };
        // SAFETY: a new mapping at an address that the system chooses. It's unmapped only when this is dropped.
        let at = unsafe { mmap(ptr::null_mut(), len, ProtFlags::READ, MapFlags::SHARED, &fd, 0)? };
        Ok(Buffer { fd, at, len })
    }

    pub fn share(&self) -> io::Result<OwnedFd> {
        self.fd.try_clone()
    }

    /// Reads it while the camera isn't writing. That holds from the end of its request until the next one.
    pub fn read<T>(&self, look: impl FnOnce(&[u8]) -> T) -> T {
        self.sync(READ_BEGINS);
        // SAFETY: the mapping has this length and lives as long as `self`, and nobody writes to it now.
        let result = look(unsafe { std::slice::from_raw_parts(self.at.cast(), self.len) });
        self.sync(READ_ENDS);
        result
    }

    /// Makes the processor see what the camera wrote. Plain memory needs none of this and refuses it.
    fn sync(&self, flags: u64) {
        // SAFETY: the kernel only reads these flags.
        let _ = unsafe { ioctl(self.fd.as_fd(), Setter::<SYNC, u64>::new(flags)) };
    }
}

fn from_heap(heap: &File, len: usize) -> io::Result<OwnedFd> {
    // Readable, writable, and closed in programs that this one starts.
    let fd_flags = (rustix::fs::OFlags::RDWR | rustix::fs::OFlags::CLOEXEC).bits();
    let mut wish = Allocation { len: len as u64, fd: 0, fd_flags, heap_flags: 0 };
    // SAFETY: this is the structure that the kernel expects with this number.
    unsafe { ioctl(heap, Updater::<ALLOCATE, Allocation>::new(&mut wish))? };
    // SAFETY: the kernel has just made this descriptor for us.
    Ok(unsafe { OwnedFd::from_raw_fd(wish.fd as i32) })
}

impl Drop for Buffer {
    fn drop(&mut self) {
        // SAFETY: nothing borrows the mapping any more.
        let _ = unsafe { munmap(self.at, self.len) };
    }
}
