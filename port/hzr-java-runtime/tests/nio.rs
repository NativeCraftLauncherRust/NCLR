use hzr_bytecode::mixin::{ClassFile, Code};
use hzr_java_runtime::{Bindings, Classes, Limits, Method, Value::*, VirtualFs, Vm};

fn call_static_raw(vm: &mut Vm, owner: &str, name: &str, desc: &str, args: &[hzr_java_runtime::Value]) -> hzr_java_runtime::Value {
    vm.call_static(&mut (), &Method::new(owner, name, desc), args).unwrap()
}

fn call_raw(vm: &mut Vm, receiver: hzr_java_runtime::Value, owner: &str, name: &str, desc: &str, args: &[hzr_java_runtime::Value]) -> hzr_java_runtime::Value {
    vm.call(&mut (), receiver, &Method::new(owner, name, desc), args).unwrap()
}

fn call_static_result(vm: &mut Vm, owner: &str, name: &str, desc: &str, args: &[hzr_java_runtime::Value]) -> hzr_java_runtime::Result<hzr_java_runtime::Value> {
    vm.call_static(&mut (), &Method::new(owner, name, desc), args)
}

fn call_result(vm: &mut Vm, receiver: hzr_java_runtime::Value, owner: &str, name: &str, desc: &str, args: &[hzr_java_runtime::Value]) -> hzr_java_runtime::Result<hzr_java_runtime::Value> {
    vm.call(&mut (), receiver, &Method::new(owner, name, desc), args)
}

macro_rules! call_static {
    ($vm:expr, $owner:expr, $name:expr, $desc:expr, &[$($arg:expr),* $(,)?]) => {{
        let args: Vec<hzr_java_runtime::Value> = vec![$($arg),*];
        call_static_raw($vm, $owner, $name, $desc, &args)
    }};
}
macro_rules! call {
    ($vm:expr, $receiver:expr, $owner:expr, $name:expr, $desc:expr, &[$($arg:expr),* $(,)?]) => {{
        let args: Vec<hzr_java_runtime::Value> = vec![$($arg),*];
        call_raw($vm, $receiver, $owner, $name, $desc, &args)
    }};
}

macro_rules! call_static_err {
    ($vm:expr, $owner:expr, $name:expr, $desc:expr, &[$($arg:expr),* $(,)?]) => {{
        let args: Vec<hzr_java_runtime::Value> = vec![$($arg),*];
        call_static_result($vm, $owner, $name, $desc, &args).unwrap_err()
    }};
}
macro_rules! call_err {
    ($vm:expr, $receiver:expr, $owner:expr, $name:expr, $desc:expr, &[$($arg:expr),* $(,)?]) => {{
        let args: Vec<hzr_java_runtime::Value> = vec![$($arg),*];
        call_result($vm, $receiver, $owner, $name, $desc, &args).unwrap_err()
    }};
}

macro_rules! text_of {
    ($vm:expr, $value:expr) => {{
        let value = $value;
        $vm.text(value).unwrap().to_owned()
    }};
}

fn empty(vm: &mut Vm, class: &str) -> hzr_java_runtime::Value {
    vm.sequence(class, &[]).unwrap()
}

fn path(vm: &mut Vm, text: &str) -> hzr_java_runtime::Value {
    vm.intern("java/nio/file/Path", text).unwrap()
}

fn string(vm: &mut Vm, text: &str) -> hzr_java_runtime::Value {
    vm.string(text).unwrap()
}

fn class(vm: &mut Vm, name: &str) -> hzr_java_runtime::Value {
    vm.intern("java/lang/Class", name).unwrap()
}

fn option(vm: &mut Vm, kind: &str, name: &str) -> hzr_java_runtime::Value {
    vm.intern(kind, name).unwrap()
}

fn open_options(vm: &mut Vm, names: &[&str]) -> hzr_java_runtime::Value {
    let values: Vec<_> = names
        .iter()
        .map(|name| option(vm, "java/nio/file/StandardOpenOption", name))
        .collect();
    vm.sequence("[Ljava/nio/file/OpenOption;", &values).unwrap()
}

fn bytes(vm: &mut Vm, data: &[u8]) -> hzr_java_runtime::Value {
    let values: Vec<_> = data.iter().map(|b| I(i32::from(*b))).collect();
    vm.sequence("[B", &values).unwrap()
}

fn byte_values(vm: &Vm, value: hzr_java_runtime::Value) -> Vec<u8> {
    vm.obj(value).unwrap().elements.iter().map(|v| v.int().unwrap() as u8).collect()
}

fn map_get(vm: &Vm, map: hzr_java_runtime::Value, key: &str) -> Option<hzr_java_runtime::Value> {
    for pair in vm.obj(map).unwrap().elements.chunks_exact(2) {
        if vm.text(pair[0]).ok() == Some(key) {
            return Some(pair[1]);
        }
    }
    None
}

fn error_class(vm: &Vm, error: hzr_java_runtime::Error) -> String {
    error.exception.and_then(|value| vm.kind(value).ok()).unwrap_or("").to_owned()
}

#[test]
fn files_write_read_move_permissions_attributes_and_links() {
    let mut vm = Vm::new(Classes::default(), Limits::default());
    let file = path(&mut vm, "config/nio.txt");
    call_static!(&mut vm, "java/nio/file/Files", "writeString", "(Ljava/nio/file/Path;Ljava/lang/CharSequence;[Ljava/nio/file/OpenOption;)Ljava/nio/file/Path;", &[file, string(&mut vm, "hello"), empty(&mut vm, "[Ljava/nio/file/OpenOption;")]);
    assert_eq!(text_of!(&mut vm, call_static!(&mut vm, "java/nio/file/Files", "readString", "(Ljava/nio/file/Path;)Ljava/lang/String;", &[file])), "hello");
    assert_eq!(call_static!(&mut vm, "java/nio/file/Files", "size", "(Ljava/nio/file/Path;)J", &[file]), J(5));

    let permissions = call_static!(&mut vm, "java/nio/file/attribute/PosixFilePermissions", "fromString", "(Ljava/lang/String;)Ljava/util/Set;", &[string(&mut vm, "rwxr-x---")]);
    call_static!(&mut vm, "java/nio/file/Files", "setPosixFilePermissions", "(Ljava/nio/file/Path;Ljava/util/Set;)Ljava/nio/file/Path;", &[file, permissions]);
    let current = call_static!(&mut vm, "java/nio/file/Files", "getPosixFilePermissions", "(Ljava/nio/file/Path;[Ljava/nio/file/LinkOption;)Ljava/util/Set;", &[file, empty(&mut vm, "[Ljava/nio/file/LinkOption;")]);
    assert_eq!(text_of!(&mut vm, call_static!(&mut vm, "java/nio/file/attribute/PosixFilePermissions", "toString", "(Ljava/util/Set;)Ljava/lang/String;", &[current])), "rwxr-x---");

    let hidden = vm.intern("java/lang/Boolean", "true").unwrap();
    call_static!(&mut vm, "java/nio/file/Files", "setAttribute", "(Ljava/nio/file/Path;Ljava/lang/String;Ljava/lang/Object;[Ljava/nio/file/LinkOption;)Ljava/nio/file/Path;", &[file, string(&mut vm, "dos:hidden"), hidden, empty(&mut vm, "[Ljava/nio/file/LinkOption;")]);
    assert_eq!(call_static!(&mut vm, "java/nio/file/Files", "isHidden", "(Ljava/nio/file/Path;)Z", &[file]), I(1));
    assert_eq!(text_of!(&mut vm, call_static!(&mut vm, "java/nio/file/Files", "getAttribute", "(Ljava/nio/file/Path;Ljava/lang/String;[Ljava/nio/file/LinkOption;)Ljava/lang/Object;", &[file, string(&mut vm, "dos:hidden"), empty(&mut vm, "[Ljava/nio/file/LinkOption;")])), "true");

    let map = call_static!(&mut vm, "java/nio/file/Files", "readAttributes", "(Ljava/nio/file/Path;Ljava/lang/String;[Ljava/nio/file/LinkOption;)Ljava/util/Map;", &[file, string(&mut vm, "posix:*"), empty(&mut vm, "[Ljava/nio/file/LinkOption;")]);
    let map_permissions = map_get(&vm, map, "permissions").unwrap();
    assert_eq!(text_of!(&mut vm, call_static!(&mut vm, "java/nio/file/attribute/PosixFilePermissions", "toString", "(Ljava/util/Set;)Ljava/lang/String;", &[map_permissions])), "rwxr-x---");

    let basic = call_static!(&mut vm, "java/nio/file/Files", "readAttributes", "(Ljava/nio/file/Path;Ljava/lang/Class;[Ljava/nio/file/LinkOption;)Ljava/lang/Object;", &[file, class(&mut vm, "java/nio/file/attribute/BasicFileAttributes"), empty(&mut vm, "[Ljava/nio/file/LinkOption;")]);
    assert_eq!(call!(&mut vm, basic, "java/nio/file/attribute/BasicFileAttributes", "size", "()J", &[]), J(5));
    assert_eq!(call!(&mut vm, basic, "java/nio/file/attribute/BasicFileAttributes", "isRegularFile", "()Z", &[]), I(1));
    let modified = call!(&mut vm, basic, "java/nio/file/attribute/BasicFileAttributes", "lastModifiedTime", "()Ljava/nio/file/attribute/FileTime;", &[]);
    assert!(call!(&mut vm, modified, "java/nio/file/attribute/FileTime", "toMillis", "()J", &[]).long().unwrap() > 0);

    let view = call_static!(&mut vm, "java/nio/file/Files", "getFileAttributeView", "(Ljava/nio/file/Path;Ljava/lang/Class;[Ljava/nio/file/LinkOption;)Ljava/lang/Object;", &[file, class(&mut vm, "java/nio/file/attribute/PosixFileAttributeView"), empty(&mut vm, "[Ljava/nio/file/LinkOption;")]);
    let view_attrs = call!(&mut vm, view, "java/nio/file/attribute/PosixFileAttributeView", "readAttributes", "()Ljava/nio/file/attribute/PosixFileAttributes;", &[]);
    assert_eq!(call!(&mut vm, view_attrs, "java/nio/file/attribute/PosixFileAttributes", "isRegularFile", "()Z", &[]), I(1));
    let private = call_static!(&mut vm, "java/nio/file/attribute/PosixFilePermissions", "fromString", "(Ljava/lang/String;)Ljava/util/Set;", &[string(&mut vm, "rw-------")]);
    call!(&mut vm, view, "java/nio/file/attribute/PosixFileAttributeView", "setPermissions", "(Ljava/util/Set;)V", &[private]);
    let current = call_static!(&mut vm, "java/nio/file/Files", "getPosixFilePermissions", "(Ljava/nio/file/Path;[Ljava/nio/file/LinkOption;)Ljava/util/Set;", &[file, empty(&mut vm, "[Ljava/nio/file/LinkOption;")]);
    assert_eq!(text_of!(&mut vm, call_static!(&mut vm, "java/nio/file/attribute/PosixFilePermissions", "toString", "(Ljava/util/Set;)Ljava/lang/String;", &[current])), "rw-------");

    let moved = path(&mut vm, "config/moved.txt");
    let atomic = option(&mut vm, "java/nio/file/StandardCopyOption", "ATOMIC_MOVE");
    let replace = option(&mut vm, "java/nio/file/StandardCopyOption", "REPLACE_EXISTING");
    let move_options = vm.sequence("[Ljava/nio/file/CopyOption;", &[atomic, replace]).unwrap();
    call_static!(&mut vm, "java/nio/file/Files", "move", "(Ljava/nio/file/Path;Ljava/nio/file/Path;[Ljava/nio/file/CopyOption;)Ljava/nio/file/Path;", &[file, moved, move_options]);
    assert_eq!(call_static!(&mut vm, "java/nio/file/Files", "exists", "(Ljava/nio/file/Path;[Ljava/nio/file/LinkOption;)Z", &[file, empty(&mut vm, "[Ljava/nio/file/LinkOption;")]), I(0));
    assert_eq!(text_of!(&mut vm, call_static!(&mut vm, "java/nio/file/Files", "readString", "(Ljava/nio/file/Path;)Ljava/lang/String;", &[moved])), "hello");

    let copied = path(&mut vm, "config/copied.txt");
    call_static!(&mut vm, "java/nio/file/Files", "copy", "(Ljava/nio/file/Path;Ljava/nio/file/Path;[Ljava/nio/file/CopyOption;)Ljava/nio/file/Path;", &[moved, copied, option(&mut vm, "java/nio/file/StandardCopyOption", "COPY_ATTRIBUTES")]);
    let copied_permissions = call_static!(&mut vm, "java/nio/file/Files", "getPosixFilePermissions", "(Ljava/nio/file/Path;[Ljava/nio/file/LinkOption;)Ljava/util/Set;", &[copied, empty(&mut vm, "[Ljava/nio/file/LinkOption;")]);
    assert_eq!(text_of!(&mut vm, call_static!(&mut vm, "java/nio/file/attribute/PosixFilePermissions", "toString", "(Ljava/util/Set;)Ljava/lang/String;", &[copied_permissions])), "rw-------");

    let link = path(&mut vm, "config/link.txt");
    call_static!(&mut vm, "java/nio/file/Files", "createSymbolicLink", "(Ljava/nio/file/Path;Ljava/nio/file/Path;[Ljava/nio/file/attribute/FileAttribute;)Ljava/nio/file/Path;", &[link, path(&mut vm, "moved.txt"), empty(&mut vm, "[Ljava/nio/file/attribute/FileAttribute;")]);
    assert_eq!(call_static!(&mut vm, "java/nio/file/Files", "isSymbolicLink", "(Ljava/nio/file/Path;)Z", &[link]), I(1));
    let target = call_static!(&mut vm, "java/nio/file/Files", "readSymbolicLink", "(Ljava/nio/file/Path;)Ljava/nio/file/Path;", &[link]);
    assert_eq!(vm.text(target).unwrap(), "moved.txt");
    let hard = path(&mut vm, "config/hard.txt");
    call_static!(&mut vm, "java/nio/file/Files", "createLink", "(Ljava/nio/file/Path;Ljava/nio/file/Path;)Ljava/nio/file/Path;", &[hard, moved]);
    assert_eq!(call_static!(&mut vm, "java/nio/file/Files", "isSameFile", "(Ljava/nio/file/Path;Ljava/nio/file/Path;)Z", &[hard, moved]), I(1));

    let temp = call_static!(&mut vm, "java/nio/file/Files", "createTempFile", "(Ljava/lang/String;Ljava/lang/String;[Ljava/nio/file/attribute/FileAttribute;)Ljava/nio/file/Path;", &[string(&mut vm, "pre"), string(&mut vm, "suf"), empty(&mut vm, "[Ljava/nio/file/attribute/FileAttribute;")]);
    assert!(vm.text(temp).unwrap().starts_with("config/pre"));
    let temp_dir = call_static!(&mut vm, "java/nio/file/Files", "createTempDirectory", "(Ljava/lang/String;[Ljava/nio/file/attribute/FileAttribute;)Ljava/nio/file/Path;", &[string(&mut vm, "dir"), empty(&mut vm, "[Ljava/nio/file/attribute/FileAttribute;")]);
    assert!(vm.text(temp_dir).unwrap().starts_with("config/dir"));

    let append = option(&mut vm, "java/nio/file/StandardOpenOption", "APPEND");
    let append_options = vm.sequence("[Ljava/nio/file/OpenOption;", &[append]).unwrap();
    let stream = call_static!(&mut vm, "java/nio/file/Files", "newOutputStream", "(Ljava/nio/file/Path;[Ljava/nio/file/OpenOption;)Ljava/io/OutputStream;", &[copied, append_options]);
    call!(&mut vm, stream, "java/io/OutputStream", "write", "([B)V", &[bytes(&mut vm, b"!")]);
    call!(&mut vm, stream, "java/io/OutputStream", "close", "()V", &[]);
    assert_eq!(text_of!(&mut vm, call_static!(&mut vm, "java/nio/file/Files", "readString", "(Ljava/nio/file/Path;)Ljava/lang/String;", &[copied])), "hello!");

    let input = call_static!(&mut vm, "java/nio/file/Files", "newInputStream", "(Ljava/nio/file/Path;[Ljava/nio/file/OpenOption;)Ljava/io/InputStream;", &[copied, empty(&mut vm, "[Ljava/nio/file/OpenOption;")]);
    assert_eq!(call!(&mut vm, input, "java/io/InputStream", "read", "()I", &[]), I(i32::from(b'h')));
    call!(&mut vm, input, "java/io/InputStream", "close", "()V", &[]);

    let file_name = string(&mut vm, "config/copied.txt");
    let file_object = vm.construct(&mut (), "java/io/File", "(Ljava/lang/String;)V", &[file_name]).unwrap();
    assert_eq!(call!(&mut vm, file_object, "java/io/File", "exists", "()Z", &[]), I(1));
    assert_eq!(call!(&mut vm, file_object, "java/io/File", "isFile", "()Z", &[]), I(1));
    assert_eq!(call!(&mut vm, file_object, "java/io/File", "length", "()J", &[]), J(6));
    assert_eq!(text_of!(&mut vm, call!(&mut vm, file_object, "java/io/File", "getName", "()Ljava/lang/String;", &[])), "copied.txt");
    let file_path = call!(&mut vm, file_object, "java/io/File", "toPath", "()Ljava/nio/file/Path;", &[]);
    assert_eq!(vm.text(file_path).unwrap(), "config/copied.txt");
}

#[test]
fn file_channel_and_byte_buffer_read_write_position_truncate() {
    let mut vm = Vm::new(Classes::default(), Limits::default());
    let file = path(&mut vm, "config/channel.bin");
    call_static!(&mut vm, "java/nio/file/Files", "writeString", "(Ljava/nio/file/Path;Ljava/lang/CharSequence;[Ljava/nio/file/OpenOption;)Ljava/nio/file/Path;", &[file, string(&mut vm, "ABCDEFGH"), empty(&mut vm, "[Ljava/nio/file/OpenOption;")]);
    let read_option = option(&mut vm, "java/nio/file/StandardOpenOption", "READ");
    let write_option = option(&mut vm, "java/nio/file/StandardOpenOption", "WRITE");
    let channel_options = vm.sequence("[Ljava/nio/file/OpenOption;", &[read_option, write_option]).unwrap();
    let channel = call_static!(&mut vm, "java/nio/channels/FileChannel", "open", "(Ljava/nio/file/Path;[Ljava/nio/file/OpenOption;)Ljava/nio/channels/FileChannel;", &[file, channel_options]);
    let buffer = call_static!(&mut vm, "java/nio/ByteBuffer", "allocate", "(I)Ljava/nio/ByteBuffer;", &[I(4)]);
    assert_eq!(call!(&mut vm, channel, "java/nio/channels/FileChannel", "read", "(Ljava/nio/ByteBuffer;)I", &[buffer]), I(4));
    call!(&mut vm, buffer, "java/nio/ByteBuffer", "flip", "()Ljava/nio/ByteBuffer;", &[]);
    assert_eq!(call!(&mut vm, buffer, "java/nio/ByteBuffer", "getInt", "()I", &[]), I(0x41424344));
    assert_eq!(call!(&mut vm, buffer, "java/nio/ByteBuffer", "remaining", "()I", &[]), I(0));

    let write = call_static!(&mut vm, "java/nio/ByteBuffer", "allocate", "(I)Ljava/nio/ByteBuffer;", &[I(4)]);
    call!(&mut vm, write, "java/nio/ByteBuffer", "putInt", "(I)Ljava/nio/ByteBuffer;", &[I(0x01020304)]);
    call!(&mut vm, write, "java/nio/ByteBuffer", "flip", "()Ljava/nio/ByteBuffer;", &[]);
    assert_eq!(call!(&mut vm, channel, "java/nio/channels/FileChannel", "write", "(Ljava/nio/ByteBuffer;J)I", &[write, J(2)]), I(4));
    assert_eq!(call!(&mut vm, channel, "java/nio/channels/FileChannel", "size", "()J", &[]), J(8));
    let data = call_static!(&mut vm, "java/nio/file/Files", "readAllBytes", "(Ljava/nio/file/Path;)[B", &[file]);
    assert_eq!(byte_values(&vm, data), vec![0x41, 0x42, 0x01, 0x02, 0x03, 0x04, 0x47, 0x48]);

    call!(&mut vm, channel, "java/nio/channels/FileChannel", "position", "(J)Ljava/nio/channels/FileChannel;", &[J(0)]);
    call!(&mut vm, channel, "java/nio/channels/FileChannel", "truncate", "(J)Ljava/nio/channels/FileChannel;", &[J(4)]);
    assert_eq!(call!(&mut vm, channel, "java/nio/channels/FileChannel", "size", "()J", &[]), J(4));
    call!(&mut vm, channel, "java/nio/channels/FileChannel", "close", "()V", &[]);
    assert_eq!(call!(&mut vm, channel, "java/nio/channels/FileChannel", "isOpen", "()Z", &[]), I(0));

    let little = call_static!(&mut vm, "java/nio/ByteBuffer", "allocate", "(I)Ljava/nio/ByteBuffer;", &[I(4)]);
    let order = vm.intern("java/nio/ByteOrder", "LITTLE_ENDIAN").unwrap();
    call!(&mut vm, little, "java/nio/ByteBuffer", "order", "(Ljava/nio/ByteOrder;)Ljava/nio/ByteBuffer;", &[order]);
    call!(&mut vm, little, "java/nio/ByteBuffer", "putInt", "(I)Ljava/nio/ByteBuffer;", &[I(0x01020304)]);
    call!(&mut vm, little, "java/nio/ByteBuffer", "flip", "()Ljava/nio/ByteBuffer;", &[]);
    assert_eq!(call!(&mut vm, little, "java/nio/ByteBuffer", "getInt", "()I", &[]), I(0x01020304));

    let wrapped = call_static!(&mut vm, "java/nio/ByteBuffer", "wrap", "([B)Ljava/nio/ByteBuffer;", &[bytes(&mut vm, b"xyz")]);
    let target = vm.sequence("[B", &[I(0), I(0), I(0)]).unwrap();
    call!(&mut vm, wrapped, "java/nio/ByteBuffer", "get", "([B)Ljava/nio/ByteBuffer;", &[target]);
    assert_eq!(byte_values(&vm, target), b"xyz".to_vec());
}

#[test]
fn watch_service_reports_create_modify_and_delete() {
    let mut vm = Vm::new(Classes::default(), Limits::default());
    let fs = call_static!(&mut vm, "java/nio/file/FileSystems", "getDefault", "()Ljava/nio/file/FileSystem;", &[]);
    let service = call!(&mut vm, fs, "java/nio/file/FileSystem", "newWatchService", "()Ljava/nio/file/WatchService;", &[]);
    let dir = path(&mut vm, "config/watch");
    call_static!(&mut vm, "java/nio/file/Files", "createDirectories", "(Ljava/nio/file/Path;[Ljava/nio/file/attribute/FileAttribute;)Ljava/nio/file/Path;", &[dir, empty(&mut vm, "[Ljava/nio/file/attribute/FileAttribute;")]);
    let create_kind = option(&mut vm, "java/nio/file/StandardWatchEventKinds", "ENTRY_CREATE");
    let modify_kind = option(&mut vm, "java/nio/file/StandardWatchEventKinds", "ENTRY_MODIFY");
    let delete_kind = option(&mut vm, "java/nio/file/StandardWatchEventKinds", "ENTRY_DELETE");
    let kinds = vm.sequence("[Ljava/nio/file/WatchEvent$Kind;", &[create_kind, modify_kind, delete_kind]).unwrap();
    let modifiers = vm.sequence("[Ljava/nio/file/WatchEvent$Modifier;", &[]).unwrap();
    let key = call!(&mut vm, dir, "java/nio/file/Path", "register", "(Ljava/nio/file/WatchService;[Ljava/nio/file/WatchEvent$Kind;[Ljava/nio/file/WatchEvent$Modifier;)Ljava/nio/file/WatchKey;", &[service, kinds, modifiers]);
    let file = path(&mut vm, "config/watch/file.txt");
    call_static!(&mut vm, "java/nio/file/Files", "writeString", "(Ljava/nio/file/Path;Ljava/lang/CharSequence;[Ljava/nio/file/OpenOption;)Ljava/nio/file/Path;", &[file, string(&mut vm, "one"), empty(&mut vm, "[Ljava/nio/file/OpenOption;")]);
    let polled = call!(&mut vm, service, "java/nio/file/WatchService", "poll", "()Ljava/nio/file/WatchKey;", &[]);
    assert_eq!(polled, key);
    let events = call!(&mut vm, key, "java/nio/file/WatchKey", "pollEvents", "()Ljava/util/List;", &[]);
    let event = vm.obj(events).unwrap().elements[0];
    let kind = call!(&mut vm, event, "java/nio/file/WatchEvent", "kind", "()Ljava/nio/file/WatchEvent$Kind;", &[]);
    assert_eq!(vm.text(kind).unwrap(), "ENTRY_CREATE");
    let context = call!(&mut vm, event, "java/nio/file/WatchEvent", "context", "()Ljava/lang/Object;", &[]);
    assert_eq!(vm.text(context).unwrap(), "config/watch/file.txt");
    assert_eq!(call!(&mut vm, key, "java/nio/file/WatchKey", "reset", "()Z", &[]), I(1));

    call_static!(&mut vm, "java/nio/file/Files", "writeString", "(Ljava/nio/file/Path;Ljava/lang/CharSequence;[Ljava/nio/file/OpenOption;)Ljava/nio/file/Path;", &[file, string(&mut vm, "two"), empty(&mut vm, "[Ljava/nio/file/OpenOption;")]);
    let polled = call!(&mut vm, service, "java/nio/file/WatchService", "poll", "()Ljava/nio/file/WatchKey;", &[]);
    assert_eq!(polled, key);
    let events = call!(&mut vm, key, "java/nio/file/WatchKey", "pollEvents", "()Ljava/util/List;", &[]);
    let event = vm.obj(events).unwrap().elements[0];
    let kind = call!(&mut vm, event, "java/nio/file/WatchEvent", "kind", "()Ljava/nio/file/WatchEvent$Kind;", &[]);
    assert_eq!(vm.text(kind).unwrap(), "ENTRY_MODIFY");

    call_static!(&mut vm, "java/nio/file/Files", "delete", "(Ljava/nio/file/Path;)V", &[file]);
    let polled = call!(&mut vm, service, "java/nio/file/WatchService", "poll", "()Ljava/nio/file/WatchKey;", &[]);
    assert_eq!(polled, key);
    let events = call!(&mut vm, key, "java/nio/file/WatchKey", "pollEvents", "()Ljava/util/List;", &[]);
    let event = vm.obj(events).unwrap().elements[0];
    let kind = call!(&mut vm, event, "java/nio/file/WatchEvent", "kind", "()Ljava/nio/file/WatchEvent$Kind;", &[]);
    assert_eq!(vm.text(kind).unwrap(), "ENTRY_DELETE");
}

#[test]
fn file_channel_transfer_map_lock_append_and_errors() {
    let mut vm = Vm::new(Classes::default(), Limits::default());
    let source_path = path(&mut vm, "config/source.txt");
    let target_path = path(&mut vm, "config/target.txt");
    call_static!(&mut vm, "java/nio/file/Files", "writeString", "(Ljava/nio/file/Path;Ljava/lang/CharSequence;[Ljava/nio/file/OpenOption;)Ljava/nio/file/Path;", &[source_path, string(&mut vm, "abcdefgh"), empty(&mut vm, "[Ljava/nio/file/OpenOption;")]);
    let read = option(&mut vm, "java/nio/file/StandardOpenOption", "READ");
    let write = option(&mut vm, "java/nio/file/StandardOpenOption", "WRITE");
    let create = option(&mut vm, "java/nio/file/StandardOpenOption", "CREATE");
    let truncate = option(&mut vm, "java/nio/file/StandardOpenOption", "TRUNCATE_EXISTING");
    let append = option(&mut vm, "java/nio/file/StandardOpenOption", "APPEND");
    let create_new = option(&mut vm, "java/nio/file/StandardOpenOption", "CREATE_NEW");
    let source_options = vm.sequence("[Ljava/nio/file/OpenOption;", &[read, write]).unwrap();
    let target_options = vm.sequence("[Ljava/nio/file/OpenOption;", &[write, create, truncate]).unwrap();
    let source = call_static!(&mut vm, "java/nio/channels/FileChannel", "open", "(Ljava/nio/file/Path;[Ljava/nio/file/OpenOption;)Ljava/nio/channels/FileChannel;", &[source_path, source_options]);
    let target = call_static!(&mut vm, "java/nio/channels/FileChannel", "open", "(Ljava/nio/file/Path;[Ljava/nio/file/OpenOption;)Ljava/nio/channels/FileChannel;", &[target_path, target_options]);
    assert_eq!(call!(&mut vm, source, "java/nio/channels/FileChannel", "transferTo", "(JJLjava/nio/channels/WritableByteChannel;)J", &[J(2), J(4), target]), J(4));
    assert_eq!(call!(&mut vm, target, "java/nio/channels/FileChannel", "position", "()J", &[]), J(4));
    assert_eq!(text_of!(&mut vm, call_static!(&mut vm, "java/nio/file/Files", "readString", "(Ljava/nio/file/Path;)Ljava/lang/String;", &[target_path])), "cdef");
    assert_eq!(call!(&mut vm, target, "java/nio/channels/FileChannel", "transferFrom", "(Ljava/nio/channels/ReadableByteChannel;JJ)J", &[source, J(4), J(2)]), J(2));
    assert_eq!(text_of!(&mut vm, call_static!(&mut vm, "java/nio/file/Files", "readString", "(Ljava/nio/file/Path;)Ljava/lang/String;", &[target_path])), "cdefab");
    assert_eq!(call!(&mut vm, source, "java/nio/channels/FileChannel", "position", "()J", &[]), J(2));

    let map_path = path(&mut vm, "config/map.txt");
    call_static!(&mut vm, "java/nio/file/Files", "writeString", "(Ljava/nio/file/Path;Ljava/lang/CharSequence;[Ljava/nio/file/OpenOption;)Ljava/nio/file/Path;", &[map_path, string(&mut vm, "hello"), empty(&mut vm, "[Ljava/nio/file/OpenOption;")]);
    let map_options = vm.sequence("[Ljava/nio/file/OpenOption;", &[read, write]).unwrap();
    let map_channel = call_static!(&mut vm, "java/nio/channels/FileChannel", "open", "(Ljava/nio/file/Path;[Ljava/nio/file/OpenOption;)Ljava/nio/channels/FileChannel;", &[map_path, map_options]);
    let read_write = option(&mut vm, "java/nio/channels/FileChannel$MapMode", "READ_WRITE");
    let read_only = option(&mut vm, "java/nio/channels/FileChannel$MapMode", "READ_ONLY");
    let private = option(&mut vm, "java/nio/channels/FileChannel$MapMode", "PRIVATE");
    let mapped = call!(&mut vm, map_channel, "java/nio/channels/FileChannel", "map", "(Ljava/nio/channels/FileChannel$MapMode;JJ)Ljava/nio/MappedByteBuffer;", &[read_write, J(0), J(5)]);
    call!(&mut vm, mapped, "java/nio/MappedByteBuffer", "put", "(IB)Ljava/nio/ByteBuffer;", &[I(0), I(i32::from(b'H'))]);
    call!(&mut vm, mapped, "java/nio/MappedByteBuffer", "force", "()Ljava/nio/MappedByteBuffer;", &[]);
    assert_eq!(text_of!(&mut vm, call_static!(&mut vm, "java/nio/file/Files", "readString", "(Ljava/nio/file/Path;)Ljava/lang/String;", &[map_path])), "Hello");
    assert_eq!(call!(&mut vm, mapped, "java/nio/MappedByteBuffer", "isLoaded", "()Z", &[]), I(1));
    assert_eq!(call!(&mut vm, mapped, "java/nio/MappedByteBuffer", "get", "(I)B", &[I(0)]), I(i32::from(b'H')));

    let read_only_options = vm.sequence("[Ljava/nio/file/OpenOption;", &[read]).unwrap();
    let read_only_channel = call_static!(&mut vm, "java/nio/channels/FileChannel", "open", "(Ljava/nio/file/Path;[Ljava/nio/file/OpenOption;)Ljava/nio/channels/FileChannel;", &[map_path, read_only_options]);
    let err = call_err!(&mut vm, read_only_channel, "java/nio/channels/FileChannel", "map", "(Ljava/nio/channels/FileChannel$MapMode;JJ)Ljava/nio/MappedByteBuffer;", &[read_write, J(0), J(5)]);
    assert_eq!(error_class(&vm, err), "java/nio/channels/NonWritableChannelException");
    let write_only_options = vm.sequence("[Ljava/nio/file/OpenOption;", &[write]).unwrap();
    let write_only_channel = call_static!(&mut vm, "java/nio/channels/FileChannel", "open", "(Ljava/nio/file/Path;[Ljava/nio/file/OpenOption;)Ljava/nio/channels/FileChannel;", &[map_path, write_only_options]);
    let err = call_err!(&mut vm, write_only_channel, "java/nio/channels/FileChannel", "map", "(Ljava/nio/channels/FileChannel$MapMode;JJ)Ljava/nio/MappedByteBuffer;", &[read_only, J(0), J(5)]);
    assert_eq!(error_class(&vm, err), "java/nio/channels/NonReadableChannelException");
    let mapped_ro = call!(&mut vm, map_channel, "java/nio/channels/FileChannel", "map", "(Ljava/nio/channels/FileChannel$MapMode;JJ)Ljava/nio/MappedByteBuffer;", &[read_only, J(0), J(5)]);
    assert_eq!(call!(&mut vm, mapped_ro, "java/nio/MappedByteBuffer", "get", "(I)B", &[I(0)]), I(i32::from(b'H')));
    let err = call_err!(&mut vm, mapped_ro, "java/nio/ByteBuffer", "put", "(IB)Ljava/nio/ByteBuffer;", &[I(0), I(1)]);
    assert_eq!(error_class(&vm, err), "java/nio/ReadOnlyBufferException");
    let mapped_private = call!(&mut vm, map_channel, "java/nio/channels/FileChannel", "map", "(Ljava/nio/channels/FileChannel$MapMode;JJ)Ljava/nio/MappedByteBuffer;", &[private, J(0), J(5)]);
    call!(&mut vm, mapped_private, "java/nio/ByteBuffer", "put", "(IB)Ljava/nio/ByteBuffer;", &[I(0), I(i32::from(b'J'))]);
    call!(&mut vm, mapped_private, "java/nio/MappedByteBuffer", "force", "()Ljava/nio/MappedByteBuffer;", &[]);
    assert_eq!(text_of!(&mut vm, call_static!(&mut vm, "java/nio/file/Files", "readString", "(Ljava/nio/file/Path;)Ljava/lang/String;", &[map_path])), "Hello");
    assert_eq!(call!(&mut vm, mapped_private, "java/nio/ByteBuffer", "get", "(I)B", &[I(0)]), I(i32::from(b'J')));

    let lock = call!(&mut vm, map_channel, "java/nio/channels/FileChannel", "tryLock", "()Ljava/nio/channels/FileLock;", &[]);
    assert_eq!(call!(&mut vm, lock, "java/nio/channels/FileLock", "isValid", "()Z", &[]), I(1));
    assert_eq!(call!(&mut vm, lock, "java/nio/channels/FileLock", "isShared", "()Z", &[]), I(0));
    assert_eq!(call!(&mut vm, lock, "java/nio/channels/FileLock", "position", "()J", &[]), J(0));
    assert_eq!(call!(&mut vm, lock, "java/nio/channels/FileLock", "size", "()J", &[]), J(i64::MAX));
    assert_eq!(call!(&mut vm, lock, "java/nio/channels/FileLock", "channel", "()Ljava/nio/channels/FileChannel;", &[]), map_channel);
    assert_eq!(call!(&mut vm, map_channel, "java/nio/channels/FileChannel", "tryLock", "()Ljava/nio/channels/FileLock;", &[]), Null);
    let err = call_err!(&mut vm, map_channel, "java/nio/channels/FileChannel", "lock", "()Ljava/nio/channels/FileLock;", &[]);
    assert_eq!(error_class(&vm, err), "java/nio/channels/OverlappingFileLockException");
    call!(&mut vm, lock, "java/nio/channels/FileLock", "release", "()V", &[]);
    assert_eq!(call!(&mut vm, lock, "java/nio/channels/FileLock", "isValid", "()Z", &[]), I(0));
    let shared = call!(&mut vm, map_channel, "java/nio/channels/FileChannel", "lock", "(JJZ)Ljava/nio/channels/FileLock;", &[J(0), J(5), I(1)]);
    assert_eq!(call!(&mut vm, shared, "java/nio/channels/FileLock", "isShared", "()Z", &[]), I(1));
    call!(&mut vm, map_channel, "java/nio/channels/FileChannel", "close", "()V", &[]);
    assert_eq!(call!(&mut vm, shared, "java/nio/channels/FileLock", "isValid", "()Z", &[]), I(0));

    let err = call_err!(&mut vm, read_only_channel, "java/nio/channels/FileChannel", "lock", "()Ljava/nio/channels/FileLock;", &[]);
    assert_eq!(error_class(&vm, err), "java/nio/channels/NonWritableChannelException");
    let shared_read = call!(&mut vm, read_only_channel, "java/nio/channels/FileChannel", "lock", "(JJZ)Ljava/nio/channels/FileLock;", &[J(0), J(5), I(1)]);
    call!(&mut vm, shared_read, "java/nio/channels/FileLock", "release", "()V", &[]);
    let err = call_err!(&mut vm, write_only_channel, "java/nio/channels/FileChannel", "lock", "(JJZ)Ljava/nio/channels/FileLock;", &[J(0), J(5), I(1)]);
    assert_eq!(error_class(&vm, err), "java/nio/channels/NonReadableChannelException");
    let exclusive_write = call!(&mut vm, write_only_channel, "java/nio/channels/FileChannel", "lock", "()Ljava/nio/channels/FileLock;", &[]);
    call!(&mut vm, exclusive_write, "java/nio/channels/FileLock", "release", "()V", &[]);

    let append_path = path(&mut vm, "config/append.txt");
    call_static!(&mut vm, "java/nio/file/Files", "writeString", "(Ljava/nio/file/Path;Ljava/lang/CharSequence;[Ljava/nio/file/OpenOption;)Ljava/nio/file/Path;", &[append_path, string(&mut vm, "A"), empty(&mut vm, "[Ljava/nio/file/OpenOption;")]);
    let append_options = vm.sequence("[Ljava/nio/file/OpenOption;", &[write, create, append]).unwrap();
    let append_channel = call_static!(&mut vm, "java/nio/channels/FileChannel", "open", "(Ljava/nio/file/Path;[Ljava/nio/file/OpenOption;)Ljava/nio/channels/FileChannel;", &[append_path, append_options]);
    let append_buffer = call_static!(&mut vm, "java/nio/ByteBuffer", "wrap", "([B)Ljava/nio/ByteBuffer;", &[bytes(&mut vm, b"BC")]);
    assert_eq!(call!(&mut vm, append_channel, "java/nio/channels/FileChannel", "write", "(Ljava/nio/ByteBuffer;)I", &[append_buffer]), I(2));
    assert_eq!(text_of!(&mut vm, call_static!(&mut vm, "java/nio/file/Files", "readString", "(Ljava/nio/file/Path;)Ljava/lang/String;", &[append_path])), "ABC");
    assert_eq!(call!(&mut vm, append_channel, "java/nio/channels/FileChannel", "position", "()J", &[]), J(3));

    let trunc_path = path(&mut vm, "config/trunc.txt");
    call_static!(&mut vm, "java/nio/file/Files", "writeString", "(Ljava/nio/file/Path;Ljava/lang/CharSequence;[Ljava/nio/file/OpenOption;)Ljava/nio/file/Path;", &[trunc_path, string(&mut vm, "abcdef"), empty(&mut vm, "[Ljava/nio/file/OpenOption;")]);
    let trunc_options = vm.sequence("[Ljava/nio/file/OpenOption;", &[read, write]).unwrap();
    let trunc_channel = call_static!(&mut vm, "java/nio/channels/FileChannel", "open", "(Ljava/nio/file/Path;[Ljava/nio/file/OpenOption;)Ljava/nio/channels/FileChannel;", &[trunc_path, trunc_options]);
    call!(&mut vm, trunc_channel, "java/nio/channels/FileChannel", "position", "(J)Ljava/nio/channels/FileChannel;", &[J(5)]);
    call!(&mut vm, trunc_channel, "java/nio/channels/FileChannel", "truncate", "(J)Ljava/nio/channels/FileChannel;", &[J(2)]);
    assert_eq!(call!(&mut vm, trunc_channel, "java/nio/channels/FileChannel", "position", "()J", &[]), J(2));
    assert_eq!(call!(&mut vm, trunc_channel, "java/nio/channels/FileChannel", "size", "()J", &[]), J(2));
    assert_eq!(text_of!(&mut vm, call_static!(&mut vm, "java/nio/file/Files", "readString", "(Ljava/nio/file/Path;)Ljava/lang/String;", &[trunc_path])), "ab");

    let missing = path(&mut vm, "config/missing.txt");
    let read_options = vm.sequence("[Ljava/nio/file/OpenOption;", &[read]).unwrap();
    let err = call_static_err!(&mut vm, "java/nio/channels/FileChannel", "open", "(Ljava/nio/file/Path;[Ljava/nio/file/OpenOption;)Ljava/nio/channels/FileChannel;", &[missing, read_options]);
    assert_eq!(error_class(&vm, err), "java/nio/file/NoSuchFileException");
    let create_new_options = vm.sequence("[Ljava/nio/file/OpenOption;", &[write, create_new]).unwrap();
    let err = call_static_err!(&mut vm, "java/nio/channels/FileChannel", "open", "(Ljava/nio/file/Path;[Ljava/nio/file/OpenOption;)Ljava/nio/channels/FileChannel;", &[map_path, create_new_options]);
    assert_eq!(error_class(&vm, err), "java/nio/file/FileAlreadyExistsException");

    let probe = call_static!(&mut vm, "java/nio/ByteBuffer", "allocate", "(I)Ljava/nio/ByteBuffer;", &[I(1)]);
    let err = call_err!(&mut vm, read_only_channel, "java/nio/channels/FileChannel", "write", "(Ljava/nio/ByteBuffer;)I", &[probe]);
    assert_eq!(error_class(&vm, err), "java/nio/channels/NonWritableChannelException");
    let err = call_err!(&mut vm, write_only_channel, "java/nio/channels/FileChannel", "read", "(Ljava/nio/ByteBuffer;)I", &[probe]);
    assert_eq!(error_class(&vm, err), "java/nio/channels/NonReadableChannelException");
    let err = call_err!(&mut vm, trunc_channel, "java/nio/channels/FileChannel", "position", "(J)Ljava/nio/channels/FileChannel;", &[J(-1)]);
    assert_eq!(error_class(&vm, err), "java/lang/IllegalArgumentException");
    let err = call_err!(&mut vm, trunc_channel, "java/nio/channels/FileChannel", "truncate", "(J)Ljava/nio/channels/FileChannel;", &[J(-1)]);
    assert_eq!(error_class(&vm, err), "java/lang/IllegalArgumentException");
    let err = call_err!(&mut vm, trunc_channel, "java/nio/channels/FileChannel", "read", "(Ljava/nio/ByteBuffer;J)I", &[probe, J(-1)]);
    assert_eq!(error_class(&vm, err), "java/lang/IllegalArgumentException");
    let err = call_err!(&mut vm, trunc_channel, "java/nio/channels/FileChannel", "write", "(Ljava/nio/ByteBuffer;J)I", &[probe, J(-1)]);
    assert_eq!(error_class(&vm, err), "java/lang/IllegalArgumentException");
    let err = call_err!(&mut vm, trunc_channel, "java/nio/channels/FileChannel", "transferTo", "(JJLjava/nio/channels/WritableByteChannel;)J", &[J(-1), J(1), target]);
    assert_eq!(error_class(&vm, err), "java/lang/IllegalArgumentException");
    let err = call_err!(&mut vm, trunc_channel, "java/nio/channels/FileChannel", "transferFrom", "(Ljava/nio/channels/ReadableByteChannel;JJ)J", &[source, J(-1), J(1)]);
    assert_eq!(error_class(&vm, err), "java/lang/IllegalArgumentException");
    let err = call_err!(&mut vm, trunc_channel, "java/nio/channels/FileChannel", "map", "(Ljava/nio/channels/FileChannel$MapMode;JJ)Ljava/nio/MappedByteBuffer;", &[read_only, J(-1), J(1)]);
    assert_eq!(error_class(&vm, err), "java/lang/IllegalArgumentException");
    let err = call_err!(&mut vm, trunc_channel, "java/nio/channels/FileChannel", "map", "(Ljava/nio/channels/FileChannel$MapMode;JJ)Ljava/nio/MappedByteBuffer;", &[read_only, J(0), J(-1)]);
    assert_eq!(error_class(&vm, err), "java/lang/IllegalArgumentException");
    let bad_mode = option(&mut vm, "java/nio/channels/FileChannel$MapMode", "BAD");
    let err = call_err!(&mut vm, trunc_channel, "java/nio/channels/FileChannel", "map", "(Ljava/nio/channels/FileChannel$MapMode;JJ)Ljava/nio/MappedByteBuffer;", &[bad_mode, J(0), J(1)]);
    assert_eq!(error_class(&vm, err), "java/lang/IllegalArgumentException");
    let err = call_err!(&mut vm, trunc_channel, "java/nio/channels/FileChannel", "lock", "(JJZ)Ljava/nio/channels/FileLock;", &[J(-1), J(1), I(0)]);
    assert_eq!(error_class(&vm, err), "java/lang/IllegalArgumentException");
    let err = call_err!(&mut vm, trunc_channel, "java/nio/channels/FileChannel", "lock", "(JJZ)Ljava/nio/channels/FileLock;", &[J(0), J(-1), I(0)]);
    assert_eq!(error_class(&vm, err), "java/lang/IllegalArgumentException");
    let non_file = vm.alloc("java/nio/channels/WritableByteChannel").unwrap();
    let err = call_err!(&mut vm, trunc_channel, "java/nio/channels/FileChannel", "transferTo", "(JJLjava/nio/channels/WritableByteChannel;)J", &[J(0), J(1), non_file]);
    assert_eq!(error_class(&vm, err), "java/lang/UnsupportedOperationException");
    let err = call_err!(&mut vm, trunc_channel, "java/nio/channels/FileChannel", "transferFrom", "(Ljava/nio/channels/ReadableByteChannel;JJ)J", &[non_file, J(0), J(1)]);
    assert_eq!(error_class(&vm, err), "java/lang/UnsupportedOperationException");
    let err = call_err!(&mut vm, trunc_channel, "java/nio/channels/FileChannel", "transferTo", "(JJLjava/nio/channels/WritableByteChannel;)J", &[J(0), J(1), trunc_channel]);
    assert_eq!(error_class(&vm, err), "java/lang/IllegalArgumentException");
    let err = call_err!(&mut vm, trunc_channel, "java/nio/channels/FileChannel", "transferFrom", "(Ljava/nio/channels/ReadableByteChannel;JJ)J", &[trunc_channel, J(0), J(1)]);
    assert_eq!(error_class(&vm, err), "java/lang/IllegalArgumentException");

    let closed = call_static!(&mut vm, "java/nio/channels/FileChannel", "open", "(Ljava/nio/file/Path;[Ljava/nio/file/OpenOption;)Ljava/nio/channels/FileChannel;", &[map_path, map_options]);
    call!(&mut vm, closed, "java/nio/channels/FileChannel", "close", "()V", &[]);
    for (name, desc, args) in [
        ("read", "(Ljava/nio/ByteBuffer;)I", vec![probe]),
        ("write", "(Ljava/nio/ByteBuffer;)I", vec![probe]),
        ("position", "()J", vec![]),
        ("size", "()J", vec![]),
        ("truncate", "(J)Ljava/nio/channels/FileChannel;", vec![J(0)]),
        ("force", "(Z)Ljava/nio/channels/FileChannel;", vec![I(1)]),
        ("transferTo", "(JJLjava/nio/channels/WritableByteChannel;)J", vec![J(0), J(1), target]),
        ("transferFrom", "(Ljava/nio/channels/ReadableByteChannel;JJ)J", vec![source, J(0), J(1)]),
        ("map", "(Ljava/nio/channels/FileChannel$MapMode;JJ)Ljava/nio/MappedByteBuffer;", vec![read_only, J(0), J(1)]),
        ("lock", "()Ljava/nio/channels/FileLock;", vec![]),
        ("tryLock", "()Ljava/nio/channels/FileLock;", vec![]),
    ] {
        let err = vm.call(&mut (), closed, &Method::new("java/nio/channels/FileChannel", name, desc), &args).unwrap_err();
        assert_eq!(error_class(&vm, err), "java/nio/channels/ClosedChannelException", "{name}");
    }
}

#[test]
fn path_byte_buffer_watch_and_file_helpers() {
    let mut vm = Vm::new(Classes::default(), Limits::default());
    let a_name = string(&mut vm, "a");
    let b_name = string(&mut vm, "b.txt");
    let more = vm.sequence("[Ljava/lang/String;", &[a_name, b_name]).unwrap();
    let p = call_static!(&mut vm, "java/nio/file/Path", "of", "(Ljava/lang/String;[Ljava/lang/String;)Ljava/nio/file/Path;", &[string(&mut vm, "config"), more]);
    assert_eq!(text_of!(&mut vm, p), "config/a/b.txt");
    let p2 = call_static!(&mut vm, "java/nio/file/Paths", "get", "(Ljava/lang/String;[Ljava/lang/String;)Ljava/nio/file/Path;", &[string(&mut vm, "config"), more]);
    assert_eq!(text_of!(&mut vm, p2), "config/a/b.txt");
    let fs = call_static!(&mut vm, "java/nio/file/FileSystems", "getDefault", "()Ljava/nio/file/FileSystem;", &[]);
    let p3 = call!(&mut vm, fs, "java/nio/file/FileSystem", "getPath", "(Ljava/lang/String;[Ljava/lang/String;)Ljava/nio/file/Path;", &[string(&mut vm, "config"), more]);
    assert_eq!(text_of!(&mut vm, p3), "config/a/b.txt");
    let root_uri = vm.intern("java/net/URI", "file:///").unwrap();
    let fs2 = call_static!(&mut vm, "java/nio/file/FileSystems", "getFileSystem", "(Ljava/net/URI;)Ljava/nio/file/FileSystem;", &[root_uri]);
    assert_eq!(vm.kind(fs2).unwrap(), "java/nio/file/FileSystem");

    let abs = path(&mut vm, "/config/a/b.txt");
    assert_eq!(call!(&mut vm, abs, "java/nio/file/Path", "isAbsolute", "()Z", &[]), I(1));
    assert_eq!(text_of!(&mut vm, call!(&mut vm, abs, "java/nio/file/Path", "getRoot", "()Ljava/nio/file/Path;", &[])), "/");
    assert_eq!(text_of!(&mut vm, call!(&mut vm, abs, "java/nio/file/Path", "getParent", "()Ljava/nio/file/Path;", &[])), "/config/a");
    assert_eq!(text_of!(&mut vm, call!(&mut vm, abs, "java/nio/file/Path", "getFileName", "()Ljava/nio/file/Path;", &[])), "b.txt");
    assert_eq!(call!(&mut vm, abs, "java/nio/file/Path", "getNameCount", "()I", &[]), I(3));
    assert_eq!(text_of!(&mut vm, call!(&mut vm, abs, "java/nio/file/Path", "getName", "(I)Ljava/nio/file/Path;", &[I(1)])), "a");
    assert_eq!(text_of!(&mut vm, call!(&mut vm, abs, "java/nio/file/Path", "subpath", "(II)Ljava/nio/file/Path;", &[I(1), I(3)])), "a/b.txt");
    assert_eq!(call!(&mut vm, abs, "java/nio/file/Path", "startsWith", "(Ljava/nio/file/Path;)Z", &[path(&mut vm, "/config")]), I(1));
    assert_eq!(call!(&mut vm, abs, "java/nio/file/Path", "endsWith", "(Ljava/nio/file/Path;)Z", &[path(&mut vm, "b.txt")]), I(1));
    assert_eq!(text_of!(&mut vm, call!(&mut vm, abs, "java/nio/file/Path", "resolve", "(Ljava/nio/file/Path;)Ljava/nio/file/Path;", &[path(&mut vm, "c.txt")])), "/config/a/b.txt/c.txt");
    assert_eq!(text_of!(&mut vm, call!(&mut vm, abs, "java/nio/file/Path", "resolve", "(Ljava/nio/file/Path;)Ljava/nio/file/Path;", &[path(&mut vm, "/x")])), "/x");
    assert_eq!(text_of!(&mut vm, call!(&mut vm, abs, "java/nio/file/Path", "resolveSibling", "(Ljava/nio/file/Path;)Ljava/nio/file/Path;", &[path(&mut vm, "c.txt")])), "/config/a/c.txt");
    let dotted = path(&mut vm, "/config/a/../b");
    assert_eq!(text_of!(&mut vm, call!(&mut vm, dotted, "java/nio/file/Path", "normalize", "()Ljava/nio/file/Path;", &[])), "/config/b");
    let base = path(&mut vm, "/config/a");
    assert_eq!(text_of!(&mut vm, call!(&mut vm, base, "java/nio/file/Path", "relativize", "(Ljava/nio/file/Path;)Ljava/nio/file/Path;", &[abs])), "b.txt");
    let relative = path(&mut vm, "config/a");
    assert_eq!(text_of!(&mut vm, call!(&mut vm, relative, "java/nio/file/Path", "toAbsolutePath", "()Ljava/nio/file/Path;", &[])), "/config/a");
    assert_eq!(text_of!(&mut vm, call!(&mut vm, relative, "java/nio/file/Path", "toRealPath", "()Ljava/nio/file/Path;", &[])), "/config/a");
    assert_eq!(text_of!(&mut vm, call!(&mut vm, abs, "java/nio/file/Path", "toUri", "()Ljava/net/URI;", &[])), "file:///config/a/b.txt");
    let file = call!(&mut vm, abs, "java/nio/file/Path", "toFile", "()Ljava/io/File;", &[]);
    assert_eq!(text_of!(&mut vm, call!(&mut vm, file, "java/io/File", "getPath", "()Ljava/lang/String;", &[])), "/config/a/b.txt");
    let iter = call!(&mut vm, abs, "java/nio/file/Path", "iterator", "()Ljava/util/Iterator;", &[]);
    assert_eq!(call!(&mut vm, iter, "java/util/Iterator", "hasNext", "()Z", &[]), I(1));
    assert_eq!(text_of!(&mut vm, call!(&mut vm, iter, "java/util/Iterator", "next", "()Ljava/lang/Object;", &[])), "config");
    assert_eq!(call!(&mut vm, abs, "java/nio/file/Path", "compareTo", "(Ljava/nio/file/Path;)I", &[path(&mut vm, "/config/a/b.txt")]), I(0));
    assert_eq!(call!(&mut vm, abs, "java/nio/file/Path", "equals", "(Ljava/lang/Object;)Z", &[path(&mut vm, "/config/a/b.txt")]), I(1));
    assert!(call!(&mut vm, abs, "java/nio/file/Path", "hashCode", "()I", &[]).int().unwrap() != 0);
    assert_eq!(text_of!(&mut vm, call!(&mut vm, abs, "java/nio/file/Path", "toString", "()Ljava/lang/String;", &[])), "/config/a/b.txt");

    let uri_text = string(&mut vm, "file:///config/uri.txt");
    let uri = vm.construct(&mut (), "java/net/URI", "(Ljava/lang/String;)V", &[uri_text]).unwrap();
    assert_eq!(text_of!(&mut vm, call!(&mut vm, uri, "java/net/URI", "toString", "()Ljava/lang/String;", &[])), "file:///config/uri.txt");
    assert_eq!(text_of!(&mut vm, call!(&mut vm, uri, "java/net/URI", "getScheme", "()Ljava/lang/String;", &[])), "file");
    assert_eq!(text_of!(&mut vm, call!(&mut vm, uri, "java/net/URI", "getPath", "()Ljava/lang/String;", &[])), "/config/uri.txt");
    let uri_path = call_static!(&mut vm, "java/nio/file/Path", "of", "(Ljava/net/URI;)Ljava/nio/file/Path;", &[uri]);
    assert_eq!(text_of!(&mut vm, uri_path), "/config/uri.txt");
    let uri_path2 = call_static!(&mut vm, "java/nio/file/Paths", "get", "(Ljava/net/URI;)Ljava/nio/file/Path;", &[uri]);
    assert_eq!(text_of!(&mut vm, uri_path2), "/config/uri.txt");
    let file_from_uri = vm.construct(&mut (), "java/io/File", "(Ljava/net/URI;)V", &[uri]).unwrap();
    assert_eq!(text_of!(&mut vm, call!(&mut vm, file_from_uri, "java/io/File", "getPath", "()Ljava/lang/String;", &[])), "/config/uri.txt");
    let provider = call!(&mut vm, fs, "java/nio/file/FileSystem", "provider", "()Ljava/nio/file/spi/FileSystemProvider;", &[]);
    assert_eq!(text_of!(&mut vm, call!(&mut vm, provider, "java/nio/file/spi/FileSystemProvider", "getScheme", "()Ljava/lang/String;", &[])), "file");
    let provider_path = call!(&mut vm, provider, "java/nio/file/spi/FileSystemProvider", "getPath", "(Ljava/net/URI;)Ljava/nio/file/Path;", &[uri]);
    assert_eq!(text_of!(&mut vm, provider_path), "/config/uri.txt");
    let provider_fs = call!(&mut vm, provider, "java/nio/file/spi/FileSystemProvider", "getFileSystem", "(Ljava/net/URI;)Ljava/nio/file/FileSystem;", &[uri]);
    assert_eq!(vm.kind(provider_fs).unwrap(), "java/nio/file/FileSystem");
    assert_eq!(text_of!(&mut vm, call!(&mut vm, provider, "java/nio/file/spi/FileSystemProvider", "toString", "()Ljava/lang/String;", &[])), "FileSystemProvider[file]");

    let b = call_static!(&mut vm, "java/nio/ByteBuffer", "allocate", "(I)Ljava/nio/ByteBuffer;", &[I(12)]);
    assert_eq!(call!(&mut vm, b, "java/nio/ByteBuffer", "capacity", "()I", &[]), I(12));
    assert_eq!(call!(&mut vm, b, "java/nio/ByteBuffer", "limit", "()I", &[]), I(12));
    assert_eq!(call!(&mut vm, b, "java/nio/ByteBuffer", "position", "()I", &[]), I(0));
    assert_eq!(call!(&mut vm, b, "java/nio/ByteBuffer", "remaining", "()I", &[]), I(12));
    assert_eq!(call!(&mut vm, b, "java/nio/ByteBuffer", "hasRemaining", "()Z", &[]), I(1));
    assert_eq!(call!(&mut vm, b, "java/nio/ByteBuffer", "isDirect", "()Z", &[]), I(0));
    assert_eq!(call!(&mut vm, b, "java/nio/ByteBuffer", "hasArray", "()Z", &[]), I(1));
    assert_eq!(call!(&mut vm, b, "java/nio/ByteBuffer", "arrayOffset", "()I", &[]), I(0));
    assert_eq!(call!(&mut vm, b, "java/nio/ByteBuffer", "isReadOnly", "()Z", &[]), I(0));
    assert_eq!(text_of!(&mut vm, call!(&mut vm, b, "java/nio/ByteBuffer", "order", "()Ljava/nio/ByteOrder;", &[])), "BIG_ENDIAN");
    let little = vm.intern("java/nio/ByteOrder", "LITTLE_ENDIAN").unwrap();
    call!(&mut vm, b, "java/nio/ByteBuffer", "order", "(Ljava/nio/ByteOrder;)Ljava/nio/ByteBuffer;", &[little]);
    assert_eq!(text_of!(&mut vm, call!(&mut vm, b, "java/nio/ByteBuffer", "order", "()Ljava/nio/ByteOrder;", &[])), "LITTLE_ENDIAN");
    assert_eq!(text_of!(&mut vm, call_static!(&mut vm, "java/nio/ByteOrder", "nativeOrder", "()Ljava/nio/ByteOrder;", &[])), "LITTLE_ENDIAN");
    assert_eq!(text_of!(&mut vm, call!(&mut vm, little, "java/nio/ByteOrder", "name", "()Ljava/lang/String;", &[])), "LITTLE_ENDIAN");
    assert_eq!(text_of!(&mut vm, call!(&mut vm, little, "java/nio/ByteOrder", "toString", "()Ljava/lang/String;", &[])), "LITTLE_ENDIAN");
    assert!(call!(&mut vm, little, "java/nio/ByteOrder", "hashCode", "()I", &[]).int().unwrap() != 0);
    call!(&mut vm, b, "java/nio/ByteBuffer", "order", "(Ljava/nio/ByteOrder;)Ljava/nio/ByteBuffer;", &[vm.intern("java/nio/ByteOrder", "BIG_ENDIAN").unwrap()]);
    call!(&mut vm, b, "java/nio/ByteBuffer", "putInt", "(I)Ljava/nio/ByteBuffer;", &[I(0x01020304)]);
    call!(&mut vm, b, "java/nio/ByteBuffer", "putLong", "(J)Ljava/nio/ByteBuffer;", &[J(0x0102030405060708)]);
    assert_eq!(call!(&mut vm, b, "java/nio/ByteBuffer", "position", "()I", &[]), I(12));
    call!(&mut vm, b, "java/nio/ByteBuffer", "flip", "()Ljava/nio/ByteBuffer;", &[]);
    assert_eq!(call!(&mut vm, b, "java/nio/ByteBuffer", "limit", "()I", &[]), I(12));
    assert_eq!(call!(&mut vm, b, "java/nio/ByteBuffer", "getInt", "()I", &[]), I(0x01020304));
    assert_eq!(call!(&mut vm, b, "java/nio/ByteBuffer", "getLong", "()J", &[]), J(0x0102030405060708));
    assert_eq!(call!(&mut vm, b, "java/nio/ByteBuffer", "remaining", "()I", &[]), I(0));
    call!(&mut vm, b, "java/nio/ByteBuffer", "rewind", "()Ljava/nio/ByteBuffer;", &[]);
    assert_eq!(call!(&mut vm, b, "java/nio/ByteBuffer", "getInt", "(I)I", &[I(0)]), I(0x01020304));
    call!(&mut vm, b, "java/nio/ByteBuffer", "mark", "()Ljava/nio/ByteBuffer;", &[]);
    call!(&mut vm, b, "java/nio/ByteBuffer", "position", "(I)Ljava/nio/ByteBuffer;", &[I(4)]);
    call!(&mut vm, b, "java/nio/ByteBuffer", "reset", "()Ljava/nio/ByteBuffer;", &[]);
    assert_eq!(call!(&mut vm, b, "java/nio/ByteBuffer", "position", "()I", &[]), I(0));

    call!(&mut vm, b, "java/nio/ByteBuffer", "clear", "()Ljava/nio/ByteBuffer;", &[]);
    call!(&mut vm, b, "java/nio/ByteBuffer", "put", "(B)Ljava/nio/ByteBuffer;", &[I(1)]);
    call!(&mut vm, b, "java/nio/ByteBuffer", "put", "([B)Ljava/nio/ByteBuffer;", &[bytes(&mut vm, &[2, 3])]);
    assert_eq!(call!(&mut vm, b, "java/nio/ByteBuffer", "position", "()I", &[]), I(3));
    call!(&mut vm, b, "java/nio/ByteBuffer", "flip", "()Ljava/nio/ByteBuffer;", &[]);
    let out = vm.sequence("[B", &[I(0), I(0), I(0)]).unwrap();
    call!(&mut vm, b, "java/nio/ByteBuffer", "get", "([B)Ljava/nio/ByteBuffer;", &[out]);
    assert_eq!(byte_values(&vm, out), vec![1, 2, 3]);
    let too_small = vm.sequence("[B", &[I(0)]).unwrap();
    let err = call_err!(&mut vm, b, "java/nio/ByteBuffer", "get", "([B)Ljava/nio/ByteBuffer;", &[too_small]);
    assert_eq!(error_class(&vm, err), "java/nio/BufferUnderflowException");
    let err = call_err!(&mut vm, b, "java/nio/ByteBuffer", "put", "(B)Ljava/nio/ByteBuffer;", &[I(1)]);
    assert_eq!(error_class(&vm, err), "java/nio/BufferOverflowException");

    call!(&mut vm, b, "java/nio/ByteBuffer", "clear", "()Ljava/nio/ByteBuffer;", &[]);
    call!(&mut vm, b, "java/nio/ByteBuffer", "put", "(B)Ljava/nio/ByteBuffer;", &[I(1)]);
    call!(&mut vm, b, "java/nio/ByteBuffer", "put", "(B)Ljava/nio/ByteBuffer;", &[I(2)]);
    call!(&mut vm, b, "java/nio/ByteBuffer", "put", "(B)Ljava/nio/ByteBuffer;", &[I(3)]);
    call!(&mut vm, b, "java/nio/ByteBuffer", "limit", "(I)Ljava/nio/ByteBuffer;", &[I(3)]);
    call!(&mut vm, b, "java/nio/ByteBuffer", "position", "(I)Ljava/nio/ByteBuffer;", &[I(1)]);
    call!(&mut vm, b, "java/nio/ByteBuffer", "compact", "()Ljava/nio/ByteBuffer;", &[]);
    assert_eq!(call!(&mut vm, b, "java/nio/ByteBuffer", "position", "()I", &[]), I(2));
    assert_eq!(call!(&mut vm, b, "java/nio/ByteBuffer", "limit", "()I", &[]), I(12));
    assert_eq!(call!(&mut vm, b, "java/nio/ByteBuffer", "get", "(I)B", &[I(0)]), I(2));
    assert_eq!(call!(&mut vm, b, "java/nio/ByteBuffer", "get", "(I)B", &[I(1)]), I(3));

    let ro = call!(&mut vm, b, "java/nio/ByteBuffer", "asReadOnlyBuffer", "()Ljava/nio/ByteBuffer;", &[]);
    assert_eq!(call!(&mut vm, ro, "java/nio/ByteBuffer", "isReadOnly", "()Z", &[]), I(1));
    assert_eq!(call!(&mut vm, ro, "java/nio/ByteBuffer", "hasArray", "()Z", &[]), I(0));
    assert_eq!(call!(&mut vm, ro, "java/nio/ByteBuffer", "get", "(I)B", &[I(0)]), I(2));
    for (name, desc, args) in [
        ("array", "()[B", vec![]),
        ("arrayOffset", "()I", vec![]),
        ("put", "(B)Ljava/nio/ByteBuffer;", vec![I(1)]),
        ("put", "(IB)Ljava/nio/ByteBuffer;", vec![I(0), I(1)]),
        ("putInt", "(II)Ljava/nio/ByteBuffer;", vec![I(0), I(1)]),
        ("compact", "()Ljava/nio/ByteBuffer;", vec![]),
    ] {
        let err = vm.call(&mut (), ro, &Method::new("java/nio/ByteBuffer", name, desc), &args).unwrap_err();
        assert_eq!(error_class(&vm, err), "java/nio/ReadOnlyBufferException", "{name}");
    }

    let dup = call!(&mut vm, b, "java/nio/ByteBuffer", "duplicate", "()Ljava/nio/ByteBuffer;", &[]);
    assert_eq!(call!(&mut vm, dup, "java/nio/ByteBuffer", "capacity", "()I", &[]), I(12));
    assert_eq!(call!(&mut vm, dup, "java/nio/ByteBuffer", "position", "()I", &[]), I(2));
    let slice = call!(&mut vm, b, "java/nio/ByteBuffer", "slice", "()Ljava/nio/ByteBuffer;", &[]);
    assert_eq!(call!(&mut vm, slice, "java/nio/ByteBuffer", "capacity", "()I", &[]), I(10));
    assert_eq!(call!(&mut vm, slice, "java/nio/ByteBuffer", "position", "()I", &[]), I(0));
    let slice2 = call!(&mut vm, b, "java/nio/ByteBuffer", "slice", "(II)Ljava/nio/ByteBuffer;", &[I(0), I(2)]);
    assert_eq!(call!(&mut vm, slice2, "java/nio/ByteBuffer", "capacity", "()I", &[]), I(2));
    assert_eq!(call!(&mut vm, slice2, "java/nio/ByteBuffer", "get", "(I)B", &[I(0)]), I(2));
    assert_eq!(call!(&mut vm, slice2, "java/nio/ByteBuffer", "get", "(I)B", &[I(1)]), I(3));

    let wrapped = call_static!(&mut vm, "java/nio/ByteBuffer", "wrap", "([BII)Ljava/nio/ByteBuffer;", &[bytes(&mut vm, b"abcdef"), I(1), I(3)]);
    assert_eq!(call!(&mut vm, wrapped, "java/nio/ByteBuffer", "capacity", "()I", &[]), I(3));
    assert_eq!(call!(&mut vm, wrapped, "java/nio/ByteBuffer", "get", "(I)B", &[I(0)]), I(i32::from(b'b')));
    assert_eq!(call!(&mut vm, wrapped, "java/nio/ByteBuffer", "get", "(I)B", &[I(2)]), I(i32::from(b'd')));
    let direct = call_static!(&mut vm, "java/nio/ByteBuffer", "allocateDirect", "(I)Ljava/nio/ByteBuffer;", &[I(2)]);
    assert_eq!(call!(&mut vm, direct, "java/nio/ByteBuffer", "isDirect", "()Z", &[]), I(0));

    let src = call_static!(&mut vm, "java/nio/ByteBuffer", "wrap", "([B)Ljava/nio/ByteBuffer;", &[bytes(&mut vm, b"xy")]);
    let dst = call_static!(&mut vm, "java/nio/ByteBuffer", "allocate", "(I)Ljava/nio/ByteBuffer;", &[I(2)]);
    call!(&mut vm, dst, "java/nio/ByteBuffer", "put", "(Ljava/nio/ByteBuffer;)Ljava/nio/ByteBuffer;", &[src]);
    assert_eq!(call!(&mut vm, dst, "java/nio/ByteBuffer", "position", "()I", &[]), I(2));
    assert_eq!(call!(&mut vm, src, "java/nio/ByteBuffer", "position", "()I", &[]), I(2));
    let err = call_err!(&mut vm, dst, "java/nio/ByteBuffer", "put", "(Ljava/nio/ByteBuffer;)Ljava/nio/ByteBuffer;", &[dst]);
    assert_eq!(error_class(&vm, err), "java/lang/IllegalArgumentException");
    let ro_dst = call!(&mut vm, dst, "java/nio/ByteBuffer", "asReadOnlyBuffer", "()Ljava/nio/ByteBuffer;", &[]);
    let src2 = call_static!(&mut vm, "java/nio/ByteBuffer", "wrap", "([B)Ljava/nio/ByteBuffer;", &[bytes(&mut vm, b"z")]);
    let err = call_err!(&mut vm, ro_dst, "java/nio/ByteBuffer", "put", "(Ljava/nio/ByteBuffer;)Ljava/nio/ByteBuffer;", &[src2]);
    assert_eq!(error_class(&vm, err), "java/nio/ReadOnlyBufferException");
    assert_eq!(call!(&mut vm, src2, "java/nio/ByteBuffer", "position", "()I", &[]), I(0));
    let src3 = call_static!(&mut vm, "java/nio/ByteBuffer", "wrap", "([B)Ljava/nio/ByteBuffer;", &[bytes(&mut vm, b"abc")]);
    let dst3 = call_static!(&mut vm, "java/nio/ByteBuffer", "allocate", "(I)Ljava/nio/ByteBuffer;", &[I(2)]);
    let err = call_err!(&mut vm, dst3, "java/nio/ByteBuffer", "put", "(Ljava/nio/ByteBuffer;)Ljava/nio/ByteBuffer;", &[src3]);
    assert_eq!(error_class(&vm, err), "java/nio/BufferOverflowException");
    assert_eq!(call!(&mut vm, src3, "java/nio/ByteBuffer", "position", "()I", &[]), I(0));
    assert_eq!(call!(&mut vm, dst3, "java/nio/ByteBuffer", "position", "()I", &[]), I(0));

    let absb = call_static!(&mut vm, "java/nio/ByteBuffer", "allocate", "(I)Ljava/nio/ByteBuffer;", &[I(8)]);
    call!(&mut vm, absb, "java/nio/ByteBuffer", "putInt", "(II)Ljava/nio/ByteBuffer;", &[I(0), I(0x01020304)]);
    assert_eq!(call!(&mut vm, absb, "java/nio/ByteBuffer", "getInt", "(I)I", &[I(0)]), I(0x01020304));
    call!(&mut vm, absb, "java/nio/ByteBuffer", "putShort", "(IS)Ljava/nio/ByteBuffer;", &[I(4), I(0x0506)]);
    assert_eq!(call!(&mut vm, absb, "java/nio/ByteBuffer", "getShort", "(I)S", &[I(4)]), I(0x0506));
    call!(&mut vm, absb, "java/nio/ByteBuffer", "putLong", "(IJ)Ljava/nio/ByteBuffer;", &[I(0), J(0x0102030405060708)]);
    assert_eq!(call!(&mut vm, absb, "java/nio/ByteBuffer", "getLong", "(I)J", &[I(0)]), J(0x0102030405060708));
    call!(&mut vm, absb, "java/nio/ByteBuffer", "putFloat", "(IF)Ljava/nio/ByteBuffer;", &[I(0), F(1.5)]);
    assert_eq!(call!(&mut vm, absb, "java/nio/ByteBuffer", "getFloat", "(I)F", &[I(0)]).float().unwrap(), 1.5);
    call!(&mut vm, absb, "java/nio/ByteBuffer", "putDouble", "(ID)Ljava/nio/ByteBuffer;", &[I(0), D(2.5)]);
    assert_eq!(call!(&mut vm, absb, "java/nio/ByteBuffer", "getDouble", "(I)D", &[I(0)]).double().unwrap(), 2.5);
    call!(&mut vm, absb, "java/nio/ByteBuffer", "putChar", "(IC)Ljava/nio/ByteBuffer;", &[I(0), I(65)]);
    assert_eq!(call!(&mut vm, absb, "java/nio/ByteBuffer", "getChar", "(I)C", &[I(0)]), I(65));
    call!(&mut vm, absb, "java/nio/ByteBuffer", "put", "(IB)Ljava/nio/ByteBuffer;", &[I(0), I(7)]);
    assert_eq!(call!(&mut vm, absb, "java/nio/ByteBuffer", "get", "(I)B", &[I(0)]), I(7));
    let err = call_err!(&mut vm, absb, "java/nio/ByteBuffer", "getInt", "(I)I", &[I(7)]);
    assert_eq!(error_class(&vm, err), "java/lang/IndexOutOfBoundsException");
    let err = call_err!(&mut vm, absb, "java/nio/ByteBuffer", "get", "(I)B", &[I(-1)]);
    assert_eq!(error_class(&vm, err), "java/lang/IndexOutOfBoundsException");

    let arr = bytes(&mut vm, b"abcdef");
    let dst4 = call_static!(&mut vm, "java/nio/ByteBuffer", "allocate", "(I)Ljava/nio/ByteBuffer;", &[I(4)]);
    call!(&mut vm, dst4, "java/nio/ByteBuffer", "put", "([BII)Ljava/nio/ByteBuffer;", &[arr, I(1), I(3)]);
    assert_eq!(call!(&mut vm, dst4, "java/nio/ByteBuffer", "position", "()I", &[]), I(3));
    call!(&mut vm, dst4, "java/nio/ByteBuffer", "flip", "()Ljava/nio/ByteBuffer;", &[]);
    let out4 = vm.sequence("[B", &[I(0), I(0), I(0), I(0), I(0)]).unwrap();
    call!(&mut vm, dst4, "java/nio/ByteBuffer", "get", "([BII)Ljava/nio/ByteBuffer;", &[out4, I(1), I(3)]);
    assert_eq!(byte_values(&vm, out4), vec![0, b'b', b'c', b'd', 0]);
    let xy = bytes(&mut vm, b"xy");
    let err = call_err!(&mut vm, dst4, "java/nio/ByteBuffer", "put", "([B)Ljava/nio/ByteBuffer;", &[xy]);
    assert_eq!(error_class(&vm, err), "java/nio/BufferOverflowException");
    assert_eq!(call!(&mut vm, dst4, "java/nio/ByteBuffer", "position", "()I", &[]), I(3));
    let err = call_err!(&mut vm, dst4, "java/nio/ByteBuffer", "get", "([B)Ljava/nio/ByteBuffer;", &[xy]);
    assert_eq!(error_class(&vm, err), "java/nio/BufferUnderflowException");
    assert_eq!(call!(&mut vm, dst4, "java/nio/ByteBuffer", "position", "()I", &[]), I(3));

    let e1 = call_static!(&mut vm, "java/nio/ByteBuffer", "wrap", "([B)Ljava/nio/ByteBuffer;", &[bytes(&mut vm, b"ab")]);
    let e2 = call_static!(&mut vm, "java/nio/ByteBuffer", "wrap", "([B)Ljava/nio/ByteBuffer;", &[bytes(&mut vm, b"ab")]);
    let e3 = call_static!(&mut vm, "java/nio/ByteBuffer", "wrap", "([B)Ljava/nio/ByteBuffer;", &[bytes(&mut vm, b"ac")]);
    assert_eq!(call!(&mut vm, e1, "java/nio/ByteBuffer", "equals", "(Ljava/lang/Object;)Z", &[e2]), I(1));
    assert_eq!(call!(&mut vm, e1, "java/nio/ByteBuffer", "compareTo", "(Ljava/nio/ByteBuffer;)I", &[e2]), I(0));
    assert!(call!(&mut vm, e1, "java/nio/ByteBuffer", "compareTo", "(Ljava/nio/ByteBuffer;)I", &[e3]).int().unwrap() < 0);
    assert_eq!(call!(&mut vm, e1, "java/nio/ByteBuffer", "hashCode", "()I", &[]), call!(&mut vm, e2, "java/nio/ByteBuffer", "hashCode", "()I", &[]));
    assert_eq!(text_of!(&mut vm, call!(&mut vm, e1, "java/nio/ByteBuffer", "toString", "()Ljava/lang/String;", &[])), "ab");
    let arr_copy = call!(&mut vm, e1, "java/nio/ByteBuffer", "array", "()[B", &[]);
    assert_eq!(byte_values(&vm, arr_copy), b"ab".to_vec());
    let err = call_err!(&mut vm, e1, "java/nio/ByteBuffer", "limit", "(I)Ljava/nio/ByteBuffer;", &[I(3)]);
    assert_eq!(error_class(&vm, err), "java/lang/IllegalArgumentException");
    let err = call_err!(&mut vm, e1, "java/nio/ByteBuffer", "position", "(I)Ljava/nio/ByteBuffer;", &[I(3)]);
    assert_eq!(error_class(&vm, err), "java/lang/IllegalArgumentException");
    let err = call_err!(&mut vm, e1, "java/nio/ByteBuffer", "limit", "(I)Ljava/nio/ByteBuffer;", &[I(-1)]);
    assert_eq!(error_class(&vm, err), "java/lang/IllegalArgumentException");
    let err = call_err!(&mut vm, e1, "java/nio/ByteBuffer", "position", "(I)Ljava/nio/ByteBuffer;", &[I(-1)]);
    assert_eq!(error_class(&vm, err), "java/lang/IllegalArgumentException");
    let fresh = call_static!(&mut vm, "java/nio/ByteBuffer", "allocate", "(I)Ljava/nio/ByteBuffer;", &[I(1)]);
    let err = call_err!(&mut vm, fresh, "java/nio/ByteBuffer", "reset", "()Ljava/nio/ByteBuffer;", &[]);
    assert_eq!(error_class(&vm, err), "java/nio/InvalidMarkException");
    let err = call_static_err!(&mut vm, "java/nio/ByteBuffer", "allocate", "(I)Ljava/nio/ByteBuffer;", &[I(-1)]);
    assert_eq!(error_class(&vm, err), "java/lang/IllegalArgumentException");
    let ab = bytes(&mut vm, b"ab");
    let err = call_static_err!(&mut vm, "java/nio/ByteBuffer", "wrap", "([BII)Ljava/nio/ByteBuffer;", &[ab, I(1), I(2)]);
    assert_eq!(error_class(&vm, err), "java/lang/IndexOutOfBoundsException");

    let watch_dir = path(&mut vm, "config/watch2");
    call_static!(&mut vm, "java/nio/file/Files", "createDirectories", "(Ljava/nio/file/Path;[Ljava/nio/file/attribute/FileAttribute;)Ljava/nio/file/Path;", &[watch_dir, empty(&mut vm, "[Ljava/nio/file/attribute/FileAttribute;")]);
    let existing = path(&mut vm, "config/watch2/existing.txt");
    call_static!(&mut vm, "java/nio/file/Files", "writeString", "(Ljava/nio/file/Path;Ljava/lang/CharSequence;[Ljava/nio/file/OpenOption;)Ljava/nio/file/Path;", &[existing, string(&mut vm, "old"), empty(&mut vm, "[Ljava/nio/file/OpenOption;")]);
    let service = call!(&mut vm, fs, "java/nio/file/FileSystem", "newWatchService", "()Ljava/nio/file/WatchService;", &[]);
    let create_kind = option(&mut vm, "java/nio/file/StandardWatchEventKinds", "ENTRY_CREATE");
    let modify_kind = option(&mut vm, "java/nio/file/StandardWatchEventKinds", "ENTRY_MODIFY");
    let delete_kind = option(&mut vm, "java/nio/file/StandardWatchEventKinds", "ENTRY_DELETE");
    let all_kinds = vm.sequence("[Ljava/nio/file/WatchEvent$Kind;", &[create_kind, modify_kind, delete_kind]).unwrap();
    let modifiers = vm.sequence("[Ljava/nio/file/WatchEvent$Modifier;", &[]).unwrap();
    let key = call!(&mut vm, watch_dir, "java/nio/file/Path", "register", "(Ljava/nio/file/WatchService;[Ljava/nio/file/WatchEvent$Kind;[Ljava/nio/file/WatchEvent$Modifier;)Ljava/nio/file/WatchKey;", &[service, all_kinds, modifiers]);
    assert_eq!(call!(&mut vm, service, "java/nio/file/WatchService", "poll", "()Ljava/nio/file/WatchKey;", &[]), Null);
    let file = path(&mut vm, "config/watch2/file.txt");
    call_static!(&mut vm, "java/nio/file/Files", "writeString", "(Ljava/nio/file/Path;Ljava/lang/CharSequence;[Ljava/nio/file/OpenOption;)Ljava/nio/file/Path;", &[file, string(&mut vm, "one"), empty(&mut vm, "[Ljava/nio/file/OpenOption;")]);
    let polled = call!(&mut vm, service, "java/nio/file/WatchService", "poll", "()Ljava/nio/file/WatchKey;", &[]);
    assert_eq!(polled, key);
    let events = call!(&mut vm, key, "java/nio/file/WatchKey", "pollEvents", "()Ljava/util/List;", &[]);
    let event = vm.obj(events).unwrap().elements[0];
    assert_eq!(text_of!(&mut vm, call!(&mut vm, event, "java/nio/file/WatchEvent", "kind", "()Ljava/nio/file/WatchEvent$Kind;", &[])), "ENTRY_CREATE");
    assert_eq!(text_of!(&mut vm, call!(&mut vm, event, "java/nio/file/WatchEvent", "context", "()Ljava/lang/Object;", &[])), "config/watch2/file.txt");
    assert_eq!(call!(&mut vm, event, "java/nio/file/WatchEvent", "count", "()I", &[]), I(1));
    assert!(text_of!(&mut vm, call!(&mut vm, event, "java/nio/file/WatchEvent", "toString", "()Ljava/lang/String;", &[])).contains("ENTRY_CREATE"));
    assert_eq!(call!(&mut vm, key, "java/nio/file/WatchKey", "reset", "()Z", &[]), I(1));
    assert_eq!(call!(&mut vm, key, "java/nio/file/WatchKey", "watchable", "()Ljava/nio/file/Watchable;", &[]), watch_dir);
    assert_eq!(call!(&mut vm, key, "java/nio/file/WatchKey", "isValid", "()Z", &[]), I(1));
    assert!(text_of!(&mut vm, call!(&mut vm, key, "java/nio/file/WatchKey", "toString", "()Ljava/lang/String;", &[])).contains("config/watch2"));
    call_static!(&mut vm, "java/nio/file/Files", "writeString", "(Ljava/nio/file/Path;Ljava/lang/CharSequence;[Ljava/nio/file/OpenOption;)Ljava/nio/file/Path;", &[file, string(&mut vm, "two"), empty(&mut vm, "[Ljava/nio/file/OpenOption;")]);
    let polled = call!(&mut vm, service, "java/nio/file/WatchService", "poll", "()Ljava/nio/file/WatchKey;", &[]);
    assert_eq!(polled, key);
    let events = call!(&mut vm, key, "java/nio/file/WatchKey", "pollEvents", "()Ljava/util/List;", &[]);
    let event = vm.obj(events).unwrap().elements[0];
    assert_eq!(text_of!(&mut vm, call!(&mut vm, event, "java/nio/file/WatchEvent", "kind", "()Ljava/nio/file/WatchEvent$Kind;", &[])), "ENTRY_MODIFY");
    call_static!(&mut vm, "java/nio/file/Files", "delete", "(Ljava/nio/file/Path;)V", &[file]);
    let polled = call!(&mut vm, service, "java/nio/file/WatchService", "poll", "()Ljava/nio/file/WatchKey;", &[]);
    assert_eq!(polled, key);
    let events = call!(&mut vm, key, "java/nio/file/WatchKey", "pollEvents", "()Ljava/util/List;", &[]);
    let event = vm.obj(events).unwrap().elements[0];
    assert_eq!(text_of!(&mut vm, call!(&mut vm, event, "java/nio/file/WatchEvent", "kind", "()Ljava/nio/file/WatchEvent$Kind;", &[])), "ENTRY_DELETE");
    assert_eq!(call!(&mut vm, service, "java/nio/file/WatchService", "poll", "()Ljava/nio/file/WatchKey;", &[]), Null);
    assert_eq!(call!(&mut vm, service, "java/nio/file/WatchService", "take", "()Ljava/nio/file/WatchKey;", &[]), Null);
    let time_unit = vm.intern("java/util/concurrent/TimeUnit", "MILLISECONDS").unwrap();
    assert_eq!(call!(&mut vm, service, "java/nio/file/WatchService", "poll", "(JLjava/util/concurrent/TimeUnit;)Ljava/nio/file/WatchKey;", &[J(1), time_unit]), Null);
    call!(&mut vm, key, "java/nio/file/WatchKey", "cancel", "()V", &[]);
    assert_eq!(call!(&mut vm, key, "java/nio/file/WatchKey", "isValid", "()Z", &[]), I(0));
    assert_eq!(call!(&mut vm, key, "java/nio/file/WatchKey", "reset", "()Z", &[]), I(0));
    let empty_events = call!(&mut vm, key, "java/nio/file/WatchKey", "pollEvents", "()Ljava/util/List;", &[]);
    assert_eq!(vm.obj(empty_events).unwrap().elements.len(), 0);

    let modify_dir = path(&mut vm, "config/watch3");
    call_static!(&mut vm, "java/nio/file/Files", "createDirectories", "(Ljava/nio/file/Path;[Ljava/nio/file/attribute/FileAttribute;)Ljava/nio/file/Path;", &[modify_dir, empty(&mut vm, "[Ljava/nio/file/attribute/FileAttribute;")]);
    let modify_only = vm.sequence("[Ljava/nio/file/WatchEvent$Kind;", &[modify_kind]).unwrap();
    let modify_key = call!(&mut vm, modify_dir, "java/nio/file/Path", "register", "(Ljava/nio/file/WatchService;[Ljava/nio/file/WatchEvent$Kind;[Ljava/nio/file/WatchEvent$Modifier;)Ljava/nio/file/WatchKey;", &[service, modify_only, modifiers]);
    let f3 = path(&mut vm, "config/watch3/f.txt");
    call_static!(&mut vm, "java/nio/file/Files", "writeString", "(Ljava/nio/file/Path;Ljava/lang/CharSequence;[Ljava/nio/file/OpenOption;)Ljava/nio/file/Path;", &[f3, string(&mut vm, "a"), empty(&mut vm, "[Ljava/nio/file/OpenOption;")]);
    assert_eq!(call!(&mut vm, service, "java/nio/file/WatchService", "poll", "()Ljava/nio/file/WatchKey;", &[]), Null);
    call_static!(&mut vm, "java/nio/file/Files", "writeString", "(Ljava/nio/file/Path;Ljava/lang/CharSequence;[Ljava/nio/file/OpenOption;)Ljava/nio/file/Path;", &[f3, string(&mut vm, "b"), empty(&mut vm, "[Ljava/nio/file/OpenOption;")]);
    let polled = call!(&mut vm, service, "java/nio/file/WatchService", "poll", "()Ljava/nio/file/WatchKey;", &[]);
    assert_eq!(polled, modify_key);
    let events = call!(&mut vm, modify_key, "java/nio/file/WatchKey", "pollEvents", "()Ljava/util/List;", &[]);
    let event = vm.obj(events).unwrap().elements[0];
    assert_eq!(text_of!(&mut vm, call!(&mut vm, event, "java/nio/file/WatchEvent", "kind", "()Ljava/nio/file/WatchEvent$Kind;", &[])), "ENTRY_MODIFY");
    call_static!(&mut vm, "java/nio/file/Files", "delete", "(Ljava/nio/file/Path;)V", &[f3]);
    assert_eq!(call!(&mut vm, service, "java/nio/file/WatchService", "poll", "()Ljava/nio/file/WatchKey;", &[]), Null);
    let err = call_err!(&mut vm, existing, "java/nio/file/Path", "register", "(Ljava/nio/file/WatchService;[Ljava/nio/file/WatchEvent$Kind;[Ljava/nio/file/WatchEvent$Modifier;)Ljava/nio/file/WatchKey;", &[service, all_kinds, modifiers]);
    assert_eq!(error_class(&vm, err), "java/nio/file/NotDirectoryException");
    call!(&mut vm, service, "java/nio/file/WatchService", "close", "()V", &[]);
    assert_eq!(call!(&mut vm, modify_key, "java/nio/file/WatchKey", "isValid", "()Z", &[]), I(0));
    assert_eq!(text_of!(&mut vm, call!(&mut vm, service, "java/nio/file/WatchService", "toString", "()Ljava/lang/String;", &[])), "WatchService[closed]");
    let err = call_err!(&mut vm, watch_dir, "java/nio/file/Path", "register", "(Ljava/nio/file/WatchService;[Ljava/nio/file/WatchEvent$Kind;[Ljava/nio/file/WatchEvent$Modifier;)Ljava/nio/file/WatchKey;", &[service, all_kinds, modifiers]);
    assert_eq!(error_class(&vm, err), "java/nio/file/ClosedWatchServiceException");
    let err = call_err!(&mut vm, service, "java/nio/file/WatchService", "poll", "()Ljava/nio/file/WatchKey;", &[]);
    assert_eq!(error_class(&vm, err), "java/nio/file/ClosedWatchServiceException");
    let err = call_err!(&mut vm, service, "java/nio/file/WatchService", "take", "()Ljava/nio/file/WatchKey;", &[]);
    assert_eq!(error_class(&vm, err), "java/nio/file/ClosedWatchServiceException");

    let file_text = string(&mut vm, "config/filehelper.txt");
    let file = vm.construct(&mut (), "java/io/File", "(Ljava/lang/String;)V", &[file_text]).unwrap();
    assert_eq!(text_of!(&mut vm, call!(&mut vm, file, "java/io/File", "getPath", "()Ljava/lang/String;", &[])), "config/filehelper.txt");
    assert_eq!(text_of!(&mut vm, call!(&mut vm, file, "java/io/File", "toString", "()Ljava/lang/String;", &[])), "config/filehelper.txt");
    assert_eq!(text_of!(&mut vm, call!(&mut vm, file, "java/io/File", "getAbsolutePath", "()Ljava/lang/String;", &[])), "/config/filehelper.txt");
    assert_eq!(text_of!(&mut vm, call!(&mut vm, file, "java/io/File", "getCanonicalPath", "()Ljava/lang/String;", &[])), "/config/filehelper.txt");
    assert_eq!(call!(&mut vm, file, "java/io/File", "isAbsolute", "()Z", &[]), I(0));
    assert_eq!(text_of!(&mut vm, call!(&mut vm, file, "java/io/File", "getName", "()Ljava/lang/String;", &[])), "filehelper.txt");
    assert_eq!(text_of!(&mut vm, call!(&mut vm, file, "java/io/File", "getParent", "()Ljava/lang/String;", &[])), "config");
    let parent_file = call!(&mut vm, file, "java/io/File", "getParentFile", "()Ljava/io/File;", &[]);
    assert_eq!(text_of!(&mut vm, call!(&mut vm, parent_file, "java/io/File", "getPath", "()Ljava/lang/String;", &[])), "config");
    let abs_file = call!(&mut vm, file, "java/io/File", "getAbsoluteFile", "()Ljava/io/File;", &[]);
    assert_eq!(text_of!(&mut vm, call!(&mut vm, abs_file, "java/io/File", "getPath", "()Ljava/lang/String;", &[])), "/config/filehelper.txt");
    let canon_file = call!(&mut vm, file, "java/io/File", "getCanonicalFile", "()Ljava/io/File;", &[]);
    assert_eq!(text_of!(&mut vm, call!(&mut vm, canon_file, "java/io/File", "getPath", "()Ljava/lang/String;", &[])), "/config/filehelper.txt");
    assert_eq!(call!(&mut vm, file, "java/io/File", "exists", "()Z", &[]), I(0));
    assert_eq!(call!(&mut vm, file, "java/io/File", "createNewFile", "()Z", &[]), I(1));
    assert_eq!(call!(&mut vm, file, "java/io/File", "createNewFile", "()Z", &[]), I(0));
    assert_eq!(call!(&mut vm, file, "java/io/File", "exists", "()Z", &[]), I(1));
    assert_eq!(call!(&mut vm, file, "java/io/File", "isFile", "()Z", &[]), I(1));
    assert_eq!(call!(&mut vm, file, "java/io/File", "isDirectory", "()Z", &[]), I(0));
    assert_eq!(call!(&mut vm, file, "java/io/File", "length", "()J", &[]), J(0));
    assert_eq!(call!(&mut vm, file, "java/io/File", "canRead", "()Z", &[]), I(1));
    assert_eq!(call!(&mut vm, file, "java/io/File", "canWrite", "()Z", &[]), I(1));
    assert_eq!(call!(&mut vm, file, "java/io/File", "canExecute", "()Z", &[]), I(0));
    assert_eq!(call!(&mut vm, file, "java/io/File", "setReadable", "(Z)Z", &[I(1)]), I(1));
    assert_eq!(call!(&mut vm, file, "java/io/File", "setWritable", "(Z)Z", &[I(1)]), I(1));
    assert_eq!(call!(&mut vm, file, "java/io/File", "setExecutable", "(Z)Z", &[I(1)]), I(1));
    assert_eq!(call!(&mut vm, file, "java/io/File", "canExecute", "()Z", &[]), I(1));
    assert_eq!(call!(&mut vm, file, "java/io/File", "setReadOnly", "()Z", &[]), I(1));
    assert_eq!(call!(&mut vm, file, "java/io/File", "canWrite", "()Z", &[]), I(0));
    assert_eq!(call!(&mut vm, file, "java/io/File", "setWritable", "(Z)Z", &[I(1)]), I(1));
    assert_eq!(call!(&mut vm, file, "java/io/File", "setLastModified", "(J)Z", &[J(1234567890000)]), I(1));
    assert_eq!(call!(&mut vm, file, "java/io/File", "lastModified", "()J", &[]), J(1234567890000));
    assert_eq!(call!(&mut vm, file, "java/io/File", "isHidden", "()Z", &[]), I(0));
    assert!(call!(&mut vm, file, "java/io/File", "getFreeSpace", "()J", &[]).long().unwrap() > 0);
    assert!(call!(&mut vm, file, "java/io/File", "getTotalSpace", "()J", &[]).long().unwrap() > 0);
    assert!(call!(&mut vm, file, "java/io/File", "getUsableSpace", "()J", &[]).long().unwrap() > 0);
    let to_uri = call!(&mut vm, file, "java/io/File", "toURI", "()Ljava/net/URI;", &[]);
    assert_eq!(text_of!(&mut vm, call!(&mut vm, to_uri, "java/net/URI", "toString", "()Ljava/lang/String;", &[])), "file:///config/filehelper.txt");
    let to_url = call!(&mut vm, file, "java/io/File", "toURL", "()Ljava/net/URL;", &[]);
    assert_eq!(text_of!(&mut vm, call!(&mut vm, to_url, "java/net/URL", "toString", "()Ljava/lang/String;", &[])), "file:///config/filehelper.txt");
    let dir_file_text = string(&mut vm, "config/filehelper-dir");
    let dir_file = vm.construct(&mut (), "java/io/File", "(Ljava/lang/String;)V", &[dir_file_text]).unwrap();
    assert_eq!(call!(&mut vm, dir_file, "java/io/File", "mkdir", "()Z", &[]), I(1));
    assert_eq!(call!(&mut vm, dir_file, "java/io/File", "mkdir", "()Z", &[]), I(0));
    let nested_file_text = string(&mut vm, "config/filehelper-nested/a/b");
    let nested_file = vm.construct(&mut (), "java/io/File", "(Ljava/lang/String;)V", &[nested_file_text]).unwrap();
    assert_eq!(call!(&mut vm, nested_file, "java/io/File", "mkdirs", "()Z", &[]), I(1));
    assert_eq!(call!(&mut vm, nested_file, "java/io/File", "mkdirs", "()Z", &[]), I(0));
    let list_dir_text = string(&mut vm, "config/filehelper-list");
    let list_dir = vm.construct(&mut (), "java/io/File", "(Ljava/lang/String;)V", &[list_dir_text]).unwrap();
    assert_eq!(call!(&mut vm, list_dir, "java/io/File", "mkdir", "()Z", &[]), I(1));
    call_static!(&mut vm, "java/nio/file/Files", "writeString", "(Ljava/nio/file/Path;Ljava/lang/CharSequence;[Ljava/nio/file/OpenOption;)Ljava/nio/file/Path;", &[path(&mut vm, "config/filehelper-list/a.txt"), string(&mut vm, "a"), empty(&mut vm, "[Ljava/nio/file/OpenOption;")]);
    call_static!(&mut vm, "java/nio/file/Files", "writeString", "(Ljava/nio/file/Path;Ljava/lang/CharSequence;[Ljava/nio/file/OpenOption;)Ljava/nio/file/Path;", &[path(&mut vm, "config/filehelper-list/b.txt"), string(&mut vm, "b"), empty(&mut vm, "[Ljava/nio/file/OpenOption;")]);
    let names = call!(&mut vm, list_dir, "java/io/File", "list", "()[Ljava/lang/String;", &[]);
    assert_eq!(vm.obj(names).unwrap().elements.len(), 2);
    let files = call!(&mut vm, list_dir, "java/io/File", "listFiles", "()[Ljava/io/File;", &[]);
    assert_eq!(vm.obj(files).unwrap().elements.len(), 2);
    assert_eq!(call!(&mut vm, file, "java/io/File", "list", "()[Ljava/lang/String;", &[]), Null);
    assert_eq!(call!(&mut vm, file, "java/io/File", "listFiles", "()[Ljava/io/File;", &[]), Null);
    let rename_target_text = string(&mut vm, "config/filehelper-renamed.txt");
    let rename_target = vm.construct(&mut (), "java/io/File", "(Ljava/lang/String;)V", &[rename_target_text]).unwrap();
    assert_eq!(call!(&mut vm, file, "java/io/File", "renameTo", "(Ljava/io/File;)Z", &[rename_target]), I(1));
    assert_eq!(call!(&mut vm, file, "java/io/File", "exists", "()Z", &[]), I(0));
    assert_eq!(call!(&mut vm, rename_target, "java/io/File", "exists", "()Z", &[]), I(1));
    assert_eq!(call!(&mut vm, rename_target, "java/io/File", "delete", "()Z", &[]), I(1));
    assert_eq!(call!(&mut vm, rename_target, "java/io/File", "delete", "()Z", &[]), I(0));
    call!(&mut vm, rename_target, "java/io/File", "deleteOnExit", "()V", &[]);
    let same_text = string(&mut vm, "config/filehelper.txt");
    let same = vm.construct(&mut (), "java/io/File", "(Ljava/lang/String;)V", &[same_text]).unwrap();
    assert_eq!(call!(&mut vm, file, "java/io/File", "equals", "(Ljava/lang/Object;)Z", &[same]), I(1));
    assert_eq!(call!(&mut vm, file, "java/io/File", "compareTo", "(Ljava/io/File;)I", &[same]), I(0));
    assert!(call!(&mut vm, file, "java/io/File", "hashCode", "()I", &[]).int().unwrap() != 0);
    let parent_text = string(&mut vm, "config");
    let parent = vm.construct(&mut (), "java/io/File", "(Ljava/lang/String;)V", &[parent_text]).unwrap();
    let child_text = string(&mut vm, "child.txt");
    let child = vm.construct(&mut (), "java/io/File", "(Ljava/io/File;Ljava/lang/String;)V", &[parent, child_text]).unwrap();
    assert_eq!(text_of!(&mut vm, call!(&mut vm, child, "java/io/File", "getPath", "()Ljava/lang/String;", &[])), "config/child.txt");
    assert_eq!(call!(&mut vm, parent, "java/io/File", "getParent", "()Ljava/lang/String;", &[]), Null);
    assert_eq!(call!(&mut vm, parent, "java/io/File", "getParentFile", "()Ljava/io/File;", &[]), Null);
    let file_uri = vm.construct(&mut (), "java/io/File", "(Ljava/net/URI;)V", &[uri]).unwrap();
    assert_eq!(text_of!(&mut vm, call!(&mut vm, file_uri, "java/io/File", "getPath", "()Ljava/lang/String;", &[])), "/config/uri.txt");
}

struct AcceptAll;

impl Bindings for AcceptAll {
    fn call(
        &mut self,
        _vm: &mut Vm,
        m: &Method,
        _receiver: Option<hzr_java_runtime::Value>,
        _args: &[hzr_java_runtime::Value],
    ) -> hzr_java_runtime::Result<Option<hzr_java_runtime::Value>> {
        if m.name == "test" {
            Ok(Some(I(1)))
        } else {
            Ok(None)
        }
    }
}

#[test]
fn files_buffered_writer_channels_streams_and_error_semantics() {
    let mut vm = Vm::new(Classes::default(), Limits::default());
    let config_dir = path(&mut vm, "config");
    call_static!(&mut vm, "java/nio/file/Files", "createDirectories", "(Ljava/nio/file/Path;[Ljava/nio/file/attribute/FileAttribute;)Ljava/nio/file/Path;", &[config_dir, empty(&mut vm, "[Ljava/nio/file/attribute/FileAttribute;")]);
    let writer_path = path(&mut vm, "config/bw.txt");
    let writer = call_static!(&mut vm, "java/nio/file/Files", "newBufferedWriter", "(Ljava/nio/file/Path;[Ljava/nio/file/OpenOption;)Ljava/io/BufferedWriter;", &[writer_path, empty(&mut vm, "[Ljava/nio/file/OpenOption;")]);
    call!(&mut vm, writer, "java/io/Writer", "write", "(Ljava/lang/String;)V", &[string(&mut vm, "hello")]);
    call!(&mut vm, writer, "java/io/Writer", "flush", "()V", &[]);
    call!(&mut vm, writer, "java/io/Writer", "write", "(Ljava/lang/String;)V", &[string(&mut vm, " world")]);
    call!(&mut vm, writer, "java/io/Writer", "close", "()V", &[]);
    assert_eq!(text_of!(&mut vm, call_static!(&mut vm, "java/nio/file/Files", "readString", "(Ljava/nio/file/Path;)Ljava/lang/String;", &[writer_path])), "hello world");

    let append_path = path(&mut vm, "config/bw-append.txt");
    call_static!(&mut vm, "java/nio/file/Files", "writeString", "(Ljava/nio/file/Path;Ljava/lang/CharSequence;[Ljava/nio/file/OpenOption;)Ljava/nio/file/Path;", &[append_path, string(&mut vm, "A"), empty(&mut vm, "[Ljava/nio/file/OpenOption;")]);
    let append = option(&mut vm, "java/nio/file/StandardOpenOption", "APPEND");
    let create = option(&mut vm, "java/nio/file/StandardOpenOption", "CREATE");
    let write = option(&mut vm, "java/nio/file/StandardOpenOption", "WRITE");
    let truncate = option(&mut vm, "java/nio/file/StandardOpenOption", "TRUNCATE_EXISTING");
    let create_new = option(&mut vm, "java/nio/file/StandardOpenOption", "CREATE_NEW");
    let append_options = vm.sequence("[Ljava/nio/file/OpenOption;", &[append, create]).unwrap();
    let writer = call_static!(&mut vm, "java/nio/file/Files", "newBufferedWriter", "(Ljava/nio/file/Path;[Ljava/nio/file/OpenOption;)Ljava/io/BufferedWriter;", &[append_path, append_options]);
    call!(&mut vm, writer, "java/io/Writer", "write", "(Ljava/lang/String;)V", &[string(&mut vm, "B")]);
    call!(&mut vm, writer, "java/io/Writer", "flush", "()V", &[]);
    call!(&mut vm, writer, "java/io/Writer", "write", "(Ljava/lang/String;)V", &[string(&mut vm, "C")]);
    call!(&mut vm, writer, "java/io/Writer", "close", "()V", &[]);
    assert_eq!(text_of!(&mut vm, call_static!(&mut vm, "java/nio/file/Files", "readString", "(Ljava/nio/file/Path;)Ljava/lang/String;", &[append_path])), "ABC");

    let write_path = path(&mut vm, "config/bw-write.txt");
    call_static!(&mut vm, "java/nio/file/Files", "writeString", "(Ljava/nio/file/Path;Ljava/lang/CharSequence;[Ljava/nio/file/OpenOption;)Ljava/nio/file/Path;", &[write_path, string(&mut vm, "abcdef"), empty(&mut vm, "[Ljava/nio/file/OpenOption;")]);
    let write_options = vm.sequence("[Ljava/nio/file/OpenOption;", &[write]).unwrap();
    let writer = call_static!(&mut vm, "java/nio/file/Files", "newBufferedWriter", "(Ljava/nio/file/Path;[Ljava/nio/file/OpenOption;)Ljava/io/BufferedWriter;", &[write_path, write_options]);
    call!(&mut vm, writer, "java/io/Writer", "write", "(Ljava/lang/String;)V", &[string(&mut vm, "XY")]);
    call!(&mut vm, writer, "java/io/Writer", "close", "()V", &[]);
    assert_eq!(text_of!(&mut vm, call_static!(&mut vm, "java/nio/file/Files", "readString", "(Ljava/nio/file/Path;)Ljava/lang/String;", &[write_path])), "XYcdef");

    let truncate_options = vm.sequence("[Ljava/nio/file/OpenOption;", &[write, truncate]).unwrap();
    let writer = call_static!(&mut vm, "java/nio/file/Files", "newBufferedWriter", "(Ljava/nio/file/Path;[Ljava/nio/file/OpenOption;)Ljava/io/BufferedWriter;", &[write_path, truncate_options]);
    call!(&mut vm, writer, "java/io/Writer", "write", "(Ljava/lang/String;)V", &[string(&mut vm, "XY")]);
    call!(&mut vm, writer, "java/io/Writer", "close", "()V", &[]);
    assert_eq!(text_of!(&mut vm, call_static!(&mut vm, "java/nio/file/Files", "readString", "(Ljava/nio/file/Path;)Ljava/lang/String;", &[write_path])), "XY");

    let create_new_options = vm.sequence("[Ljava/nio/file/OpenOption;", &[write, create_new]).unwrap();
    let err = call_static_err!(&mut vm, "java/nio/file/Files", "newBufferedWriter", "(Ljava/nio/file/Path;[Ljava/nio/file/OpenOption;)Ljava/io/BufferedWriter;", &[write_path, create_new_options]);
    assert_eq!(error_class(&vm, err), "java/nio/file/FileAlreadyExistsException");
    let missing = path(&mut vm, "config/bw-missing.txt");
    let err = call_static_err!(&mut vm, "java/nio/file/Files", "newBufferedWriter", "(Ljava/nio/file/Path;[Ljava/nio/file/OpenOption;)Ljava/io/BufferedWriter;", &[missing, write_options]);
    assert_eq!(error_class(&vm, err), "java/nio/file/NoSuchFileException");
    let create_options = vm.sequence("[Ljava/nio/file/OpenOption;", &[write, create]).unwrap();
    let writer = call_static!(&mut vm, "java/nio/file/Files", "newBufferedWriter", "(Ljava/nio/file/Path;[Ljava/nio/file/OpenOption;)Ljava/io/BufferedWriter;", &[missing, create_options]);
    call!(&mut vm, writer, "java/io/Writer", "write", "(Ljava/lang/String;)V", &[string(&mut vm, "new")]);
    call!(&mut vm, writer, "java/io/Writer", "close", "()V", &[]);
    assert_eq!(text_of!(&mut vm, call_static!(&mut vm, "java/nio/file/Files", "readString", "(Ljava/nio/file/Path;)Ljava/lang/String;", &[missing])), "new");

    let reader_path = path(&mut vm, "config/br.txt");
    call_static!(&mut vm, "java/nio/file/Files", "writeString", "(Ljava/nio/file/Path;Ljava/lang/CharSequence;[Ljava/nio/file/OpenOption;)Ljava/nio/file/Path;", &[reader_path, string(&mut vm, "line1\nline2\n"), empty(&mut vm, "[Ljava/nio/file/OpenOption;")]);
    let charset = vm.intern("java/nio/charset/Charset", "UTF-8").unwrap();
    let reader = call_static!(&mut vm, "java/nio/file/Files", "newBufferedReader", "(Ljava/nio/file/Path;Ljava/nio/charset/Charset;)Ljava/io/BufferedReader;", &[reader_path, charset]);
    assert_eq!(text_of!(&mut vm, call!(&mut vm, reader, "java/io/BufferedReader", "readLine", "()Ljava/lang/String;", &[])), "line1");
    assert_eq!(text_of!(&mut vm, call!(&mut vm, reader, "java/io/BufferedReader", "readLine", "()Ljava/lang/String;", &[])), "line2");
    assert_eq!(call!(&mut vm, reader, "java/io/BufferedReader", "readLine", "()Ljava/lang/String;", &[]), Null);
    assert_eq!(call!(&mut vm, reader, "java/io/BufferedReader", "read", "()I", &[]), I(-1));
    assert_eq!(call!(&mut vm, reader, "java/io/BufferedReader", "ready", "()Z", &[]), I(1));
    call!(&mut vm, reader, "java/io/Reader", "close", "()V", &[]);
    let reader = call_static!(&mut vm, "java/nio/file/Files", "newBufferedReader", "(Ljava/nio/file/Path;Ljava/nio/charset/Charset;)Ljava/io/BufferedReader;", &[reader_path, charset]);
    let lines = call!(&mut vm, reader, "java/io/BufferedReader", "lines", "()Ljava/util/stream/Stream;", &[]);
    let line_list = call!(&mut vm, lines, "java/util/stream/Stream", "toList", "()Ljava/util/List;", &[]);
    assert_eq!(vm.obj(line_list).unwrap().elements.len(), 2);
    call!(&mut vm, lines, "java/util/stream/Stream", "close", "()V", &[]);
    let err = call_static_err!(&mut vm, "java/nio/file/Files", "newBufferedReader", "(Ljava/nio/file/Path;Ljava/nio/charset/Charset;)Ljava/io/BufferedReader;", &[path(&mut vm, "config/br-missing.txt"), charset]);
    assert_eq!(error_class(&vm, err), "java/nio/file/NoSuchFileException");

    let channel_path = path(&mut vm, "config/nbc.txt");
    let read = read_option(&mut vm);
    let channel_options = vm.sequence("[Ljava/nio/file/OpenOption;", &[read, write, create, truncate]).unwrap();
    let channel = call_static!(&mut vm, "java/nio/file/Files", "newByteChannel", "(Ljava/nio/file/Path;Ljava/util/Set;[Ljava/nio/file/attribute/FileAttribute;)Ljava/nio/channels/SeekableByteChannel;", &[channel_path, channel_options, empty(&mut vm, "[Ljava/nio/file/attribute/FileAttribute;")]);
    let buffer = call_static!(&mut vm, "java/nio/ByteBuffer", "wrap", "([B)Ljava/nio/ByteBuffer;", &[bytes(&mut vm, b"hi")]);
    assert_eq!(call!(&mut vm, channel, "java/nio/channels/WritableByteChannel", "write", "(Ljava/nio/ByteBuffer;)I", &[buffer]), I(2));
    assert_eq!(call!(&mut vm, channel, "java/nio/channels/SeekableByteChannel", "position", "(J)Ljava/nio/channels/SeekableByteChannel;", &[J(0)]), channel);
    assert_eq!(call!(&mut vm, channel, "java/nio/channels/SeekableByteChannel", "size", "()J", &[]), J(2));
    let read_buffer = call_static!(&mut vm, "java/nio/ByteBuffer", "allocate", "(I)Ljava/nio/ByteBuffer;", &[I(2)]);
    assert_eq!(call!(&mut vm, channel, "java/nio/channels/ReadableByteChannel", "read", "(Ljava/nio/ByteBuffer;)I", &[read_buffer]), I(2));
    call!(&mut vm, read_buffer, "java/nio/ByteBuffer", "flip", "()Ljava/nio/ByteBuffer;", &[]);
    assert_eq!(call!(&mut vm, read_buffer, "java/nio/ByteBuffer", "get", "()B", &[]), I(i32::from(b'h')));
    assert_eq!(call!(&mut vm, read_buffer, "java/nio/ByteBuffer", "get", "()B", &[]), I(i32::from(b'i')));
    assert_eq!(call!(&mut vm, channel, "java/nio/channels/Channel", "isOpen", "()Z", &[]), I(1));
    call!(&mut vm, channel, "java/nio/channels/ByteChannel", "close", "()V", &[]);
    assert_eq!(call!(&mut vm, channel, "java/nio/channels/Channel", "isOpen", "()Z", &[]), I(0));
    let err = call_static_err!(&mut vm, "java/nio/file/Files", "newByteChannel", "(Ljava/nio/file/Path;Ljava/util/Set;[Ljava/nio/file/attribute/FileAttribute;)Ljava/nio/channels/SeekableByteChannel;", &[channel_path, create_new_options, empty(&mut vm, "[Ljava/nio/file/attribute/FileAttribute;")]);
    assert_eq!(error_class(&vm, err), "java/nio/file/FileAlreadyExistsException");

    let input_path = path(&mut vm, "config/input.txt");
    call_static!(&mut vm, "java/nio/file/Files", "writeString", "(Ljava/nio/file/Path;Ljava/lang/CharSequence;[Ljava/nio/file/OpenOption;)Ljava/nio/file/Path;", &[input_path, string(&mut vm, "abcdef"), empty(&mut vm, "[Ljava/nio/file/OpenOption;")]);
    let input = call_static!(&mut vm, "java/nio/file/Files", "newInputStream", "(Ljava/nio/file/Path;[Ljava/nio/file/OpenOption;)Ljava/io/InputStream;", &[input_path, empty(&mut vm, "[Ljava/nio/file/OpenOption;")]);
    assert_eq!(call!(&mut vm, input, "java/io/InputStream", "read", "()I", &[]), I(i32::from(b'a')));
    let two = vm.sequence("[B", &[I(0), I(0)]).unwrap();
    assert_eq!(call!(&mut vm, input, "java/io/InputStream", "read", "([B)I", &[two]), I(2));
    assert_eq!(byte_values(&vm, two), b"bc".to_vec());
    let three = vm.sequence("[B", &[I(0), I(0), I(0)]).unwrap();
    assert_eq!(call!(&mut vm, input, "java/io/InputStream", "read", "([BII)I", &[three, I(1), I(2)]), I(2));
    assert_eq!(byte_values(&vm, three), vec![0, b'd', b'e']);
    assert_eq!(call!(&mut vm, input, "java/io/InputStream", "skip", "(J)J", &[J(1)]), J(1));
    assert_eq!(call!(&mut vm, input, "java/io/InputStream", "available", "()I", &[]), I(0));
    assert_eq!(call!(&mut vm, input, "java/io/InputStream", "read", "()I", &[]), I(-1));
    let rest = call!(&mut vm, input, "java/io/InputStream", "readAllBytes", "()[B", &[]);
    assert_eq!(byte_values(&vm, rest), Vec::<u8>::new());
    call!(&mut vm, input, "java/io/InputStream", "close", "()V", &[]);
    let err = call_err!(&mut vm, input, "java/io/InputStream", "read", "()I", &[]);
    assert_eq!(error_class(&vm, err), "java/io/IOException");
    let err = call_static_err!(&mut vm, "java/nio/file/Files", "newInputStream", "(Ljava/nio/file/Path;[Ljava/nio/file/OpenOption;)Ljava/io/InputStream;", &[path(&mut vm, "config/input-missing.txt"), empty(&mut vm, "[Ljava/nio/file/OpenOption;")]);
    assert_eq!(error_class(&vm, err), "java/nio/file/NoSuchFileException");

    let output_path = path(&mut vm, "config/output.txt");
    let output = call_static!(&mut vm, "java/nio/file/Files", "newOutputStream", "(Ljava/nio/file/Path;[Ljava/nio/file/OpenOption;)Ljava/io/OutputStream;", &[output_path, empty(&mut vm, "[Ljava/nio/file/OpenOption;")]);
    call!(&mut vm, output, "java/io/OutputStream", "write", "(I)V", &[I(i32::from(b'A'))]);
    call!(&mut vm, output, "java/io/OutputStream", "write", "([B)V", &[bytes(&mut vm, b"BC")]);
    call!(&mut vm, output, "java/io/OutputStream", "write", "([BII)V", &[bytes(&mut vm, b"xyz"), I(1), I(2)]);
    call!(&mut vm, output, "java/io/OutputStream", "flush", "()V", &[]);
    call!(&mut vm, output, "java/io/OutputStream", "close", "()V", &[]);
    assert_eq!(text_of!(&mut vm, call_static!(&mut vm, "java/nio/file/Files", "readString", "(Ljava/nio/file/Path;)Ljava/lang/String;", &[output_path])), "ABCyz");
    let err = call_err!(&mut vm, output, "java/io/OutputStream", "write", "(I)V", &[I(65)]);
    assert_eq!(error_class(&vm, err), "java/io/IOException");
    let err = call_err!(&mut vm, output, "java/io/OutputStream", "flush", "()V", &[]);
    assert_eq!(error_class(&vm, err), "java/io/IOException");
    let err = call_static_err!(&mut vm, "java/nio/file/Files", "newOutputStream", "(Ljava/nio/file/Path;[Ljava/nio/file/OpenOption;)Ljava/io/OutputStream;", &[path(&mut vm, "config/output-missing.txt"), write_options]);
    assert_eq!(error_class(&vm, err), "java/nio/file/NoSuchFileException");

    let dir = path(&mut vm, "config/streams");
    call_static!(&mut vm, "java/nio/file/Files", "createDirectories", "(Ljava/nio/file/Path;[Ljava/nio/file/attribute/FileAttribute;)Ljava/nio/file/Path;", &[dir, empty(&mut vm, "[Ljava/nio/file/attribute/FileAttribute;")]);
    let a = path(&mut vm, "config/streams/a.txt");
    let b = path(&mut vm, "config/streams/b.txt");
    let sub = path(&mut vm, "config/streams/sub");
    let c = path(&mut vm, "config/streams/sub/c.txt");
    call_static!(&mut vm, "java/nio/file/Files", "writeString", "(Ljava/nio/file/Path;Ljava/lang/CharSequence;[Ljava/nio/file/OpenOption;)Ljava/nio/file/Path;", &[a, string(&mut vm, "one\ntwo\n"), empty(&mut vm, "[Ljava/nio/file/OpenOption;")]);
    call_static!(&mut vm, "java/nio/file/Files", "writeString", "(Ljava/nio/file/Path;Ljava/lang/CharSequence;[Ljava/nio/file/OpenOption;)Ljava/nio/file/Path;", &[b, string(&mut vm, "three"), empty(&mut vm, "[Ljava/nio/file/OpenOption;")]);
    call_static!(&mut vm, "java/nio/file/Files", "createDirectories", "(Ljava/nio/file/Path;[Ljava/nio/file/attribute/FileAttribute;)Ljava/nio/file/Path;", &[sub, empty(&mut vm, "[Ljava/nio/file/attribute/FileAttribute;")]);
    call_static!(&mut vm, "java/nio/file/Files", "writeString", "(Ljava/nio/file/Path;Ljava/lang/CharSequence;[Ljava/nio/file/OpenOption;)Ljava/nio/file/Path;", &[c, string(&mut vm, "four"), empty(&mut vm, "[Ljava/nio/file/OpenOption;")]);
    let list = call_static!(&mut vm, "java/nio/file/Files", "list", "(Ljava/nio/file/Path;)Ljava/util/stream/Stream;", &[dir]);
    let listed = call!(&mut vm, list, "java/util/stream/Stream", "toList", "()Ljava/util/List;", &[]);
    assert_eq!(vm.obj(listed).unwrap().elements.len(), 3);
    call!(&mut vm, list, "java/util/stream/Stream", "close", "()V", &[]);
    let stream = call_static!(&mut vm, "java/nio/file/Files", "newDirectoryStream", "(Ljava/nio/file/Path;)Ljava/nio/file/DirectoryStream;", &[dir]);
    let iterator = call!(&mut vm, stream, "java/nio/file/DirectoryStream", "iterator", "()Ljava/util/Iterator;", &[]);
    assert_eq!(call!(&mut vm, iterator, "java/util/Iterator", "hasNext", "()Z", &[]), I(1));
    let first = call!(&mut vm, iterator, "java/util/Iterator", "next", "()Ljava/lang/Object;", &[]);
    assert!(vm.text(first).unwrap().starts_with("config/streams/"));
    call!(&mut vm, stream, "java/nio/file/DirectoryStream", "close", "()V", &[]);
    let lines = call_static!(&mut vm, "java/nio/file/Files", "lines", "(Ljava/nio/file/Path;)Ljava/util/stream/Stream;", &[a]);
    let line_list = call!(&mut vm, lines, "java/util/stream/Stream", "toList", "()Ljava/util/List;", &[]);
    assert_eq!(vm.obj(line_list).unwrap().elements.len(), 2);
    let all_lines = call_static!(&mut vm, "java/nio/file/Files", "readAllLines", "(Ljava/nio/file/Path;)Ljava/util/List;", &[a]);
    assert_eq!(vm.obj(all_lines).unwrap().elements.len(), 2);
    assert_eq!(call_static!(&mut vm, "java/nio/file/Files", "mismatch", "(Ljava/nio/file/Path;Ljava/nio/file/Path;)J", &[a, a]), J(-1));
    assert_eq!(call_static!(&mut vm, "java/nio/file/Files", "mismatch", "(Ljava/nio/file/Path;Ljava/nio/file/Path;)J", &[a, b]), J(0));
    assert_eq!(call_static!(&mut vm, "java/nio/file/Files", "probeContentType", "(Ljava/nio/file/Path;)Ljava/lang/String;", &[a]), Null);
    let walk = call_static!(&mut vm, "java/nio/file/Files", "walk", "(Ljava/nio/file/Path;[Ljava/nio/file/FileVisitOption;)Ljava/util/stream/Stream;", &[dir, empty(&mut vm, "[Ljava/nio/file/FileVisitOption;")]);
    let walked = call!(&mut vm, walk, "java/util/stream/Stream", "toList", "()Ljava/util/List;", &[]);
    assert_eq!(vm.obj(walked).unwrap().elements.len(), 5);
    let walk1 = call_static!(&mut vm, "java/nio/file/Files", "walk", "(Ljava/nio/file/Path;I[Ljava/nio/file/FileVisitOption;)Ljava/util/stream/Stream;", &[dir, I(1), empty(&mut vm, "[Ljava/nio/file/FileVisitOption;")]);
    let walked1 = call!(&mut vm, walk1, "java/util/stream/Stream", "toList", "()Ljava/util/List;", &[]);
    assert_eq!(vm.obj(walked1).unwrap().elements.len(), 4);
    let matcher = vm.alloc("java/util/function/BiPredicate").unwrap();
    let visit_options = empty(&mut vm, "[Ljava/nio/file/FileVisitOption;");
    let found = vm.call_static(&mut AcceptAll, &Method::new("java/nio/file/Files", "find", "(Ljava/nio/file/Path;ILjava/util/function/BiPredicate;[Ljava/nio/file/FileVisitOption;)Ljava/util/stream/Stream;"), &[dir, I(2), matcher, visit_options]).unwrap();
    let found_list = call!(&mut vm, found, "java/util/stream/Stream", "toList", "()Ljava/util/List;", &[]);
    assert_eq!(vm.obj(found_list).unwrap().elements.len(), 5);
    let err = call_static_err!(&mut vm, "java/nio/file/Files", "walk", "(Ljava/nio/file/Path;[Ljava/nio/file/FileVisitOption;)Ljava/util/stream/Stream;", &[path(&mut vm, "config/no-walk"), empty(&mut vm, "[Ljava/nio/file/FileVisitOption;")]);
    assert_eq!(error_class(&vm, err), "java/nio/file/NoSuchFileException");
    let err = call_static_err!(&mut vm, "java/nio/file/Files", "find", "(Ljava/nio/file/Path;ILjava/util/function/BiPredicate;[Ljava/nio/file/FileVisitOption;)Ljava/util/stream/Stream;", &[path(&mut vm, "config/no-find"), I(1), matcher, empty(&mut vm, "[Ljava/nio/file/FileVisitOption;")]);
    assert_eq!(error_class(&vm, err), "java/nio/file/NoSuchFileException");
    let err = call_static_err!(&mut vm, "java/nio/file/Files", "walk", "(Ljava/nio/file/Path;I[Ljava/nio/file/FileVisitOption;)Ljava/util/stream/Stream;", &[dir, I(-1), empty(&mut vm, "[Ljava/nio/file/FileVisitOption;")]);
    assert_eq!(error_class(&vm, err), "java/lang/IllegalArgumentException");
    let err = call_static_err!(&mut vm, "java/nio/file/Files", "find", "(Ljava/nio/file/Path;ILjava/util/function/BiPredicate;[Ljava/nio/file/FileVisitOption;)Ljava/util/stream/Stream;", &[dir, I(-1), matcher, empty(&mut vm, "[Ljava/nio/file/FileVisitOption;")]);
    assert_eq!(error_class(&vm, err), "java/lang/IllegalArgumentException");
    let err = call_static_err!(&mut vm, "java/nio/file/Files", "list", "(Ljava/nio/file/Path;)Ljava/util/stream/Stream;", &[a]);
    assert_eq!(error_class(&vm, err), "java/nio/file/NotDirectoryException");
    let err = call_static_err!(&mut vm, "java/nio/file/Files", "list", "(Ljava/nio/file/Path;)Ljava/util/stream/Stream;", &[path(&mut vm, "config/no-list")]);
    assert_eq!(error_class(&vm, err), "java/nio/file/NoSuchFileException");
    let err = call_static_err!(&mut vm, "java/nio/file/Files", "newDirectoryStream", "(Ljava/nio/file/Path;)Ljava/nio/file/DirectoryStream;", &[a]);
    assert_eq!(error_class(&vm, err), "java/nio/file/NotDirectoryException");
    let err = call_static_err!(&mut vm, "java/nio/file/Files", "lines", "(Ljava/nio/file/Path;)Ljava/util/stream/Stream;", &[path(&mut vm, "config/no-lines")]);
    assert_eq!(error_class(&vm, err), "java/nio/file/NoSuchFileException");
    let err = call_static_err!(&mut vm, "java/nio/file/Files", "mismatch", "(Ljava/nio/file/Path;Ljava/nio/file/Path;)J", &[a, path(&mut vm, "config/no-mismatch")]);
    assert_eq!(error_class(&vm, err), "java/nio/file/NoSuchFileException");

    let copy_source = path(&mut vm, "config/copy-source.txt");
    let copy_target = path(&mut vm, "config/copy-target.txt");
    call_static!(&mut vm, "java/nio/file/Files", "writeString", "(Ljava/nio/file/Path;Ljava/lang/CharSequence;[Ljava/nio/file/OpenOption;)Ljava/nio/file/Path;", &[copy_source, string(&mut vm, "copy"), empty(&mut vm, "[Ljava/nio/file/OpenOption;")]);
    call_static!(&mut vm, "java/nio/file/Files", "copy", "(Ljava/nio/file/Path;Ljava/nio/file/Path;[Ljava/nio/file/CopyOption;)Ljava/nio/file/Path;", &[copy_source, copy_target, empty(&mut vm, "[Ljava/nio/file/CopyOption;")]);
    assert_eq!(text_of!(&mut vm, call_static!(&mut vm, "java/nio/file/Files", "readString", "(Ljava/nio/file/Path;)Ljava/lang/String;", &[copy_target])), "copy");
    let err = call_static_err!(&mut vm, "java/nio/file/Files", "copy", "(Ljava/nio/file/Path;Ljava/nio/file/Path;[Ljava/nio/file/CopyOption;)Ljava/nio/file/Path;", &[copy_source, copy_target, empty(&mut vm, "[Ljava/nio/file/CopyOption;")]);
    assert_eq!(error_class(&vm, err), "java/nio/file/FileAlreadyExistsException");
    let replace = option(&mut vm, "java/nio/file/StandardCopyOption", "REPLACE_EXISTING");
    let replace_options = vm.sequence("[Ljava/nio/file/CopyOption;", &[replace]).unwrap();
    call_static!(&mut vm, "java/nio/file/Files", "writeString", "(Ljava/nio/file/Path;Ljava/lang/CharSequence;[Ljava/nio/file/OpenOption;)Ljava/nio/file/Path;", &[copy_source, string(&mut vm, "new"), empty(&mut vm, "[Ljava/nio/file/OpenOption;")]);
    call_static!(&mut vm, "java/nio/file/Files", "copy", "(Ljava/nio/file/Path;Ljava/nio/file/Path;[Ljava/nio/file/CopyOption;)Ljava/nio/file/Path;", &[copy_source, copy_target, replace_options]);
    assert_eq!(text_of!(&mut vm, call_static!(&mut vm, "java/nio/file/Files", "readString", "(Ljava/nio/file/Path;)Ljava/lang/String;", &[copy_target])), "new");
    let err = call_static_err!(&mut vm, "java/nio/file/Files", "move", "(Ljava/nio/file/Path;Ljava/nio/file/Path;[Ljava/nio/file/CopyOption;)Ljava/nio/file/Path;", &[copy_source, copy_target, empty(&mut vm, "[Ljava/nio/file/CopyOption;")]);
    assert_eq!(error_class(&vm, err), "java/nio/file/FileAlreadyExistsException");
    call_static!(&mut vm, "java/nio/file/Files", "move", "(Ljava/nio/file/Path;Ljava/nio/file/Path;[Ljava/nio/file/CopyOption;)Ljava/nio/file/Path;", &[copy_source, copy_target, replace_options]);
    assert_eq!(call_static!(&mut vm, "java/nio/file/Files", "exists", "(Ljava/nio/file/Path;[Ljava/nio/file/LinkOption;)Z", &[copy_source, empty(&mut vm, "[Ljava/nio/file/LinkOption;")]), I(0));
    assert_eq!(text_of!(&mut vm, call_static!(&mut vm, "java/nio/file/Files", "readString", "(Ljava/nio/file/Path;)Ljava/lang/String;", &[copy_target])), "new");

    let empty_dir = path(&mut vm, "config/empty-dir");
    call_static!(&mut vm, "java/nio/file/Files", "createDirectory", "(Ljava/nio/file/Path;[Ljava/nio/file/attribute/FileAttribute;)Ljava/nio/file/Path;", &[empty_dir, empty(&mut vm, "[Ljava/nio/file/attribute/FileAttribute;")]);
    let err = call_static_err!(&mut vm, "java/nio/file/Files", "delete", "(Ljava/nio/file/Path;)V", &[dir]);
    assert_eq!(error_class(&vm, err), "java/nio/file/DirectoryNotEmptyException");
    call_static!(&mut vm, "java/nio/file/Files", "delete", "(Ljava/nio/file/Path;)V", &[empty_dir]);
    assert_eq!(call_static!(&mut vm, "java/nio/file/Files", "exists", "(Ljava/nio/file/Path;[Ljava/nio/file/LinkOption;)Z", &[empty_dir, empty(&mut vm, "[Ljava/nio/file/LinkOption;")]), I(0));
    let err = call_static_err!(&mut vm, "java/nio/file/Files", "delete", "(Ljava/nio/file/Path;)V", &[empty_dir]);
    assert_eq!(error_class(&vm, err), "java/nio/file/NoSuchFileException");
    assert_eq!(call_static!(&mut vm, "java/nio/file/Files", "deleteIfExists", "(Ljava/nio/file/Path;)Z", &[empty_dir]), I(0));
    assert_eq!(call_static!(&mut vm, "java/nio/file/Files", "notExists", "(Ljava/nio/file/Path;[Ljava/nio/file/LinkOption;)Z", &[empty_dir, empty(&mut vm, "[Ljava/nio/file/LinkOption;")]), I(1));
    assert_eq!(call_static!(&mut vm, "java/nio/file/Files", "isDirectory", "(Ljava/nio/file/Path;[Ljava/nio/file/LinkOption;)Z", &[empty_dir, empty(&mut vm, "[Ljava/nio/file/LinkOption;")]), I(0));
    assert_eq!(call_static!(&mut vm, "java/nio/file/Files", "isRegularFile", "(Ljava/nio/file/Path;[Ljava/nio/file/LinkOption;)Z", &[empty_dir, empty(&mut vm, "[Ljava/nio/file/LinkOption;")]), I(0));
    assert_eq!(call_static!(&mut vm, "java/nio/file/Files", "isSymbolicLink", "(Ljava/nio/file/Path;)Z", &[empty_dir]), I(0));
    assert_eq!(call_static!(&mut vm, "java/nio/file/Files", "isReadable", "(Ljava/nio/file/Path;)Z", &[empty_dir]), I(0));
    assert_eq!(call_static!(&mut vm, "java/nio/file/Files", "isWritable", "(Ljava/nio/file/Path;)Z", &[empty_dir]), I(0));
    assert_eq!(call_static!(&mut vm, "java/nio/file/Files", "isExecutable", "(Ljava/nio/file/Path;)Z", &[empty_dir]), I(0));
    assert_eq!(call_static!(&mut vm, "java/nio/file/Files", "isHidden", "(Ljava/nio/file/Path;)Z", &[empty_dir]), I(0));
    let err = call_static_err!(&mut vm, "java/nio/file/Files", "size", "(Ljava/nio/file/Path;)J", &[empty_dir]);
    assert_eq!(error_class(&vm, err), "java/nio/file/NoSuchFileException");
    let err = call_static_err!(&mut vm, "java/nio/file/Files", "getLastModifiedTime", "(Ljava/nio/file/Path;[Ljava/nio/file/LinkOption;)Ljava/nio/file/attribute/FileTime;", &[empty_dir, empty(&mut vm, "[Ljava/nio/file/LinkOption;")]);
    assert_eq!(error_class(&vm, err), "java/nio/file/NoSuchFileException");
    let err = call_static_err!(&mut vm, "java/nio/file/Files", "getOwner", "(Ljava/nio/file/Path;[Ljava/nio/file/LinkOption;)Ljava/nio/file/attribute/UserPrincipal;", &[empty_dir, empty(&mut vm, "[Ljava/nio/file/LinkOption;")]);
    assert_eq!(error_class(&vm, err), "java/nio/file/NoSuchFileException");
    let err = call_static_err!(&mut vm, "java/nio/file/Files", "getPosixFilePermissions", "(Ljava/nio/file/Path;[Ljava/nio/file/LinkOption;)Ljava/util/Set;", &[empty_dir, empty(&mut vm, "[Ljava/nio/file/LinkOption;")]);
    assert_eq!(error_class(&vm, err), "java/nio/file/NoSuchFileException");
    let err = call_static_err!(&mut vm, "java/nio/file/Files", "isSameFile", "(Ljava/nio/file/Path;Ljava/nio/file/Path;)Z", &[empty_dir, a]);
    assert_eq!(error_class(&vm, err), "java/nio/file/NoSuchFileException");
    let err = call_static_err!(&mut vm, "java/nio/file/Files", "getFileStore", "(Ljava/nio/file/Path;)Ljava/nio/file/FileStore;", &[empty_dir]);
    assert_eq!(error_class(&vm, err), "java/nio/file/NoSuchFileException");
    let err = call_static_err!(&mut vm, "java/nio/file/Files", "getAttribute", "(Ljava/nio/file/Path;Ljava/lang/String;[Ljava/nio/file/LinkOption;)Ljava/lang/Object;", &[a, string(&mut vm, "bogus:value"), empty(&mut vm, "[Ljava/nio/file/LinkOption;")]);
    assert_eq!(error_class(&vm, err), "java/lang/IllegalArgumentException");
    let err = call_static_err!(&mut vm, "java/nio/file/Files", "setAttribute", "(Ljava/nio/file/Path;Ljava/lang/String;Ljava/lang/Object;[Ljava/nio/file/LinkOption;)Ljava/nio/file/Path;", &[a, string(&mut vm, "basic:size"), string(&mut vm, "1"), empty(&mut vm, "[Ljava/nio/file/LinkOption;")]);
    assert_eq!(error_class(&vm, err), "java/lang/UnsupportedOperationException");
    let err = call_static_err!(&mut vm, "java/nio/file/Files", "readAttributes", "(Ljava/nio/file/Path;Ljava/lang/Class;[Ljava/nio/file/LinkOption;)Ljava/lang/Object;", &[a, class(&mut vm, "java/lang/String"), empty(&mut vm, "[Ljava/nio/file/LinkOption;")]);
    assert_eq!(error_class(&vm, err), "java/lang/UnsupportedOperationException");
    assert_eq!(call_static!(&mut vm, "java/nio/file/Files", "getFileAttributeView", "(Ljava/nio/file/Path;Ljava/lang/Class;[Ljava/nio/file/LinkOption;)Ljava/nio/file/attribute/FileAttributeView;", &[a, class(&mut vm, "java/lang/String"), empty(&mut vm, "[Ljava/nio/file/LinkOption;")]), Null);
    let err = call_static_err!(&mut vm, "java/nio/file/Files", "createFile", "(Ljava/nio/file/Path;[Ljava/nio/file/attribute/FileAttribute;)Ljava/nio/file/Path;", &[a, empty(&mut vm, "[Ljava/nio/file/attribute/FileAttribute;")]);
    assert_eq!(error_class(&vm, err), "java/nio/file/FileAlreadyExistsException");
    let err = call_static_err!(&mut vm, "java/nio/file/Files", "createDirectory", "(Ljava/nio/file/Path;[Ljava/nio/file/attribute/FileAttribute;)Ljava/nio/file/Path;", &[dir, empty(&mut vm, "[Ljava/nio/file/attribute/FileAttribute;")]);
    assert_eq!(error_class(&vm, err), "java/nio/file/FileAlreadyExistsException");
    let err = call_static_err!(&mut vm, "java/nio/file/Files", "createFile", "(Ljava/nio/file/Path;[Ljava/nio/file/attribute/FileAttribute;)Ljava/nio/file/Path;", &[path(&mut vm, "config/no-parent/file.txt"), empty(&mut vm, "[Ljava/nio/file/attribute/FileAttribute;")]);
    assert_eq!(error_class(&vm, err), "java/nio/file/NoSuchFileException");
    let err = call_static_err!(&mut vm, "java/nio/file/Files", "createDirectory", "(Ljava/nio/file/Path;[Ljava/nio/file/attribute/FileAttribute;)Ljava/nio/file/Path;", &[path(&mut vm, "config/no-parent-dir/child"), empty(&mut vm, "[Ljava/nio/file/attribute/FileAttribute;")]);
    assert_eq!(error_class(&vm, err), "java/nio/file/NoSuchFileException");
    let err = call_static_err!(&mut vm, "java/nio/file/Files", "createLink", "(Ljava/nio/file/Path;Ljava/nio/file/Path;)Ljava/nio/file/Path;", &[a, b]);
    assert_eq!(error_class(&vm, err), "java/nio/file/FileAlreadyExistsException");
    let err = call_static_err!(&mut vm, "java/nio/file/Files", "createLink", "(Ljava/nio/file/Path;Ljava/nio/file/Path;)Ljava/nio/file/Path;", &[path(&mut vm, "config/new-link"), path(&mut vm, "config/no-existing")]);
    assert_eq!(error_class(&vm, err), "java/nio/file/NoSuchFileException");
    let err = call_static_err!(&mut vm, "java/nio/file/Files", "createSymbolicLink", "(Ljava/nio/file/Path;Ljava/nio/file/Path;[Ljava/nio/file/attribute/FileAttribute;)Ljava/nio/file/Path;", &[path(&mut vm, "config/escape-link"), path(&mut vm, "../outside"), empty(&mut vm, "[Ljava/nio/file/attribute/FileAttribute;")]);
    assert_eq!(error_class(&vm, err), "java/io/IOException");
    let err = call_static_err!(&mut vm, "java/nio/file/Files", "readSymbolicLink", "(Ljava/nio/file/Path;)Ljava/nio/file/Path;", &[a]);
    assert_eq!(error_class(&vm, err), "java/nio/file/NotLinkException");
    let err = call_static_err!(&mut vm, "java/nio/file/Files", "readSymbolicLink", "(Ljava/nio/file/Path;)Ljava/nio/file/Path;", &[path(&mut vm, "config/no-link")]);
    assert_eq!(error_class(&vm, err), "java/nio/file/NoSuchFileException");
    let err = call_static_err!(&mut vm, "java/nio/file/Files", "createTempFile", "(Ljava/nio/file/Path;Ljava/lang/String;Ljava/lang/String;[Ljava/nio/file/attribute/FileAttribute;)Ljava/nio/file/Path;", &[path(&mut vm, "config/no-temp-dir"), string(&mut vm, "p"), string(&mut vm, "s"), empty(&mut vm, "[Ljava/nio/file/attribute/FileAttribute;")]);
    assert_eq!(error_class(&vm, err), "java/nio/file/NoSuchFileException");
    let err = call_static_err!(&mut vm, "java/nio/file/Files", "createTempFile", "(Ljava/nio/file/Path;Ljava/lang/String;Ljava/lang/String;[Ljava/nio/file/attribute/FileAttribute;)Ljava/nio/file/Path;", &[a, string(&mut vm, "p"), string(&mut vm, "s"), empty(&mut vm, "[Ljava/nio/file/attribute/FileAttribute;")]);
    assert_eq!(error_class(&vm, err), "java/nio/file/NotDirectoryException");
    let err = call_static_err!(&mut vm, "java/nio/file/Files", "createTempDirectory", "(Ljava/nio/file/Path;Ljava/lang/String;[Ljava/nio/file/attribute/FileAttribute;)Ljava/nio/file/Path;", &[path(&mut vm, "config/no-temp-dir"), string(&mut vm, "p"), empty(&mut vm, "[Ljava/nio/file/attribute/FileAttribute;")]);
    assert_eq!(error_class(&vm, err), "java/nio/file/NoSuchFileException");
    let err = call_static_err!(&mut vm, "java/nio/file/Files", "createTempDirectory", "(Ljava/nio/file/Path;Ljava/lang/String;[Ljava/nio/file/attribute/FileAttribute;)Ljava/nio/file/Path;", &[a, string(&mut vm, "p"), empty(&mut vm, "[Ljava/nio/file/attribute/FileAttribute;")]);
    assert_eq!(error_class(&vm, err), "java/nio/file/NotDirectoryException");
    let err = call_static_err!(&mut vm, "java/nio/file/Files", "readString", "(Ljava/nio/file/Path;)Ljava/lang/String;", &[path(&mut vm, "config/no-read")]);
    assert_eq!(error_class(&vm, err), "java/nio/file/NoSuchFileException");
    let err = call_static_err!(&mut vm, "java/nio/file/Files", "readAllBytes", "(Ljava/nio/file/Path;)[B", &[path(&mut vm, "config/no-read")]);
    assert_eq!(error_class(&vm, err), "java/nio/file/NoSuchFileException");
    let err = call_static_err!(&mut vm, "java/nio/file/Files", "readAllLines", "(Ljava/nio/file/Path;)Ljava/util/List;", &[path(&mut vm, "config/no-read")]);
    assert_eq!(error_class(&vm, err), "java/nio/file/NoSuchFileException");
}

fn read_option(vm: &mut Vm) -> hzr_java_runtime::Value {
    option(vm, "java/nio/file/StandardOpenOption", "READ")
}

#[test]
fn files_permissions_owner_times_dos_attributes_and_stores() {
    let mut vm = Vm::new(Classes::default(), Limits::default());
    let file = path(&mut vm, "config/attrs.txt");
    call_static!(&mut vm, "java/nio/file/Files", "writeString", "(Ljava/nio/file/Path;Ljava/lang/CharSequence;[Ljava/nio/file/OpenOption;)Ljava/nio/file/Path;", &[file, string(&mut vm, "abc"), empty(&mut vm, "[Ljava/nio/file/OpenOption;")]);
    let nofollow = empty(&mut vm, "[Ljava/nio/file/LinkOption;");
    let permissions = call_static!(&mut vm, "java/nio/file/attribute/PosixFilePermissions", "fromString", "(Ljava/lang/String;)Ljava/util/Set;", &[string(&mut vm, "rw-r-----")]);
    call_static!(&mut vm, "java/nio/file/Files", "setPosixFilePermissions", "(Ljava/nio/file/Path;Ljava/util/Set;)Ljava/nio/file/Path;", &[file, permissions]);
    let current = call_static!(&mut vm, "java/nio/file/Files", "getPosixFilePermissions", "(Ljava/nio/file/Path;[Ljava/nio/file/LinkOption;)Ljava/util/Set;", &[file, nofollow]);
    assert_eq!(text_of!(&mut vm, call_static!(&mut vm, "java/nio/file/attribute/PosixFilePermissions", "toString", "(Ljava/util/Set;)Ljava/lang/String;", &[current])), "rw-r-----");
    let err = call_static_err!(&mut vm, "java/nio/file/attribute/PosixFilePermissions", "fromString", "(Ljava/lang/String;)Ljava/util/Set;", &[string(&mut vm, "bad")]);
    assert_eq!(error_class(&vm, err), "java/lang/IllegalArgumentException");

    let owner = call_static!(&mut vm, "java/nio/file/Files", "getOwner", "(Ljava/nio/file/Path;[Ljava/nio/file/LinkOption;)Ljava/nio/file/attribute/UserPrincipal;", &[file, nofollow]);
    assert_eq!(text_of!(&mut vm, call!(&mut vm, owner, "java/nio/file/attribute/UserPrincipal", "getName", "()Ljava/lang/String;", &[])), "owner");
    let fs = call_static!(&mut vm, "java/nio/file/FileSystems", "getDefault", "()Ljava/nio/file/FileSystem;", &[]);
    let lookup = call!(&mut vm, fs, "java/nio/file/FileSystem", "getUserPrincipalLookupService", "()Ljava/nio/file/attribute/UserPrincipalLookupService;", &[]);
    let new_owner = call!(&mut vm, lookup, "java/nio/file/attribute/UserPrincipalLookupService", "lookupPrincipalByName", "(Ljava/lang/String;)Ljava/nio/file/attribute/UserPrincipal;", &[string(&mut vm, "newowner")]);
    assert_eq!(text_of!(&mut vm, call!(&mut vm, new_owner, "java/nio/file/attribute/UserPrincipal", "getName", "()Ljava/lang/String;", &[])), "newowner");
    call_static!(&mut vm, "java/nio/file/Files", "setOwner", "(Ljava/nio/file/Path;Ljava/nio/file/attribute/UserPrincipal;)Ljava/nio/file/Path;", &[file, new_owner]);
    let owner = call_static!(&mut vm, "java/nio/file/Files", "getOwner", "(Ljava/nio/file/Path;[Ljava/nio/file/LinkOption;)Ljava/nio/file/attribute/UserPrincipal;", &[file, nofollow]);
    assert_eq!(text_of!(&mut vm, call!(&mut vm, owner, "java/nio/file/attribute/UserPrincipal", "getName", "()Ljava/lang/String;", &[])), "newowner");
    let owner2 = call!(&mut vm, lookup, "java/nio/file/attribute/UserPrincipalLookupService", "lookupPrincipalByName", "(Ljava/lang/String;)Ljava/nio/file/attribute/UserPrincipal;", &[string(&mut vm, "owner2")]);
    call_static!(&mut vm, "java/nio/file/Files", "setAttribute", "(Ljava/nio/file/Path;Ljava/lang/String;Ljava/lang/Object;[Ljava/nio/file/LinkOption;)Ljava/nio/file/Path;", &[file, string(&mut vm, "posix:owner"), owner2, nofollow]);
    let got_owner = call_static!(&mut vm, "java/nio/file/Files", "getAttribute", "(Ljava/nio/file/Path;Ljava/lang/String;[Ljava/nio/file/LinkOption;)Ljava/lang/Object;", &[file, string(&mut vm, "posix:owner"), nofollow]);
    assert_eq!(text_of!(&mut vm, call!(&mut vm, got_owner, "java/nio/file/attribute/UserPrincipal", "getName", "()Ljava/lang/String;", &[])), "owner2");
    let group = call!(&mut vm, lookup, "java/nio/file/attribute/UserPrincipalLookupService", "lookupPrincipalByGroupName", "(Ljava/lang/String;)Ljava/nio/file/attribute/GroupPrincipal;", &[string(&mut vm, "staff")]);
    assert_eq!(text_of!(&mut vm, call!(&mut vm, group, "java/nio/file/attribute/GroupPrincipal", "getName", "()Ljava/lang/String;", &[])), "staff");
    call_static!(&mut vm, "java/nio/file/Files", "setAttribute", "(Ljava/nio/file/Path;Ljava/lang/String;Ljava/lang/Object;[Ljava/nio/file/LinkOption;)Ljava/nio/file/Path;", &[file, string(&mut vm, "posix:group"), group, nofollow]);
    let got_group = call_static!(&mut vm, "java/nio/file/Files", "getAttribute", "(Ljava/nio/file/Path;Ljava/lang/String;[Ljava/nio/file/LinkOption;)Ljava/lang/Object;", &[file, string(&mut vm, "posix:group"), nofollow]);
    assert_eq!(text_of!(&mut vm, call!(&mut vm, got_group, "java/nio/file/attribute/GroupPrincipal", "getName", "()Ljava/lang/String;", &[])), "staff");
    let got_owner_view = call_static!(&mut vm, "java/nio/file/Files", "getAttribute", "(Ljava/nio/file/Path;Ljava/lang/String;[Ljava/nio/file/LinkOption;)Ljava/lang/Object;", &[file, string(&mut vm, "owner:owner"), nofollow]);
    assert_eq!(text_of!(&mut vm, call!(&mut vm, got_owner_view, "java/nio/file/attribute/UserPrincipal", "getName", "()Ljava/lang/String;", &[])), "owner2");

    let time = call_static!(&mut vm, "java/nio/file/attribute/FileTime", "fromMillis", "(J)Ljava/nio/file/attribute/FileTime;", &[J(1234567890000)]);
    call_static!(&mut vm, "java/nio/file/Files", "setLastModifiedTime", "(Ljava/nio/file/Path;Ljava/nio/file/attribute/FileTime;)Ljava/nio/file/Path;", &[file, time]);
    let modified = call_static!(&mut vm, "java/nio/file/Files", "getLastModifiedTime", "(Ljava/nio/file/Path;[Ljava/nio/file/LinkOption;)Ljava/nio/file/attribute/FileTime;", &[file, nofollow]);
    assert_eq!(call!(&mut vm, modified, "java/nio/file/attribute/FileTime", "toMillis", "()J", &[]), J(1234567890000));
    let access = call_static!(&mut vm, "java/nio/file/attribute/FileTime", "fromMillis", "(J)Ljava/nio/file/attribute/FileTime;", &[J(1234567891000)]);
    call_static!(&mut vm, "java/nio/file/Files", "setAttribute", "(Ljava/nio/file/Path;Ljava/lang/String;Ljava/lang/Object;[Ljava/nio/file/LinkOption;)Ljava/nio/file/Path;", &[file, string(&mut vm, "basic:lastAccessTime"), access, nofollow]);
    let got_access = call_static!(&mut vm, "java/nio/file/Files", "getAttribute", "(Ljava/nio/file/Path;Ljava/lang/String;[Ljava/nio/file/LinkOption;)Ljava/lang/Object;", &[file, string(&mut vm, "basic:lastAccessTime"), nofollow]);
    assert_eq!(call!(&mut vm, got_access, "java/nio/file/attribute/FileTime", "toMillis", "()J", &[]), J(1234567891000));
    let created = call_static!(&mut vm, "java/nio/file/attribute/FileTime", "fromMillis", "(J)Ljava/nio/file/attribute/FileTime;", &[J(1234567892000)]);
    call_static!(&mut vm, "java/nio/file/Files", "setAttribute", "(Ljava/nio/file/Path;Ljava/lang/String;Ljava/lang/Object;[Ljava/nio/file/LinkOption;)Ljava/nio/file/Path;", &[file, string(&mut vm, "basic:creationTime"), created, nofollow]);
    let got_created = call_static!(&mut vm, "java/nio/file/Files", "getAttribute", "(Ljava/nio/file/Path;Ljava/lang/String;[Ljava/nio/file/LinkOption;)Ljava/lang/Object;", &[file, string(&mut vm, "basic:creationTime"), nofollow]);
    assert_eq!(call!(&mut vm, got_created, "java/nio/file/attribute/FileTime", "toMillis", "()J", &[]), J(1234567892000));

    let true_value = vm.intern("java/lang/Boolean", "true").unwrap();
    let false_value = vm.intern("java/lang/Boolean", "false").unwrap();
    call_static!(&mut vm, "java/nio/file/Files", "setAttribute", "(Ljava/nio/file/Path;Ljava/lang/String;Ljava/lang/Object;[Ljava/nio/file/LinkOption;)Ljava/nio/file/Path;", &[file, string(&mut vm, "dos:readonly"), true_value, nofollow]);
    assert_eq!(text_of!(&mut vm, call_static!(&mut vm, "java/nio/file/Files", "getAttribute", "(Ljava/nio/file/Path;Ljava/lang/String;[Ljava/nio/file/LinkOption;)Ljava/lang/Object;", &[file, string(&mut vm, "dos:readonly"), nofollow])), "true");
    assert_eq!(call_static!(&mut vm, "java/nio/file/Files", "isWritable", "(Ljava/nio/file/Path;)Z", &[file]), I(0));
    call_static!(&mut vm, "java/nio/file/Files", "setAttribute", "(Ljava/nio/file/Path;Ljava/lang/String;Ljava/lang/Object;[Ljava/nio/file/LinkOption;)Ljava/nio/file/Path;", &[file, string(&mut vm, "dos:readonly"), false_value, nofollow]);
    assert_eq!(call_static!(&mut vm, "java/nio/file/Files", "isWritable", "(Ljava/nio/file/Path;)Z", &[file]), I(1));
    for (name, expected) in [("dos:hidden", "true"), ("dos:archive", "true"), ("dos:system", "true")] {
        call_static!(&mut vm, "java/nio/file/Files", "setAttribute", "(Ljava/nio/file/Path;Ljava/lang/String;Ljava/lang/Object;[Ljava/nio/file/LinkOption;)Ljava/nio/file/Path;", &[file, string(&mut vm, name), true_value, nofollow]);
        assert_eq!(text_of!(&mut vm, call_static!(&mut vm, "java/nio/file/Files", "getAttribute", "(Ljava/nio/file/Path;Ljava/lang/String;[Ljava/nio/file/LinkOption;)Ljava/lang/Object;", &[file, string(&mut vm, name), nofollow])), expected);
    }
    assert_eq!(call_static!(&mut vm, "java/nio/file/Files", "isHidden", "(Ljava/nio/file/Path;)Z", &[file]), I(1));

    let basic_map = call_static!(&mut vm, "java/nio/file/Files", "readAttributes", "(Ljava/nio/file/Path;Ljava/lang/String;[Ljava/nio/file/LinkOption;)Ljava/util/Map;", &[file, string(&mut vm, "basic:*"), nofollow]);
    for key in ["size", "isRegularFile", "isDirectory", "isSymbolicLink", "isOther", "fileKey", "lastModifiedTime", "lastAccessTime", "creationTime"] {
        assert!(map_get(&vm, basic_map, key).is_some(), "{key}");
    }
    let posix_map = call_static!(&mut vm, "java/nio/file/Files", "readAttributes", "(Ljava/nio/file/Path;Ljava/lang/String;[Ljava/nio/file/LinkOption;)Ljava/util/Map;", &[file, string(&mut vm, "posix:*"), nofollow]);
    for key in ["permissions", "owner", "group"] {
        assert!(map_get(&vm, posix_map, key).is_some(), "{key}");
    }
    let dos_map = call_static!(&mut vm, "java/nio/file/Files", "readAttributes", "(Ljava/nio/file/Path;Ljava/lang/String;[Ljava/nio/file/LinkOption;)Ljava/util/Map;", &[file, string(&mut vm, "dos:*"), nofollow]);
    for key in ["readonly", "hidden", "archive", "system"] {
        assert!(map_get(&vm, dos_map, key).is_some(), "{key}");
    }
    let owner_map = call_static!(&mut vm, "java/nio/file/Files", "readAttributes", "(Ljava/nio/file/Path;Ljava/lang/String;[Ljava/nio/file/LinkOption;)Ljava/util/Map;", &[file, string(&mut vm, "owner:*"), nofollow]);
    assert!(map_get(&vm, owner_map, "owner").is_some());
    let selected = call_static!(&mut vm, "java/nio/file/Files", "readAttributes", "(Ljava/nio/file/Path;Ljava/lang/String;[Ljava/nio/file/LinkOption;)Ljava/util/Map;", &[file, string(&mut vm, "basic:size,isDirectory"), nofollow]);
    assert_eq!(vm.obj(selected).unwrap().elements.len(), 4);
    let star = call_static!(&mut vm, "java/nio/file/Files", "readAttributes", "(Ljava/nio/file/Path;Ljava/lang/String;[Ljava/nio/file/LinkOption;)Ljava/util/Map;", &[file, string(&mut vm, "*"), nofollow]);
    assert!(map_get(&vm, star, "size").is_some());
    let size_value = call_static!(&mut vm, "java/nio/file/Files", "getAttribute", "(Ljava/nio/file/Path;Ljava/lang/String;[Ljava/nio/file/LinkOption;)Ljava/lang/Object;", &[file, string(&mut vm, "basic:size"), nofollow]);
    assert_eq!(vm.display(size_value).unwrap(), "3");
    assert_eq!(text_of!(&mut vm, call_static!(&mut vm, "java/nio/file/Files", "getAttribute", "(Ljava/nio/file/Path;Ljava/lang/String;[Ljava/nio/file/LinkOption;)Ljava/lang/Object;", &[file, string(&mut vm, "basic:isDirectory"), nofollow])), "false");
    assert_eq!(text_of!(&mut vm, call_static!(&mut vm, "java/nio/file/Files", "getAttribute", "(Ljava/nio/file/Path;Ljava/lang/String;[Ljava/nio/file/LinkOption;)Ljava/lang/Object;", &[file, string(&mut vm, "basic:fileKey"), nofollow])), "mem:config/attrs.txt");
    let got_perms = call_static!(&mut vm, "java/nio/file/Files", "getAttribute", "(Ljava/nio/file/Path;Ljava/lang/String;[Ljava/nio/file/LinkOption;)Ljava/lang/Object;", &[file, string(&mut vm, "posix:permissions"), nofollow]);
    assert_eq!(text_of!(&mut vm, call_static!(&mut vm, "java/nio/file/attribute/PosixFilePermissions", "toString", "(Ljava/util/Set;)Ljava/lang/String;", &[got_perms])), "rw-r-----");

    let basic_view = call_static!(&mut vm, "java/nio/file/Files", "getFileAttributeView", "(Ljava/nio/file/Path;Ljava/lang/Class;[Ljava/nio/file/LinkOption;)Ljava/nio/file/attribute/FileAttributeView;", &[file, class(&mut vm, "java/nio/file/attribute/BasicFileAttributeView"), nofollow]);
    assert_eq!(text_of!(&mut vm, call!(&mut vm, basic_view, "java/nio/file/attribute/FileAttributeView", "name", "()Ljava/lang/String;", &[])), "basic");
    let basic_attrs = call!(&mut vm, basic_view, "java/nio/file/attribute/BasicFileAttributeView", "readAttributes", "()Ljava/nio/file/attribute/BasicFileAttributes;", &[]);
    assert_eq!(call!(&mut vm, basic_attrs, "java/nio/file/attribute/BasicFileAttributes", "size", "()J", &[]), J(3));
    let new_time = call_static!(&mut vm, "java/nio/file/attribute/FileTime", "fromMillis", "(J)Ljava/nio/file/attribute/FileTime;", &[J(1234567893000)]);
    call!(&mut vm, basic_view, "java/nio/file/attribute/BasicFileAttributeView", "setTimes", "(Ljava/nio/file/attribute/FileTime;Ljava/nio/file/attribute/FileTime;Ljava/nio/file/attribute/FileTime;)V", &[new_time, new_time, new_time]);
    let modified = call_static!(&mut vm, "java/nio/file/Files", "getLastModifiedTime", "(Ljava/nio/file/Path;[Ljava/nio/file/LinkOption;)Ljava/nio/file/attribute/FileTime;", &[file, nofollow]);
    assert_eq!(call!(&mut vm, modified, "java/nio/file/attribute/FileTime", "toMillis", "()J", &[]), J(1234567893000));
    call!(&mut vm, basic_view, "java/nio/file/attribute/BasicFileAttributeView", "setAttribute", "(Ljava/lang/String;Ljava/lang/Object;)V", &[string(&mut vm, "lastModifiedTime"), new_time]);

    let posix_view = call_static!(&mut vm, "java/nio/file/Files", "getFileAttributeView", "(Ljava/nio/file/Path;Ljava/lang/Class;[Ljava/nio/file/LinkOption;)Ljava/nio/file/attribute/FileAttributeView;", &[file, class(&mut vm, "java/nio/file/attribute/PosixFileAttributeView"), nofollow]);
    assert_eq!(text_of!(&mut vm, call!(&mut vm, posix_view, "java/nio/file/attribute/FileAttributeView", "name", "()Ljava/lang/String;", &[])), "posix");
    let posix_attrs = call!(&mut vm, posix_view, "java/nio/file/attribute/PosixFileAttributeView", "readAttributes", "()Ljava/nio/file/attribute/PosixFileAttributes;", &[]);
    let posix_owner = call!(&mut vm, posix_attrs, "java/nio/file/attribute/PosixFileAttributes", "owner", "()Ljava/nio/file/attribute/UserPrincipal;", &[]);
    assert_eq!(text_of!(&mut vm, call!(&mut vm, posix_owner, "java/nio/file/attribute/UserPrincipal", "getName", "()Ljava/lang/String;", &[])), "owner2");
    let view_perms = call_static!(&mut vm, "java/nio/file/attribute/PosixFilePermissions", "fromString", "(Ljava/lang/String;)Ljava/util/Set;", &[string(&mut vm, "rwx------")]);
    call!(&mut vm, posix_view, "java/nio/file/attribute/PosixFileAttributeView", "setPermissions", "(Ljava/util/Set;)V", &[view_perms]);
    assert_eq!(text_of!(&mut vm, call_static!(&mut vm, "java/nio/file/attribute/PosixFilePermissions", "toString", "(Ljava/util/Set;)Ljava/lang/String;", &[call_static!(&mut vm, "java/nio/file/Files", "getPosixFilePermissions", "(Ljava/nio/file/Path;[Ljava/nio/file/LinkOption;)Ljava/util/Set;", &[file, nofollow])])), "rwx------");
    call!(&mut vm, posix_view, "java/nio/file/attribute/PosixFileAttributeView", "setOwner", "(Ljava/nio/file/attribute/UserPrincipal;)V", &[owner2]);
    let view_owner = call!(&mut vm, posix_view, "java/nio/file/attribute/PosixFileAttributeView", "getOwner", "()Ljava/nio/file/attribute/UserPrincipal;", &[]);
    assert_eq!(text_of!(&mut vm, call!(&mut vm, view_owner, "java/nio/file/attribute/UserPrincipal", "getName", "()Ljava/lang/String;", &[])), "owner2");
    call!(&mut vm, posix_view, "java/nio/file/attribute/PosixFileAttributeView", "setGroup", "(Ljava/nio/file/attribute/GroupPrincipal;)V", &[group]);
    let view_group = call!(&mut vm, posix_view, "java/nio/file/attribute/PosixFileAttributeView", "getGroup", "()Ljava/nio/file/attribute/GroupPrincipal;", &[]);
    assert_eq!(text_of!(&mut vm, call!(&mut vm, view_group, "java/nio/file/attribute/GroupPrincipal", "getName", "()Ljava/lang/String;", &[])), "staff");
    call!(&mut vm, posix_view, "java/nio/file/attribute/PosixFileAttributeView", "setAttribute", "(Ljava/lang/String;Ljava/lang/Object;)V", &[string(&mut vm, "permissions"), view_perms]);

    let dos_view = call_static!(&mut vm, "java/nio/file/Files", "getFileAttributeView", "(Ljava/nio/file/Path;Ljava/lang/Class;[Ljava/nio/file/LinkOption;)Ljava/nio/file/attribute/FileAttributeView;", &[file, class(&mut vm, "java/nio/file/attribute/DosFileAttributeView"), nofollow]);
    assert_eq!(text_of!(&mut vm, call!(&mut vm, dos_view, "java/nio/file/attribute/FileAttributeView", "name", "()Ljava/lang/String;", &[])), "dos");
    let dos_attrs = call!(&mut vm, dos_view, "java/nio/file/attribute/DosFileAttributeView", "readAttributes", "()Ljava/nio/file/attribute/DosFileAttributes;", &[]);
    assert_eq!(call!(&mut vm, dos_attrs, "java/nio/file/attribute/DosFileAttributes", "isHidden", "()Z", &[]), I(1));
    call!(&mut vm, dos_view, "java/nio/file/attribute/DosFileAttributeView", "setReadOnly", "(Z)V", &[I(1)]);
    assert_eq!(call!(&mut vm, dos_view, "java/nio/file/attribute/DosFileAttributeView", "readAttributes", "()Ljava/nio/file/attribute/DosFileAttributes;", &[]).int().is_err(), true);
    let dos_attrs = call!(&mut vm, dos_view, "java/nio/file/attribute/DosFileAttributeView", "readAttributes", "()Ljava/nio/file/attribute/DosFileAttributes;", &[]);
    assert_eq!(call!(&mut vm, dos_attrs, "java/nio/file/attribute/DosFileAttributes", "isReadOnly", "()Z", &[]), I(1));
    call!(&mut vm, dos_view, "java/nio/file/attribute/DosFileAttributeView", "setReadOnly", "(Z)V", &[I(0)]);
    call!(&mut vm, dos_view, "java/nio/file/attribute/DosFileAttributeView", "setHidden", "(Z)V", &[I(0)]);
    call!(&mut vm, dos_view, "java/nio/file/attribute/DosFileAttributeView", "setArchive", "(Z)V", &[I(0)]);
    call!(&mut vm, dos_view, "java/nio/file/attribute/DosFileAttributeView", "setSystem", "(Z)V", &[I(0)]);
    let dos_attrs = call!(&mut vm, dos_view, "java/nio/file/attribute/DosFileAttributeView", "readAttributes", "()Ljava/nio/file/attribute/DosFileAttributes;", &[]);
    assert_eq!(call!(&mut vm, dos_attrs, "java/nio/file/attribute/DosFileAttributes", "isReadOnly", "()Z", &[]), I(0));
    assert_eq!(call!(&mut vm, dos_attrs, "java/nio/file/attribute/DosFileAttributes", "isHidden", "()Z", &[]), I(0));
    assert_eq!(call!(&mut vm, dos_attrs, "java/nio/file/attribute/DosFileAttributes", "isArchive", "()Z", &[]), I(0));
    assert_eq!(call!(&mut vm, dos_attrs, "java/nio/file/attribute/DosFileAttributes", "isSystem", "()Z", &[]), I(0));

    let owner_view = call_static!(&mut vm, "java/nio/file/Files", "getFileAttributeView", "(Ljava/nio/file/Path;Ljava/lang/Class;[Ljava/nio/file/LinkOption;)Ljava/nio/file/attribute/FileAttributeView;", &[file, class(&mut vm, "java/nio/file/attribute/FileOwnerAttributeView"), nofollow]);
    assert_eq!(text_of!(&mut vm, call!(&mut vm, owner_view, "java/nio/file/attribute/FileAttributeView", "name", "()Ljava/lang/String;", &[])), "owner");
    let owner_view_owner = call!(&mut vm, owner_view, "java/nio/file/attribute/FileOwnerAttributeView", "getOwner", "()Ljava/nio/file/attribute/UserPrincipal;", &[]);
    assert_eq!(text_of!(&mut vm, call!(&mut vm, owner_view_owner, "java/nio/file/attribute/UserPrincipal", "getName", "()Ljava/lang/String;", &[])), "owner2");
    call!(&mut vm, owner_view, "java/nio/file/attribute/FileOwnerAttributeView", "setOwner", "(Ljava/nio/file/attribute/UserPrincipal;)V", &[new_owner]);
    let owner_view_owner = call!(&mut vm, owner_view, "java/nio/file/attribute/FileOwnerAttributeView", "getOwner", "()Ljava/nio/file/attribute/UserPrincipal;", &[]);
    assert_eq!(text_of!(&mut vm, call!(&mut vm, owner_view_owner, "java/nio/file/attribute/UserPrincipal", "getName", "()Ljava/lang/String;", &[])), "newowner");

    let user_view = call_static!(&mut vm, "java/nio/file/Files", "getFileAttributeView", "(Ljava/nio/file/Path;Ljava/lang/Class;[Ljava/nio/file/LinkOption;)Ljava/nio/file/attribute/FileAttributeView;", &[file, class(&mut vm, "java/nio/file/attribute/UserDefinedFileAttributeView"), nofollow]);
    assert_eq!(text_of!(&mut vm, call!(&mut vm, user_view, "java/nio/file/attribute/FileAttributeView", "name", "()Ljava/lang/String;", &[])), "user");
    let user_list = call!(&mut vm, user_view, "java/nio/file/attribute/UserDefinedFileAttributeView", "list", "()Ljava/util/List;", &[]);
    assert_eq!(vm.obj(user_list).unwrap().elements.len(), 0);
    let err = call_err!(&mut vm, user_view, "java/nio/file/attribute/UserDefinedFileAttributeView", "size", "(Ljava/lang/String;)I", &[string(&mut vm, "x")]);
    assert_eq!(error_class(&vm, err), "java/nio/file/FileSystemException");
    let err = call_err!(&mut vm, user_view, "java/nio/file/attribute/UserDefinedFileAttributeView", "read", "(Ljava/lang/String;Ljava/nio/ByteBuffer;)I", &[string(&mut vm, "x"), call_static!(&mut vm, "java/nio/ByteBuffer", "allocate", "(I)Ljava/nio/ByteBuffer;", &[I(1)])]);
    assert_eq!(error_class(&vm, err), "java/nio/file/FileSystemException");
    assert_eq!(call!(&mut vm, user_view, "java/nio/file/attribute/UserDefinedFileAttributeView", "write", "(Ljava/lang/String;Ljava/nio/ByteBuffer;)I", &[string(&mut vm, "x"), call_static!(&mut vm, "java/nio/ByteBuffer", "allocate", "(I)Ljava/nio/ByteBuffer;", &[I(0)])]), I(0));
    let user_list = call!(&mut vm, user_view, "java/nio/file/attribute/UserDefinedFileAttributeView", "list", "()Ljava/util/List;", &[]);
    assert_eq!(vm.obj(user_list).unwrap().elements.len(), 1);
    assert_eq!(call!(&mut vm, user_view, "java/nio/file/attribute/UserDefinedFileAttributeView", "size", "(Ljava/lang/String;)I", &[string(&mut vm, "x")]), I(0));
    assert_eq!(call!(&mut vm, user_view, "java/nio/file/attribute/UserDefinedFileAttributeView", "read", "(Ljava/lang/String;Ljava/nio/ByteBuffer;)I", &[string(&mut vm, "x"), call_static!(&mut vm, "java/nio/ByteBuffer", "allocate", "(I)Ljava/nio/ByteBuffer;", &[I(0)])]), I(0));
    call!(&mut vm, user_view, "java/nio/file/attribute/UserDefinedFileAttributeView", "delete", "(Ljava/lang/String;)V", &[string(&mut vm, "x")]);
    let err = call_err!(&mut vm, user_view, "java/nio/file/attribute/UserDefinedFileAttributeView", "delete", "(Ljava/lang/String;)V", &[string(&mut vm, "x")]);
    assert_eq!(error_class(&vm, err), "java/nio/file/FileSystemException");

    let store = call_static!(&mut vm, "java/nio/file/Files", "getFileStore", "(Ljava/nio/file/Path;)Ljava/nio/file/FileStore;", &[file]);
    assert_eq!(text_of!(&mut vm, call!(&mut vm, store, "java/nio/file/FileStore", "name", "()Ljava/lang/String;", &[])), "memory");
    assert_eq!(text_of!(&mut vm, call!(&mut vm, store, "java/nio/file/FileStore", "type", "()Ljava/lang/String;", &[])), "memory");
    assert_eq!(call!(&mut vm, store, "java/nio/file/FileStore", "isReadOnly", "()Z", &[]), I(0));
    assert!(call!(&mut vm, store, "java/nio/file/FileStore", "getTotalSpace", "()J", &[]).long().unwrap() > 0);
    assert!(call!(&mut vm, store, "java/nio/file/FileStore", "getUsableSpace", "()J", &[]).long().unwrap() > 0);
    assert!(call!(&mut vm, store, "java/nio/file/FileStore", "getUnallocatedSpace", "()J", &[]).long().unwrap() > 0);
    for view in ["basic", "posix", "dos", "owner", "user"] {
        assert_eq!(call!(&mut vm, store, "java/nio/file/FileStore", "supportsFileAttributeView", "(Ljava/lang/String;)Z", &[string(&mut vm, view)]), I(1), "{view}");
    }
    assert_eq!(call!(&mut vm, store, "java/nio/file/FileStore", "supportsFileAttributeView", "(Ljava/lang/String;)Z", &[string(&mut vm, "bogus")]), I(0));
    let total_value = call!(&mut vm, store, "java/nio/file/FileStore", "getAttribute", "(Ljava/lang/String;)Ljava/lang/Object;", &[string(&mut vm, "totalSpace")]);
    assert_eq!(vm.display(total_value).unwrap(), "4294967296");
    assert_eq!(text_of!(&mut vm, call!(&mut vm, store, "java/nio/file/FileStore", "getAttribute", "(Ljava/lang/String;)Ljava/lang/Object;", &[string(&mut vm, "readOnly")])), "false");
    let store_size = call!(&mut vm, store, "java/nio/file/FileStore", "getAttribute", "(Ljava/lang/String;)Ljava/lang/Object;", &[string(&mut vm, "basic:size")]);
    assert_eq!(vm.display(store_size).unwrap(), "3");
    assert_eq!(text_of!(&mut vm, call!(&mut vm, store, "java/nio/file/FileStore", "toString", "()Ljava/lang/String;", &[])), "FileStore[memory]");
    let stores = call!(&mut vm, fs, "java/nio/file/FileSystem", "getFileStores", "()Ljava/lang/Iterable;", &[]);
    assert_eq!(vm.obj(stores).unwrap().elements.len(), 1);
    let views = call!(&mut vm, fs, "java/nio/file/FileSystem", "supportedFileAttributeViews", "()Ljava/util/Set;", &[]);
    assert_eq!(vm.obj(views).unwrap().elements.len(), 5);
    let roots = call!(&mut vm, fs, "java/nio/file/FileSystem", "getRootDirectories", "()Ljava/lang/Iterable;", &[]);
    assert_eq!(vm.obj(roots).unwrap().elements.len(), 1);
    assert_eq!(text_of!(&mut vm, call!(&mut vm, fs, "java/nio/file/FileSystem", "getSeparator", "()Ljava/lang/String;", &[])), "/");
    assert_eq!(call!(&mut vm, fs, "java/nio/file/FileSystem", "isReadOnly", "()Z", &[]), I(0));
    assert_eq!(call!(&mut vm, fs, "java/nio/file/FileSystem", "isOpen", "()Z", &[]), I(1));
    call!(&mut vm, fs, "java/nio/file/FileSystem", "close", "()V", &[]);

    let ft = call_static!(&mut vm, "java/nio/file/attribute/FileTime", "fromMillis", "(J)Ljava/nio/file/attribute/FileTime;", &[J(1234)]);
    assert_eq!(call!(&mut vm, ft, "java/nio/file/attribute/FileTime", "toMillis", "()J", &[]), J(1234));
    assert_eq!(text_of!(&mut vm, call!(&mut vm, ft, "java/nio/file/attribute/FileTime", "toString", "()Ljava/lang/String;", &[])), "1234ms");
    let inst = call_static!(&mut vm, "java/time/Instant", "ofEpochMilli", "(J)Ljava/time/Instant;", &[J(1234)]);
    assert_eq!(call!(&mut vm, inst, "java/time/Instant", "toEpochMilli", "()J", &[]), J(1234));
    assert_eq!(call!(&mut vm, inst, "java/time/Instant", "getEpochSecond", "()J", &[]), J(1));
    assert_eq!(call!(&mut vm, inst, "java/time/Instant", "getNano", "()I", &[]), I(234_000_000));
    let ft2 = call_static!(&mut vm, "java/nio/file/attribute/FileTime", "from", "(Ljava/time/Instant;)Ljava/nio/file/attribute/FileTime;", &[inst]);
    assert_eq!(call!(&mut vm, ft2, "java/nio/file/attribute/FileTime", "toMillis", "()J", &[]), J(1234));
    let inst2 = call!(&mut vm, ft, "java/nio/file/attribute/FileTime", "toInstant", "()Ljava/time/Instant;", &[]);
    assert_eq!(call!(&mut vm, inst2, "java/time/Instant", "toEpochMilli", "()J", &[]), J(1234));
    assert_eq!(call!(&mut vm, ft, "java/nio/file/attribute/FileTime", "equals", "(Ljava/lang/Object;)Z", &[ft2]), I(1));
    assert_eq!(call!(&mut vm, ft, "java/nio/file/attribute/FileTime", "compareTo", "(Ljava/nio/file/attribute/FileTime;)I", &[ft2]), I(0));
    assert_eq!(call!(&mut vm, ft, "java/nio/file/attribute/FileTime", "hashCode", "()I", &[]), call!(&mut vm, ft2, "java/nio/file/attribute/FileTime", "hashCode", "()I", &[]));
    let now = call_static!(&mut vm, "java/time/Instant", "now", "()Ljava/time/Instant;", &[]);
    assert!(call!(&mut vm, now, "java/time/Instant", "toEpochMilli", "()J", &[]).long().unwrap() > 0);
    let epoch_seconds = call_static!(&mut vm, "java/time/Instant", "ofEpochSecond", "(J)Ljava/time/Instant;", &[J(2)]);
    assert_eq!(call!(&mut vm, epoch_seconds, "java/time/Instant", "toEpochMilli", "()J", &[]), J(2000));
    let epoch_nanos = call_static!(&mut vm, "java/time/Instant", "ofEpochSecond", "(JJ)Ljava/time/Instant;", &[J(2), J(500_000_000)]);
    assert_eq!(call!(&mut vm, epoch_nanos, "java/time/Instant", "toEpochMilli", "()J", &[]), J(2500));
    assert_eq!(call!(&mut vm, inst, "java/time/Instant", "plusMillis", "(J)Ljava/time/Instant;", &[J(100)]).long().is_err(), true);
    let plus = call!(&mut vm, inst, "java/time/Instant", "plusMillis", "(J)Ljava/time/Instant;", &[J(100)]);
    assert_eq!(call!(&mut vm, plus, "java/time/Instant", "toEpochMilli", "()J", &[]), J(1334));
    let minus = call!(&mut vm, inst, "java/time/Instant", "minusMillis", "(J)Ljava/time/Instant;", &[J(100)]);
    assert_eq!(call!(&mut vm, minus, "java/time/Instant", "toEpochMilli", "()J", &[]), J(1134));
    let plus_sec = call!(&mut vm, inst, "java/time/Instant", "plusSeconds", "(J)Ljava/time/Instant;", &[J(1)]);
    assert_eq!(call!(&mut vm, plus_sec, "java/time/Instant", "toEpochMilli", "()J", &[]), J(2234));
    let minus_sec = call!(&mut vm, inst, "java/time/Instant", "minusSeconds", "(J)Ljava/time/Instant;", &[J(1)]);
    assert_eq!(call!(&mut vm, minus_sec, "java/time/Instant", "toEpochMilli", "()J", &[]), J(234));
    let plus_nanos = call!(&mut vm, inst, "java/time/Instant", "plusNanos", "(J)Ljava/time/Instant;", &[J(1_000_000)]);
    assert_eq!(call!(&mut vm, plus_nanos, "java/time/Instant", "toEpochMilli", "()J", &[]), J(1235));
    let minus_nanos = call!(&mut vm, inst, "java/time/Instant", "minusNanos", "(J)Ljava/time/Instant;", &[J(1_000_000)]);
    assert_eq!(call!(&mut vm, minus_nanos, "java/time/Instant", "toEpochMilli", "()J", &[]), J(1233));
    assert_eq!(text_of!(&mut vm, call!(&mut vm, inst, "java/time/Instant", "toString", "()Ljava/lang/String;", &[])), "1970-01-01T00:00:01.234Z");
    assert_eq!(call!(&mut vm, inst, "java/time/Instant", "equals", "(Ljava/lang/Object;)Z", &[inst2]), I(1));
    assert_eq!(call!(&mut vm, inst, "java/time/Instant", "compareTo", "(Ljava/time/Instant;)I", &[inst2]), I(0));
    assert_eq!(call!(&mut vm, inst, "java/time/Instant", "hashCode", "()I", &[]), call!(&mut vm, inst2, "java/time/Instant", "hashCode", "()I", &[]));

    let missing = path(&mut vm, "config/attrs-missing.txt");
    let err = call_static_err!(&mut vm, "java/nio/file/Files", "getOwner", "(Ljava/nio/file/Path;[Ljava/nio/file/LinkOption;)Ljava/nio/file/attribute/UserPrincipal;", &[missing, nofollow]);
    assert_eq!(error_class(&vm, err), "java/nio/file/NoSuchFileException");
    let err = call_static_err!(&mut vm, "java/nio/file/Files", "setOwner", "(Ljava/nio/file/Path;Ljava/nio/file/attribute/UserPrincipal;)Ljava/nio/file/Path;", &[missing, new_owner]);
    assert_eq!(error_class(&vm, err), "java/nio/file/NoSuchFileException");
    let err = call_static_err!(&mut vm, "java/nio/file/Files", "setPosixFilePermissions", "(Ljava/nio/file/Path;Ljava/util/Set;)Ljava/nio/file/Path;", &[missing, permissions]);
    assert_eq!(error_class(&vm, err), "java/nio/file/NoSuchFileException");
    let err = call_static_err!(&mut vm, "java/nio/file/Files", "setLastModifiedTime", "(Ljava/nio/file/Path;Ljava/nio/file/attribute/FileTime;)Ljava/nio/file/Path;", &[missing, time]);
    assert_eq!(error_class(&vm, err), "java/nio/file/NoSuchFileException");
    let err = call_static_err!(&mut vm, "java/nio/file/Files", "getAttribute", "(Ljava/nio/file/Path;Ljava/lang/String;[Ljava/nio/file/LinkOption;)Ljava/lang/Object;", &[missing, string(&mut vm, "basic:size"), nofollow]);
    assert_eq!(error_class(&vm, err), "java/nio/file/NoSuchFileException");
    let err = call_static_err!(&mut vm, "java/nio/file/Files", "setAttribute", "(Ljava/nio/file/Path;Ljava/lang/String;Ljava/lang/Object;[Ljava/nio/file/LinkOption;)Ljava/nio/file/Path;", &[missing, string(&mut vm, "dos:hidden"), true_value, nofollow]);
    assert_eq!(error_class(&vm, err), "java/nio/file/NoSuchFileException");
    let err = call_static_err!(&mut vm, "java/nio/file/Files", "readAttributes", "(Ljava/nio/file/Path;Ljava/lang/String;[Ljava/nio/file/LinkOption;)Ljava/util/Map;", &[missing, string(&mut vm, "basic:*"), nofollow]);
    assert_eq!(error_class(&vm, err), "java/nio/file/NoSuchFileException");
}

#[test]
fn file_attributes_are_applied_on_creation() {
    let mut vm = Vm::new(Classes::default(), Limits::default());
    let config = path(&mut vm, "config");
    call_static!(&mut vm, "java/nio/file/Files", "createDirectories", "(Ljava/nio/file/Path;[Ljava/nio/file/attribute/FileAttribute;)Ljava/nio/file/Path;", &[config, empty(&mut vm, "[Ljava/nio/file/attribute/FileAttribute;")]);
    let perms = call_static!(&mut vm, "java/nio/file/attribute/PosixFilePermissions", "fromString", "(Ljava/lang/String;)Ljava/util/Set;", &[string(&mut vm, "rwx------")]);
    let attr = call_static!(&mut vm, "java/nio/file/attribute/PosixFilePermissions", "asFileAttribute", "(Ljava/util/Set;)Ljava/nio/file/attribute/FileAttribute;", &[perms]);
    assert_eq!(text_of!(&mut vm, call!(&mut vm, attr, "java/nio/file/attribute/FileAttribute", "name", "()Ljava/lang/String;", &[])), "posix:permissions");
    assert_eq!(call!(&mut vm, attr, "java/nio/file/attribute/FileAttribute", "value", "()Ljava/lang/Object;", &[]), perms);
    let nofollow = empty(&mut vm, "[Ljava/nio/file/LinkOption;");
    let check_perms = |vm: &mut Vm, p: hzr_java_runtime::Value| {
        let current = call_static!(vm, "java/nio/file/Files", "getPosixFilePermissions", "(Ljava/nio/file/Path;[Ljava/nio/file/LinkOption;)Ljava/util/Set;", &[p, empty(vm, "[Ljava/nio/file/LinkOption;")]);
        text_of!(vm, call_static!(vm, "java/nio/file/attribute/PosixFilePermissions", "toString", "(Ljava/util/Set;)Ljava/lang/String;", &[current]))
    };

    let file = path(&mut vm, "config/attr-file.txt");
    call_static!(&mut vm, "java/nio/file/Files", "createFile", "(Ljava/nio/file/Path;[Ljava/nio/file/attribute/FileAttribute;)Ljava/nio/file/Path;", &[file, attr]);
    assert_eq!(check_perms(&mut vm, file), "rwx------");
    let dir = path(&mut vm, "config/attr-dir");
    call_static!(&mut vm, "java/nio/file/Files", "createDirectory", "(Ljava/nio/file/Path;[Ljava/nio/file/attribute/FileAttribute;)Ljava/nio/file/Path;", &[dir, attr]);
    assert_eq!(check_perms(&mut vm, dir), "rwx------");
    let nested = path(&mut vm, "config/attr-nested/a/b");
    call_static!(&mut vm, "java/nio/file/Files", "createDirectories", "(Ljava/nio/file/Path;[Ljava/nio/file/attribute/FileAttribute;)Ljava/nio/file/Path;", &[nested, attr]);
    assert_eq!(check_perms(&mut vm, nested), "rwx------");
    let temp = call_static!(&mut vm, "java/nio/file/Files", "createTempFile", "(Ljava/lang/String;Ljava/lang/String;[Ljava/nio/file/attribute/FileAttribute;)Ljava/nio/file/Path;", &[string(&mut vm, "pre"), string(&mut vm, "suf"), attr]);
    assert_eq!(check_perms(&mut vm, temp), "rwx------");
    let temp_dir = call_static!(&mut vm, "java/nio/file/Files", "createTempDirectory", "(Ljava/lang/String;[Ljava/nio/file/attribute/FileAttribute;)Ljava/nio/file/Path;", &[string(&mut vm, "dir"), attr]);
    assert_eq!(check_perms(&mut vm, temp_dir), "rwx------");

    let attr_array = vm.sequence("[Ljava/nio/file/attribute/FileAttribute;", &[attr]).unwrap();
    let file_array = path(&mut vm, "config/attr-array.txt");
    call_static!(&mut vm, "java/nio/file/Files", "createFile", "(Ljava/nio/file/Path;[Ljava/nio/file/attribute/FileAttribute;)Ljava/nio/file/Path;", &[file_array, attr_array]);
    assert_eq!(check_perms(&mut vm, file_array), "rwx------");
    let dir_array = path(&mut vm, "config/attr-array-dir");
    call_static!(&mut vm, "java/nio/file/Files", "createDirectory", "(Ljava/nio/file/Path;[Ljava/nio/file/attribute/FileAttribute;)Ljava/nio/file/Path;", &[dir_array, attr_array]);
    assert_eq!(check_perms(&mut vm, dir_array), "rwx------");
    let nested_array = path(&mut vm, "config/attr-array-nested/a");
    call_static!(&mut vm, "java/nio/file/Files", "createDirectories", "(Ljava/nio/file/Path;[Ljava/nio/file/attribute/FileAttribute;)Ljava/nio/file/Path;", &[nested_array, attr_array]);
    assert_eq!(check_perms(&mut vm, nested_array), "rwx------");
    let temp_array = call_static!(&mut vm, "java/nio/file/Files", "createTempFile", "(Ljava/lang/String;Ljava/lang/String;[Ljava/nio/file/attribute/FileAttribute;)Ljava/nio/file/Path;", &[string(&mut vm, "pre"), string(&mut vm, "suf"), attr_array]);
    assert_eq!(check_perms(&mut vm, temp_array), "rwx------");
    let temp_dir_array = call_static!(&mut vm, "java/nio/file/Files", "createTempDirectory", "(Ljava/lang/String;[Ljava/nio/file/attribute/FileAttribute;)Ljava/nio/file/Path;", &[string(&mut vm, "dir"), attr_array]);
    assert_eq!(check_perms(&mut vm, temp_dir_array), "rwx------");

    let read = option(&mut vm, "java/nio/file/StandardOpenOption", "READ");
    let write = option(&mut vm, "java/nio/file/StandardOpenOption", "WRITE");
    let create = option(&mut vm, "java/nio/file/StandardOpenOption", "CREATE");
    let options = vm.sequence("[Ljava/nio/file/OpenOption;", &[read, write, create]).unwrap();
    let channel_file = path(&mut vm, "config/attr-channel.txt");
    let channel = call_static!(&mut vm, "java/nio/file/Files", "newByteChannel", "(Ljava/nio/file/Path;Ljava/util/Set;[Ljava/nio/file/attribute/FileAttribute;)Ljava/nio/channels/SeekableByteChannel;", &[channel_file, options, attr_array]);
    assert_eq!(check_perms(&mut vm, channel_file), "rwx------");
    call!(&mut vm, channel, "java/nio/channels/SeekableByteChannel", "close", "()V", &[]);
    let fc_file = path(&mut vm, "config/attr-fc.txt");
    let fc = call_static!(&mut vm, "java/nio/channels/FileChannel", "open", "(Ljava/nio/file/Path;[Ljava/nio/file/OpenOption;[Ljava/nio/file/attribute/FileAttribute;)Ljava/nio/channels/FileChannel;", &[fc_file, options, attr_array]);
    assert_eq!(check_perms(&mut vm, fc_file), "rwx------");
    call!(&mut vm, fc, "java/nio/channels/FileChannel", "close", "()V", &[]);

    let hidden_attr = vm.alloc("java/nio/file/attribute/FileAttribute").unwrap();
    let hidden_name = string(&mut vm, "dos:hidden");
    vm.set(hidden_attr, "#name", hidden_name).unwrap();
    let true_value = vm.intern("java/lang/Boolean", "true").unwrap();
    vm.set(hidden_attr, "#value", true_value).unwrap();
    let hidden_file = path(&mut vm, "config/attr-hidden.txt");
    call_static!(&mut vm, "java/nio/file/Files", "createFile", "(Ljava/nio/file/Path;[Ljava/nio/file/attribute/FileAttribute;)Ljava/nio/file/Path;", &[hidden_file, hidden_attr]);
    assert_eq!(call_static!(&mut vm, "java/nio/file/Files", "isHidden", "(Ljava/nio/file/Path;)Z", &[hidden_file]), I(1));
    let time = call_static!(&mut vm, "java/nio/file/attribute/FileTime", "fromMillis", "(J)Ljava/nio/file/attribute/FileTime;", &[J(1234567890000)]);
    let time_attr = vm.alloc("java/nio/file/attribute/FileAttribute").unwrap();
    let time_name = string(&mut vm, "basic:lastModifiedTime");
    vm.set(time_attr, "#name", time_name).unwrap();
    vm.set(time_attr, "#value", time).unwrap();
    let time_file = path(&mut vm, "config/attr-time.txt");
    call_static!(&mut vm, "java/nio/file/Files", "createFile", "(Ljava/nio/file/Path;[Ljava/nio/file/attribute/FileAttribute;)Ljava/nio/file/Path;", &[time_file, time_attr]);
    let modified = call_static!(&mut vm, "java/nio/file/Files", "getLastModifiedTime", "(Ljava/nio/file/Path;[Ljava/nio/file/LinkOption;)Ljava/nio/file/attribute/FileTime;", &[time_file, nofollow]);
    assert_eq!(call!(&mut vm, modified, "java/nio/file/attribute/FileTime", "toMillis", "()J", &[]), J(1234567890000));

    let err = call_static_err!(&mut vm, "java/nio/file/Files", "createFile", "(Ljava/nio/file/Path;[Ljava/nio/file/attribute/FileAttribute;)Ljava/nio/file/Path;", &[file, attr]);
    assert_eq!(error_class(&vm, err), "java/nio/file/FileAlreadyExistsException");
    let err = call_static_err!(&mut vm, "java/nio/file/Files", "createDirectory", "(Ljava/nio/file/Path;[Ljava/nio/file/attribute/FileAttribute;)Ljava/nio/file/Path;", &[dir, attr]);
    assert_eq!(error_class(&vm, err), "java/nio/file/FileAlreadyExistsException");
    let err = call_static_err!(&mut vm, "java/nio/file/Files", "createDirectories", "(Ljava/nio/file/Path;[Ljava/nio/file/attribute/FileAttribute;)Ljava/nio/file/Path;", &[file, attr]);
    assert_eq!(error_class(&vm, err), "java/nio/file/NotDirectoryException");
    let err = call_static_err!(&mut vm, "java/nio/file/Files", "createFile", "(Ljava/nio/file/Path;[Ljava/nio/file/attribute/FileAttribute;)Ljava/nio/file/Path;", &[path(&mut vm, "config/attr-missing/file.txt"), attr]);
    assert_eq!(error_class(&vm, err), "java/nio/file/NoSuchFileException");
    let err = call_static_err!(&mut vm, "java/nio/file/Files", "createDirectory", "(Ljava/nio/file/Path;[Ljava/nio/file/attribute/FileAttribute;)Ljava/nio/file/Path;", &[path(&mut vm, "config/attr-missing/child"), attr]);
    assert_eq!(error_class(&vm, err), "java/nio/file/NoSuchFileException");
    let err = call_static_err!(&mut vm, "java/nio/file/Files", "createTempFile", "(Ljava/nio/file/Path;Ljava/lang/String;Ljava/lang/String;[Ljava/nio/file/attribute/FileAttribute;)Ljava/nio/file/Path;", &[path(&mut vm, "config/attr-missing-dir"), string(&mut vm, "p"), string(&mut vm, "s"), attr]);
    assert_eq!(error_class(&vm, err), "java/nio/file/NoSuchFileException");
    let err = call_static_err!(&mut vm, "java/nio/file/Files", "createTempFile", "(Ljava/nio/file/Path;Ljava/lang/String;Ljava/lang/String;[Ljava/nio/file/attribute/FileAttribute;)Ljava/nio/file/Path;", &[file, string(&mut vm, "p"), string(&mut vm, "s"), attr]);
    assert_eq!(error_class(&vm, err), "java/nio/file/NotDirectoryException");
    let err = call_static_err!(&mut vm, "java/nio/file/Files", "createTempDirectory", "(Ljava/nio/file/Path;Ljava/lang/String;[Ljava/nio/file/attribute/FileAttribute;)Ljava/nio/file/Path;", &[path(&mut vm, "config/attr-missing-dir"), string(&mut vm, "p"), attr]);
    assert_eq!(error_class(&vm, err), "java/nio/file/NoSuchFileException");
    let err = call_static_err!(&mut vm, "java/nio/file/Files", "createTempDirectory", "(Ljava/nio/file/Path;Ljava/lang/String;[Ljava/nio/file/attribute/FileAttribute;)Ljava/nio/file/Path;", &[file, string(&mut vm, "p"), attr]);
    assert_eq!(error_class(&vm, err), "java/nio/file/NotDirectoryException");
}

struct RecordingVisitor {
    events: Vec<String>,
    skip_subtree: Option<String>,
    terminate_at: Option<String>,
    skip_siblings: Option<String>,
}

impl RecordingVisitor {
    fn new() -> Self {
        Self { events: Vec::new(), skip_subtree: None, terminate_at: None, skip_siblings: None }
    }
}

impl Bindings for RecordingVisitor {
    fn call(
        &mut self,
        vm: &mut Vm,
        m: &Method,
        _receiver: Option<hzr_java_runtime::Value>,
        args: &[hzr_java_runtime::Value],
    ) -> hzr_java_runtime::Result<Option<hzr_java_runtime::Value>> {
        let path = args.first().and_then(|value| vm.text(*value).ok()).unwrap_or("").to_owned();
        self.events.push(format!("{}:{path}", m.name));
        let result = if m.name == "preVisitDirectory" && self.skip_subtree.as_deref() == Some(path.as_str()) {
            "SKIP_SUBTREE"
        } else if self.terminate_at.as_deref() == Some(path.as_str()) {
            "TERMINATE"
        } else if self.skip_siblings.as_deref() == Some(path.as_str()) {
            "SKIP_SIBLINGS"
        } else {
            "CONTINUE"
        };
        Ok(Some(vm.intern("java/nio/file/FileVisitResult", result)?))
    }
}

#[test]
fn walk_file_tree_invokes_visitor_callbacks() {
    let mut vm = Vm::new(Classes::default(), Limits::default());
    let root = path(&mut vm, "config/walk");
    let a = path(&mut vm, "config/walk/a.txt");
    let sub = path(&mut vm, "config/walk/sub");
    let b = path(&mut vm, "config/walk/sub/b.txt");
    let empty_dir = path(&mut vm, "config/walk/empty");
    call_static!(&mut vm, "java/nio/file/Files", "createDirectories", "(Ljava/nio/file/Path;[Ljava/nio/file/attribute/FileAttribute;)Ljava/nio/file/Path;", &[root, empty(&mut vm, "[Ljava/nio/file/attribute/FileAttribute;")]);
    call_static!(&mut vm, "java/nio/file/Files", "writeString", "(Ljava/nio/file/Path;Ljava/lang/CharSequence;[Ljava/nio/file/OpenOption;)Ljava/nio/file/Path;", &[a, string(&mut vm, "a"), empty(&mut vm, "[Ljava/nio/file/OpenOption;")]);
    call_static!(&mut vm, "java/nio/file/Files", "createDirectories", "(Ljava/nio/file/Path;[Ljava/nio/file/attribute/FileAttribute;)Ljava/nio/file/Path;", &[sub, empty(&mut vm, "[Ljava/nio/file/attribute/FileAttribute;")]);
    call_static!(&mut vm, "java/nio/file/Files", "writeString", "(Ljava/nio/file/Path;Ljava/lang/CharSequence;[Ljava/nio/file/OpenOption;)Ljava/nio/file/Path;", &[b, string(&mut vm, "b"), empty(&mut vm, "[Ljava/nio/file/OpenOption;")]);
    call_static!(&mut vm, "java/nio/file/Files", "createDirectory", "(Ljava/nio/file/Path;[Ljava/nio/file/attribute/FileAttribute;)Ljava/nio/file/Path;", &[empty_dir, empty(&mut vm, "[Ljava/nio/file/attribute/FileAttribute;")]);

    let visitor_object = vm.alloc("java/nio/file/FileVisitor").unwrap();
    let mut visitor = RecordingVisitor::new();
    let result = vm.call_static(&mut visitor, &Method::new("java/nio/file/Files", "walkFileTree", "(Ljava/nio/file/Path;Ljava/nio/file/FileVisitor;)Ljava/nio/file/Path;"), &[root, visitor_object]).unwrap();
    assert_eq!(result, root);
    assert!(visitor.events.contains(&"preVisitDirectory:config/walk".to_owned()));
    assert!(visitor.events.contains(&"visitFile:config/walk/a.txt".to_owned()));
    assert!(visitor.events.contains(&"preVisitDirectory:config/walk/sub".to_owned()));
    assert!(visitor.events.contains(&"visitFile:config/walk/sub/b.txt".to_owned()));
    assert!(visitor.events.contains(&"preVisitDirectory:config/walk/empty".to_owned()));
    assert!(visitor.events.contains(&"postVisitDirectory:config/walk/sub".to_owned()));
    assert!(visitor.events.contains(&"postVisitDirectory:config/walk".to_owned()));
    assert_eq!(visitor.events.len(), 8);

    let mut visitor = RecordingVisitor::new();
    visitor.skip_subtree = Some("config/walk/sub".to_owned());
    vm.call_static(&mut visitor, &Method::new("java/nio/file/Files", "walkFileTree", "(Ljava/nio/file/Path;Ljava/nio/file/FileVisitor;)Ljava/nio/file/Path;"), &[root, visitor_object]).unwrap();
    assert!(visitor.events.contains(&"preVisitDirectory:config/walk/sub".to_owned()));
    assert!(!visitor.events.contains(&"visitFile:config/walk/sub/b.txt".to_owned()));
    assert!(!visitor.events.contains(&"postVisitDirectory:config/walk/sub".to_owned()));

    let mut visitor = RecordingVisitor::new();
    visitor.terminate_at = Some("config/walk/a.txt".to_owned());
    vm.call_static(&mut visitor, &Method::new("java/nio/file/Files", "walkFileTree", "(Ljava/nio/file/Path;Ljava/nio/file/FileVisitor;)Ljava/nio/file/Path;"), &[root, visitor_object]).unwrap();
    assert!(visitor.events.contains(&"visitFile:config/walk/a.txt".to_owned()));
    assert!(!visitor.events.contains(&"preVisitDirectory:config/walk/sub".to_owned()));
    assert!(!visitor.events.contains(&"postVisitDirectory:config/walk".to_owned()));

    let mut visitor = RecordingVisitor::new();
    visitor.skip_siblings = Some("config/walk/a.txt".to_owned());
    vm.call_static(&mut visitor, &Method::new("java/nio/file/Files", "walkFileTree", "(Ljava/nio/file/Path;Ljava/nio/file/FileVisitor;)Ljava/nio/file/Path;"), &[root, visitor_object]).unwrap();
    assert!(visitor.events.contains(&"visitFile:config/walk/a.txt".to_owned()));
    assert!(!visitor.events.contains(&"preVisitDirectory:config/walk/sub".to_owned()));
    assert!(visitor.events.contains(&"postVisitDirectory:config/walk".to_owned()));

    let mut visitor = RecordingVisitor::new();
    let options = empty(&mut vm, "[Ljava/nio/file/FileVisitOption;");
    vm.call_static(&mut visitor, &Method::new("java/nio/file/Files", "walkFileTree", "(Ljava/nio/file/Path;Ljava/util/Set;ILjava/nio/file/FileVisitor;)Ljava/nio/file/Path;"), &[root, options, I(1), visitor_object]).unwrap();
    assert!(visitor.events.contains(&"preVisitDirectory:config/walk/sub".to_owned()));
    assert!(!visitor.events.contains(&"visitFile:config/walk/sub/b.txt".to_owned()));
    assert!(visitor.events.contains(&"postVisitDirectory:config/walk/sub".to_owned()));

    let mut visitor = RecordingVisitor::new();
    let missing = path(&mut vm, "config/walk-missing");
    vm.call_static(&mut visitor, &Method::new("java/nio/file/Files", "walkFileTree", "(Ljava/nio/file/Path;Ljava/nio/file/FileVisitor;)Ljava/nio/file/Path;"), &[missing, visitor_object]).unwrap();
    assert!(visitor.events.iter().any(|event| event.starts_with("visitFileFailed:config/walk-missing")));
    let err = call_static_err!(&mut vm, "java/nio/file/Files", "walkFileTree", "(Ljava/nio/file/Path;Ljava/util/Set;ILjava/nio/file/FileVisitor;)Ljava/nio/file/Path;", &[root, empty(&mut vm, "[Ljava/nio/file/FileVisitOption;"), I(-1), visitor_object]);
    assert_eq!(error_class(&vm, err), "java/lang/IllegalArgumentException");
}

#[test]
fn interface_owner_dispatch_for_nio_types() {
    let mut vm = Vm::new(Classes::default(), Limits::default());
    let config = path(&mut vm, "config");
    call_static!(&mut vm, "java/nio/file/Files", "createDirectories", "(Ljava/nio/file/Path;[Ljava/nio/file/attribute/FileAttribute;)Ljava/nio/file/Path;", &[config, empty(&mut vm, "[Ljava/nio/file/attribute/FileAttribute;")]);
    let file_path = path(&mut vm, "config/iface.txt");
    call_static!(&mut vm, "java/nio/file/Files", "writeString", "(Ljava/nio/file/Path;Ljava/lang/CharSequence;[Ljava/nio/file/OpenOption;)Ljava/nio/file/Path;", &[file_path, string(&mut vm, "abcdef"), empty(&mut vm, "[Ljava/nio/file/OpenOption;")]);
    let read = option(&mut vm, "java/nio/file/StandardOpenOption", "READ");
    let write = option(&mut vm, "java/nio/file/StandardOpenOption", "WRITE");
    let options = vm.sequence("[Ljava/nio/file/OpenOption;", &[read, write]).unwrap();
    let channel = call_static!(&mut vm, "java/nio/channels/FileChannel", "open", "(Ljava/nio/file/Path;[Ljava/nio/file/OpenOption;)Ljava/nio/channels/FileChannel;", &[file_path, options]);
    let buffer = call_static!(&mut vm, "java/nio/ByteBuffer", "allocate", "(I)Ljava/nio/ByteBuffer;", &[I(4)]);
    assert_eq!(call!(&mut vm, channel, "java/nio/channels/ReadableByteChannel", "read", "(Ljava/nio/ByteBuffer;)I", &[buffer]), I(4));
    call!(&mut vm, buffer, "java/nio/ByteBuffer", "flip", "()Ljava/nio/ByteBuffer;", &[]);
    assert_eq!(call!(&mut vm, buffer, "java/nio/ByteBuffer", "getInt", "()I", &[]), I(0x61626364));
    let write_buffer = call_static!(&mut vm, "java/nio/ByteBuffer", "wrap", "([B)Ljava/nio/ByteBuffer;", &[bytes(&mut vm, b"XY")]);
    assert_eq!(call!(&mut vm, channel, "java/nio/channels/WritableByteChannel", "write", "(Ljava/nio/ByteBuffer;)I", &[write_buffer]), I(2));
    assert_eq!(call!(&mut vm, channel, "java/nio/channels/ByteChannel", "write", "(Ljava/nio/ByteBuffer;)I", &[write_buffer]), I(0));
    assert_eq!(call!(&mut vm, channel, "java/nio/channels/SeekableByteChannel", "position", "(J)Ljava/nio/channels/SeekableByteChannel;", &[J(0)]), channel);
    assert_eq!(call!(&mut vm, channel, "java/nio/channels/SeekableByteChannel", "size", "()J", &[]), J(6));
    assert_eq!(call!(&mut vm, channel, "java/nio/channels/SeekableByteChannel", "truncate", "(J)Ljava/nio/channels/SeekableByteChannel;", &[J(4)]), channel);
    assert_eq!(call!(&mut vm, channel, "java/nio/channels/Channel", "isOpen", "()Z", &[]), I(1));
    let mapped = call!(&mut vm, channel, "java/nio/channels/FileChannel", "map", "(Ljava/nio/channels/FileChannel$MapMode;JJ)Ljava/nio/MappedByteBuffer;", &[option(&mut vm, "java/nio/channels/FileChannel$MapMode", "READ_WRITE"), J(0), J(4)]);
    assert_eq!(call!(&mut vm, mapped, "java/nio/Buffer", "capacity", "()I", &[]), I(4));
    assert_eq!(call!(&mut vm, mapped, "java/nio/Buffer", "limit", "()I", &[]), I(4));
    assert_eq!(call!(&mut vm, mapped, "java/nio/Buffer", "position", "()I", &[]), I(0));
    assert_eq!(call!(&mut vm, mapped, "java/nio/Buffer", "remaining", "()I", &[]), I(4));
    assert_eq!(call!(&mut vm, mapped, "java/nio/ByteBuffer", "getInt", "()I", &[]), I(0x61626364));
    call!(&mut vm, mapped, "java/nio/ByteBuffer", "putInt", "(II)Ljava/nio/ByteBuffer;", &[I(0), I(0x01020304)]);
    call!(&mut vm, mapped, "java/nio/Buffer", "position", "(I)Ljava/nio/Buffer;", &[I(0)]);
    call!(&mut vm, mapped, "java/nio/MappedByteBuffer", "force", "()Ljava/nio/MappedByteBuffer;", &[]);
    call!(&mut vm, mapped, "java/nio/MappedByteBuffer", "load", "()Ljava/nio/MappedByteBuffer;", &[]);
    assert_eq!(call!(&mut vm, mapped, "java/nio/MappedByteBuffer", "isLoaded", "()Z", &[]), I(1));
    assert_eq!(call!(&mut vm, mapped, "java/lang/Comparable", "compareTo", "(Ljava/lang/Object;)I", &[call_static!(&mut vm, "java/nio/ByteBuffer", "wrap", "([B)Ljava/nio/ByteBuffer;", &[bytes(&mut vm, b"\x01\x02\x03\x04")])]), I(0));
    assert_eq!(call!(&mut vm, channel, "java/nio/channels/InterruptibleChannel", "close", "()V", &[]), Void);
    assert_eq!(call!(&mut vm, channel, "java/nio/channels/Channel", "isOpen", "()Z", &[]), I(0));

    let path_a = path(&mut vm, "config/a");
    let path_b = path(&mut vm, "config/b");
    assert!(call!(&mut vm, path_a, "java/lang/Comparable", "compareTo", "(Ljava/lang/Object;)I", &[path_b]).int().unwrap() < 0);
    let path_iter = call!(&mut vm, path_a, "java/lang/Iterable", "iterator", "()Ljava/util/Iterator;", &[]);
    assert_eq!(call!(&mut vm, path_iter, "java/util/Iterator", "hasNext", "()Z", &[]), I(1));
    let fs = call_static!(&mut vm, "java/nio/file/FileSystems", "getDefault", "()Ljava/nio/file/FileSystem;", &[]);
    let service = call!(&mut vm, fs, "java/nio/file/FileSystem", "newWatchService", "()Ljava/nio/file/WatchService;", &[]);
    let create_kind = option(&mut vm, "java/nio/file/StandardWatchEventKinds", "ENTRY_CREATE");
    let kinds = vm.sequence("[Ljava/nio/file/WatchEvent$Kind;", &[create_kind]).unwrap();
    let modifiers = empty(&mut vm, "[Ljava/nio/file/WatchEvent$Modifier;");
    let key = call!(&mut vm, config, "java/nio/file/Watchable", "register", "(Ljava/nio/file/WatchService;[Ljava/nio/file/WatchEvent$Kind;[Ljava/nio/file/WatchEvent$Modifier;)Ljava/nio/file/WatchKey;", &[service, kinds, modifiers]);
    call!(&mut vm, key, "java/nio/file/WatchKey", "cancel", "()V", &[]);
    call!(&mut vm, service, "java/io/Closeable", "close", "()V", &[]);
    call!(&mut vm, service, "java/lang/AutoCloseable", "close", "()V", &[]);
    call!(&mut vm, fs, "java/io/Closeable", "close", "()V", &[]);
    call!(&mut vm, fs, "java/lang/AutoCloseable", "close", "()V", &[]);

    let file_name = string(&mut vm, "config/iface.txt");
    let file = vm.construct(&mut (), "java/io/File", "(Ljava/lang/String;)V", &[file_name]).unwrap();
    let file2 = vm.construct(&mut (), "java/io/File", "(Ljava/lang/String;)V", &[file_name]).unwrap();
    assert_eq!(call!(&mut vm, file, "java/lang/Comparable", "compareTo", "(Ljava/lang/Object;)I", &[file2]), I(0));
    let ft = call_static!(&mut vm, "java/nio/file/attribute/FileTime", "fromMillis", "(J)Ljava/nio/file/attribute/FileTime;", &[J(10)]);
    let ft2 = call_static!(&mut vm, "java/nio/file/attribute/FileTime", "fromMillis", "(J)Ljava/nio/file/attribute/FileTime;", &[J(20)]);
    assert!(call!(&mut vm, ft, "java/lang/Comparable", "compareTo", "(Ljava/lang/Object;)I", &[ft2]).int().unwrap() < 0);
    let inst = call_static!(&mut vm, "java/time/Instant", "ofEpochMilli", "(J)Ljava/time/Instant;", &[J(10)]);
    let inst2 = call_static!(&mut vm, "java/time/Instant", "ofEpochMilli", "(J)Ljava/time/Instant;", &[J(20)]);
    assert!(call!(&mut vm, inst, "java/lang/Comparable", "compareTo", "(Ljava/lang/Object;)I", &[inst2]).int().unwrap() < 0);

    let lock_channel = call_static!(&mut vm, "java/nio/channels/FileChannel", "open", "(Ljava/nio/file/Path;[Ljava/nio/file/OpenOption;)Ljava/nio/channels/FileChannel;", &[file_path, options]);
    let lock = call!(&mut vm, lock_channel, "java/nio/channels/FileChannel", "lock", "()Ljava/nio/channels/FileLock;", &[]);
    call!(&mut vm, lock, "java/io/Closeable", "close", "()V", &[]);
    let lock = call!(&mut vm, lock_channel, "java/nio/channels/FileChannel", "lock", "()Ljava/nio/channels/FileLock;", &[]);
    call!(&mut vm, lock, "java/lang/AutoCloseable", "close", "()V", &[]);
    call!(&mut vm, lock_channel, "java/io/Closeable", "close", "()V", &[]);

    let input = call_static!(&mut vm, "java/nio/file/Files", "newInputStream", "(Ljava/nio/file/Path;[Ljava/nio/file/OpenOption;)Ljava/io/InputStream;", &[file_path, empty(&mut vm, "[Ljava/nio/file/OpenOption;")]);
    call!(&mut vm, input, "java/io/Closeable", "close", "()V", &[]);
    let input = call_static!(&mut vm, "java/nio/file/Files", "newInputStream", "(Ljava/nio/file/Path;[Ljava/nio/file/OpenOption;)Ljava/io/InputStream;", &[file_path, empty(&mut vm, "[Ljava/nio/file/OpenOption;")]);
    call!(&mut vm, input, "java/lang/AutoCloseable", "close", "()V", &[]);
    let output = call_static!(&mut vm, "java/nio/file/Files", "newOutputStream", "(Ljava/nio/file/Path;[Ljava/nio/file/OpenOption;)Ljava/io/OutputStream;", &[path(&mut vm, "config/iface-out.txt"), empty(&mut vm, "[Ljava/nio/file/OpenOption;")]);
    call!(&mut vm, output, "java/io/Closeable", "close", "()V", &[]);
    let output = call_static!(&mut vm, "java/nio/file/Files", "newOutputStream", "(Ljava/nio/file/Path;[Ljava/nio/file/OpenOption;)Ljava/io/OutputStream;", &[path(&mut vm, "config/iface-out2.txt"), empty(&mut vm, "[Ljava/nio/file/OpenOption;")]);
    call!(&mut vm, output, "java/lang/AutoCloseable", "close", "()V", &[]);

    let writer = call_static!(&mut vm, "java/nio/file/Files", "newBufferedWriter", "(Ljava/nio/file/Path;[Ljava/nio/file/OpenOption;)Ljava/io/BufferedWriter;", &[path(&mut vm, "config/iface-writer.txt"), empty(&mut vm, "[Ljava/nio/file/OpenOption;")]);
    call!(&mut vm, writer, "java/io/Writer", "write", "(Ljava/lang/String;)V", &[string(&mut vm, "one")]);
    call!(&mut vm, writer, "java/io/Writer", "newLine", "()V", &[]);
    call!(&mut vm, writer, "java/lang/Appendable", "append", "(Ljava/lang/CharSequence;)Ljava/lang/Appendable;", &[string(&mut vm, "two")]);
    call!(&mut vm, writer, "java/io/Flushable", "flush", "()V", &[]);
    call!(&mut vm, writer, "java/io/Closeable", "close", "()V", &[]);
    let writer = call_static!(&mut vm, "java/nio/file/Files", "newBufferedWriter", "(Ljava/nio/file/Path;[Ljava/nio/file/OpenOption;)Ljava/io/BufferedWriter;", &[path(&mut vm, "config/iface-writer2.txt"), empty(&mut vm, "[Ljava/nio/file/OpenOption;")]);
    call!(&mut vm, writer, "java/lang/AutoCloseable", "close", "()V", &[]);
    let reader_path = path(&mut vm, "config/iface-reader.txt");
    call_static!(&mut vm, "java/nio/file/Files", "writeString", "(Ljava/nio/file/Path;Ljava/lang/CharSequence;[Ljava/nio/file/OpenOption;)Ljava/nio/file/Path;", &[reader_path, string(&mut vm, "abc"), empty(&mut vm, "[Ljava/nio/file/OpenOption;")]);
    let charset = vm.intern("java/nio/charset/Charset", "UTF-8").unwrap();
    let reader = call_static!(&mut vm, "java/nio/file/Files", "newBufferedReader", "(Ljava/nio/file/Path;Ljava/nio/charset/Charset;)Ljava/io/BufferedReader;", &[reader_path, charset]);
    assert_eq!(call!(&mut vm, reader, "java/io/Reader", "read", "()I", &[]), I(i32::from(b'a')));
    call!(&mut vm, reader, "java/io/Closeable", "close", "()V", &[]);
    let reader = call_static!(&mut vm, "java/nio/file/Files", "newBufferedReader", "(Ljava/nio/file/Path;Ljava/nio/charset/Charset;)Ljava/io/BufferedReader;", &[reader_path, charset]);
    call!(&mut vm, reader, "java/lang/AutoCloseable", "close", "()V", &[]);

    let dir_stream = call_static!(&mut vm, "java/nio/file/Files", "newDirectoryStream", "(Ljava/nio/file/Path;)Ljava/nio/file/DirectoryStream;", &[config]);
    let dir_iter = call!(&mut vm, dir_stream, "java/lang/Iterable", "iterator", "()Ljava/util/Iterator;", &[]);
    assert_eq!(call!(&mut vm, dir_iter, "java/util/Iterator", "hasNext", "()Z", &[]), I(1));
    call!(&mut vm, dir_stream, "java/io/Closeable", "close", "()V", &[]);
    let dir_stream = call_static!(&mut vm, "java/nio/file/Files", "newDirectoryStream", "(Ljava/nio/file/Path;)Ljava/nio/file/DirectoryStream;", &[config]);
    call!(&mut vm, dir_stream, "java/lang/AutoCloseable", "close", "()V", &[]);

    let stream = call_static!(&mut vm, "java/nio/file/Files", "list", "(Ljava/nio/file/Path;)Ljava/util/stream/Stream;", &[config]);
    let stream_iter = call!(&mut vm, stream, "java/util/stream/BaseStream", "iterator", "()Ljava/util/Iterator;", &[]);
    assert_eq!(call!(&mut vm, stream_iter, "java/util/Iterator", "hasNext", "()Z", &[]), I(1));
    call!(&mut vm, stream, "java/util/stream/BaseStream", "onClose", "(Ljava/lang/Runnable;)Ljava/util/stream/BaseStream;", &[Null]);
    call!(&mut vm, stream, "java/util/stream/BaseStream", "close", "()V", &[]);
    let stream = call_static!(&mut vm, "java/nio/file/Files", "list", "(Ljava/nio/file/Path;)Ljava/util/stream/Stream;", &[config]);
    call!(&mut vm, stream, "java/lang/AutoCloseable", "close", "()V", &[]);

    let nofollow = empty(&mut vm, "[Ljava/nio/file/LinkOption;");
    let basic_view = call_static!(&mut vm, "java/nio/file/Files", "getFileAttributeView", "(Ljava/nio/file/Path;Ljava/lang/Class;[Ljava/nio/file/LinkOption;)Ljava/nio/file/attribute/FileAttributeView;", &[file_path, class(&mut vm, "java/nio/file/attribute/BasicFileAttributeView"), nofollow]);
    assert_eq!(text_of!(&mut vm, call!(&mut vm, basic_view, "java/nio/file/attribute/FileAttributeView", "name", "()Ljava/lang/String;", &[])), "basic");
    let basic_attrs = call!(&mut vm, basic_view, "java/nio/file/attribute/BasicFileAttributeView", "readAttributes", "()Ljava/nio/file/attribute/BasicFileAttributes;", &[]);
    assert_eq!(call!(&mut vm, basic_attrs, "java/nio/file/attribute/BasicFileAttributes", "size", "()J", &[]), J(4));
    let time = call_static!(&mut vm, "java/nio/file/attribute/FileTime", "fromMillis", "(J)Ljava/nio/file/attribute/FileTime;", &[J(1234)]);
    call!(&mut vm, basic_view, "java/nio/file/attribute/BasicFileAttributeView", "setTimes", "(Ljava/nio/file/attribute/FileTime;Ljava/nio/file/attribute/FileTime;Ljava/nio/file/attribute/FileTime;)V", &[time, time, time]);
    call!(&mut vm, basic_view, "java/nio/file/attribute/BasicFileAttributeView", "setAttribute", "(Ljava/lang/String;Ljava/lang/Object;)V", &[string(&mut vm, "lastModifiedTime"), time]);
    let posix_view = call_static!(&mut vm, "java/nio/file/Files", "getFileAttributeView", "(Ljava/nio/file/Path;Ljava/lang/Class;[Ljava/nio/file/LinkOption;)Ljava/nio/file/attribute/FileAttributeView;", &[file_path, class(&mut vm, "java/nio/file/attribute/PosixFileAttributeView"), nofollow]);
    let perms = call_static!(&mut vm, "java/nio/file/attribute/PosixFilePermissions", "fromString", "(Ljava/lang/String;)Ljava/util/Set;", &[string(&mut vm, "rwx------")]);
    call!(&mut vm, posix_view, "java/nio/file/attribute/PosixFileAttributeView", "setPermissions", "(Ljava/util/Set;)V", &[perms]);
    let lookup = call!(&mut vm, fs, "java/nio/file/FileSystem", "getUserPrincipalLookupService", "()Ljava/nio/file/attribute/UserPrincipalLookupService;", &[]);
    let owner = call!(&mut vm, lookup, "java/nio/file/attribute/UserPrincipalLookupService", "lookupPrincipalByName", "(Ljava/lang/String;)Ljava/nio/file/attribute/UserPrincipal;", &[string(&mut vm, "alice")]);
    let group = call!(&mut vm, lookup, "java/nio/file/attribute/UserPrincipalLookupService", "lookupPrincipalByGroupName", "(Ljava/lang/String;)Ljava/nio/file/attribute/GroupPrincipal;", &[string(&mut vm, "staff")]);
    call!(&mut vm, posix_view, "java/nio/file/attribute/PosixFileAttributeView", "setOwner", "(Ljava/nio/file/attribute/UserPrincipal;)V", &[owner]);
    call!(&mut vm, posix_view, "java/nio/file/attribute/PosixFileAttributeView", "setGroup", "(Ljava/nio/file/attribute/GroupPrincipal;)V", &[group]);
    assert_eq!(text_of!(&mut vm, call!(&mut vm, posix_view, "java/nio/file/attribute/PosixFileAttributeView", "getOwner", "()Ljava/nio/file/attribute/UserPrincipal;", &[])), "");
    let view_owner = call!(&mut vm, posix_view, "java/nio/file/attribute/PosixFileAttributeView", "getOwner", "()Ljava/nio/file/attribute/UserPrincipal;", &[]);
    assert_eq!(text_of!(&mut vm, call!(&mut vm, view_owner, "java/nio/file/attribute/UserPrincipal", "getName", "()Ljava/lang/String;", &[])), "alice");
    let view_group = call!(&mut vm, posix_view, "java/nio/file/attribute/PosixFileAttributeView", "getGroup", "()Ljava/nio/file/attribute/GroupPrincipal;", &[]);
    assert_eq!(text_of!(&mut vm, call!(&mut vm, view_group, "java/nio/file/attribute/GroupPrincipal", "getName", "()Ljava/lang/String;", &[])), "staff");
    let dos_view = call_static!(&mut vm, "java/nio/file/Files", "getFileAttributeView", "(Ljava/nio/file/Path;Ljava/lang/Class;[Ljava/nio/file/LinkOption;)Ljava/nio/file/attribute/FileAttributeView;", &[file_path, class(&mut vm, "java/nio/file/attribute/DosFileAttributeView"), nofollow]);
    call!(&mut vm, dos_view, "java/nio/file/attribute/DosFileAttributeView", "setReadOnly", "(Z)V", &[I(0)]);
    call!(&mut vm, dos_view, "java/nio/file/attribute/DosFileAttributeView", "setHidden", "(Z)V", &[I(0)]);
    call!(&mut vm, dos_view, "java/nio/file/attribute/DosFileAttributeView", "setArchive", "(Z)V", &[I(0)]);
    call!(&mut vm, dos_view, "java/nio/file/attribute/DosFileAttributeView", "setSystem", "(Z)V", &[I(0)]);
    let owner_view = call_static!(&mut vm, "java/nio/file/Files", "getFileAttributeView", "(Ljava/nio/file/Path;Ljava/lang/Class;[Ljava/nio/file/LinkOption;)Ljava/nio/file/attribute/FileAttributeView;", &[file_path, class(&mut vm, "java/nio/file/attribute/FileOwnerAttributeView"), nofollow]);
    let owner_view_owner = call!(&mut vm, owner_view, "java/nio/file/attribute/FileOwnerAttributeView", "getOwner", "()Ljava/nio/file/attribute/UserPrincipal;", &[]);
    assert_eq!(text_of!(&mut vm, call!(&mut vm, owner_view_owner, "java/nio/file/attribute/UserPrincipal", "getName", "()Ljava/lang/String;", &[])), "alice");
    call!(&mut vm, owner_view, "java/nio/file/attribute/FileOwnerAttributeView", "setOwner", "(Ljava/nio/file/attribute/UserPrincipal;)V", &[owner]);
    let user_view = call_static!(&mut vm, "java/nio/file/Files", "getFileAttributeView", "(Ljava/nio/file/Path;Ljava/lang/Class;[Ljava/nio/file/LinkOption;)Ljava/nio/file/attribute/FileAttributeView;", &[file_path, class(&mut vm, "java/nio/file/attribute/UserDefinedFileAttributeView"), nofollow]);
    let user_list = call!(&mut vm, user_view, "java/nio/file/attribute/UserDefinedFileAttributeView", "list", "()Ljava/util/List;", &[]);
    assert_eq!(vm.obj(user_list).unwrap().elements.len(), 0);
    let err = call_err!(&mut vm, user_view, "java/nio/file/attribute/UserDefinedFileAttributeView", "size", "(Ljava/lang/String;)I", &[string(&mut vm, "x")]);
    assert_eq!(error_class(&vm, err), "java/nio/file/FileSystemException");
    let user_buffer = call_static!(&mut vm, "java/nio/ByteBuffer", "allocate", "(I)Ljava/nio/ByteBuffer;", &[I(1)]);
    let err = call_err!(&mut vm, user_view, "java/nio/file/attribute/UserDefinedFileAttributeView", "read", "(Ljava/lang/String;Ljava/nio/ByteBuffer;)I", &[string(&mut vm, "x"), user_buffer]);
    assert_eq!(error_class(&vm, err), "java/nio/file/FileSystemException");
    assert_eq!(call!(&mut vm, user_view, "java/nio/file/attribute/UserDefinedFileAttributeView", "write", "(Ljava/lang/String;Ljava/nio/ByteBuffer;)I", &[string(&mut vm, "x"), call_static!(&mut vm, "java/nio/ByteBuffer", "allocate", "(I)Ljava/nio/ByteBuffer;", &[I(0)])]), I(0));
    call!(&mut vm, user_view, "java/nio/file/attribute/UserDefinedFileAttributeView", "delete", "(Ljava/lang/String;)V", &[string(&mut vm, "x")]);

    let attr = call_static!(&mut vm, "java/nio/file/attribute/PosixFilePermissions", "asFileAttribute", "(Ljava/util/Set;)Ljava/nio/file/attribute/FileAttribute;", &[perms]);
    assert_eq!(text_of!(&mut vm, call!(&mut vm, attr, "java/nio/file/attribute/FileAttribute", "name", "()Ljava/lang/String;", &[])), "posix:permissions");
    assert_eq!(call!(&mut vm, attr, "java/nio/file/attribute/FileAttribute", "value", "()Ljava/lang/Object;", &[]), perms);
    assert_eq!(text_of!(&mut vm, call!(&mut vm, owner, "java/nio/file/attribute/UserPrincipal", "toString", "()Ljava/lang/String;", &[])), "alice");
    assert_eq!(call!(&mut vm, owner, "java/nio/file/attribute/UserPrincipal", "equals", "(Ljava/lang/Object;)Z", &[owner]), I(1));
    assert!(call!(&mut vm, owner, "java/nio/file/attribute/UserPrincipal", "hashCode", "()I", &[]).int().unwrap() != 0);
    assert_eq!(text_of!(&mut vm, call!(&mut vm, group, "java/nio/file/attribute/GroupPrincipal", "toString", "()Ljava/lang/String;", &[])), "staff");

    let store = call_static!(&mut vm, "java/nio/file/Files", "getFileStore", "(Ljava/nio/file/Path;)Ljava/nio/file/FileStore;", &[file_path]);
    assert_eq!(text_of!(&mut vm, call!(&mut vm, store, "java/nio/file/FileStore", "name", "()Ljava/lang/String;", &[])), "memory");
    assert_eq!(text_of!(&mut vm, call!(&mut vm, store, "java/nio/file/FileStore", "type", "()Ljava/lang/String;", &[])), "memory");
    assert_eq!(call!(&mut vm, store, "java/nio/file/FileStore", "isReadOnly", "()Z", &[]), I(0));
    assert!(call!(&mut vm, store, "java/nio/file/FileStore", "getTotalSpace", "()J", &[]).long().unwrap() > 0);
    assert!(call!(&mut vm, store, "java/nio/file/FileStore", "getUsableSpace", "()J", &[]).long().unwrap() > 0);
    assert!(call!(&mut vm, store, "java/nio/file/FileStore", "getUnallocatedSpace", "()J", &[]).long().unwrap() > 0);
    assert_eq!(call!(&mut vm, store, "java/nio/file/FileStore", "supportsFileAttributeView", "(Ljava/lang/String;)Z", &[string(&mut vm, "posix")]), I(1));
    assert_eq!(text_of!(&mut vm, call!(&mut vm, store, "java/nio/file/FileStore", "toString", "()Ljava/lang/String;", &[])), "FileStore[memory]");
    let provider = call!(&mut vm, fs, "java/nio/file/FileSystem", "provider", "()Ljava/nio/file/spi/FileSystemProvider;", &[]);
    assert_eq!(text_of!(&mut vm, call!(&mut vm, provider, "java/nio/file/spi/FileSystemProvider", "getScheme", "()Ljava/lang/String;", &[])), "file");
    assert_eq!(text_of!(&mut vm, call!(&mut vm, provider, "java/nio/file/spi/FileSystemProvider", "toString", "()Ljava/lang/String;", &[])), "FileSystemProvider[file]");

    assert!(vm.is_instance(&(), mapped, "java/nio/ByteBuffer"));
    assert!(vm.is_instance(&(), mapped, "java/nio/Buffer"));
    assert!(vm.is_instance(&(), mapped, "java/lang/Comparable"));
    assert!(vm.is_instance(&(), channel, "java/nio/channels/SeekableByteChannel"));
    assert!(vm.is_instance(&(), channel, "java/nio/channels/ByteChannel"));
    assert!(vm.is_instance(&(), channel, "java/nio/channels/Channel"));
    assert!(vm.is_instance(&(), channel, "java/io/Closeable"));
    assert!(vm.is_instance(&(), writer, "java/io/Writer"));
    assert!(vm.is_instance(&(), writer, "java/lang/Appendable"));
    assert!(vm.is_instance(&(), writer, "java/io/Flushable"));
    assert!(vm.is_instance(&(), reader, "java/io/Reader"));
    assert!(vm.is_instance(&(), dir_stream, "java/lang/Iterable"));
    assert!(vm.is_instance(&(), dir_stream, "java/io/Closeable"));
    assert!(vm.is_instance(&(), stream, "java/util/stream/BaseStream"));
    assert!(vm.is_instance(&(), stream, "java/lang/AutoCloseable"));
    assert!(vm.is_instance(&(), path_a, "java/lang/Comparable"));
    assert!(vm.is_instance(&(), path_a, "java/lang/Iterable"));
    assert!(vm.is_instance(&(), path_a, "java/nio/file/Watchable"));
    assert!(vm.is_instance(&(), file, "java/lang/Comparable"));
    assert!(vm.is_instance(&(), ft, "java/lang/Comparable"));
    assert!(vm.is_instance(&(), inst, "java/lang/Comparable"));
    assert!(vm.is_instance(&(), posix_view, "java/nio/file/attribute/BasicFileAttributeView"));
    assert!(vm.is_instance(&(), posix_view, "java/nio/file/attribute/FileOwnerAttributeView"));
    assert!(vm.is_instance(&(), posix_view, "java/nio/file/attribute/FileAttributeView"));
    assert!(vm.is_instance(&(), group, "java/nio/file/attribute/UserPrincipal"));
}

struct Cleanup(std::path::PathBuf);

impl Drop for Cleanup {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

#[test]
fn sandboxed_real_filesystem_nio_and_symlink_boundaries() {
    let root = std::env::temp_dir().join(format!("hzr-nio-sandbox-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(root.join("config")).unwrap();
    std::fs::create_dir_all(root.join("game")).unwrap();
    std::fs::create_dir_all(root.join("outside")).unwrap();
    std::fs::write(root.join("outside/secret.txt"), b"secret").unwrap();
    let _cleanup = Cleanup(root.clone());
    let mut vm = Vm::new(Classes::default(), Limits::default());
    vm.fs = VirtualFs::sandboxed(root.clone());
    let nofollow = empty(&mut vm, "[Ljava/nio/file/LinkOption;");
    let real = path(&mut vm, "config/real.txt");
    call_static!(&mut vm, "java/nio/file/Files", "writeString", "(Ljava/nio/file/Path;Ljava/lang/CharSequence;[Ljava/nio/file/OpenOption;)Ljava/nio/file/Path;", &[real, string(&mut vm, "hello"), empty(&mut vm, "[Ljava/nio/file/OpenOption;")]);
    assert_eq!(text_of!(&mut vm, call_static!(&mut vm, "java/nio/file/Files", "readString", "(Ljava/nio/file/Path;)Ljava/lang/String;", &[real])), "hello");
    assert_eq!(call_static!(&mut vm, "java/nio/file/Files", "size", "(Ljava/nio/file/Path;)J", &[real]), J(5));
    assert_eq!(call_static!(&mut vm, "java/nio/file/Files", "exists", "(Ljava/nio/file/Path;[Ljava/nio/file/LinkOption;)Z", &[real, nofollow]), I(1));
    assert_eq!(call_static!(&mut vm, "java/nio/file/Files", "isRegularFile", "(Ljava/nio/file/Path;[Ljava/nio/file/LinkOption;)Z", &[real, nofollow]), I(1));
    assert_eq!(call_static!(&mut vm, "java/nio/file/Files", "isDirectory", "(Ljava/nio/file/Path;[Ljava/nio/file/LinkOption;)Z", &[real, nofollow]), I(0));
    let modified = call_static!(&mut vm, "java/nio/file/Files", "getLastModifiedTime", "(Ljava/nio/file/Path;[Ljava/nio/file/LinkOption;)Ljava/nio/file/attribute/FileTime;", &[real, nofollow]);
    assert!(call!(&mut vm, modified, "java/nio/file/attribute/FileTime", "toMillis", "()J", &[]).long().unwrap() > 0);
    let owner = call_static!(&mut vm, "java/nio/file/Files", "getOwner", "(Ljava/nio/file/Path;[Ljava/nio/file/LinkOption;)Ljava/nio/file/attribute/UserPrincipal;", &[real, nofollow]);
    let owner_name = text_of!(&mut vm, call!(&mut vm, owner, "java/nio/file/attribute/UserPrincipal", "getName", "()Ljava/lang/String;", &[]));
    #[cfg(unix)]
    assert!(owner_name.starts_with("uid:"));
    #[cfg(not(unix))]
    assert_eq!(owner_name, "owner");
    let group = call_static!(&mut vm, "java/nio/file/Files", "getAttribute", "(Ljava/nio/file/Path;Ljava/lang/String;[Ljava/nio/file/LinkOption;)Ljava/lang/Object;", &[real, string(&mut vm, "posix:group"), nofollow]);
    let group_name = text_of!(&mut vm, call!(&mut vm, group, "java/nio/file/attribute/GroupPrincipal", "getName", "()Ljava/lang/String;", &[]));
    #[cfg(unix)]
    assert!(group_name.starts_with("gid:"));
    #[cfg(not(unix))]
    assert_eq!(group_name, "group");
    let posix_map = call_static!(&mut vm, "java/nio/file/Files", "readAttributes", "(Ljava/nio/file/Path;Ljava/lang/String;[Ljava/nio/file/LinkOption;)Ljava/util/Map;", &[real, string(&mut vm, "posix:*"), nofollow]);
    assert!(map_get(&vm, posix_map, "permissions").is_some());
    assert!(map_get(&vm, posix_map, "owner").is_some());
    let basic_map = call_static!(&mut vm, "java/nio/file/Files", "readAttributes", "(Ljava/nio/file/Path;Ljava/lang/String;[Ljava/nio/file/LinkOption;)Ljava/util/Map;", &[real, string(&mut vm, "basic:*"), nofollow]);
    assert!(map_get(&vm, basic_map, "fileKey").is_some());
    let store = call_static!(&mut vm, "java/nio/file/Files", "getFileStore", "(Ljava/nio/file/Path;)Ljava/nio/file/FileStore;", &[real]);
    assert_eq!(text_of!(&mut vm, call!(&mut vm, store, "java/nio/file/FileStore", "name", "()Ljava/lang/String;", &[])), "sandbox");
    assert_eq!(text_of!(&mut vm, call!(&mut vm, store, "java/nio/file/FileStore", "type", "()Ljava/lang/String;", &[])), "sandbox");
    assert_eq!(call!(&mut vm, store, "java/nio/file/FileStore", "isReadOnly", "()Z", &[]), I(0));
    assert_eq!(call!(&mut vm, store, "java/nio/file/FileStore", "getTotalSpace", "()J", &[]), J(0));
    assert_eq!(call!(&mut vm, store, "java/nio/file/FileStore", "getUsableSpace", "()J", &[]), J(0));
    assert_eq!(call!(&mut vm, store, "java/nio/file/FileStore", "getUnallocatedSpace", "()J", &[]), J(0));
    assert_eq!(call!(&mut vm, store, "java/nio/file/FileStore", "supportsFileAttributeView", "(Ljava/lang/String;)Z", &[string(&mut vm, "posix")]), I(1));
    let total_value = call!(&mut vm, store, "java/nio/file/FileStore", "getAttribute", "(Ljava/lang/String;)Ljava/lang/Object;", &[string(&mut vm, "totalSpace")]);
    assert_eq!(vm.display(total_value).unwrap(), "0");

    let perms = call_static!(&mut vm, "java/nio/file/attribute/PosixFilePermissions", "fromString", "(Ljava/lang/String;)Ljava/util/Set;", &[string(&mut vm, "rw-------")]);
    call_static!(&mut vm, "java/nio/file/Files", "setPosixFilePermissions", "(Ljava/nio/file/Path;Ljava/util/Set;)Ljava/nio/file/Path;", &[real, perms]);
    let current = call_static!(&mut vm, "java/nio/file/Files", "getPosixFilePermissions", "(Ljava/nio/file/Path;[Ljava/nio/file/LinkOption;)Ljava/util/Set;", &[real, nofollow]);
    assert_eq!(text_of!(&mut vm, call_static!(&mut vm, "java/nio/file/attribute/PosixFilePermissions", "toString", "(Ljava/util/Set;)Ljava/lang/String;", &[current])), if cfg!(unix) { "rw-------" } else { "rw-r--r--" });
    let time = call_static!(&mut vm, "java/nio/file/attribute/FileTime", "fromMillis", "(J)Ljava/nio/file/attribute/FileTime;", &[J(1234567890000)]);
    call_static!(&mut vm, "java/nio/file/Files", "setLastModifiedTime", "(Ljava/nio/file/Path;Ljava/nio/file/attribute/FileTime;)Ljava/nio/file/Path;", &[real, time]);
    let modified = call_static!(&mut vm, "java/nio/file/Files", "getLastModifiedTime", "(Ljava/nio/file/Path;[Ljava/nio/file/LinkOption;)Ljava/nio/file/attribute/FileTime;", &[real, nofollow]);
    assert_eq!(call!(&mut vm, modified, "java/nio/file/attribute/FileTime", "toMillis", "()J", &[]), J(1234567890000));
    let true_value = vm.intern("java/lang/Boolean", "true").unwrap();
    let false_value = vm.intern("java/lang/Boolean", "false").unwrap();
    call_static!(&mut vm, "java/nio/file/Files", "setAttribute", "(Ljava/nio/file/Path;Ljava/lang/String;Ljava/lang/Object;[Ljava/nio/file/LinkOption;)Ljava/nio/file/Path;", &[real, string(&mut vm, "dos:readonly"), true_value, nofollow]);
    assert_eq!(text_of!(&mut vm, call_static!(&mut vm, "java/nio/file/Files", "getAttribute", "(Ljava/nio/file/Path;Ljava/lang/String;[Ljava/nio/file/LinkOption;)Ljava/lang/Object;", &[real, string(&mut vm, "dos:readonly"), nofollow])), "true");
    assert_eq!(call_static!(&mut vm, "java/nio/file/Files", "isWritable", "(Ljava/nio/file/Path;)Z", &[real]), I(0));
    call_static!(&mut vm, "java/nio/file/Files", "setAttribute", "(Ljava/nio/file/Path;Ljava/lang/String;Ljava/lang/Object;[Ljava/nio/file/LinkOption;)Ljava/nio/file/Path;", &[real, string(&mut vm, "dos:readonly"), false_value, nofollow]);
    assert_eq!(call_static!(&mut vm, "java/nio/file/Files", "isWritable", "(Ljava/nio/file/Path;)Z", &[real]), I(1));

    let dir = path(&mut vm, "config/dir");
    call_static!(&mut vm, "java/nio/file/Files", "createDirectory", "(Ljava/nio/file/Path;[Ljava/nio/file/attribute/FileAttribute;)Ljava/nio/file/Path;", &[dir, empty(&mut vm, "[Ljava/nio/file/attribute/FileAttribute;")]);
    let nested = path(&mut vm, "config/a/b");
    call_static!(&mut vm, "java/nio/file/Files", "createDirectories", "(Ljava/nio/file/Path;[Ljava/nio/file/attribute/FileAttribute;)Ljava/nio/file/Path;", &[nested, empty(&mut vm, "[Ljava/nio/file/attribute/FileAttribute;")]);
    let new_file = path(&mut vm, "config/new.txt");
    call_static!(&mut vm, "java/nio/file/Files", "createFile", "(Ljava/nio/file/Path;[Ljava/nio/file/attribute/FileAttribute;)Ljava/nio/file/Path;", &[new_file, empty(&mut vm, "[Ljava/nio/file/attribute/FileAttribute;")]);
    let temp = call_static!(&mut vm, "java/nio/file/Files", "createTempFile", "(Ljava/nio/file/Path;Ljava/lang/String;Ljava/lang/String;[Ljava/nio/file/attribute/FileAttribute;)Ljava/nio/file/Path;", &[dir, string(&mut vm, "pre"), string(&mut vm, "suf"), empty(&mut vm, "[Ljava/nio/file/attribute/FileAttribute;")]);
    assert!(text_of!(&mut vm, temp).starts_with("config/dir/pre"));
    let temp_dir = call_static!(&mut vm, "java/nio/file/Files", "createTempDirectory", "(Ljava/nio/file/Path;Ljava/lang/String;[Ljava/nio/file/attribute/FileAttribute;)Ljava/nio/file/Path;", &[dir, string(&mut vm, "dir"), empty(&mut vm, "[Ljava/nio/file/attribute/FileAttribute;")]);
    assert!(text_of!(&mut vm, temp_dir).starts_with("config/dir/dir"));
    let hard = path(&mut vm, "config/hard.txt");
    call_static!(&mut vm, "java/nio/file/Files", "createLink", "(Ljava/nio/file/Path;Ljava/nio/file/Path;)Ljava/nio/file/Path;", &[hard, real]);
    // Only Unix metadata exposes an inode shared by hard links.
    #[cfg(unix)]
    assert_eq!(call_static!(&mut vm, "java/nio/file/Files", "isSameFile", "(Ljava/nio/file/Path;Ljava/nio/file/Path;)Z", &[hard, real]), I(1));
    assert_eq!(text_of!(&mut vm, call_static!(&mut vm, "java/nio/file/Files", "readString", "(Ljava/nio/file/Path;)Ljava/lang/String;", &[hard])), "hello");
    call_static!(&mut vm, "java/nio/file/Files", "delete", "(Ljava/nio/file/Path;)V", &[hard]);
    assert_eq!(text_of!(&mut vm, call_static!(&mut vm, "java/nio/file/Files", "readString", "(Ljava/nio/file/Path;)Ljava/lang/String;", &[real])), "hello");

    let copied = path(&mut vm, "config/copied.txt");
    let copy_attrs = option(&mut vm, "java/nio/file/StandardCopyOption", "COPY_ATTRIBUTES");
    call_static!(&mut vm, "java/nio/file/Files", "copy", "(Ljava/nio/file/Path;Ljava/nio/file/Path;[Ljava/nio/file/CopyOption;)Ljava/nio/file/Path;", &[real, copied, copy_attrs]);
    assert_eq!(text_of!(&mut vm, call_static!(&mut vm, "java/nio/file/Files", "readString", "(Ljava/nio/file/Path;)Ljava/lang/String;", &[copied])), "hello");
    let copied_perms = call_static!(&mut vm, "java/nio/file/Files", "getPosixFilePermissions", "(Ljava/nio/file/Path;[Ljava/nio/file/LinkOption;)Ljava/util/Set;", &[copied, nofollow]);
    assert_eq!(text_of!(&mut vm, call_static!(&mut vm, "java/nio/file/attribute/PosixFilePermissions", "toString", "(Ljava/util/Set;)Ljava/lang/String;", &[copied_perms])), if cfg!(unix) { "rw-------" } else { "rw-r--r--" });
    let moved = path(&mut vm, "config/moved.txt");
    let atomic = option(&mut vm, "java/nio/file/StandardCopyOption", "ATOMIC_MOVE");
    let replace = option(&mut vm, "java/nio/file/StandardCopyOption", "REPLACE_EXISTING");
    let move_options = vm.sequence("[Ljava/nio/file/CopyOption;", &[atomic, replace]).unwrap();
    call_static!(&mut vm, "java/nio/file/Files", "move", "(Ljava/nio/file/Path;Ljava/nio/file/Path;[Ljava/nio/file/CopyOption;)Ljava/nio/file/Path;", &[copied, moved, move_options]);
    assert_eq!(call_static!(&mut vm, "java/nio/file/Files", "exists", "(Ljava/nio/file/Path;[Ljava/nio/file/LinkOption;)Z", &[copied, nofollow]), I(0));
    assert_eq!(text_of!(&mut vm, call_static!(&mut vm, "java/nio/file/Files", "readString", "(Ljava/nio/file/Path;)Ljava/lang/String;", &[moved])), "hello");
    let moved2 = path(&mut vm, "config/moved2.txt");
    let replace_options = vm.sequence("[Ljava/nio/file/CopyOption;", &[replace]).unwrap();
    call_static!(&mut vm, "java/nio/file/Files", "move", "(Ljava/nio/file/Path;Ljava/nio/file/Path;[Ljava/nio/file/CopyOption;)Ljava/nio/file/Path;", &[moved, moved2, replace_options]);
    assert_eq!(text_of!(&mut vm, call_static!(&mut vm, "java/nio/file/Files", "readString", "(Ljava/nio/file/Path;)Ljava/lang/String;", &[moved2])), "hello");

    let append_path = path(&mut vm, "config/append.txt");
    call_static!(&mut vm, "java/nio/file/Files", "writeString", "(Ljava/nio/file/Path;Ljava/lang/CharSequence;[Ljava/nio/file/OpenOption;)Ljava/nio/file/Path;", &[append_path, string(&mut vm, "A"), empty(&mut vm, "[Ljava/nio/file/OpenOption;")]);
    let append = option(&mut vm, "java/nio/file/StandardOpenOption", "APPEND");
    let create = option(&mut vm, "java/nio/file/StandardOpenOption", "CREATE");
    let write = option(&mut vm, "java/nio/file/StandardOpenOption", "WRITE");
    let read = option(&mut vm, "java/nio/file/StandardOpenOption", "READ");
    let truncate = option(&mut vm, "java/nio/file/StandardOpenOption", "TRUNCATE_EXISTING");
    let append_options = vm.sequence("[Ljava/nio/file/OpenOption;", &[append, create]).unwrap();
    let output = call_static!(&mut vm, "java/nio/file/Files", "newOutputStream", "(Ljava/nio/file/Path;[Ljava/nio/file/OpenOption;)Ljava/io/OutputStream;", &[append_path, append_options]);
    call!(&mut vm, output, "java/io/OutputStream", "write", "([B)V", &[bytes(&mut vm, b"B")]);
    call!(&mut vm, output, "java/io/OutputStream", "close", "()V", &[]);
    assert_eq!(text_of!(&mut vm, call_static!(&mut vm, "java/nio/file/Files", "readString", "(Ljava/nio/file/Path;)Ljava/lang/String;", &[append_path])), "AB");
    let writer_path = path(&mut vm, "config/writer.txt");
    call_static!(&mut vm, "java/nio/file/Files", "writeString", "(Ljava/nio/file/Path;Ljava/lang/CharSequence;[Ljava/nio/file/OpenOption;)Ljava/nio/file/Path;", &[writer_path, string(&mut vm, "abcdef"), empty(&mut vm, "[Ljava/nio/file/OpenOption;")]);
    let write_options = vm.sequence("[Ljava/nio/file/OpenOption;", &[write]).unwrap();
    let writer = call_static!(&mut vm, "java/nio/file/Files", "newBufferedWriter", "(Ljava/nio/file/Path;[Ljava/nio/file/OpenOption;)Ljava/io/BufferedWriter;", &[writer_path, write_options]);
    call!(&mut vm, writer, "java/io/Writer", "write", "(Ljava/lang/String;)V", &[string(&mut vm, "XY")]);
    call!(&mut vm, writer, "java/io/Writer", "close", "()V", &[]);
    assert_eq!(text_of!(&mut vm, call_static!(&mut vm, "java/nio/file/Files", "readString", "(Ljava/nio/file/Path;)Ljava/lang/String;", &[writer_path])), "XYcdef");
    let charset = vm.intern("java/nio/charset/Charset", "UTF-8").unwrap();
    let reader = call_static!(&mut vm, "java/nio/file/Files", "newBufferedReader", "(Ljava/nio/file/Path;Ljava/nio/charset/Charset;)Ljava/io/BufferedReader;", &[writer_path, charset]);
    assert_eq!(text_of!(&mut vm, call!(&mut vm, reader, "java/io/BufferedReader", "readLine", "()Ljava/lang/String;", &[])), "XYcdef");
    call!(&mut vm, reader, "java/io/Reader", "close", "()V", &[]);

    let channel_path = path(&mut vm, "config/channel.txt");
    let channel_options = vm.sequence("[Ljava/nio/file/OpenOption;", &[read, write, create, truncate]).unwrap();
    let channel = call_static!(&mut vm, "java/nio/channels/FileChannel", "open", "(Ljava/nio/file/Path;[Ljava/nio/file/OpenOption;)Ljava/nio/channels/FileChannel;", &[channel_path, channel_options]);
    let hello = call_static!(&mut vm, "java/nio/ByteBuffer", "wrap", "([B)Ljava/nio/ByteBuffer;", &[bytes(&mut vm, b"hello")]);
    assert_eq!(call!(&mut vm, channel, "java/nio/channels/FileChannel", "write", "(Ljava/nio/ByteBuffer;)I", &[hello]), I(5));
    let mapped = call!(&mut vm, channel, "java/nio/channels/FileChannel", "map", "(Ljava/nio/channels/FileChannel$MapMode;JJ)Ljava/nio/MappedByteBuffer;", &[option(&mut vm, "java/nio/channels/FileChannel$MapMode", "READ_WRITE"), J(0), J(5)]);
    call!(&mut vm, mapped, "java/nio/ByteBuffer", "put", "(IB)Ljava/nio/ByteBuffer;", &[I(0), I(i32::from(b'H'))]);
    call!(&mut vm, mapped, "java/nio/MappedByteBuffer", "force", "()Ljava/nio/MappedByteBuffer;", &[]);
    assert_eq!(text_of!(&mut vm, call_static!(&mut vm, "java/nio/file/Files", "readString", "(Ljava/nio/file/Path;)Ljava/lang/String;", &[channel_path])), "Hello");
    let lock = call!(&mut vm, channel, "java/nio/channels/FileChannel", "tryLock", "()Ljava/nio/channels/FileLock;", &[]);
    assert_eq!(call!(&mut vm, lock, "java/nio/channels/FileLock", "isValid", "()Z", &[]), I(1));
    call!(&mut vm, lock, "java/nio/channels/FileLock", "release", "()V", &[]);
    call!(&mut vm, channel, "java/nio/channels/FileChannel", "close", "()V", &[]);

    let delete_real = path(&mut vm, "config/delete-real.txt");
    let delete_real_options = open_options(&mut vm, &["WRITE", "CREATE", "DELETE_ON_CLOSE"]);
    let delete_real_channel = call_static!(&mut vm, "java/nio/channels/FileChannel", "open", "(Ljava/nio/file/Path;[Ljava/nio/file/OpenOption;)Ljava/nio/channels/FileChannel;", &[delete_real, delete_real_options]);
    let delete_payload = call_static!(&mut vm, "java/nio/ByteBuffer", "wrap", "([B)Ljava/nio/ByteBuffer;", &[bytes(&mut vm, b"x")]);
    assert_eq!(call!(&mut vm, delete_real_channel, "java/nio/channels/FileChannel", "write", "(Ljava/nio/ByteBuffer;)I", &[delete_payload]), I(1));
    call!(&mut vm, delete_real_channel, "java/nio/channels/FileChannel", "close", "()V", &[]);
    assert_eq!(call_static!(&mut vm, "java/nio/file/Files", "exists", "(Ljava/nio/file/Path;[Ljava/nio/file/LinkOption;)Z", &[delete_real, nofollow]), I(0));
    let sync_real = path(&mut vm, "config/sync-real.txt");
    let sync_real_options = open_options(&mut vm, &["WRITE", "CREATE", "TRUNCATE_EXISTING", "SYNC"]);
    let sync_real_channel = call_static!(&mut vm, "java/nio/channels/FileChannel", "open", "(Ljava/nio/file/Path;[Ljava/nio/file/OpenOption;)Ljava/nio/channels/FileChannel;", &[sync_real, sync_real_options]);
    let sync_payload = call_static!(&mut vm, "java/nio/ByteBuffer", "wrap", "([B)Ljava/nio/ByteBuffer;", &[bytes(&mut vm, b"sync")]);
    assert_eq!(call!(&mut vm, sync_real_channel, "java/nio/channels/FileChannel", "write", "(Ljava/nio/ByteBuffer;)I", &[sync_payload]), I(4));
    call!(&mut vm, sync_real_channel, "java/nio/channels/FileChannel", "close", "()V", &[]);
    assert_eq!(text_of!(&mut vm, call_static!(&mut vm, "java/nio/file/Files", "readString", "(Ljava/nio/file/Path;)Ljava/lang/String;", &[sync_real])), "sync");

    let xattr_real = path(&mut vm, "config/xattr-real.txt");
    call_static!(&mut vm, "java/nio/file/Files", "writeString", "(Ljava/nio/file/Path;Ljava/lang/CharSequence;[Ljava/nio/file/OpenOption;)Ljava/nio/file/Path;", &[xattr_real, string(&mut vm, "real"), empty(&mut vm, "[Ljava/nio/file/OpenOption;")]);
    call_static!(&mut vm, "java/nio/file/Files", "setAttribute", "(Ljava/nio/file/Path;Ljava/lang/String;Ljava/lang/Object;[Ljava/nio/file/LinkOption;)Ljava/nio/file/Path;", &[xattr_real, string(&mut vm, "user:meta"), bytes(&mut vm, b"rm"), nofollow]);
    let xattr_real_value = call_static!(&mut vm, "java/nio/file/Files", "getAttribute", "(Ljava/nio/file/Path;Ljava/lang/String;[Ljava/nio/file/LinkOption;)Ljava/lang/Object;", &[xattr_real, string(&mut vm, "user:meta"), nofollow]);
    assert_eq!(byte_values(&vm, xattr_real_value), b"rm");
    let xattr_real_moved = path(&mut vm, "config/xattr-real-moved.txt");
    let atomic_move = option(&mut vm, "java/nio/file/StandardCopyOption", "ATOMIC_MOVE");
    let atomic_options = vm.sequence("[Ljava/nio/file/CopyOption;", &[atomic_move]).unwrap();
    call_static!(&mut vm, "java/nio/file/Files", "move", "(Ljava/nio/file/Path;Ljava/nio/file/Path;[Ljava/nio/file/CopyOption;)Ljava/nio/file/Path;", &[xattr_real, xattr_real_moved, atomic_options]);
    let xattr_moved_value = call_static!(&mut vm, "java/nio/file/Files", "getAttribute", "(Ljava/nio/file/Path;Ljava/lang/String;[Ljava/nio/file/LinkOption;)Ljava/lang/Object;", &[xattr_real_moved, string(&mut vm, "user:meta"), nofollow]);
    assert_eq!(byte_values(&vm, xattr_moved_value), b"rm");
    call_static!(&mut vm, "java/nio/file/Files", "delete", "(Ljava/nio/file/Path;)V", &[xattr_real_moved]);
    call_static!(&mut vm, "java/nio/file/Files", "writeString", "(Ljava/nio/file/Path;Ljava/lang/CharSequence;[Ljava/nio/file/OpenOption;)Ljava/nio/file/Path;", &[xattr_real_moved, string(&mut vm, "fresh"), empty(&mut vm, "[Ljava/nio/file/OpenOption;")]);
    let xattr_fresh = call_static!(&mut vm, "java/nio/file/Files", "readAttributes", "(Ljava/nio/file/Path;Ljava/lang/String;[Ljava/nio/file/LinkOption;)Ljava/util/Map;", &[xattr_real_moved, string(&mut vm, "user:*"), nofollow]);
    assert_eq!(vm.obj(xattr_fresh).unwrap().elements.len(), 0);

    #[cfg(unix)]
    {
        let link = path(&mut vm, "config/link.txt");
        call_static!(&mut vm, "java/nio/file/Files", "createSymbolicLink", "(Ljava/nio/file/Path;Ljava/nio/file/Path;[Ljava/nio/file/attribute/FileAttribute;)Ljava/nio/file/Path;", &[link, path(&mut vm, "real.txt"), empty(&mut vm, "[Ljava/nio/file/attribute/FileAttribute;")]);
        assert_eq!(call_static!(&mut vm, "java/nio/file/Files", "isSymbolicLink", "(Ljava/nio/file/Path;)Z", &[link]), I(1));
        assert_eq!(text_of!(&mut vm, call_static!(&mut vm, "java/nio/file/Files", "readSymbolicLink", "(Ljava/nio/file/Path;)Ljava/nio/file/Path;", &[link])), "real.txt");
        assert_eq!(call_static!(&mut vm, "java/nio/file/Files", "exists", "(Ljava/nio/file/Path;[Ljava/nio/file/LinkOption;)Z", &[link, nofollow]), I(0));
        let nofollow_option = option(&mut vm, "java/nio/file/LinkOption", "NOFOLLOW_LINKS");
        let nofollow_array = vm.sequence("[Ljava/nio/file/LinkOption;", &[nofollow_option]).unwrap();
        assert_eq!(call_static!(&mut vm, "java/nio/file/Files", "exists", "(Ljava/nio/file/Path;[Ljava/nio/file/LinkOption;)Z", &[link, nofollow_array]), I(1));
        assert_eq!(call_static!(&mut vm, "java/nio/file/Files", "isRegularFile", "(Ljava/nio/file/Path;[Ljava/nio/file/LinkOption;)Z", &[link, nofollow_array]), I(0));
        let link_attrs = call_static!(&mut vm, "java/nio/file/Files", "readAttributes", "(Ljava/nio/file/Path;Ljava/lang/Class;[Ljava/nio/file/LinkOption;)Ljava/lang/Object;", &[link, class(&mut vm, "java/nio/file/attribute/BasicFileAttributes"), nofollow_array]);
        assert_eq!(call!(&mut vm, link_attrs, "java/nio/file/attribute/BasicFileAttributes", "isSymbolicLink", "()Z", &[]), I(1));
        let err = call_static_err!(&mut vm, "java/nio/file/Files", "readAttributes", "(Ljava/nio/file/Path;Ljava/lang/Class;[Ljava/nio/file/LinkOption;)Ljava/lang/Object;", &[link, class(&mut vm, "java/nio/file/attribute/BasicFileAttributes"), nofollow]);
        assert_eq!(error_class(&vm, err), "java/io/IOException");
        let err = call_static_err!(&mut vm, "java/nio/file/Files", "readString", "(Ljava/nio/file/Path;)Ljava/lang/String;", &[link]);
        assert_eq!(error_class(&vm, err), "java/io/IOException");
        let link_time = call_static!(&mut vm, "java/nio/file/Files", "getLastModifiedTime", "(Ljava/nio/file/Path;[Ljava/nio/file/LinkOption;)Ljava/nio/file/attribute/FileTime;", &[link, nofollow_array]);
        assert!(call!(&mut vm, link_time, "java/nio/file/attribute/FileTime", "toMillis", "()J", &[]).long().unwrap() > 0);
        let err = call_static_err!(&mut vm, "java/nio/file/Files", "getLastModifiedTime", "(Ljava/nio/file/Path;[Ljava/nio/file/LinkOption;)Ljava/nio/file/attribute/FileTime;", &[link, nofollow]);
        assert_eq!(error_class(&vm, err), "java/io/IOException");
        call_static!(&mut vm, "java/nio/file/Files", "delete", "(Ljava/nio/file/Path;)V", &[link]);
        assert_eq!(call_static!(&mut vm, "java/nio/file/Files", "exists", "(Ljava/nio/file/Path;[Ljava/nio/file/LinkOption;)Z", &[link, nofollow_array]), I(0));
    }

    for (name, target) in [("config/escape-link", "../outside/secret.txt"), ("config/abs-link", "/etc/passwd"), ("config/back-link", "..\\outside")] {
        let err = call_static_err!(&mut vm, "java/nio/file/Files", "createSymbolicLink", "(Ljava/nio/file/Path;Ljava/nio/file/Path;[Ljava/nio/file/attribute/FileAttribute;)Ljava/nio/file/Path;", &[path(&mut vm, name), path(&mut vm, target), empty(&mut vm, "[Ljava/nio/file/attribute/FileAttribute;")]);
        assert_eq!(error_class(&vm, err), "java/io/IOException", "{name}");
    }
    #[cfg(unix)]
    {
        let dir_link = path(&mut vm, "config/dir-link");
        call_static!(&mut vm, "java/nio/file/Files", "createSymbolicLink", "(Ljava/nio/file/Path;Ljava/nio/file/Path;[Ljava/nio/file/attribute/FileAttribute;)Ljava/nio/file/Path;", &[dir_link, path(&mut vm, "dir"), empty(&mut vm, "[Ljava/nio/file/attribute/FileAttribute;")]);
        assert_eq!(call_static!(&mut vm, "java/nio/file/Files", "isDirectory", "(Ljava/nio/file/Path;[Ljava/nio/file/LinkOption;)Z", &[dir_link, nofollow]), I(0));
        assert_eq!(call_static!(&mut vm, "java/nio/file/Files", "isDirectory", "(Ljava/nio/file/Path;[Ljava/nio/file/LinkOption;)Z", &[dir_link, nofollow_array]), I(0));
        let err = call_static_err!(&mut vm, "java/nio/file/Files", "list", "(Ljava/nio/file/Path;)Ljava/util/stream/Stream;", &[dir_link]);
        assert_eq!(error_class(&vm, err), "java/io/IOException");
        call_static!(&mut vm, "java/nio/file/Files", "delete", "(Ljava/nio/file/Path;)V", &[dir_link]);
    }

    for bad in ["../outside/secret.txt", "/outside/secret.txt", "config/../outside/secret.txt", "config/../../outside/secret.txt", "config\\evil.txt", "config/evil\0.txt", "other/file.txt"] {
        let err = call_static_err!(&mut vm, "java/nio/file/Files", "writeString", "(Ljava/nio/file/Path;Ljava/lang/CharSequence;[Ljava/nio/file/OpenOption;)Ljava/nio/file/Path;", &[path(&mut vm, bad), string(&mut vm, "x"), empty(&mut vm, "[Ljava/nio/file/OpenOption;")]);
        assert_eq!(error_class(&vm, err), "java/io/IOException", "{bad}");
    }
    assert_eq!(call_static!(&mut vm, "java/nio/file/Files", "exists", "(Ljava/nio/file/Path;[Ljava/nio/file/LinkOption;)Z", &[path(&mut vm, "../outside/secret.txt"), nofollow]), I(0));
    let err = call_static_err!(&mut vm, "java/nio/file/Files", "readString", "(Ljava/nio/file/Path;)Ljava/lang/String;", &[path(&mut vm, "../outside/secret.txt")]);
    assert_eq!(error_class(&vm, err), "java/io/IOException");
    let err = call_static_err!(&mut vm, "java/nio/file/Files", "createDirectory", "(Ljava/nio/file/Path;[Ljava/nio/file/attribute/FileAttribute;)Ljava/nio/file/Path;", &[path(&mut vm, "other"), empty(&mut vm, "[Ljava/nio/file/attribute/FileAttribute;")]);
    assert_eq!(error_class(&vm, err), "java/io/IOException");
    assert_eq!(text_of!(&mut vm, call_static!(&mut vm, "java/nio/file/Files", "readString", "(Ljava/nio/file/Path;)Ljava/lang/String;", &[path(&mut vm, "/config/real.txt")])), "hello");

    let nonempty = path(&mut vm, "config/nonempty");
    call_static!(&mut vm, "java/nio/file/Files", "createDirectories", "(Ljava/nio/file/Path;[Ljava/nio/file/attribute/FileAttribute;)Ljava/nio/file/Path;", &[path(&mut vm, "config/nonempty/sub"), empty(&mut vm, "[Ljava/nio/file/attribute/FileAttribute;")]);
    call_static!(&mut vm, "java/nio/file/Files", "writeString", "(Ljava/nio/file/Path;Ljava/lang/CharSequence;[Ljava/nio/file/OpenOption;)Ljava/nio/file/Path;", &[path(&mut vm, "config/nonempty/sub/f.txt"), string(&mut vm, "x"), empty(&mut vm, "[Ljava/nio/file/OpenOption;")]);
    let err = call_static_err!(&mut vm, "java/nio/file/Files", "delete", "(Ljava/nio/file/Path;)V", &[nonempty]);
    assert_eq!(error_class(&vm, err), "java/nio/file/DirectoryNotEmptyException");
    let nonempty_name = string(&mut vm, "config/nonempty");
    let nonempty_file = vm.construct(&mut (), "java/io/File", "(Ljava/lang/String;)V", &[nonempty_name]).unwrap();
    assert_eq!(call!(&mut vm, nonempty_file, "java/io/File", "delete", "()Z", &[]), I(0));
    call_static!(&mut vm, "java/nio/file/Files", "delete", "(Ljava/nio/file/Path;)V", &[path(&mut vm, "config/nonempty/sub/f.txt")]);
    call_static!(&mut vm, "java/nio/file/Files", "delete", "(Ljava/nio/file/Path;)V", &[path(&mut vm, "config/nonempty/sub")]);
    call_static!(&mut vm, "java/nio/file/Files", "delete", "(Ljava/nio/file/Path;)V", &[nonempty]);

    let watch_dir = path(&mut vm, "config/watch");
    call_static!(&mut vm, "java/nio/file/Files", "createDirectories", "(Ljava/nio/file/Path;[Ljava/nio/file/attribute/FileAttribute;)Ljava/nio/file/Path;", &[watch_dir, empty(&mut vm, "[Ljava/nio/file/attribute/FileAttribute;")]);
    let fs = call_static!(&mut vm, "java/nio/file/FileSystems", "getDefault", "()Ljava/nio/file/FileSystem;", &[]);
    let service = call!(&mut vm, fs, "java/nio/file/FileSystem", "newWatchService", "()Ljava/nio/file/WatchService;", &[]);
    let create_kind = option(&mut vm, "java/nio/file/StandardWatchEventKinds", "ENTRY_CREATE");
    let modify_kind = option(&mut vm, "java/nio/file/StandardWatchEventKinds", "ENTRY_MODIFY");
    let delete_kind = option(&mut vm, "java/nio/file/StandardWatchEventKinds", "ENTRY_DELETE");
    let kinds = vm.sequence("[Ljava/nio/file/WatchEvent$Kind;", &[create_kind, modify_kind, delete_kind]).unwrap();
    let modifiers = empty(&mut vm, "[Ljava/nio/file/WatchEvent$Modifier;");
    let key = call!(&mut vm, watch_dir, "java/nio/file/Path", "register", "(Ljava/nio/file/WatchService;[Ljava/nio/file/WatchEvent$Kind;[Ljava/nio/file/WatchEvent$Modifier;)Ljava/nio/file/WatchKey;", &[service, kinds, modifiers]);
    let watched = path(&mut vm, "config/watch/w.txt");
    call_static!(&mut vm, "java/nio/file/Files", "writeString", "(Ljava/nio/file/Path;Ljava/lang/CharSequence;[Ljava/nio/file/OpenOption;)Ljava/nio/file/Path;", &[watched, string(&mut vm, "one"), empty(&mut vm, "[Ljava/nio/file/OpenOption;")]);
    assert_eq!(call!(&mut vm, service, "java/nio/file/WatchService", "poll", "()Ljava/nio/file/WatchKey;", &[]), key);
    let events = call!(&mut vm, key, "java/nio/file/WatchKey", "pollEvents", "()Ljava/util/List;", &[]);
    let event = vm.obj(events).unwrap().elements[0];
    assert_eq!(text_of!(&mut vm, call!(&mut vm, event, "java/nio/file/WatchEvent", "kind", "()Ljava/nio/file/WatchEvent$Kind;", &[])), "ENTRY_CREATE");
    call_static!(&mut vm, "java/nio/file/Files", "writeString", "(Ljava/nio/file/Path;Ljava/lang/CharSequence;[Ljava/nio/file/OpenOption;)Ljava/nio/file/Path;", &[watched, string(&mut vm, "two"), empty(&mut vm, "[Ljava/nio/file/OpenOption;")]);
    assert_eq!(call!(&mut vm, service, "java/nio/file/WatchService", "poll", "()Ljava/nio/file/WatchKey;", &[]), key);
    let events = call!(&mut vm, key, "java/nio/file/WatchKey", "pollEvents", "()Ljava/util/List;", &[]);
    let event = vm.obj(events).unwrap().elements[0];
    assert_eq!(text_of!(&mut vm, call!(&mut vm, event, "java/nio/file/WatchEvent", "kind", "()Ljava/nio/file/WatchEvent$Kind;", &[])), "ENTRY_MODIFY");
    call_static!(&mut vm, "java/nio/file/Files", "delete", "(Ljava/nio/file/Path;)V", &[watched]);
    assert_eq!(call!(&mut vm, service, "java/nio/file/WatchService", "poll", "()Ljava/nio/file/WatchKey;", &[]), key);
    let events = call!(&mut vm, key, "java/nio/file/WatchKey", "pollEvents", "()Ljava/util/List;", &[]);
    let event = vm.obj(events).unwrap().elements[0];
    assert_eq!(text_of!(&mut vm, call!(&mut vm, event, "java/nio/file/WatchEvent", "kind", "()Ljava/nio/file/WatchEvent$Kind;", &[])), "ENTRY_DELETE");
    call!(&mut vm, service, "java/nio/file/WatchService", "close", "()V", &[]);

    let mut visitor = RecordingVisitor::new();
    let visitor_object = vm.alloc("java/nio/file/FileVisitor").unwrap();
    vm.call_static(&mut visitor, &Method::new("java/nio/file/Files", "walkFileTree", "(Ljava/nio/file/Path;Ljava/nio/file/FileVisitor;)Ljava/nio/file/Path;"), &[dir, visitor_object]).unwrap();
    assert!(visitor.events.iter().any(|event| event.starts_with("preVisitDirectory:config/dir")));
    let matcher = vm.alloc("java/util/function/BiPredicate").unwrap();
    let visit_options = empty(&mut vm, "[Ljava/nio/file/FileVisitOption;");
    let found = vm.call_static(&mut AcceptAll, &Method::new("java/nio/file/Files", "find", "(Ljava/nio/file/Path;ILjava/util/function/BiPredicate;[Ljava/nio/file/FileVisitOption;)Ljava/util/stream/Stream;"), &[dir, I(2), matcher, visit_options]).unwrap();
    let found_list = call!(&mut vm, found, "java/util/stream/Stream", "toList", "()Ljava/util/List;", &[]);
    assert!(vm.obj(found_list).unwrap().elements.len() >= 3);
    let list = call_static!(&mut vm, "java/nio/file/Files", "list", "(Ljava/nio/file/Path;)Ljava/util/stream/Stream;", &[dir]);
    let listed = call!(&mut vm, list, "java/util/stream/Stream", "toList", "()Ljava/util/List;", &[]);
    assert!(vm.obj(listed).unwrap().elements.len() >= 2);
    let dir_stream = call_static!(&mut vm, "java/nio/file/Files", "newDirectoryStream", "(Ljava/nio/file/Path;)Ljava/nio/file/DirectoryStream;", &[dir]);
    let dir_iter = call!(&mut vm, dir_stream, "java/nio/file/DirectoryStream", "iterator", "()Ljava/util/Iterator;", &[]);
    assert_eq!(call!(&mut vm, dir_iter, "java/util/Iterator", "hasNext", "()Z", &[]), I(1));
    call!(&mut vm, dir_stream, "java/nio/file/DirectoryStream", "close", "()V", &[]);
    assert_eq!(call_static!(&mut vm, "java/nio/file/Files", "mismatch", "(Ljava/nio/file/Path;Ljava/nio/file/Path;)J", &[real, real]), J(-1));
    assert_eq!(call_static!(&mut vm, "java/nio/file/Files", "probeContentType", "(Ljava/nio/file/Path;)Ljava/lang/String;", &[real]), Null);
    let file_system = call_static!(&mut vm, "java/nio/file/Files", "getFileSystem", "(Ljava/nio/file/Path;)Ljava/nio/file/FileSystem;", &[real]);
    assert_eq!(vm.kind(file_system).unwrap(), "java/nio/file/FileSystem");
    let hidden_file = path(&mut vm, "config/.hidden");
    call_static!(&mut vm, "java/nio/file/Files", "writeString", "(Ljava/nio/file/Path;Ljava/lang/CharSequence;[Ljava/nio/file/OpenOption;)Ljava/nio/file/Path;", &[hidden_file, string(&mut vm, "h"), empty(&mut vm, "[Ljava/nio/file/OpenOption;")]);
    assert_eq!(call_static!(&mut vm, "java/nio/file/Files", "isHidden", "(Ljava/nio/file/Path;)Z", &[hidden_file]), I(1));
    let err = call_static_err!(&mut vm, "java/nio/file/Files", "createFile", "(Ljava/nio/file/Path;[Ljava/nio/file/attribute/FileAttribute;)Ljava/nio/file/Path;", &[real, empty(&mut vm, "[Ljava/nio/file/attribute/FileAttribute;")]);
    assert_eq!(error_class(&vm, err), "java/nio/file/FileAlreadyExistsException");
    let err = call_static_err!(&mut vm, "java/nio/file/Files", "createDirectory", "(Ljava/nio/file/Path;[Ljava/nio/file/attribute/FileAttribute;)Ljava/nio/file/Path;", &[dir, empty(&mut vm, "[Ljava/nio/file/attribute/FileAttribute;")]);
    assert_eq!(error_class(&vm, err), "java/nio/file/FileAlreadyExistsException");
    let err = call_static_err!(&mut vm, "java/nio/file/Files", "createFile", "(Ljava/nio/file/Path;[Ljava/nio/file/attribute/FileAttribute;)Ljava/nio/file/Path;", &[path(&mut vm, "config/missing-parent/file.txt"), empty(&mut vm, "[Ljava/nio/file/attribute/FileAttribute;")]);
    assert_eq!(error_class(&vm, err), "java/nio/file/NoSuchFileException");
    let err = call_static_err!(&mut vm, "java/nio/file/Files", "delete", "(Ljava/nio/file/Path;)V", &[path(&mut vm, "config/missing-delete")]);
    assert_eq!(error_class(&vm, err), "java/nio/file/NoSuchFileException");
    assert_eq!(call_static!(&mut vm, "java/nio/file/Files", "deleteIfExists", "(Ljava/nio/file/Path;)Z", &[path(&mut vm, "config/missing-delete")]), I(0));
    let err = call_static_err!(&mut vm, "java/nio/file/Files", "readString", "(Ljava/nio/file/Path;)Ljava/lang/String;", &[path(&mut vm, "config/missing-read")]);
    assert_eq!(error_class(&vm, err), "java/nio/file/NoSuchFileException");
    let err = call_static_err!(&mut vm, "java/nio/file/Files", "newInputStream", "(Ljava/nio/file/Path;[Ljava/nio/file/OpenOption;)Ljava/io/InputStream;", &[path(&mut vm, "config/missing-input"), empty(&mut vm, "[Ljava/nio/file/OpenOption;")]);
    assert_eq!(error_class(&vm, err), "java/nio/file/NoSuchFileException");
    let err = call_static_err!(&mut vm, "java/nio/file/Files", "newOutputStream", "(Ljava/nio/file/Path;[Ljava/nio/file/OpenOption;)Ljava/io/OutputStream;", &[path(&mut vm, "config/missing-output"), write_options]);
    assert_eq!(error_class(&vm, err), "java/nio/file/NoSuchFileException");
    let err = call_static_err!(&mut vm, "java/nio/file/Files", "newBufferedWriter", "(Ljava/nio/file/Path;[Ljava/nio/file/OpenOption;)Ljava/io/BufferedWriter;", &[path(&mut vm, "config/missing-writer"), write_options]);
    assert_eq!(error_class(&vm, err), "java/nio/file/NoSuchFileException");
    let err = call_static_err!(&mut vm, "java/nio/file/Files", "newByteChannel", "(Ljava/nio/file/Path;Ljava/util/Set;[Ljava/nio/file/attribute/FileAttribute;)Ljava/nio/channels/SeekableByteChannel;", &[path(&mut vm, "config/missing-channel"), write_options, empty(&mut vm, "[Ljava/nio/file/attribute/FileAttribute;")]);
    assert_eq!(error_class(&vm, err), "java/nio/file/NoSuchFileException");
    let err = call_static_err!(&mut vm, "java/nio/file/Files", "getFileStore", "(Ljava/nio/file/Path;)Ljava/nio/file/FileStore;", &[path(&mut vm, "config/missing-store")]);
    assert_eq!(error_class(&vm, err), "java/nio/file/NoSuchFileException");
    let err = call_static_err!(&mut vm, "java/nio/file/Files", "readSymbolicLink", "(Ljava/nio/file/Path;)Ljava/nio/file/Path;", &[real]);
    assert_eq!(error_class(&vm, err), "java/nio/file/NotLinkException");
    let err = call_static_err!(&mut vm, "java/nio/file/Files", "readSymbolicLink", "(Ljava/nio/file/Path;)Ljava/nio/file/Path;", &[path(&mut vm, "config/missing-link")]);
    assert_eq!(error_class(&vm, err), "java/nio/file/NoSuchFileException");
    let err = call_static_err!(&mut vm, "java/nio/file/Files", "createTempFile", "(Ljava/nio/file/Path;Ljava/lang/String;Ljava/lang/String;[Ljava/nio/file/attribute/FileAttribute;)Ljava/nio/file/Path;", &[path(&mut vm, "config/missing-temp"), string(&mut vm, "p"), string(&mut vm, "s"), empty(&mut vm, "[Ljava/nio/file/attribute/FileAttribute;")]);
    assert_eq!(error_class(&vm, err), "java/nio/file/NoSuchFileException");
    let err = call_static_err!(&mut vm, "java/nio/file/Files", "createTempFile", "(Ljava/nio/file/Path;Ljava/lang/String;Ljava/lang/String;[Ljava/nio/file/attribute/FileAttribute;)Ljava/nio/file/Path;", &[real, string(&mut vm, "p"), string(&mut vm, "s"), empty(&mut vm, "[Ljava/nio/file/attribute/FileAttribute;")]);
    assert_eq!(error_class(&vm, err), "java/nio/file/NotDirectoryException");
    let err = call_static_err!(&mut vm, "java/nio/file/Files", "createTempDirectory", "(Ljava/nio/file/Path;Ljava/lang/String;[Ljava/nio/file/attribute/FileAttribute;)Ljava/nio/file/Path;", &[path(&mut vm, "config/missing-temp"), string(&mut vm, "p"), empty(&mut vm, "[Ljava/nio/file/attribute/FileAttribute;")]);
    assert_eq!(error_class(&vm, err), "java/nio/file/NoSuchFileException");
    let err = call_static_err!(&mut vm, "java/nio/file/Files", "createTempDirectory", "(Ljava/nio/file/Path;Ljava/lang/String;[Ljava/nio/file/attribute/FileAttribute;)Ljava/nio/file/Path;", &[real, string(&mut vm, "p"), empty(&mut vm, "[Ljava/nio/file/attribute/FileAttribute;")]);
    assert_eq!(error_class(&vm, err), "java/nio/file/NotDirectoryException");
}

#[test]
fn file_channel_gather_scatter_and_open_options() {
    let mut vm = Vm::new(Classes::default(), Limits::default());
    let config = path(&mut vm, "config");
    call_static!(&mut vm, "java/nio/file/Files", "createDirectories", "(Ljava/nio/file/Path;[Ljava/nio/file/attribute/FileAttribute;)Ljava/nio/file/Path;", &[config, empty(&mut vm, "[Ljava/nio/file/attribute/FileAttribute;")]);
    let file = path(&mut vm, "config/gather.txt");
    let options = open_options(&mut vm, &["READ", "WRITE", "CREATE", "TRUNCATE_EXISTING"]);
    let channel = call_static!(&mut vm, "java/nio/channels/FileChannel", "open", "(Ljava/nio/file/Path;[Ljava/nio/file/OpenOption;)Ljava/nio/channels/FileChannel;", &[file, options]);
    let first = call_static!(&mut vm, "java/nio/ByteBuffer", "wrap", "([B)Ljava/nio/ByteBuffer;", &[bytes(&mut vm, b"abc")]);
    let second = call_static!(&mut vm, "java/nio/ByteBuffer", "wrap", "([B)Ljava/nio/ByteBuffer;", &[bytes(&mut vm, b"de")]);
    let buffers = vm.sequence("[Ljava/nio/ByteBuffer;", &[first, second]).unwrap();
    assert_eq!(call!(&mut vm, channel, "java/nio/channels/FileChannel", "write", "([Ljava/nio/ByteBuffer;)J", &[buffers]), J(5));
    let zero_write = call_static!(&mut vm, "java/nio/ByteBuffer", "allocate", "(I)Ljava/nio/ByteBuffer;", &[I(0)]);
    let third = call_static!(&mut vm, "java/nio/ByteBuffer", "wrap", "([B)Ljava/nio/ByteBuffer;", &[bytes(&mut vm, b"xy")]);
    let fourth = call_static!(&mut vm, "java/nio/ByteBuffer", "wrap", "([B)Ljava/nio/ByteBuffer;", &[bytes(&mut vm, b"z")]);
    let ranged = vm.sequence("[Ljava/nio/ByteBuffer;", &[zero_write, third, fourth]).unwrap();
    assert_eq!(call!(&mut vm, channel, "java/nio/channels/FileChannel", "write", "([Ljava/nio/ByteBuffer;II)J", &[ranged, I(1), I(2)]), J(3));
    let err = call_err!(&mut vm, channel, "java/nio/channels/FileChannel", "write", "([Ljava/nio/ByteBuffer;II)J", &[ranged, I(-1), I(1)]);
    assert_eq!(error_class(&vm, err), "java/lang/IndexOutOfBoundsException");
    let err = call_err!(&mut vm, channel, "java/nio/channels/FileChannel", "write", "([Ljava/nio/ByteBuffer;II)J", &[ranged, I(0), I(4)]);
    assert_eq!(error_class(&vm, err), "java/lang/IndexOutOfBoundsException");
    call!(&mut vm, channel, "java/nio/channels/FileChannel", "close", "()V", &[]);
    assert_eq!(text_of!(&mut vm, call_static!(&mut vm, "java/nio/file/Files", "readString", "(Ljava/nio/file/Path;)Ljava/lang/String;", &[file])), "abcdexyz");

    let read_options = open_options(&mut vm, &["READ"]);
    let channel = call_static!(&mut vm, "java/nio/channels/FileChannel", "open", "(Ljava/nio/file/Path;[Ljava/nio/file/OpenOption;)Ljava/nio/channels/FileChannel;", &[file, read_options]);
    let a = call_static!(&mut vm, "java/nio/ByteBuffer", "allocate", "(I)Ljava/nio/ByteBuffer;", &[I(2)]);
    let b = call_static!(&mut vm, "java/nio/ByteBuffer", "allocate", "(I)Ljava/nio/ByteBuffer;", &[I(4)]);
    let dsts = vm.sequence("[Ljava/nio/ByteBuffer;", &[a, b]).unwrap();
    assert_eq!(call!(&mut vm, channel, "java/nio/channels/FileChannel", "read", "([Ljava/nio/ByteBuffer;)J", &[dsts]), J(6));
    let a_bytes = call!(&mut vm, a, "java/nio/ByteBuffer", "array", "()[B", &[]);
    let b_bytes = call!(&mut vm, b, "java/nio/ByteBuffer", "array", "()[B", &[]);
    assert_eq!(byte_values(&vm, a_bytes), b"ab");
    assert_eq!(byte_values(&vm, b_bytes), b"cdex");
    call!(&mut vm, channel, "java/nio/channels/FileChannel", "close", "()V", &[]);

    let channel = call_static!(&mut vm, "java/nio/channels/FileChannel", "open", "(Ljava/nio/file/Path;[Ljava/nio/file/OpenOption;)Ljava/nio/channels/FileChannel;", &[file, read_options]);
    let zero = call_static!(&mut vm, "java/nio/ByteBuffer", "allocate", "(I)Ljava/nio/ByteBuffer;", &[I(0)]);
    let two = call_static!(&mut vm, "java/nio/ByteBuffer", "allocate", "(I)Ljava/nio/ByteBuffer;", &[I(2)]);
    let four = call_static!(&mut vm, "java/nio/ByteBuffer", "allocate", "(I)Ljava/nio/ByteBuffer;", &[I(4)]);
    let ranged = vm.sequence("[Ljava/nio/ByteBuffer;", &[zero, two, four]).unwrap();
    assert_eq!(call!(&mut vm, channel, "java/nio/channels/FileChannel", "read", "([Ljava/nio/ByteBuffer;II)J", &[ranged, I(1), I(2)]), J(6));
    let two_bytes = call!(&mut vm, two, "java/nio/ByteBuffer", "array", "()[B", &[]);
    let four_bytes = call!(&mut vm, four, "java/nio/ByteBuffer", "array", "()[B", &[]);
    assert_eq!(byte_values(&vm, two_bytes), b"ab");
    assert_eq!(byte_values(&vm, four_bytes), b"cdex");
    let err = call_err!(&mut vm, channel, "java/nio/channels/FileChannel", "read", "([Ljava/nio/ByteBuffer;II)J", &[ranged, I(0), I(4)]);
    assert_eq!(error_class(&vm, err), "java/lang/IndexOutOfBoundsException");
    call!(&mut vm, channel, "java/nio/channels/FileChannel", "close", "()V", &[]);

    let delete_file = path(&mut vm, "config/delete-on-close.txt");
    let delete_options = open_options(&mut vm, &["WRITE", "CREATE", "DELETE_ON_CLOSE"]);
    let channel = call_static!(&mut vm, "java/nio/channels/FileChannel", "open", "(Ljava/nio/file/Path;[Ljava/nio/file/OpenOption;)Ljava/nio/channels/FileChannel;", &[delete_file, delete_options]);
    let payload = call_static!(&mut vm, "java/nio/ByteBuffer", "wrap", "([B)Ljava/nio/ByteBuffer;", &[bytes(&mut vm, b"bye")]);
    assert_eq!(call!(&mut vm, channel, "java/nio/channels/FileChannel", "write", "(Ljava/nio/ByteBuffer;)I", &[payload]), I(3));
    call!(&mut vm, channel, "java/nio/channels/FileChannel", "close", "()V", &[]);
    assert_eq!(call_static!(&mut vm, "java/nio/file/Files", "exists", "(Ljava/nio/file/Path;[Ljava/nio/file/LinkOption;)Z", &[delete_file, empty(&mut vm, "[Ljava/nio/file/LinkOption;")]), I(0));

    for (name, option_name) in [("sync.txt", "SYNC"), ("dsync.txt", "DSYNC"), ("sparse.txt", "SPARSE")] {
        let target = path(&mut vm, &format!("config/{name}"));
        let opts = open_options(&mut vm, &["WRITE", "CREATE", "TRUNCATE_EXISTING", option_name]);
        let channel = call_static!(&mut vm, "java/nio/channels/FileChannel", "open", "(Ljava/nio/file/Path;[Ljava/nio/file/OpenOption;)Ljava/nio/channels/FileChannel;", &[target, opts]);
        let payload = call_static!(&mut vm, "java/nio/ByteBuffer", "wrap", "([B)Ljava/nio/ByteBuffer;", &[bytes(&mut vm, option_name.as_bytes())]);
        assert_eq!(call!(&mut vm, channel, "java/nio/channels/FileChannel", "write", "(Ljava/nio/ByteBuffer;)I", &[payload]), I(option_name.len() as i32));
        call!(&mut vm, channel, "java/nio/channels/FileChannel", "close", "()V", &[]);
        assert_eq!(text_of!(&mut vm, call_static!(&mut vm, "java/nio/file/Files", "readString", "(Ljava/nio/file/Path;)Ljava/lang/String;", &[target])), option_name);
    }
}

#[test]
fn watch_service_timed_poll_and_negative_timeout() {
    let mut vm = Vm::new(Classes::default(), Limits::default());
    let fs = call_static!(&mut vm, "java/nio/file/FileSystems", "getDefault", "()Ljava/nio/file/FileSystem;", &[]);
    let service = call!(&mut vm, fs, "java/nio/file/FileSystem", "newWatchService", "()Ljava/nio/file/WatchService;", &[]);
    let dir = path(&mut vm, "config/watch-timed");
    call_static!(&mut vm, "java/nio/file/Files", "createDirectories", "(Ljava/nio/file/Path;[Ljava/nio/file/attribute/FileAttribute;)Ljava/nio/file/Path;", &[dir, empty(&mut vm, "[Ljava/nio/file/attribute/FileAttribute;")]);
    let create_kind = option(&mut vm, "java/nio/file/StandardWatchEventKinds", "ENTRY_CREATE");
    let kinds = vm.sequence("[Ljava/nio/file/WatchEvent$Kind;", &[create_kind]).unwrap();
    let modifiers = empty(&mut vm, "[Ljava/nio/file/WatchEvent$Modifier;");
    let key = call!(&mut vm, dir, "java/nio/file/Path", "register", "(Ljava/nio/file/WatchService;[Ljava/nio/file/WatchEvent$Kind;[Ljava/nio/file/WatchEvent$Modifier;)Ljava/nio/file/WatchKey;", &[service, kinds, modifiers]);
    let millis = vm.intern("java/util/concurrent/TimeUnit", "MILLISECONDS").unwrap();
    assert_eq!(call!(&mut vm, service, "java/nio/file/WatchService", "poll", "(JLjava/util/concurrent/TimeUnit;)Ljava/nio/file/WatchKey;", &[J(0), millis]), Null);
    assert_eq!(call!(&mut vm, service, "java/nio/file/WatchService", "poll", "(JLjava/util/concurrent/TimeUnit;)Ljava/nio/file/WatchKey;", &[J(20), millis]), Null);
    let file = path(&mut vm, "config/watch-timed/file.txt");
    call_static!(&mut vm, "java/nio/file/Files", "writeString", "(Ljava/nio/file/Path;Ljava/lang/CharSequence;[Ljava/nio/file/OpenOption;)Ljava/nio/file/Path;", &[file, string(&mut vm, "timed"), empty(&mut vm, "[Ljava/nio/file/OpenOption;")]);
    let polled = call!(&mut vm, service, "java/nio/file/WatchService", "poll", "(JLjava/util/concurrent/TimeUnit;)Ljava/nio/file/WatchKey;", &[J(100), millis]);
    assert_eq!(polled, key);
    let events = call!(&mut vm, key, "java/nio/file/WatchKey", "pollEvents", "()Ljava/util/List;", &[]);
    assert_eq!(vm.obj(events).unwrap().elements.len(), 1);
    assert_eq!(call!(&mut vm, key, "java/nio/file/WatchKey", "reset", "()Z", &[]), I(1));
    assert_eq!(call!(&mut vm, service, "java/nio/file/WatchService", "poll", "(JLjava/util/concurrent/TimeUnit;)Ljava/nio/file/WatchKey;", &[J(0), millis]), Null);
    let err = call_err!(&mut vm, service, "java/nio/file/WatchService", "poll", "(JLjava/util/concurrent/TimeUnit;)Ljava/nio/file/WatchKey;", &[J(-1), millis]);
    assert_eq!(error_class(&vm, err), "java/lang/IllegalArgumentException");
}

#[test]
fn user_defined_attributes_roundtrip_and_lifecycle() {
    let mut vm = Vm::new(Classes::default(), Limits::default());
    let file = path(&mut vm, "config/xattr.txt");
    call_static!(&mut vm, "java/nio/file/Files", "writeString", "(Ljava/nio/file/Path;Ljava/lang/CharSequence;[Ljava/nio/file/OpenOption;)Ljava/nio/file/Path;", &[file, string(&mut vm, "data"), empty(&mut vm, "[Ljava/nio/file/OpenOption;")]);
    let nofollow = empty(&mut vm, "[Ljava/nio/file/LinkOption;");
    let view = call_static!(&mut vm, "java/nio/file/Files", "getFileAttributeView", "(Ljava/nio/file/Path;Ljava/lang/Class;[Ljava/nio/file/LinkOption;)Ljava/nio/file/attribute/FileAttributeView;", &[file, class(&mut vm, "java/nio/file/attribute/UserDefinedFileAttributeView"), nofollow]);
    let source = call_static!(&mut vm, "java/nio/ByteBuffer", "wrap", "([B)Ljava/nio/ByteBuffer;", &[bytes(&mut vm, &[1, 2, 3])]);
    assert_eq!(call!(&mut vm, view, "java/nio/file/attribute/UserDefinedFileAttributeView", "write", "(Ljava/lang/String;Ljava/nio/ByteBuffer;)I", &[string(&mut vm, "meta"), source]), I(3));
    let list = call!(&mut vm, view, "java/nio/file/attribute/UserDefinedFileAttributeView", "list", "()Ljava/util/List;", &[]);
    assert_eq!(vm.obj(list).unwrap().elements.len(), 1);
    assert_eq!(text_of!(&mut vm, vm.obj(list).unwrap().elements[0]), "meta");
    assert_eq!(call!(&mut vm, view, "java/nio/file/attribute/UserDefinedFileAttributeView", "size", "(Ljava/lang/String;)I", &[string(&mut vm, "meta")]), I(3));
    let target = call_static!(&mut vm, "java/nio/ByteBuffer", "allocate", "(I)Ljava/nio/ByteBuffer;", &[I(10)]);
    assert_eq!(call!(&mut vm, view, "java/nio/file/attribute/UserDefinedFileAttributeView", "read", "(Ljava/lang/String;Ljava/nio/ByteBuffer;)I", &[string(&mut vm, "meta"), target]), I(3));
    assert_eq!(call!(&mut vm, target, "java/nio/Buffer", "position", "()I", &[]), I(3));
    let target_bytes = call!(&mut vm, target, "java/nio/ByteBuffer", "array", "()[B", &[]);
    assert_eq!(&byte_values(&vm, target_bytes)[..3], &[1, 2, 3]);
    let small = call_static!(&mut vm, "java/nio/ByteBuffer", "allocate", "(I)Ljava/nio/ByteBuffer;", &[I(2)]);
    let err = call_err!(&mut vm, view, "java/nio/file/attribute/UserDefinedFileAttributeView", "read", "(Ljava/lang/String;Ljava/nio/ByteBuffer;)I", &[string(&mut vm, "meta"), small]);
    assert_eq!(error_class(&vm, err), "java/nio/file/FileSystemException");

    let got = call_static!(&mut vm, "java/nio/file/Files", "getAttribute", "(Ljava/nio/file/Path;Ljava/lang/String;[Ljava/nio/file/LinkOption;)Ljava/lang/Object;", &[file, string(&mut vm, "user:meta"), nofollow]);
    assert_eq!(byte_values(&vm, got), vec![1, 2, 3]);
    call_static!(&mut vm, "java/nio/file/Files", "setAttribute", "(Ljava/nio/file/Path;Ljava/lang/String;Ljava/lang/Object;[Ljava/nio/file/LinkOption;)Ljava/nio/file/Path;", &[file, string(&mut vm, "user:other"), bytes(&mut vm, b"xy"), nofollow]);
    let all = call_static!(&mut vm, "java/nio/file/Files", "readAttributes", "(Ljava/nio/file/Path;Ljava/lang/String;[Ljava/nio/file/LinkOption;)Ljava/util/Map;", &[file, string(&mut vm, "user:*"), nofollow]);
    assert_eq!(byte_values(&vm, map_get(&vm, all, "meta").unwrap()), vec![1, 2, 3]);
    assert_eq!(byte_values(&vm, map_get(&vm, all, "other").unwrap()), b"xy");
    let one = call_static!(&mut vm, "java/nio/file/Files", "readAttributes", "(Ljava/nio/file/Path;Ljava/lang/String;[Ljava/nio/file/LinkOption;)Ljava/util/Map;", &[file, string(&mut vm, "user:meta"), nofollow]);
    assert_eq!(vm.obj(one).unwrap().elements.len(), 2);
    let err = call_static_err!(&mut vm, "java/nio/file/Files", "getAttribute", "(Ljava/nio/file/Path;Ljava/lang/String;[Ljava/nio/file/LinkOption;)Ljava/lang/Object;", &[file, string(&mut vm, "user:missing"), nofollow]);
    assert_eq!(error_class(&vm, err), "java/nio/file/FileSystemException");
    let err = call_static_err!(&mut vm, "java/nio/file/Files", "setAttribute", "(Ljava/nio/file/Path;Ljava/lang/String;Ljava/lang/Object;[Ljava/nio/file/LinkOption;)Ljava/nio/file/Path;", &[file, string(&mut vm, "user:bad/name"), bytes(&mut vm, b"x"), nofollow]);
    assert_eq!(error_class(&vm, err), "java/nio/file/FileSystemException");
    let err = call_static_err!(&mut vm, "java/nio/file/Files", "readAttributes", "(Ljava/nio/file/Path;Ljava/lang/String;[Ljava/nio/file/LinkOption;)Ljava/util/Map;", &[file, string(&mut vm, "user:missing"), nofollow]);
    assert_eq!(error_class(&vm, err), "java/nio/file/FileSystemException");

    let moved = path(&mut vm, "config/xattr-moved.txt");
    let atomic = option(&mut vm, "java/nio/file/StandardCopyOption", "ATOMIC_MOVE");
    call_static!(&mut vm, "java/nio/file/Files", "move", "(Ljava/nio/file/Path;Ljava/nio/file/Path;[Ljava/nio/file/CopyOption;)Ljava/nio/file/Path;", &[file, moved, vm.sequence("[Ljava/nio/file/CopyOption;", &[atomic]).unwrap()]);
    let moved_meta = call_static!(&mut vm, "java/nio/file/Files", "getAttribute", "(Ljava/nio/file/Path;Ljava/lang/String;[Ljava/nio/file/LinkOption;)Ljava/lang/Object;", &[moved, string(&mut vm, "user:meta"), nofollow]);
    assert_eq!(byte_values(&vm, moved_meta), vec![1, 2, 3]);
    let copied = path(&mut vm, "config/xattr-copied.txt");
    let copy_attrs = option(&mut vm, "java/nio/file/StandardCopyOption", "COPY_ATTRIBUTES");
    call_static!(&mut vm, "java/nio/file/Files", "copy", "(Ljava/nio/file/Path;Ljava/nio/file/Path;[Ljava/nio/file/CopyOption;)Ljava/nio/file/Path;", &[moved, copied, vm.sequence("[Ljava/nio/file/CopyOption;", &[copy_attrs]).unwrap()]);
    let copied_other = call_static!(&mut vm, "java/nio/file/Files", "getAttribute", "(Ljava/nio/file/Path;Ljava/lang/String;[Ljava/nio/file/LinkOption;)Ljava/lang/Object;", &[copied, string(&mut vm, "user:other"), nofollow]);
    assert_eq!(byte_values(&vm, copied_other), b"xy");
    let copied_plain = path(&mut vm, "config/xattr-copied-plain.txt");
    call_static!(&mut vm, "java/nio/file/Files", "copy", "(Ljava/nio/file/Path;Ljava/nio/file/Path;[Ljava/nio/file/CopyOption;)Ljava/nio/file/Path;", &[moved, copied_plain, empty(&mut vm, "[Ljava/nio/file/CopyOption;")]);
    let err = call_static_err!(&mut vm, "java/nio/file/Files", "getAttribute", "(Ljava/nio/file/Path;Ljava/lang/String;[Ljava/nio/file/LinkOption;)Ljava/lang/Object;", &[copied_plain, string(&mut vm, "user:meta"), nofollow]);
    assert_eq!(error_class(&vm, err), "java/nio/file/FileSystemException");

    call_static!(&mut vm, "java/nio/file/Files", "delete", "(Ljava/nio/file/Path;)V", &[moved]);
    call_static!(&mut vm, "java/nio/file/Files", "writeString", "(Ljava/nio/file/Path;Ljava/lang/CharSequence;[Ljava/nio/file/OpenOption;)Ljava/nio/file/Path;", &[moved, string(&mut vm, "fresh"), empty(&mut vm, "[Ljava/nio/file/OpenOption;")]);
    let fresh = call_static!(&mut vm, "java/nio/file/Files", "readAttributes", "(Ljava/nio/file/Path;Ljava/lang/String;[Ljava/nio/file/LinkOption;)Ljava/util/Map;", &[moved, string(&mut vm, "user:*"), nofollow]);
    assert_eq!(vm.obj(fresh).unwrap().elements.len(), 0);

    let dir = path(&mut vm, "config/xdir");
    call_static!(&mut vm, "java/nio/file/Files", "createDirectories", "(Ljava/nio/file/Path;[Ljava/nio/file/attribute/FileAttribute;)Ljava/nio/file/Path;", &[dir, empty(&mut vm, "[Ljava/nio/file/attribute/FileAttribute;")]);
    let child = path(&mut vm, "config/xdir/child.txt");
    call_static!(&mut vm, "java/nio/file/Files", "writeString", "(Ljava/nio/file/Path;Ljava/lang/CharSequence;[Ljava/nio/file/OpenOption;)Ljava/nio/file/Path;", &[child, string(&mut vm, "child"), empty(&mut vm, "[Ljava/nio/file/OpenOption;")]);
    call_static!(&mut vm, "java/nio/file/Files", "setAttribute", "(Ljava/nio/file/Path;Ljava/lang/String;Ljava/lang/Object;[Ljava/nio/file/LinkOption;)Ljava/nio/file/Path;", &[dir, string(&mut vm, "user:dir"), bytes(&mut vm, b"d"), nofollow]);
    call_static!(&mut vm, "java/nio/file/Files", "setAttribute", "(Ljava/nio/file/Path;Ljava/lang/String;Ljava/lang/Object;[Ljava/nio/file/LinkOption;)Ljava/nio/file/Path;", &[child, string(&mut vm, "user:child"), bytes(&mut vm, b"c"), nofollow]);
    let dir2 = path(&mut vm, "config/xdir2");
    call_static!(&mut vm, "java/nio/file/Files", "move", "(Ljava/nio/file/Path;Ljava/nio/file/Path;[Ljava/nio/file/CopyOption;)Ljava/nio/file/Path;", &[dir, dir2, empty(&mut vm, "[Ljava/nio/file/CopyOption;")]);
    let dir_attr = call_static!(&mut vm, "java/nio/file/Files", "getAttribute", "(Ljava/nio/file/Path;Ljava/lang/String;[Ljava/nio/file/LinkOption;)Ljava/lang/Object;", &[dir2, string(&mut vm, "user:dir"), nofollow]);
    assert_eq!(byte_values(&vm, dir_attr), b"d");
    let child2 = path(&mut vm, "config/xdir2/child.txt");
    let child_attr = call_static!(&mut vm, "java/nio/file/Files", "getAttribute", "(Ljava/nio/file/Path;Ljava/lang/String;[Ljava/nio/file/LinkOption;)Ljava/lang/Object;", &[child2, string(&mut vm, "user:child"), nofollow]);
    assert_eq!(byte_values(&vm, child_attr), b"c");

    let limit_file = path(&mut vm, "config/xattr-limit.txt");
    call_static!(&mut vm, "java/nio/file/Files", "writeString", "(Ljava/nio/file/Path;Ljava/lang/CharSequence;[Ljava/nio/file/OpenOption;)Ljava/nio/file/Path;", &[limit_file, string(&mut vm, "limit"), empty(&mut vm, "[Ljava/nio/file/OpenOption;")]);
    for index in 0..64 {
        call_static!(&mut vm, "java/nio/file/Files", "setAttribute", "(Ljava/nio/file/Path;Ljava/lang/String;Ljava/lang/Object;[Ljava/nio/file/LinkOption;)Ljava/nio/file/Path;", &[limit_file, string(&mut vm, &format!("user:a{index}")), bytes(&mut vm, b"x"), nofollow]);
    }
    let err = call_static_err!(&mut vm, "java/nio/file/Files", "setAttribute", "(Ljava/nio/file/Path;Ljava/lang/String;Ljava/lang/Object;[Ljava/nio/file/LinkOption;)Ljava/nio/file/Path;", &[limit_file, string(&mut vm, "user:overflow"), bytes(&mut vm, b"x"), nofollow]);
    assert_eq!(error_class(&vm, err), "java/nio/file/FileSystemException");
}

#[test]
fn guest_channel_transfer_uses_guest_methods() {
    let mut sink = ClassFile::new("test/GuestSink", "java/lang/Object", 0x0021).unwrap();
    let writable = sink.class("java/nio/channels/WritableByteChannel").unwrap();
    sink.interfaces.push(writable);
    let object_init = sink.methodref("java/lang/Object", "<init>", "()V", false).unwrap();
    sink.add_method(
        0x0001,
        "<init>",
        "()V",
        Some(Code {
            max_stack: 1,
            max_locals: 1,
            code: vec![0x2a, 0xb7, (object_init >> 8) as u8, object_init as u8, 0xb1],
            handlers: Vec::new(),
            attributes: Vec::new(),
        }),
    );
    let remaining = sink.methodref("java/nio/ByteBuffer", "remaining", "()I", false).unwrap();
    sink.add_method(
        0x0001,
        "write",
        "(Ljava/nio/ByteBuffer;)I",
        Some(Code {
            max_stack: 1,
            max_locals: 2,
            code: vec![0x2b, 0xb6, (remaining >> 8) as u8, remaining as u8, 0xac],
            handlers: Vec::new(),
            attributes: Vec::new(),
        }),
    );
    sink.add_method(
        0x0001,
        "close",
        "()V",
        Some(Code {
            max_stack: 0,
            max_locals: 1,
            code: vec![0xb1],
            handlers: Vec::new(),
            attributes: Vec::new(),
        }),
    );
    sink.add_method(
        0x0001,
        "isOpen",
        "()Z",
        Some(Code {
            max_stack: 1,
            max_locals: 1,
            code: vec![0x04, 0xac],
            handlers: Vec::new(),
            attributes: Vec::new(),
        }),
    );
    let sink_bytes = sink.to_bytes().unwrap();

    let mut source = ClassFile::new("test/GuestSource", "java/lang/Object", 0x0021).unwrap();
    let readable = source.class("java/nio/channels/ReadableByteChannel").unwrap();
    source.interfaces.push(readable);
    let object_init = source.methodref("java/lang/Object", "<init>", "()V", false).unwrap();
    source.add_method(
        0x0001,
        "<init>",
        "()V",
        Some(Code {
            max_stack: 1,
            max_locals: 1,
            code: vec![0x2a, 0xb7, (object_init >> 8) as u8, object_init as u8, 0xb1],
            handlers: Vec::new(),
            attributes: Vec::new(),
        }),
    );
    let put = source.methodref("java/nio/ByteBuffer", "put", "(B)Ljava/nio/ByteBuffer;", false).unwrap();
    source.add_method(
        0x0001,
        "read",
        "(Ljava/nio/ByteBuffer;)I",
        Some(Code {
            max_stack: 2,
            max_locals: 2,
            code: vec![0x2b, 0x10, 0x41, 0xb6, (put >> 8) as u8, put as u8, 0x57, 0x04, 0xac],
            handlers: Vec::new(),
            attributes: Vec::new(),
        }),
    );
    source.add_method(
        0x0001,
        "close",
        "()V",
        Some(Code {
            max_stack: 0,
            max_locals: 1,
            code: vec![0xb1],
            handlers: Vec::new(),
            attributes: Vec::new(),
        }),
    );
    source.add_method(
        0x0001,
        "isOpen",
        "()Z",
        Some(Code {
            max_stack: 1,
            max_locals: 1,
            code: vec![0x04, 0xac],
            handlers: Vec::new(),
            attributes: Vec::new(),
        }),
    );
    let source_bytes = source.to_bytes().unwrap();

    let mut pool = Classes::default();
    pool.insert(&sink_bytes).unwrap();
    pool.insert(&source_bytes).unwrap();
    let mut vm = Vm::new(pool, Limits::default());
    let file = path(&mut vm, "config/guest-transfer.txt");
    call_static!(&mut vm, "java/nio/file/Files", "writeString", "(Ljava/nio/file/Path;Ljava/lang/CharSequence;[Ljava/nio/file/OpenOption;)Ljava/nio/file/Path;", &[file, string(&mut vm, "hello"), empty(&mut vm, "[Ljava/nio/file/OpenOption;")]);
    let read_options = open_options(&mut vm, &["READ"]);
    let channel = call_static!(&mut vm, "java/nio/channels/FileChannel", "open", "(Ljava/nio/file/Path;[Ljava/nio/file/OpenOption;)Ljava/nio/channels/FileChannel;", &[file, read_options]);
    let sink = vm.alloc("test/GuestSink").unwrap();
    assert_eq!(call!(&mut vm, channel, "java/nio/channels/FileChannel", "transferTo", "(JJLjava/nio/channels/WritableByteChannel;)J", &[J(0), J(5), sink]), J(5));
    call!(&mut vm, channel, "java/nio/channels/FileChannel", "close", "()V", &[]);

    let write_options = open_options(&mut vm, &["WRITE", "CREATE", "TRUNCATE_EXISTING"]);
    let channel = call_static!(&mut vm, "java/nio/channels/FileChannel", "open", "(Ljava/nio/file/Path;[Ljava/nio/file/OpenOption;)Ljava/nio/channels/FileChannel;", &[file, write_options]);
    let source = vm.alloc("test/GuestSource").unwrap();
    assert_eq!(call!(&mut vm, channel, "java/nio/channels/FileChannel", "transferFrom", "(Ljava/nio/channels/ReadableByteChannel;JJ)J", &[source, J(0), J(5)]), J(1));
    call!(&mut vm, channel, "java/nio/channels/FileChannel", "close", "()V", &[]);
    assert_eq!(text_of!(&mut vm, call_static!(&mut vm, "java/nio/file/Files", "readString", "(Ljava/nio/file/Path;)Ljava/lang/String;", &[file])), "A");
}
