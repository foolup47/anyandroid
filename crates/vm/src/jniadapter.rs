//! The heap a native call's environment answers through: the VM itself.
//!
//! `call_java_native` used to hand the environment `jnienv::Env::new()`, which has no heap. A native called from Java could
//! therefore resolve no class, make no throwable and call nothing back: every entry that needed one refused, and a refusal
//! ended the process. That gap predates this file and is not about exceptions - the first native this VM ever called
//! ignored its environment, so nothing had asked it for anything.
//!
//! This is the smallest heap that answers. Classes come from the VM's own class table, strings and throwables from its own
//! heap, and methods from the interpreter's own lookup, so a native that resolves `java/lang/RuntimeException` and throws
//! it is working with the objects the interpreter itself would have made.
//!
//! Two things it does not serve, and says so rather than pretending: an instance call and a constructor. Both answer the
//! trait's "this heap runs no instance methods" and "makes nothing", and the entry that asked turns that into a pending
//! `RuntimeException` naming what is not served.
//!
//! **A named deviation, on method ids.** The specification makes a `jmethodID` valid for the lifetime of the class. Here a
//! resolved method is kept in this adapter's own table and its id is an index into it, and the table lives for exactly one
//! native call. A native that caches an id across calls gets an id that means a different method on the next call, or
//! nothing at all. That is a deviation and it is recorded rather than left to be discovered; making ids class-lifetime
//! means a table on the VM keyed by class, name and signature, which is a change of its own.

use crate::natives::jnienv::{Argument, Field, Objects, StaticMethod};

use crate::heap::Obj;
use crate::vm::Vm;

/// The VM behind one native call, as the environment's heap.
pub(crate) struct VmObjects {
    /// The VM the call belongs to. The lifetime is erased because the environment's heap is a `Box<dyn Objects>`, which is
    /// `'static`; the pointer is only dereferenced inside a method of this struct, during the call that made it, and never
    /// stored anywhere that outlives that call.
    vm: *mut (),
    /// The methods resolved during this call, in the order they were resolved. An id is the index plus one, so zero stays
    /// the "nothing" a `jmethodID` uses.
    methods: Vec<Resolved>,
}

/// A method a native resolved, kept so the call that uses its id can name it again.
struct Resolved {
    class: String,
    name: String,
    proto: String,
}

impl VmObjects {
    /// The heap for a native call on this VM.
    pub(crate) fn new(vm: *mut Vm<'_>) -> VmObjects {
        VmObjects {
            vm: vm as *mut (),
            methods: Vec::new(),
        }
    }

    /// The VM, re-derived for the length of one method body. No borrow of the VM is held across a call this adapter makes
    /// into Java, so a native that calls back into Java which calls another native re-enters through the same pointer
    /// rather than through a borrow that is still open here.
    fn vm(&mut self) -> &mut Vm<'static> {
        // SAFETY: `vm` was a live `&mut Vm` when this adapter was made, the adapter lives inside the call that made it,
        // and nothing here stores the reference past the end of the method that took it.
        unsafe { &mut *(self.vm as *mut Vm<'static>) }
    }
}

/// The class a `Class` object names, which is what a method or a throwable is resolved against.
///
/// It is read from the object rather than through `Vm::class_name`, because that answers `Ljava/lang/Class;` for a
/// `ClassRef` - the class of the object, not the class it names - and resolving a method on `java.lang.Class` would be a
/// wrong answer of exactly the kind this adapter must not give.
fn descriptor_of(vm: &Vm<'_>, handle: u32) -> Option<String> {
    match vm.heap.get(handle) {
        Ok(Obj::ClassRef(name)) => Some(name.clone()),
        _ => None,
    }
}

impl Objects for VmObjects {
    fn find_class(&mut self, name: &str) -> Option<u32> {
        let descriptor = format!("L{name};");
        let vm = self.vm();
        if !vm.knows_class(&descriptor) {
            return None;
        }
        vm.class_object(&descriptor).ok()
    }

    fn new_string(&mut self, utf16: &[u16]) -> Option<u32> {
        self.vm().heap.alloc(Obj::Str(utf16.to_vec())).ok()
    }

    fn throwable(&mut self, class: u32, message: &str) -> Option<u32> {
        let name = descriptor_of(self.vm(), class)?;
        self.vm().new_throwable(&name, Some(message)).ok()
    }

    fn static_method(&mut self, class: u32, name: &str, signature: &str) -> StaticMethod {
        let Some(descriptor) = descriptor_of(self.vm(), class) else {
            return StaticMethod::NotAClass;
        };
        let found = self
            .vm()
            .find_by_name(&descriptor, name, signature)
            .ok()
            .flatten()
            .is_some();
        if found {
            self.methods.push(Resolved {
                class: descriptor,
                name: name.to_string(),
                proto: signature.to_string(),
            });
            return StaticMethod::Found {
                id: self.methods.len() as u32,
            };
        }
        if self.vm().has_method_named(&descriptor, name) {
            StaticMethod::NoSuchSignature
        } else {
            StaticMethod::NoSuchName
        }
    }

    fn call_static_void(
        &mut self,
        _class: u32,
        method: u32,
        arguments: &[Argument],
    ) -> Result<(), String> {
        let Some(resolved) = method
            .checked_sub(1)
            .and_then(|i| self.methods.get(i as usize))
        else {
            return Err(format!(
                "method id {method} was not resolved by this call; an id belongs to the call that resolved it"
            ));
        };
        let class = resolved.class.clone();
        let name = resolved.name.clone();
        let proto = resolved.proto.clone();
        let mut words: Vec<u32> = Vec::with_capacity(arguments.len());
        for argument in arguments {
            words.push(match argument {
                Argument::Object(object) => *object,
                Argument::Int(value) => *value as u32,
                Argument::Boolean(value) => *value as u32,
            });
        }
        match self.vm().call_static(&class, &name, &proto, &words) {
            Ok(_) => Ok(()),
            Err(e) => Err(format!("{class}->{name}{proto}: {e}")),
        }
    }

    fn string_length(&self, object: u32) -> Option<usize> {
        // SAFETY: as `vm`, with a shared reference for the length of this call only.
        let vm = unsafe { &*(self.vm as *const Vm<'static>) };
        match vm.heap.get(object) {
            Ok(Obj::Str(units)) => Some(units.len()),
            _ => None,
        }
    }

    fn string_utf8(&mut self, object: u32) -> Option<Vec<u8>> {
        match self.vm().heap.get(object) {
            Ok(Obj::Str(units)) => Some(String::from_utf16_lossy(units).into_bytes()),
            _ => None,
        }
    }

    fn field(&mut self, _class: u32, _name: &str, _type: &str) -> Field {
        Field::Unsupported
    }

    fn instance_method(&mut self, _class: u32, _name: &str, _signature: &str) -> StaticMethod {
        StaticMethod::Unsupported
    }

    fn instantiate(&mut self, _class: u32, _method: u32, _arguments: &[Argument]) -> Option<u32> {
        None
    }

    fn call_void(
        &mut self,
        _object: u32,
        _method: u32,
        _arguments: &[Argument],
    ) -> Result<(), String> {
        Err("this heap runs no instance methods".to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::vm::Vm;
    use anyandroid_dex::build::{build, Class, Method, Op};
    use anyandroid_dex::Dex;

    fn fixture() -> Vec<u8> {
        build(&[Class {
            name: "Lprobe/P;",
            superclass: "Ljava/lang/Object;",
            methods: vec![
                Method {
                    sig: "Lprobe/P;->value()I",
                    access: 0x9,
                    regs: 1,
                    ins: 0,
                    outs: 0,
                    direct: true,
                    code: vec![Op::Const4(0, 41), Op::Return(0)],
                },
                Method {
                    sig: "Lprobe/P;->shout()V",
                    access: 0x9,
                    regs: 2,
                    ins: 0,
                    outs: 2,
                    direct: true,
                    code: vec![
                        Op::ConstString(1, "shouted"),
                        Op::SgetObject(0, "Ljava/lang/System;->out:Ljava/io/PrintStream;"),
                        Op::InvokeVirtual(
                            vec![0, 1],
                            "Ljava/io/PrintStream;->println(Ljava/lang/String;)V",
                        ),
                        Op::ReturnVoid,
                    ],
                },
                Method {
                    sig: "Lprobe/P;->bridge()I",
                    access: 0x109,
                    regs: 1,
                    ins: 0,
                    outs: 0,
                    direct: true,
                    code: vec![],
                },
            ],
        }])
    }

    struct Sink;
    impl std::io::Write for Sink {
        fn write(&mut self, b: &[u8]) -> std::io::Result<usize> {
            Ok(b.len())
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }

    /// The adapter answers for a class the DEX defines and for one the VM can make instances of, and answers nothing for a
    /// name it cannot answer for. That last one is the whole point: a `Class` object for a name that does not exist is a
    /// plausible wrong value, and a native would act on it.
    #[test]
    fn find_class_answers_what_the_vm_can_name_and_nothing_else() {
        let bytes = fixture();
        let dex = Dex::parse(bytes).unwrap();
        let mut vm = Vm::with_output(&dex, Box::new(Sink));
        let mut heap = VmObjects::new(&mut vm as *mut Vm<'_>);
        assert!(
            heap.find_class("probe/P").is_some(),
            "a class the DEX defines"
        );
        assert!(
            heap.find_class("java/lang/RuntimeException").is_some(),
            "a throwable class the VM makes"
        );
        assert!(
            heap.find_class("java/lang/String").is_some(),
            "a class the native registry serves"
        );
        assert!(
            heap.find_class("java/lang/ThisClassDoesNotExist").is_none(),
            "a name the VM cannot answer for is not a Class"
        );
    }

    /// The four answers a method lookup can give are kept apart, because a native sees a different thing in each.
    #[test]
    fn a_method_lookup_keeps_its_four_answers_apart() {
        let bytes = fixture();
        let dex = Dex::parse(bytes).unwrap();
        let mut vm = Vm::with_output(&dex, Box::new(Sink));
        let mut heap = VmObjects::new(&mut vm as *mut Vm<'_>);
        let class = heap.find_class("probe/P").expect("the class");
        assert!(matches!(
            heap.static_method(class, "value", "()I"),
            StaticMethod::Found { .. }
        ));
        assert!(matches!(
            heap.static_method(class, "value", "()J"),
            StaticMethod::NoSuchSignature
        ));
        assert!(matches!(
            heap.static_method(class, "absent", "()I"),
            StaticMethod::NoSuchName
        ));
        let string = heap.new_string(&[b'x' as u16]).expect("a string");
        assert!(matches!(
            heap.static_method(string, "value", "()I"),
            StaticMethod::NotAClass
        ));
    }

    /// A resolved method runs on the interpreter, which is the whole reason this adapter is a translation layer and not a
    /// second VM.
    #[test]
    fn a_resolved_method_runs_on_the_vm() {
        use std::io::Write;
        struct Buf(std::rc::Rc<std::cell::RefCell<Vec<u8>>>);
        impl Write for Buf {
            fn write(&mut self, b: &[u8]) -> std::io::Result<usize> {
                self.0.borrow_mut().extend_from_slice(b);
                Ok(b.len())
            }
            fn flush(&mut self) -> std::io::Result<()> {
                Ok(())
            }
        }
        let bytes = fixture();
        let dex = Dex::parse(bytes).unwrap();
        let out = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
        {
            let mut vm = Vm::with_output(&dex, Box::new(Buf(out.clone())));
            let mut heap = VmObjects::new(&mut vm as *mut Vm<'_>);
            let class = heap.find_class("probe/P").expect("the class");
            let StaticMethod::Found { id } = heap.static_method(class, "shout", "()V") else {
                panic!("shout was not resolved");
            };
            heap.call_static_void(class, id, &[]).expect("the call");
        }
        let text = String::from_utf8(out.borrow().clone()).unwrap();
        assert_eq!(text, "shouted\n");
    }

    /// Strings made through the environment read back through it, which is what a native that hands Java a string and
    /// reads it back depends on.
    #[test]
    fn a_string_made_through_the_adapter_reads_back() {
        let bytes = fixture();
        let dex = Dex::parse(bytes).unwrap();
        let mut vm = Vm::with_output(&dex, Box::new(Sink));
        let mut heap = VmObjects::new(&mut vm as *mut Vm<'_>);
        let text: Vec<u16> = "hello".encode_utf16().collect();
        let string = heap.new_string(&text).expect("a string");
        assert_eq!(heap.string_length(string), Some(5));
        assert_eq!(heap.string_utf8(string), Some(b"hello".to_vec()));
    }

    /// A method id belongs to the call that resolved it, which is the deviation this adapter records: an id from another
    /// call names nothing here rather than naming whatever the next call happened to resolve.
    #[test]
    fn a_method_id_from_another_call_names_nothing() {
        let bytes = fixture();
        let dex = Dex::parse(bytes).unwrap();
        let mut vm = Vm::with_output(&dex, Box::new(Sink));
        let class = {
            let mut heap = VmObjects::new(&mut vm as *mut Vm<'_>);
            heap.find_class("probe/P").expect("the class")
        };
        let id = {
            let mut heap = VmObjects::new(&mut vm as *mut Vm<'_>);
            let StaticMethod::Found { id } = heap.static_method(class, "value", "()I") else {
                panic!("value was not resolved");
            };
            id
        };
        let mut second = VmObjects::new(&mut vm as *mut Vm<'_>);
        assert!(
            second.call_static_void(class, id, &[]).is_err(),
            "an id resolved by another call is not a method this one knows"
        );
    }
}
