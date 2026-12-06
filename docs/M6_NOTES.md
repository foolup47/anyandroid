# M6 notes: native code

Status: not started. M5 comes first. This file records the decisions and the constraints, so the same
ground is not covered twice.

## 1. The direction is an ARM64 guest on an x86_64 Windows host

Most of the translation work that exists goes the other way:

- **Box64** translates x86_64 guest code so it runs on an ARM64 host. Wrong direction for us.
- **FEX-Emu** does the same for x86 and x86_64 guests on ARM64 hosts. Wrong direction for us.
- **QEMU user mode** does translate in the direction we need, but it is GPL-2.0. Linking it into this
  Apache-2.0 binary conflicts with our license, so it is not usable as a linked component.

Neither Box64 nor FEX fits, and the reason is the direction, not the quality of either project. If 6b
ever happens it is our own translator.

## 2. The split

- **6a**: the ELF loader, the Bionic shim, JNI, and the SysV to MS x86_64 calling-convention thunks,
  for x86_64 `.so` files. Code runs on the CPU directly, with no interpreter. This is the milestone
  that makes apps with native code runnable on x86_64 Windows.
- **6b**: ARM64 to x86_64 translation. A separate decision, and we stop before starting it.

## 3. Gate before committing to 6a: the TLS spike

Required first step: load a small x86_64 `.so` on Windows and call its `JNI_OnLoad`.

The expected biggest risk is thread-local storage. Linux x86_64 code assumes `%fs` points at the
thread pointer, and Windows uses `%gs` for the TEB. Whether user mode can set `%fs` cleanly is not
obvious, and it has to be tried on Windows rather than assumed. If it fails, 6a needs a different
plan, and that plan is a decision, not something to improvise inside the milestone.

What the spike has to prove, in order:

1. our own ELF loader maps the file's segments into the process, since the Windows PE loader cannot
   load an ELF file;
2. `JNI_OnLoad` is entered and returns a version, with a `JavaVM` and `JNIEnv` we provide;
3. a JNI call that touches thread-local state works, which is the part that depends on `%fs`;
4. control returns to our code with the process still healthy.

## 4. Speed budget

The 30 million instructions per second figure in the M5 brief is a budget for the dex interpreter. It
does not apply to native code: 6a runs it on the CPU at native speed.

## 5. Licensing constraint

GPL-2.0 components cannot be linked into this Apache-2.0 binary. That rules out QEMU user mode and any
other GPL translator as a linked library. Re-implement or read for reference, do not link.
