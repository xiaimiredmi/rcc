#ifndef _RCC_ASSERT_H
#define _RCC_ASSERT_H

void abort(void);

#define assert(x) ((x) ? (void)0 : abort())

#endif
