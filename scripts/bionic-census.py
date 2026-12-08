#!/usr/bin/env python3
"""Count the bionic surface the measured app's own x86_64 libraries need (docs/PLAN-M6.md's A2).

    scripts/bionic-census.py --apk PATH --maps DIR

Why a census and not a list: A2 says the shim has to cover the libraries that actually appear, and the honest way
to size that is to read them out of a real artifact rather than to recall the usual suspects. So this reads the
pinned APK, takes its `lib/x86_64/*.so` members, and prints, per library: what it declares in `DT_NEEDED`, how
many dynamic symbols it defines, and every symbol it imports - grouped by the binding the object gives it, by the
way the object references it, and by the platform library that would have to answer it.

Three things this deliberately does not do, because a census that overstates itself is worse than a short one:

* It does not claim reachability. Whether an imported symbol is on the path of a class initialiser or is never
  called cannot be decided from the file, so every imported symbol is classified by what the file *does* say
  about it: its binding, and whether a relocation references it and of which kind. A `JUMP_SLOT` reference is a
  call through the PLT, a `GLOB_DAT` or `R_X86_64_64` reference is an address the loader must fill before the
  object runs, a TLS relocation is a thread-local access, and a symbol with no reference at all is one the object
  never names in code or data it carries.
* It does not guess a provider for a symbol nothing names. A versioned reference names the file its version
  belongs to in `DT_VERNEED`, and that file is the answer; a name with no version need is decided by the platform
  library whose own version script exports it (`scripts/bionic-maps.py` writes those out), and a name no version
  script exports is printed as uncovered. The family rules are kept as a printed cross-check over the same names,
  never as the verdict.
* It does not guess a provider for a symbol no rule covers. Those are printed by name, under a heading that says
  the rule is missing, rather than folded into a total.
* It does not call one app the population. The entry that quotes this says what the count covers.

Everything it prints is re-derivable from the APK and this file: the APK's sha256 is the one
`scripts/android-object.sh` pins, and the per-library hashes are printed beside the counts.
"""

import hashlib
import os
import re
import struct
import sys
import zipfile

EM_X86_64 = 62
PT_LOAD = 1
PT_DYNAMIC = 2
SHT_SYMTAB = 2
SHT_RELA = 4
SHT_REL = 9
SHT_DYNSYM = 11

DT_NULL = 0
DT_NEEDED = 1
DT_HASH = 4
DT_STRTAB = 5
DT_SYMTAB = 6
DT_STRSZ = 10
DT_SYMENT = 11
DT_RELA = 7
DT_RELASZ = 8
DT_RELAENT = 9
DT_REL = 17
DT_RELSZ = 18
DT_RELENT = 19
DT_PLTRELSZ = 2
DT_PLTREL = 20
DT_JMPREL = 23
DT_VERSYM = 0x6FFFFFF0
DT_VERNEED = 0x6FFFFFFE
DT_VERNEEDNUM = 0x6FFFFFFF

STB_LOCAL = 0
STB_GLOBAL = 1
STB_WEAK = 2

R_X86_64_64 = 1
R_X86_64_GLOB_DAT = 6
R_X86_64_JUMP_SLOT = 7
R_X86_64_TLS_KINDS = {16, 17, 18, 19, 20, 21, 22, 23}

BINDINGS = {STB_LOCAL: "local", STB_GLOBAL: "global", STB_WEAK: "weak"}

# Which platform library answers a name. Two kinds of rule, kept apart because they fail differently: a family
# rule is a prefix, and a name rule is a name matched exactly. A prefix rule over a family with its own spelling
# (`ANativeWindow_`, `egl`, `SL_IID_`) is safe; a prefix rule over names that happen to share letters is not, and
# the first version of the libm rule was a list of names matched as prefixes, so `trunc` claimed `truncate`, which
# the header table puts in `unistd.h`, and which bionic exports from `libc.so` (docs/DECISIONS.md entry 127). Anything no rule covers
# is printed by name instead of being guessed at, and a rule whose library is not in the object's DT_NEEDED list
# is called out, because that symbol can only arrive through a dlopen or not at all.
PREFIX_PROVIDERS = [
    ("libandroid.so", ("ANativeWindow_", "ANativeActivity_", "AInputEvent_", "AInputQueue_", "AKeyEvent_",
                       "AConfiguration_", "AAsset", "ALooper_", "ASensor", "AMotionEvent_", "AHardwareBuffer_",
                       "AImage", "ABitmap")),
    ("liblog.so", ("__android_log",)),
    ("libOpenSLES.so", ("SL_", "slCreateEngine")),
    ("libEGL.so", ("egl",)),
    ("libGLESv2.so", ("gl",)),
]

# The C runtime surface this app imports, by name. It is a list rather than a prefix rule because a prefix
# rule over C names matches the wrong library's symbols: `open` would claim `opendir`, and `read` would claim
# `readdir`. The list was taken from this census's own output - every name below is printed by the row that
# uses it - and a name that is not in it is printed as uncovered rather than guessed into libc.
LIBC_NAMES = frozenset('''
(PLT) (PLT), (address) 1: 260: 5:
9: __FD_ISSET_chk __FD_SET_chk __assert2 __ctype_get_mb_cur_max __cxa_atexit
__cxa_finalize __errno __memcpy_chk __memmove_chk __memset_chk __open_2
__read_chk __stack_chk_fail __strcat_chk __strchr_chk __strcpy_chk __strlen_chk
__strncpy_chk2 __vsnprintf_chk __vsprintf_chk abort accept accept4
android_set_abort_message atof atoi basename bind bsearch
btowc call calloc chdir clearerr clock_gettime
close closedir closelog connect covers data
dirname dup epoll_create epoll_ctl epoll_wait eventfd
eventfd_read eventfd_write execvp exit fchmod fchmodat
fclose fcntl fdopen fdopendir feof ferror
fflush fgets fileno fopen fork fprintf
fputc fputs fread free freeaddrinfo freelocale
fseek fseeko fstat fsync ftell ftello
ftruncate fwrite getaddrinfo getcwd getenv geteuid
gethostbyname getpeername getpid getpwuid_r getsockname getsockopt
gettimeofday global gmtime gmtime_r if_nametoindex inet_addr
inet_ntoa inet_ntop inet_pton inotify_add_watch inotify_init1 ioctl
iswalpha_l iswblank_l iswcntrl_l iswdigit_l iswlower_l iswprint_l
iswpunct_l iswspace_l iswupper_l iswxdigit_l it link
listen localeconv localtime localtime_r lstat malloc
mbrlen mbrtowc mbsnrtowcs mbsrtowcs mbtowc memchr
memcmp memcpy memmove memrchr memset mkdir
mktime mmap mprotect munmap nanosleep newlocale
no open openat opendir openlog pathconf
poll posix_memalign pread printf provider pthread_attr_destroy
pthread_attr_getstack pthread_cond_broadcast pthread_cond_destroy pthread_cond_signal pthread_cond_timedwait pthread_cond_wait
pthread_create pthread_detach pthread_getattr_np pthread_getspecific pthread_join pthread_key_create
pthread_key_delete pthread_mutex_destroy pthread_mutex_init pthread_mutex_lock pthread_mutex_trylock pthread_mutex_unlock
pthread_mutexattr_destroy pthread_mutexattr_init pthread_mutexattr_settype pthread_once pthread_rwlock_rdlock pthread_rwlock_unlock
pthread_rwlock_wrlock pthread_self pthread_setname_np pthread_setspecific puts pwrite
qsort raise rand read readdir readlink
realloc realpath recvfrom remove rename rule
sched_yield select sendfile sendmsg sendto setbuf
setlocale setsockopt setvbuf shutdown sigaction sigaltstack
sigemptyset snprintf socket srand sscanf stat
statvfs strcasecmp strchr strcmp strcoll_l strcpy
strcspn strdup strerror strerror_r strftime strftime_l
strlen strncasecmp strncmp strncpy strnlen strrchr
strspn strstr strtod strtof strtol strtold
strtold_l strtoll strtoll_l strtoul strtoull strtoull_l
strxfrm_l swprintf symlink syscall sysconf sysinfo
syslog time timegm towlower_l towupper_l unlink
unlinkat uselocale usleep utimensat vasprintf vfprintf
vsnprintf vsprintf vsscanf waitpid wcrtomb wcscoll_l
wcslen wcsnrtombs wcstod wcstof wcstol wcstold
wcstoll wcstoul wcstoull wcsxfrm_l wctob weak
wmemchr wmemcmp write
'''.split()) | {
    # Both are bionic's own, and both were uncovered by the first run of this script: `__sF` is the stdio
    # array Android's stdio.h points stdin, stdout and stderr at, and `__cxa_thread_atexit_impl` is the C++
    # thread_local destructor registration bionic's libc exports since API 23. crates/native/tests/fixture/
    # bionic-headers.txt lists both, under stdio.h and under the compiler's own runtime, and that table is the
    # evidence for teaching them here rather than a recollection of what bionic exports.
    '__sF',
    '__cxa_thread_atexit_impl',
    # The header table puts this in `unistd.h`, and bionic exports it from `libc.so`. It reached the libm rule in the first
    # version because that rule matched names as prefixes and `trunc` is one of libm's (entry 127).
    'truncate',
}

def die(message: str) -> None:
    print("bionic-census: " + message, file=sys.stderr)
    sys.exit(2)


# Which platform library a Bionic header belongs to. The census's own table is a rule over names; this is the
# second opinion, taken from crates/native/tests/fixture/bionic-headers.txt, which lists the header each imported
# name comes from. The two have to agree, and the first run of this check is why it exists: the libm list carried
# `truncate`, which bionic declares in `unistd.h` and exports from `libc.so`, and a table checked only against
# itself cannot see that (docs/DECISIONS.md entry 127).
HEADER_PROVIDERS = [
    # Two headers below sit where their name does not suggest, and both are named here rather than left to the
    # default so the exception is visible: `android/set_abort_message.h` declares a function Bionic's libc
    # defines, so `libc.so` exports it, and `link.h` is the dynamic linker's own header, whose names `libdl.so`
    # exports. Every other header under `android/` is libandroid's.
    ("android/set_abort_message.h", "libc.so"),
    ("link.h", "libdl.so"),
    ("android/log.h", "liblog.so"),
    ("android/", "libandroid.so"),
    ("EGL/", "libEGL.so"),
    ("GLES2/", "libGLESv2.so"),
    ("GLES3/", "libGLESv2.so"),
    ("SLES/", "libOpenSLES.so"),
    ("math.h", "libm.so"),
    ("complex.h", "libm.so"),
    ("dlfcn.h", "libdl.so"),
    # The compiler emits this call and no public header declares it; the symbol is bionic's libc's.
    ("the compiler's own runtime", "libc.so"),
    # The application's own static dependency, which no platform library answers.
    ("zstd.h", None),
]


def header_provider(header: str):
    for prefix, library in HEADER_PROVIDERS:
        if header.startswith(prefix):
            return library
    return "libc.so"


def headers_beside_this_script() -> dict:
    """The header table, name to the set of headers it is declared in."""
    path = os.path.join(os.path.dirname(os.path.dirname(os.path.abspath(__file__))),
                        "crates", "native", "tests", "fixture", "bionic-headers.txt")
    table = {}
    with open(path, "r", encoding="utf-8") as handle:
        for line in handle:
            if line.startswith("#") or " :: " not in line:
                continue
            header, names = line.split(" :: ", 1)
            for name in names.split():
                table.setdefault(name, set()).add(header.strip())
    return table


def header_check(imported: list) -> list:
    """Every name the table assigns to a library has to sit under that library's header, and the reverse.

    The reverse is the direction that matters: a name this file gives to libm but which the header table puts
    under `unistd.h` is a name in the wrong bucket, whatever the count says. What the check knows about Bionic is
    only what these two files say; it reads no header of Bionic's and no export list of Bionic's."""
    table = headers_beside_this_script()
    disagreements = []
    checked = 0
    for name in sorted(imported):
        headers = table.get(name)
        if not headers:
            disagreements.append("%s is not in bionic-headers.txt" % name)
            continue
        checked += 1
        mine = provider_of(name)
        theirs = {header_provider(header) for header in headers}
        if len(theirs) != 1 or mine not in theirs:
            disagreements.append("%s is %s by this table and %s by bionic-headers.txt (%s)"
                                 % (name, mine, sorted(theirs), ", ".join(sorted(headers))))
    print("bionic-census: header table agreement: %d of %d names, %d disagree, and a disagreement here does not "
          "fail this row: the object is the authority and this table is the weaker source"
          % (checked - len(disagreements), checked, len(disagreements)))
    for line in disagreements:
        print("bionic-census: header table disagrees: " + line)
    return disagreements


_DERIVED = {}


def derived_name_providers() -> dict:
    """The non-libc libraries' names, taken from `crates/native/tests/fixture/bionic-headers.txt`.

    Taken rather than typed, because a list typed here is a second copy of a table that already exists, and the
    first version of the libm list was exactly that copy and was wrong in it (docs/DECISIONS.md entry 127). A
    name the header table does not carry still falls through to the prefix families below, which is what the
    families are for: a name no rule covers is printed, not guessed."""
    if not _DERIVED:
        for name, headers in headers_beside_this_script().items():
            for header in headers:
                library = header_provider(header)
                if library and library != "libc.so":
                    _DERIVED.setdefault(library, set()).add(name)
    return _DERIVED


def provider_of(name: str):
    if name in LIBC_NAMES:
        return "libc.so"
    for library, names in sorted(derived_name_providers().items()):
        if name in names:
            return library
    for library, prefixes in PREFIX_PROVIDERS:
        for prefix in prefixes:
            if name.startswith(prefix):
                return library
    return None


class Elf:
    """Just enough of an ELF64 reader for this census, and it refuses what it cannot read."""

    def __init__(self, data: bytes, label: str):
        self.label = label
        self.data = data
        if len(data) < 64 or data[:4] != b"\x7fELF":
            die(label + ": not an ELF file")
        if data[4] != 2:
            die(label + ": not ELF64 (class " + str(data[4]) + ")")
        if data[5] != 1:
            die(label + ": not little-endian")
        (self.e_type, self.e_machine, _version, _entry, self.phoff, self.shoff, _flags, _ehsize,
         self.phentsize, self.phnum, self.shentsize, self.shnum, _shstrndx) = struct.unpack_from(
            "<HHIQQQIHHHHHH", data, 16)
        if self.e_machine != EM_X86_64:
            die(label + ": e_machine " + str(self.e_machine) + " is not x86_64 (" + str(EM_X86_64) + ")")
        self.segments = []
        for index in range(self.phnum):
            offset = self.phoff + index * self.phentsize
            kind, _flags, p_offset, vaddr, _paddr, filesz, memsz, _align = struct.unpack_from(
                "<IIQQQQQQ", data, offset)
            self.segments.append((kind, p_offset, vaddr, filesz, memsz))
        self.sections = []
        for index in range(self.shnum):
            offset = self.shoff + index * self.shentsize
            (name, kind, _flags, _addr, sh_offset, size, link, _info, _align,
             entsize) = struct.unpack_from("<IIQQQQIIQQ", data, offset)
            self.sections.append((name, kind, sh_offset, size, link, entsize))

    def file_offset(self, vaddr: int):
        for kind, p_offset, start, filesz, _memsz in self.segments:
            if kind == PT_LOAD and start <= vaddr < start + filesz:
                return p_offset + (vaddr - start)
        return None

    def dynamic(self) -> list:
        for kind, p_offset, _vaddr, filesz, _memsz in self.segments:
            if kind != PT_DYNAMIC:
                continue
            entries = []
            for offset in range(p_offset, p_offset + filesz, 16):
                tag, value = struct.unpack_from("<qQ", self.data, offset)
                if tag == DT_NULL:
                    break
                entries.append((tag, value))
            return entries
        die(self.label + ": no PT_DYNAMIC: there is no dynamic section to read")

    def string(self, table_offset: int, index: int) -> str:
        start = table_offset + index
        end = self.data.index(b"\0", start)
        return self.data[start:end].decode("latin-1")

    def version_needs(self, tags: dict, nsyms: int) -> dict:
        """Which file each versioned import says provides it, from `DT_VERSYM` and `DT_VERNEED`.

        A versioned reference names a version, and `DT_VERNEED` says which file that version belongs to, so the
        object answers for itself: no table of ours is consulted for a name this returns. Returns index ->
        (file, version)."""
        versym, verneed, count = tags.get(DT_VERSYM), tags.get(DT_VERNEED), tags.get(DT_VERNEEDNUM, 0)
        if versym is None or verneed is None or not count:
            return {}
        versym_at, verneed_at = self.file_offset(versym), self.file_offset(verneed)
        if versym_at is None or verneed_at is None:
            die(self.label + ": DT_VERSYM or DT_VERNEED is outside every PT_LOAD")
        strtab = self.file_offset(tags[DT_STRTAB])
        aux = {}
        entry = verneed_at
        for _ in range(count):
            _version, aux_count, file_name, aux_offset, next_entry = struct.unpack_from(
                "<HHIII", self.data, entry)
            named = self.string(strtab, file_name)
            at = entry + aux_offset
            for _ in range(aux_count):
                _hash, _flags, other, version_name, next_aux = struct.unpack_from(
                    "<IHHII", self.data, at)
                aux[other & 0x7FFF] = (named, self.string(strtab, version_name), other & 0x7FFF)
                if next_aux == 0:
                    break
                at += next_aux
            if next_entry == 0:
                break
            entry += next_entry
        out = {}
        for index in range(1, nsyms):
            raw = struct.unpack_from("<H", self.data, versym_at + index * 2)[0]
            wanted = raw & 0x7FFF
            if wanted >= 2 and wanted in aux:
                out[index] = aux[wanted]
        return out

    def census(self) -> dict:
        dynamic = self.dynamic()
        tags = {}
        needed = []
        for tag, value in dynamic:
            if tag == DT_NEEDED:
                needed.append(value)
            else:
                tags[tag] = value
        for tag in (DT_STRTAB, DT_SYMTAB):
            if tag not in tags:
                die(self.label + ": no " + ("DT_STRTAB" if tag == DT_STRTAB else "DT_SYMTAB") +
                    ", so the dynamic symbols cannot be read")
        strtab = self.file_offset(tags[DT_STRTAB])
        symtab = self.file_offset(tags[DT_SYMTAB])
        if strtab is None or symtab is None:
            die(self.label + ": DT_STRTAB or DT_SYMTAB is outside every PT_LOAD")
        syment = tags.get(DT_SYMENT, 24)
        if syment != 24:
            die(self.label + ": DT_SYMENT " + str(syment) + " is not 24")
        if DT_HASH not in tags:
            die(self.label + ": no DT_HASH, so the symbol count cannot be read without a System V hash table")
        hash_offset = self.file_offset(tags[DT_HASH])
        if hash_offset is None:
            die(self.label + ": DT_HASH is outside every PT_LOAD")
        _buckets, chains = struct.unpack_from("<II", self.data, hash_offset)

        version_needs = self.version_needs(tags, chains)
        symbols = []
        for index in range(1, chains):
            offset = symtab + index * syment
            name, info, _other, shndx, _value, _size = struct.unpack_from("<IBBHQQ", self.data, offset)
            symbols.append({
                "index": index,
                "name": self.string(strtab, name) if name else "",
                "binding": BINDINGS.get(info >> 4, "other " + str(info >> 4)),
                "type": info & 0xF,
                "defined": shndx != 0,
                # The file the object itself says provides this name, when it carries a version for it.
                "version_file": version_needs.get(index, (None, None))[0],
                "version_name": version_needs.get(index, (None, None))[1],
            })

        # How the object references each symbol, from its relocations.
        references = {}
        def note(kind: int, symbol: int, where: str) -> None:
            if symbol == 0:
                return
            slot = references.setdefault(symbol, set())
            if kind == R_X86_64_JUMP_SLOT:
                slot.add("call (PLT)")
            elif kind in (R_X86_64_64, R_X86_64_GLOB_DAT):
                slot.add("data (address)")
            elif kind in R_X86_64_TLS_KINDS:
                slot.add("thread-local")
            else:
                slot.add("other (" + str(kind) + ")")

        for _name, kind, sh_offset, size, _link, entsize in self.sections:
            if kind not in (SHT_RELA, SHT_REL):
                continue
            step = 24 if kind == SHT_RELA else 16
            for index in range(size // step):
                offset = sh_offset + index * step
                info = struct.unpack_from("<Q", self.data, offset + 8)[0]
                note(info & 0xFFFFFFFF, info >> 32, "section")
        if DT_JMPREL in tags:
            at = self.file_offset(tags[DT_JMPREL])
            step = 24 if tags.get(DT_PLTREL) == 7 else 16
            for index in range(tags.get(DT_PLTRELSZ, 0) // step):
                offset = at + index * step
                info = struct.unpack_from("<Q", self.data, offset + 8)[0]
                note(info & 0xFFFFFFFF, info >> 32, "plt")

        return {
            "needed": [self.string(strtab, index) for index in needed],
            "symbols": symbols,
            "references": references,
            "version_needs": version_needs,
        }


MAP_LIBRARIES = ("libc.so", "libm.so", "libdl.so", "liblog.so", "libandroid.so", "libEGL.so", "libGLESv2.so",
                 "libOpenSLES.so")


def maps_exporters(directory: str) -> dict:
    """Which names each platform library exports, read out of the version scripts `scripts/bionic-maps.py` pins.

    A version script is not a symbol table: it lists what a library exports and hides the rest behind `local: *;`.
    That is exactly the question here, which library answers a name, and it is the strongest source this tree can
    hold for a name the object has no version need for, because it is the platform's own declaration rather than a
    rule of ours (docs/DECISIONS.md entry 128)."""
    out = {}
    for library in MAP_LIBRARIES:
        path = os.path.join(directory, library + ".map.txt")
        if not os.path.exists(path):
            die("no %s: run scripts/bionic-maps.py --dir %s first" % (path, directory))
        names = set()
        with open(path, "r", encoding="utf-8") as handle:
            for line in handle:
                line = line.split("#", 1)[0]
                for chunk in line.split(";"):
                    name = chunk.strip()
                    if name not in ("global", "local") and re.fullmatch(r"[A-Za-z_][A-Za-z0-9_]*", name):
                        names.add(name)
        out[library] = names
    return out


def classify(census: dict, exporters: dict) -> dict:
    needed = set(census["needed"])
    imported = [symbol for symbol in census["symbols"] if not symbol["defined"]]
    defined = [symbol for symbol in census["symbols"] if symbol["defined"]]
    groups = {}
    sources = {"object": 0, "maps": 0, "none": 0}
    disagreements = []
    maps_attributed = {}
    shared = {}
    absent = []
    unneeded = []
    map_disagreements = []
    rule_agreements = []
    rule_disagreements = []
    for symbol in imported:
        kinds = census["references"].get(symbol["index"], set())
        if not kinds:
            reference = "no relocation names it"
        else:
            reference = ", ".join(sorted(kinds))
        # The object's own answer first: a versioned reference names the file the version belongs to, and that
        # file is the library that has to provide the name. A name with no version need has nothing to say for
        # itself, and the family rules answer for those (docs/DECISIONS.md entry 127).
        named = symbol.get("version_file")
        ruled = provider_of(symbol["name"])
        if named:
            library = named
            sources["object"] += 1
            if library not in needed:
                disagreements.append((symbol["name"], named, "the object names a file the object does not declare"))
            if ruled and ruled != named:
                disagreements.append((symbol["name"], named, "the family rules said " + ruled))
            if symbol["name"] not in exporters.get(named, set()):
                map_disagreements.append((symbol["name"], named,
                                          sorted(library for library in exporters
                                                 if symbol["name"] in exporters[library])))
        else:
            exporting = sorted(library for library in exporters if symbol["name"] in exporters[library])
            if not exporting:
                library = None
                sources["none"] += 1
                absent.append(symbol["name"])
            elif len(exporting) == 1:
                library = exporting[0]
                sources["maps"] += 1
                maps_attributed[symbol["name"]] = library
            else:
                shared[symbol["name"]] = exporting
                declared = [one for one in exporting if one in needed]
                if len(declared) == 1:
                    library = declared[0]
                    sources["maps"] += 1
                    maps_attributed[symbol["name"]] = library
                else:
                    library = None
                    sources["none"] += 1
            if library is not None:
                if library not in needed:
                    unneeded.append(symbol["name"])
                if ruled == library:
                    rule_agreements.append(symbol["name"])
                elif ruled:
                    rule_disagreements.append((symbol["name"], ruled, library))
        key = (symbol["binding"], reference, library)
        groups.setdefault(key, []).append(symbol["name"])
    return {
        "imported": imported,
        "defined": defined,
        "groups": groups,
        "needed": needed,
        "sources": sources,
        "disagreements": disagreements,
        "maps_attributed": maps_attributed,
        "shared": shared,
        "absent": absent,
        "unneeded": unneeded,
        "map_disagreements": map_disagreements,
        "rule_agreements": rule_agreements,
        "rule_disagreements": rule_disagreements,
        "version_needs": census["version_needs"],
    }


# What the entries quote, asserted by the row rather than printed and forgotten. A change to the APK, to the rule
# tables or to the parsing has to turn the row red instead of printing a different census nobody re-reads
# (docs/DECISIONS.md entries 124 and 125).
BASELINE = {
    "libraries": 1,
    "needed": ["libandroid.so", "liblog.so", "libOpenSLES.so", "libEGL.so", "libm.so", "libdl.so", "libc.so"],
    "symbols": 3432,
    "defined": 3084,
    "imported": 348,
    "providers": {"libc.so": 273, "libm.so": 34, "libEGL.so": 20, "libOpenSLES.so": 5, "libandroid.so": 5,
                  "libdl.so": 5, "liblog.so": 2, None: 4},
    "references": {"call": 328, "call and data": 15, "data": 5, "thread-local": 0, "none": 0},
    "attribution": {"object": 311, "maps": 33, "none": 4},
    "uncovered": ["ZSTD_trace_compress_begin", "ZSTD_trace_compress_end", "ZSTD_trace_decompress_begin",
                  "ZSTD_trace_decompress_end"],
}


def reference_kind(kinds: set) -> str:
    """One name for how an import is referenced, from the set of relocation kinds that name it."""
    if not kinds:
        return "none"
    if all(kind.startswith("call") for kind in kinds):
        return "call"
    if all(kind.startswith("data") for kind in kinds):
        return "data"
    if all(kind == "thread-local" for kind in kinds):
        return "thread-local"
    if any(kind == "thread-local" for kind in kinds):
        return "thread-local and other"
    return "call and data"


def report(name: str, data: bytes, exporters: dict) -> dict:
    digest = hashlib.sha256(data).hexdigest()
    print("bionic-census: library %s (%d bytes, sha256 %s)" % (name, len(data), digest))
    census = Elf(data, name).census()
    facts = classify(census, exporters)
    print("bionic-census: needed %d: %s" % (len(census["needed"]), " ".join(census["needed"])))
    print("bionic-census: dynamic symbols %d, defined %d, imported %d distinct"
          % (len(census["symbols"]), len(facts["defined"]), len(facts["imported"])))
    for (binding, reference, library), names in sorted(facts["groups"].items(), key=lambda item: (-len(item[1]), str(item[0]))):
        where = library if library else "no provider rule covers it"
        print("bionic-census:   %-6s %-22s %-16s %3d: %s"
              % (binding, reference, where, len(names), " ".join(sorted(names))))
    counts = {}
    for (_binding, _reference, library), names in facts["groups"].items():
        counts[library] = counts.get(library, 0) + len(names)
    references = {"call": 0, "call and data": 0, "data": 0, "thread-local": 0, "none": 0}
    for symbol in facts["imported"]:
        references[reference_kind(census["references"].get(symbol["index"], set()))] += 1
    print("bionic-census: references: %d call-only, %d call and data, %d data-only, %d thread-local, %d none"
          % (references["call"], references["call and data"], references["data"], references["thread-local"],
             references["none"]))
    print("bionic-census: by provider: %s"
          % " ".join("%s %d" % (library or "uncovered", count)
                     for library, count in sorted(counts.items(), key=lambda item: (-item[1], str(item[0])))))
    files = {}
    for (_file, version, _index) in facts["version_needs"].values():
        files.setdefault(_file, set()).add(version)
    print("bionic-census: version needs: %d of %d imports carry one, in %d files: %s"
          % (len(facts["version_needs"]), len(facts["imported"]), len(files),
             ", ".join("%s (%s)" % (name, " ".join(sorted(versions)))
                       for name, versions in sorted(files.items()))))
    print("bionic-census: attribution: %d from the object's version need, %d from the platform's export lists, "
          "%d from nothing" % (facts["sources"]["object"], facts["sources"]["maps"], facts["sources"]["none"]))
    versioned = facts["sources"]["object"]
    print("bionic-census: maps: %d version scripts, every import checked against all of them: %s"
          % (len(exporters), " ".join(sorted(exporters))))
    print("bionic-census: maps: the object and the maps agree on %d of %d versioned names"
          % (versioned - len(facts["map_disagreements"]), versioned))
    for name, named, exporting in sorted(facts["map_disagreements"]):
        print("bionic-census: maps: the object and the maps disagree: %s: DT_VERNEED names %s, the maps that "
              "export it: %s, and the object wins" % (name, named, " ".join(exporting) or "none"))
    print("bionic-census: maps: %d names with no version need, %d the maps decide, %d nothing exports"
          % (len(facts["imported"]) - versioned, facts["sources"]["maps"], facts["sources"]["none"]))
    by_library = {}
    for name, library in facts["maps_attributed"].items():
        by_library.setdefault(library, []).append(name)
    for library in sorted(by_library):
        print("bionic-census: maps: %s %d: %s"
              % (library, len(by_library[library]), " ".join(sorted(by_library[library]))))
    if facts["shared"]:
        for name in sorted(facts["shared"]):
            print("bionic-census: maps: %s is exported by %d maps: %s, and the object declares %s"
                  % (name, len(facts["shared"][name]), " ".join(facts["shared"][name]),
                     facts["maps_attributed"].get(name) or "none of them"))
    else:
        print("bionic-census: maps: names exported by more than one map: none")
    print("bionic-census: maps: names whose map library the object does not declare: %s"
          % (" ".join(sorted(facts["unneeded"])) or "none"))
    print("bionic-census: maps: nothing exports: %d names in none of the %d: %s"
          % (len(facts["absent"]), len(exporters), " ".join(sorted(facts["absent"]))))
    print("bionic-census: family rules: %d of %d names the maps decide agree with the rule table, %d disagree"
          % (len(facts["rule_agreements"]), len(facts["maps_attributed"]), len(facts["rule_disagreements"])))
    for name, ruled, mapped in sorted(facts["rule_disagreements"]):
        print("bionic-census: family rules: %s is %s by the rule table and %s by the maps" % (name, ruled, mapped))
    index_of = {symbol["name"]: symbol["index"] for symbol in facts["imported"]}
    for name, named, why in sorted(facts["disagreements"]):
        print("bionic-census: the object and our tables disagree: %s: DT_VERNEED names %s, %s"
              % (name, named, why))
        index = index_of[name]
        where, version, version_index = facts["version_needs"][index]
        print("bionic-census:   %s: symbol %d, DT_VERSYM[%d] gives version index %d, DT_VERNEED[%d] names %s, "
              "version %s" % (name, index, index, version_index, version_index, where, version))
    absent = sorted({library for (_binding, _reference, library) in facts["groups"]
                     if library and library not in facts["needed"]})
    if absent:
        print("bionic-census: provider rules naming a library the object does not declare: %s"
              % " ".join(absent))
    else:
        print("bionic-census: provider rules naming a library the object does not declare: none")
    return {
        "symbols": len(census["symbols"]),
        "defined": len(facts["defined"]),
        "imported": len(facts["imported"]),
        "needed": list(census["needed"]),
        "providers": counts,
        "references": references,
        "uncovered": sorted(name for (_binding, _reference, library), names in facts["groups"].items()
                            if library is None for name in names),
        "imports": sorted(symbol["name"] for symbol in facts["imported"]),
        "attribution": dict(facts["sources"]),
        "maps_agreement": {"object": versioned - len(facts["map_disagreements"]),
                           "rules": len(facts["rule_agreements"])},
        "version_files": sorted(files),
    }


def main() -> int:
    arguments = sys.argv[1:]
    if len(arguments) != 4 or arguments[0] != "--apk" or arguments[2] != "--maps":
        die("usage: bionic-census.py --apk PATH --maps DIR")
    path, maps = arguments[1], arguments[3]
    exporters = maps_exporters(maps)
    with open(path, "rb") as handle:
        data = handle.read()
    print("bionic-census: apk %s (%d bytes, sha256 %s)" % (path, len(data), hashlib.sha256(data).hexdigest()))
    with zipfile.ZipFile(path) as archive:
        members = sorted(name for name in archive.namelist()
                         if name.startswith("lib/x86_64/") and name.endswith(".so"))
        print("bionic-census: x86_64 libraries in the apk: %d" % len(members))
        if not members:
            die("no lib/x86_64/*.so member: there is nothing to count")
        measured = [report(member, archive.read(member), exporters) for member in members]
    imported = sorted({name for measured_one in measured for name in measured_one["imports"]})
    # Printed, never fatal: the object's version needs and the maps decide, and this table is the weaker source
    # (docs/DECISIONS.md entry 127).
    header_check(imported)
    wrong = []
    if len(members) != BASELINE["libraries"]:
        wrong.append("libraries %d, baseline %d" % (len(members), BASELINE["libraries"]))
    for measured_one in measured:
        for field in ("symbols", "defined", "imported"):
            if measured_one[field] != BASELINE[field]:
                wrong.append("%s %d, baseline %d" % (field, measured_one[field], BASELINE[field]))
        if measured_one["needed"] != BASELINE["needed"]:
            wrong.append("needed %s, baseline %s" % (" ".join(measured_one["needed"]),
                                                     " ".join(BASELINE["needed"])))
        if measured_one["providers"] != BASELINE["providers"]:
            wrong.append("providers %s, baseline %s" % (measured_one["providers"], BASELINE["providers"]))
        if measured_one["attribution"] != BASELINE["attribution"]:
            wrong.append("attribution %s, baseline %s" % (measured_one["attribution"], BASELINE["attribution"]))
        if measured_one["references"] != BASELINE["references"]:
            wrong.append("references %s, baseline %s" % (measured_one["references"], BASELINE["references"]))
        if measured_one["uncovered"] != BASELINE["uncovered"]:
            wrong.append("uncovered %s, baseline %s" % (" ".join(measured_one["uncovered"]),
                                                        " ".join(BASELINE["uncovered"])))
    if wrong:
        for line in wrong:
            print("bionic-census: baseline WRONG: " + line)
        return 1
    print("bionic-census: baseline: %d libraries, %d dynamic symbols, %d defined, %d imported, the provider "
          "split, the reference split and %d uncovered names all match the numbers the entries quote"
          % (BASELINE["libraries"], BASELINE["symbols"], BASELINE["defined"], BASELINE["imported"],
             len(BASELINE["uncovered"])))
    return 0


if __name__ == "__main__":
    sys.exit(main())
