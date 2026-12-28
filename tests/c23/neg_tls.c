/* Negative gate: thread-local storage on a target where the CRT does not set
 * up a thread pointer must be refused at compile time with an explicit
 * diagnostic. */
_Thread_local int slot;

int main(void)
{
    slot = 7;
    return slot;
}
