#!/bin/sh
# Original reproducible guest build recipe. Run from scratch with official
# quickjs-amalgam.c/quickjs.h and explicitly granted WASI SDK 29 directory.
set -eu
SDK=${1:?absolute verified WASI SDK directory}
"$SDK/bin/clang" --sysroot="$SDK/share/wasi-sysroot" -O2 -mexec-model=reactor \
 -Wl,--strip-all -Wl,--export-memory -Wl,-z,stack-size=1048576 \
 -Wl,--max-memory=1073741824 \
 -Wl,--export=ws_init -Wl,--export=ws_time -Wl,--export=ws_input \
 -Wl,--export=ws_frame -Wl,--export=ws_timer_ptr -Wl,--export=ws_timer_count \
 -Wl,--export=ws_load -Wl,--export=ws_call -Wl,--export=ws_output_ptr -Wl,--export=ws_output_len \
 -Wl,--wrap=__wasi_clock_time_get -Wl,--wrap=__wasi_random_get \
 -Wl,--wrap=__wasi_fd_close -Wl,--wrap=__wasi_fd_fdstat_get \
 -Wl,--wrap=__wasi_fd_seek -Wl,--wrap=__wasi_fd_write \
 quickjs-amalgam.c scene_guest.c guest_denied.c -o scene_guest.wasm
