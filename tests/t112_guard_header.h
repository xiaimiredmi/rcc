/* A header that starts with #ifndef <macro> / #error / #endif is not an
   include guard: the macro may be defined by the caller and the rest of the
   file must still be processed. */
#ifndef RCC_TEST_STARTING_HEADER
#error "callers must define RCC_TEST_STARTING_HEADER"
#endif

#define GUARDED_VALUE 7
