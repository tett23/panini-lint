#![no_std]

extern crate alloc;

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;
use core::alloc::{GlobalAlloc, Layout};
use core::cell::UnsafeCell;
use core::panic::PanicInfo;

use poc_plugin_glossary_wasm::{
    describe_jsonl, parse_glossary_tsv, run_glossary_with_optional_data, ABI_VERSION,
};

const HEAP_SIZE: usize = 512 * 1024;

struct BumpHeap {
    buf: UnsafeCell<[u8; HEAP_SIZE]>,
    next: UnsafeCell<usize>,
}

unsafe impl Sync for BumpHeap {}

#[global_allocator]
static HEAP: BumpHeap = BumpHeap {
    buf: UnsafeCell::new([0u8; HEAP_SIZE]),
    next: UnsafeCell::new(0),
};

unsafe impl GlobalAlloc for BumpHeap {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        let align = layout.align().max(1);
        let cur = unsafe { *self.next.get() };
        let aligned = (cur + align - 1) & !(align - 1);
        let end = aligned.saturating_add(layout.size());
        if end > HEAP_SIZE {
            return core::ptr::null_mut();
        }
        unsafe { *self.next.get() = end };
        unsafe { (self.buf.get() as *mut u8).add(aligned) }
    }

    unsafe fn dealloc(&self, _ptr: *mut u8, _layout: Layout) {}
}

#[panic_handler]
fn panic(_info: &PanicInfo) -> ! {
    #[cfg(target_arch = "wasm32")]
    {
        core::arch::wasm32::unreachable()
    }
    #[cfg(not(target_arch = "wasm32"))]
    loop {}
}

#[unsafe(no_mangle)]
pub extern "C" fn panini_abi_version() -> u32 {
    ABI_VERSION
}

#[unsafe(no_mangle)]
pub extern "C" fn panini_alloc(len: usize) -> *mut u8 {
    let mut buf = Vec::<u8>::with_capacity(len.max(1));
    let ptr = buf.as_mut_ptr();
    core::mem::forget(buf);
    ptr
}

fn pack_string_result(s: String) -> u64 {
    let bytes = s.into_bytes();
    let len = bytes.len() as u32;
    let ptr = bytes.as_ptr() as u32;
    core::mem::forget(bytes);
    ((ptr as u64) << 32) | (len as u64)
}

#[unsafe(no_mangle)]
pub extern "C" fn panini_describe() -> u64 {
    pack_string_result(describe_jsonl())
}

#[unsafe(no_mangle)]
pub extern "C" fn panini_check_data(ptr: *const u8, len: usize) -> u64 {
    let slice = unsafe { core::slice::from_raw_parts(ptr, len) };
    let text = core::str::from_utf8(slice).unwrap_or("");
    let (_, errors) = parse_glossary_tsv(text);
    let mut out = String::new();
    for err in errors {
        out.push_str(&format!("{{\"kind\":\"data_error\",\"message\":\"{}\"}}\n", err));
    }
    pack_string_result(out)
}

#[unsafe(no_mangle)]
pub extern "C" fn panini_check(
    ir_ptr: *const u8,
    ir_len: usize,
    data_ptr: *const u8,
    data_len: usize,
) -> u64 {
    let ir_slice = unsafe { core::slice::from_raw_parts(ir_ptr, ir_len) };
    let ir_jsonl = core::str::from_utf8(ir_slice).unwrap_or("");
    let data_tsv = if data_ptr.is_null() || data_len == 0 {
        None
    } else {
        let s = unsafe { core::slice::from_raw_parts(data_ptr, data_len) };
        core::str::from_utf8(s).ok()
    };
    pack_string_result(run_glossary_with_optional_data(ir_jsonl, data_tsv))
}
