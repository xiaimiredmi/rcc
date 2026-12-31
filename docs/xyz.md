# XYZ

XYZ is the small language that ships inside `rcc`. Its shape is Rust, with the
ceremony removed: no type annotations, no semicolons, no `mut`, no `!` after
`println`, and no `#include` to remember. It is compiled by `rcc` itself - the
front end lowers XYZ straight into rcc's own AST, so no external compiler and no
temporary `.c` file is involved.

    rcc hello.xyz -o hello        # compile and link
    rcc -xyz hello.xyz -o hello   # same thing, spelled out
    rcc -xyz2c hello.xyz          # print the C form on stdout
    rcc -c2xyz hello.c            # print the XYZ form of a C file

Files ending in `.xyz` are recognised automatically. `-O2` is the default for
XYZ input; pass `-O0`..`-O3` to override.

## The language in one screen

    fn add(a, b) {
        return a + b
    }

    fn main() {
        print("name: ")
        let name = input()
        print("age: ")
        let age = input_int()
        println("hello {}, next year you are {}", name, age + 1)
        println("{} + {} = {}", age, age, add(age, age))

        let a = [1, 2, 3, 4]
        let total = 0
        for i in 0..len(a) {
            total = total + a[i]
        }
        println("total = {}", total)

        let n = 0
        loop {
            n = n + 1
            if n >= 3 {
                break
            }
        }
        while n > 0 {
            n = n - 1
        }
        println("left over: {}", n)

        if write_file("note.txt", "hello from XYZ") {
            println("{}", read_file("note.txt"))
            remove_file("note.txt")
        }
    }

## What is different from Rust

| Rust | XYZ | Why |
| --- | --- | --- |
| `fn add(a: i64, b: i64) -> i64` | `fn add(a, b)` | Types come from the call sites and from the `return` expression. Write `a: f64` when you want to force one. |
| `let mut n = 0;` | `let n = 0` | Variables are assignable; there is no `mut`, and no `;`. |
| `println!("{}", x)` | `println("{}", x)` | No `!`, no macro. |
| `std::io::stdin().read_line(&mut s)` | `input()` | One line, one call, returns `str`. `input_int()` and `input_float()` parse as they read. |
| `use std::fs;` | `write_file`, `read_file`, `remove_file` | Built in, no import. |
| `s.len()` | `len(s)` | Works on strings and on arrays. |

`println` and `print` pick the conversion from the value itself: strings print as
`%s`, floats as `%g`, integers as `%lld`, so you never write a format letter.
A placeholder can carry a precision, as in `{:.2}`. If the first argument holds
no placeholder at all, the remaining arguments are appended separated by spaces.

## Built-in functions

| Call | Result |
| --- | --- |
| `input()` | one line of stdin as `str`, without the newline |
| `input_int()` | one line parsed as an integer |
| `input_float()` | one line parsed as a float |
| `len(s)` | `strlen` for strings, element count for arrays |
| `concat(a, b)` | new string, `a` followed by `b` |
| `parse_int(s)` | integer from a string |
| `write_file(path, text)` | `1` on success, `0` on failure |
| `read_file(path)` | whole file as `str`, empty string on failure |
| `remove_file(path)` | `1` when the file is gone |

Every helper above is only emitted when the program actually calls it, and
functions that are never reached from `main` are dropped before code
generation, so a small program stays small.

## Size

Because the front end folds constants, propagates single assignments, removes
dead locals and prunes unreachable functions, small XYZ programs come out
noticeably smaller than the same program written by hand and handed to a
general-purpose compiler. A hello-world with a folded string constant lands
around 23 KB on Windows and a few KB on Linux, both fully working executables.
