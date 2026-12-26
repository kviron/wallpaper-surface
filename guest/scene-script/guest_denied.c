/* Guest-local WASI libc fallback denials. SPDX-License-Identifier: Apache-2.0
 * No OS calls or host imports. Runtime clock/random are explicitly supplied
 * through JSRuntimeOptions; reaching the libc ambient fallback is a trap.
 */
#include <wasi/api.h>
__wasi_errno_t __wrap___wasi_clock_time_get(__wasi_clockid_t id, __wasi_timestamp_t precision, __wasi_timestamp_t *out) {
    (void)id; (void)precision; (void)out; __builtin_trap();
}
__wasi_errno_t __wrap___wasi_random_get(uint8_t *buf, __wasi_size_t len) {
    (void)buf; (void)len; __builtin_trap();
}
__wasi_errno_t __wrap___wasi_fd_close(__wasi_fd_t fd) {
    (void)fd; return __WASI_ERRNO_BADF;
}
__wasi_errno_t __wrap___wasi_fd_fdstat_get(__wasi_fd_t fd, __wasi_fdstat_t *out) {
    (void)fd; (void)out; return __WASI_ERRNO_BADF;
}
__wasi_errno_t __wrap___wasi_fd_seek(__wasi_fd_t fd, __wasi_filedelta_t offset, __wasi_whence_t whence, __wasi_filesize_t *out) {
    (void)fd; (void)offset; (void)whence; (void)out; return __WASI_ERRNO_BADF;
}
__wasi_errno_t __wrap___wasi_fd_write(__wasi_fd_t fd, const __wasi_ciovec_t *iov, size_t count, __wasi_size_t *out) {
    (void)fd; (void)iov; (void)count; (void)out; return __WASI_ERRNO_BADF;
}
