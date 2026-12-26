#ifndef _RCC_STDATOMIC_H
#define _RCC_STDATOMIC_H

/* C23 <stdatomic.h>, single-threaded implementation.  rcc's model is
 * lock-free and effectively sequential, so the atomic types are plain
 * integer typedefs and every operation has plain load/store semantics.
 * The memory_order argument is accepted and ignored.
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
typedef int atomic_int;
typedef unsigned int atomic_uint;
typedef long atomic_long;
typedef unsigned long atomic_ulong;
typedef int atomic_size_t;
typedef int atomic_flag;

#define ATOMIC_BOOL_LOCK_FREE 2
#define ATOMIC_CHAR_LOCK_FREE 2
#define ATOMIC_INT_LOCK_FREE 2
#define ATOMIC_LONG_LOCK_FREE 2
#define ATOMIC_POINTER_LOCK_FREE 2
#define ATOMIC_FLAG_INIT 0

#define atomic_init(obj, value) (*(obj) = (value))
#define atomic_load(obj) (*(obj))
#define atomic_store(obj, value) (*(obj) = (value))
#define atomic_exchange(obj, value) \
    ({ typeof(*(obj)) __rcc_old = *(obj); *(obj) = (value); __rcc_old; })
#define atomic_fetch_add(obj, value) \
    ({ typeof(*(obj)) __rcc_old = *(obj); *(obj) = __rcc_old + (value); __rcc_old; })
#define atomic_fetch_sub(obj, value) \
    ({ typeof(*(obj)) __rcc_old = *(obj); *(obj) = __rcc_old - (value); __rcc_old; })
#define atomic_fetch_or(obj, value) \
    ({ typeof(*(obj)) __rcc_old = *(obj); *(obj) = __rcc_old | (value); __rcc_old; })
#define atomic_fetch_and(obj, value) \
    ({ typeof(*(obj)) __rcc_old = *(obj); *(obj) = __rcc_old & (value); __rcc_old; })
#define atomic_fetch_xor(obj, value) \
    ({ typeof(*(obj)) __rcc_old = *(obj); *(obj) = __rcc_old ^ (value); __rcc_old; })
#define atomic_compare_exchange_strong(obj, expected, desired) \
    ({ int __rcc_ok = (*(obj) == *(expected)); \
       if (__rcc_ok) *(obj) = (desired); else *(expected) = *(obj); \
       __rcc_ok; })
#define atomic_flag_test_and_set(obj) atomic_exchange(obj, 1)
#define atomic_flag_clear(obj) atomic_store(obj, 0)
#define atomic_is_lock_free(obj) 1
#define atomic_thread_fence(order) ((void)0)
#define atomic_signal_fence(order) ((void)0)

#endif
