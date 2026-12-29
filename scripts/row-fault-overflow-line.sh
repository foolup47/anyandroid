#!/usr/bin/env bash
# Does a stack overflow get a line that says which side the recursion was on?
#
# Why a row: on 0xc00000fd the ordinary stack line is the one that cannot help - it reads the eight words at Rsp, and at an
# overflow Rsp sits at the guard page, so the runner's two records carried the exception and the registers and no stack at
# all. The capture walks *up* from Rsp and names the code it finds, which is the fact that tells a guest recursion from a host
# one (docs/DECISIONS.md entry 874). This row runs the module's tests, which compile on every host, and checks that the
# Windows half is still gated on the overflow code and still refuses to read a page it cannot read.
#
# What it does not measure: whether the walk finds frames on a real overflow. That is the Windows run's fact, and the line
# states its own limit - a walk from the guard page reads what is still in the stack, and if the recursion overwrote those
# frames the words are noise, which the line says rather than pretending.
set -Eeuo pipefail
trap 'echo "FAILED at ${BASH_SOURCE[0]}:${LINENO}: ${BASH_COMMAND}" >&2' ERR
cd "$(dirname "$0")/.."
export PATH="$HOME/.cargo/bin:$PATH"
out=$(cargo test -p anyandroid-native --lib fault 2>&1) || { printf '%s\n' "$out"; echo "fault overflow: the module's tests did not pass"; exit 1; }
# Every case this row is about is required by name, because a case nothing names can be deleted and the row stays green -
# which is how the dropped-frame count shipped unheld and then, one cut later, was held only by a case nothing held.
# The count is not asserted: `mod win`'s own cases compile on Windows and not here, so a total is one host's number and a
# row that requires it reds the other host for being right (docs/DECISIONS.md entry 875). What is required is that nothing
# failed and that every case this row is about is present by name.
grep -qE 'test result: ok\. [0-9]+ passed; 0 failed' <<< "$out" || { printf '%s\n' "$out"; echo "fault overflow: the module's tests did not all pass on this host"; exit 1; }
listed=$(cargo test -p anyandroid-native --lib fault -- --list 2>&1) || { printf '%s\n' "$listed"; echo "fault overflow: the module's cases could not be listed"; exit 1; }
for case in the_overflow_line_names_each_frame_and_the_side_it_is_on the_overflow_line_says_so_when_no_word_above_the_stack_names_code the_overflow_line_counts_the_frames_it_does_not_print every_frame_the_walk_keeps_fits_the_buffer_with_the_longest_owner the_overflow_line_names_the_guest_frames_among_the_printed_ones the_overflow_line_keeps_its_tail_when_the_frames_do_not_fit a_committed_readable_page_is_readable an_uncommitted_page_is_not_readable a_noaccess_page_is_not_readable a_guard_page_is_not_readable_whatever_its_protection; do
  grep -q "$case" <<< "$listed" || { printf '%s\n' "$listed"; echo "fault overflow: $case is not among the module's cases"; exit 1; }
done
source=crates/native/src/fault.rs
grep -q 'code == super::STACK_OVERFLOW' "$source" || { echo "fault overflow: the handler does not branch on the overflow code, so the walk would run for every exception"; exit 1; }
grep -q 'fn overflow_words' "$source" || { echo "fault overflow: the module carries no overflow walk"; exit 1; }
grep -q 'super::readable' "$source" || { echo "fault overflow: the walk does not call the module-level guard predicate, so the condition the tests hold is not the one the handler applies"; exit 1; }
grep -q 'load_overflow_line' "$source" || { echo "fault overflow: the capture has no line to print"; exit 1; }
# A line of host frames is complete and useless: the count of guest frames is required by name, and so is the count of words
# the walk read, because a dropped-frame count that only the walk produced is a number nothing else checks
# (docs/DECISIONS.md entry 877).
grep -q 'frame(s) this line prints guest' "$source" || { echo "fault overflow: the line does not say how many of the frames it prints are on the guest's side, so a line of host frames reads as complete"; exit 1; }
grep -q 'the walk read {scanned} word(s) from Rsp' "$source" || { echo "fault overflow: the line does not say how many words the walk read, so the dropped count has nothing to be held against"; exit 1; }
echo "fault overflow: the overflow line names each frame and the side it is on, says how many of the frames it prints are guest frames and how many words the walk read, keeps its tail when the frames do not fit, a walk that finds none says so, the guard predicate answers committed, uncommitted, noaccess and guard on every host, the handler branches on the overflow code only, and the walk calls that predicate rather than a copy of it; whether the walk finds frames on a real overflow, and whether the guest's frames are below the translator, is the Windows run's to report"
