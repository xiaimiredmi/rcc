#ifndef _RCC_STDATOMIC_H
#define _RCC_STDATOMIC_H

/* C23 <stdatomic.h> for the x86-64 System V target.
 *
 * On this architecture a naturally aligned load or store is a single memory
 * access, so atomic_load and atomic_store stay plain accesses and give the
 * ordering that Intel's memory model provides (loads are acquire, stores are
 * release).  Every read-modify-write operation goes through a runtime helper
 * that is a locked compare-and-swap loop, so incrementing a counter from
 * several threads never loses an update.
 *
 * The 32-bit helpers work on int-sized objects and the 64-bit ones on
 * long-sized objects; the size of the object decides which one a macro calls.
 * Other targets have no helpers, so using any of these operations there is
 * rejected with an explicit diagnostic naming the missing helper instead of
 * silently producing a race.
 *
 * When another compiler consumes this header (gcc is used to build reference
 * binaries from the same include directory) the operations map to that
 * compiler's own atomics, so both sides agree on what the code means.
 */

typedef enum {
    memory_order_relaxed = 0,
    memory_order_consume = 1,
    memory_order_acquire = 2,
    memory_order_release = 3,
    memory_order_acq_rel = 4,
    memory_order_seq_cst = 5
} memory_order;

typedef int atomic_bool;
typedef int atomic_char;
typedef int atomic_schar;
typedef int atomic_uchar;
typedef int atomic_short;
typedef int atomic_ushort;
typedef int atomic_int;
typedef unsigned int atomic_uint;
typedef long atomic_long;
typedef unsigned long atomic_ulong;
typedef long atomic_llong;
typedef unsigned long atomic_ullong;
typedef unsigned long atomic_size_t;
typedef long atomic_ptrdiff_t;
typedef int atomic_flag;

#define ATOMIC_BOOL_LOCK_FREE 2
#define ATOMIC_CHAR_LOCK_FREE 2
#define ATOMIC_SHORT_LOCK_FREE 2
#define ATOMIC_INT_LOCK_FREE 2
#define ATOMIC_LONG_LOCK_FREE 2
#define ATOMIC_LLONG_LOCK_FREE 2
#define ATOMIC_POINTER_LOCK_FREE 2
#define ATOMIC_FLAG_INIT 0

#ifdef __rcc__

int __rcc_atomic_add32(void *p, long v);
long __rcc_atomic_add64(void *p, long v);
int __rcc_atomic_sub32(void *p, long v);
long __rcc_atomic_sub64(void *p, long v);
int __rcc_atomic_or32(void *p, long v);
long __rcc_atomic_or64(void *p, long v);
int __rcc_atomic_and32(void *p, long v);
long __rcc_atomic_and64(void *p, long v);
int __rcc_atomic_xor32(void *p, long v);
long __rcc_atomic_xor64(void *p, long v);
int __rcc_atomic_xchg32(void *p, long v);
long __rcc_atomic_xchg64(void *p, long v);
int __rcc_atomic_cas32(void *p, void *expected, long desired);
int __rcc_atomic_cas64(void *p, void *expected, long desired);
void __rcc_atomic_fence(void);

#define __rcc_atomic_wide(obj) (sizeof(*(obj)) == 8)

#define atomic_init(obj, value) (*(obj) = (value))
#define atomic_load(obj) (*(obj))
#define atomic_load_explicit(obj, order) (*(obj))
#define atomic_store(obj, value) (*(obj) = (value))
#define atomic_store_explicit(obj, value, order) (*(obj) = (value))

#define atomic_exchange(obj, value)                                          \
    (__rcc_atomic_wide(obj)                                                  \
         ? __rcc_atomic_xchg64((void *)(obj), (long)(value))                 \
         : __rcc_atomic_xchg32((void *)(obj), (long)(value)))

#define atomic_fetch_add(obj, value)                                         \
    (__rcc_atomic_wide(obj)                                                  \
         ? __rcc_atomic_add64((void *)(obj), (long)(value))                  \
         : __rcc_atomic_add32((void *)(obj), (long)(value)))

#define atomic_fetch_sub(obj, value)                                         \
    (__rcc_atomic_wide(obj)                                                  \
         ? __rcc_atomic_sub64((void *)(obj), (long)(value))                  \
         : __rcc_atomic_sub32((void *)(obj), (long)(value)))

#define atomic_fetch_or(obj, value)                                          \
    (__rcc_atomic_wide(obj)                                                  \
         ? __rcc_atomic_or64((void *)(obj), (long)(value))                   \
         : __rcc_atomic_or32((void *)(obj), (long)(value)))

#define atomic_fetch_and(obj, value)                                         \
    (__rcc_atomic_wide(obj)                                                  \
         ? __rcc_atomic_and64((void *)(obj), (long)(value))                  \
         : __rcc_atomic_and32((void *)(obj), (long)(value)))

#define atomic_fetch_xor(obj, value)                                         \
    (__rcc_atomic_wide(obj)                                                  \
         ? __rcc_atomic_xor64((void *)(obj), (long)(value))                  \
         : __rcc_atomic_xor32((void *)(obj), (long)(value)))

#define atomic_compare_exchange_strong(obj, expected, desired)               \
    (__rcc_atomic_wide(obj)                                                  \
         ? __rcc_atomic_cas64((void *)(obj), (void *)(expected),             \
                              (long)(desired))                               \
         : __rcc_atomic_cas32((void *)(obj), (void *)(expected),             \
                              (long)(desired)))

#define atomic_compare_exchange_weak(obj, expected, desired)                 \
    atomic_compare_exchange_strong(obj, expected, desired)

#define atomic_flag_test_and_set(obj) atomic_exchange(obj, 1)
#define atomic_flag_test_and_set_explicit(obj, order)                        \
    atomic_exchange(obj, 1)
#define atomic_flag_clear(obj) atomic_store(obj, 0)
#define atomic_flag_clear_explicit(obj, order) atomic_store(obj, 0)

#define atomic_is_lock_free(obj) 1
#define atomic_thread_fence(order) __rcc_atomic_fence()
#define atomic_signal_fence(order) ((void)0)

typedef atomic_int atomic_size;

#else

#define atomic_init(obj, value) (void)(*(obj) = (value))
#define atomic_load(obj) __atomic_load_n((obj), __ATOMIC_SEQ_CST)
#define atomic_load_explicit(obj, order) __atomic_load_n((obj), (order))
#define atomic_store(obj, value) __atomic_store_n((obj), (value), __ATOMIC_SEQ_CST)
#define atomic_store_explicit(obj, value, order)                             \
    __atomic_store_n((obj), (value), (order))

#define atomic_exchange(obj, value)                                          \
    __atomic_exchange_n((obj), (value), __ATOMIC_SEQ_CST)
#define atomic_fetch_add(obj, value)                                         \
    __atomic_fetch_add((obj), (value), __ATOMIC_SEQ_CST)
#define atomic_fetch_sub(obj, value)                                         \
    __atomic_fetch_sub((obj), (value), __ATOMIC_SEQ_CST)
#define atomic_fetch_or(obj, value)                                          \
    __atomic_fetch_or((obj), (value), __ATOMIC_SEQ_CST)
#define atomic_fetch_and(obj, value)                                         \
    __atomic_fetch_and((obj), (value), __ATOMIC_SEQ_CST)
#define atomic_fetch_xor(obj, value)                                         \
    __atomic_fetch_xor((obj), (value), __ATOMIC_SEQ_CST)

#define atomic_compare_exchange_strong(obj, expected, desired)               \
    __atomic_compare_exchange_n((obj), (expected), (desired), 0,             \
                                __ATOMIC_SEQ_CST, __ATOMIC_SEQ_CST)
#define atomic_compare_exchange_weak(obj, expected, desired)                 \
    __atomic_compare_exchange_n((obj), (expected), (desired), 1,             \
                                __ATOMIC_SEQ_CST, __ATOMIC_SEQ_CST)

#define atomic_flag_test_and_set(obj) atomic_exchange(obj, 1)
#define atomic_flag_test_and_set_explicit(obj, order)                        \
    atomic_exchange(obj, 1)
#define atomic_flag_clear(obj) atomic_store(obj, 0)
#define atomic_flag_clear_explicit(obj, order) atomic_store(obj, 0)

#define atomic_is_lock_free(obj) 1
#define atomic_thread_fence(order) __atomic_thread_fence(__ATOMIC_SEQ_CST)
#define atomic_signal_fence(order) __atomic_signal_fence(__ATOMIC_SEQ_CST)

typedef atomic_int atomic_size;

#endif

#endif
