#ifndef _RCC_STDARG_H
#define _RCC_STDARG_H

typedef char *va_list;

#define va_start(ap, last) ((ap) = (char *)&(last))
#define va_arg(ap, type) (*(type *)((ap) += sizeof(type)))
#define va_end(ap) ((void)0)

#endif
