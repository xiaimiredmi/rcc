/* Negative gate: an atomic read-modify-write operation on a target that ships
 * no helpers must be refused at compile time with an explicit diagnostic,
 * never accepted and left to fail at link time. */
#include <stdatomic.h>

atomic_int counter;

int main(void)
{
    atomic_fetch_add(&counter, 1);
    return atomic_load(&counter);
}
