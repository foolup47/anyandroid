//! The seam between the environment and an object heap, and the two directions it has to cover (docs/DECISIONS.md
//! entry 377).
//!
//! `crates/native` holds no heap, so an environment with no heap refuses `NewString` by name rather than inventing a
//! reference. With a heap, `NewString` answers a reference to an object the heap made - and deleting that reference has
//! to reach the heap, or every reference a guest's frame releases leaks the object behind it.

use anyandroid_native::jnienv::{Env, Objects};
use core::cell::RefCell;
use core::ffi::c_void;
use std::rc::Rc;

/// A heap that records what it was asked for and what it got back, and hands out handles from one upwards.
#[derive(Default)]
struct FakeHeap {
    made: Rc<RefCell<Vec<Vec<u16>>>>,
    released: Rc<RefCell<Vec<u32>>>,
    next: u32,
}

impl Objects for FakeHeap {
    fn new_string(&mut self, utf16: &[u16]) -> Option<u32> {
        self.made.borrow_mut().push(utf16.to_vec());
        self.next += 1;
        Some(self.next)
    }

    fn release(&mut self, object: u32) {
        self.released.borrow_mut().push(object);
    }
}

type NewString = unsafe extern "C" fn(*mut c_void, *const u16, i32) -> *mut c_void;
type Delete = unsafe extern "C" fn(*mut c_void, *mut c_void);
type Push = unsafe extern "C" fn(*mut c_void, i32) -> i32;
type Pop = unsafe extern "C" fn(*mut c_void, *mut c_void) -> *mut c_void;

fn entry<T: Copy>(env: *mut c_void, index: usize) -> T {
    let table = unsafe { *(env as *const usize) as *const usize };
    let word = unsafe { *table.add(index) };
    assert_ne!(word, 0, "entry {index} is a null pointer");
    unsafe { std::mem::transmute_copy::<usize, T>(&word) }
}

#[test]
fn an_environment_with_no_heap_refuses_new_string_rather_than_inventing_a_reference() {
    let mut env = Env::new();
    let text = [b'h' as u16];
    let why = unsafe { env.new_string(text.as_ptr(), 1) }
        .expect_err("an environment with no heap cannot make an object");
    assert!(
        why.contains("NewString needs an object heap"),
        "the refusal has to say what is missing: {why}"
    );
}

#[test]
fn a_frame_pop_releases_every_object_the_frame_made() {
    let made = Rc::new(RefCell::new(Vec::new()));
    let released = Rc::new(RefCell::new(Vec::new()));
    let heap = FakeHeap {
        made: Rc::clone(&made),
        released: Rc::clone(&released),
        next: 0,
    };
    let mut env = Env::with_objects(Box::new(heap));
    let jni = env.as_jni_env();
    let text: Vec<u16> = "frame".encode_utf16().collect();
    unsafe {
        let push: Push = entry(jni, 19);
        let new_string: NewString = entry(jni, 163);
        let pop: Pop = entry(jni, 20);
        assert_eq!(push(jni, 4), 0, "the frame opened");
        assert!(!new_string(jni, text.as_ptr(), text.len() as i32).is_null());
        assert!(!new_string(jni, text.as_ptr(), text.len() as i32).is_null());
        assert!(
            pop(jni, std::ptr::null_mut()).is_null(),
            "the pop carried nothing out"
        );
    }
    assert_eq!(made.borrow().len(), 2, "the frame made two strings");
    let released = released.borrow().clone();
    assert_eq!(
        released.len(),
        2,
        "the pop released both objects the frame made, and it released {released:?}"
    );
}

#[test]
fn new_string_reaches_the_heap_and_deleting_the_reference_releases_the_object() {
    let made = Rc::new(RefCell::new(Vec::new()));
    let released = Rc::new(RefCell::new(Vec::new()));
    let heap = FakeHeap {
        made: Rc::clone(&made),
        released: Rc::clone(&released),
        next: 0,
    };
    let mut env = Env::with_objects(Box::new(heap));

    let text: Vec<u16> = "hello".encode_utf16().collect();
    let jni = env.as_jni_env();
    let reference = unsafe {
        let new_string: NewString = entry(jni, 163);
        new_string(jni, text.as_ptr(), text.len() as i32)
    };
    assert!(!reference.is_null(), "NewString answered a reference");
    assert_eq!(made.borrow().len(), 1, "the heap was asked for one string");
    assert_eq!(
        made.borrow()[0],
        text,
        "the heap was handed the UTF-16 the native passed"
    );

    unsafe {
        let delete: Delete = entry(jni, 23);
        delete(jni, reference);
    }
    assert_eq!(
        released.borrow().as_slice(),
        &[1u32],
        "deleting the reference released the object it named"
    );
}
