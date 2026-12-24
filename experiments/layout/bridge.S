// Only height_pull borrows memory. All functions return a scalar.
// Validate nonempty dimensions before entering the constrained Rattle code.
.text
#ifdef __aarch64__
.macro ENTRY name
.p2align 2
.globl _ratty_layout_\name
_ratty_layout_\name:
.endm
#define BODY(name) .incbin name
#define NULL_HISTORY cbz x0, 9f
#define FIRST cbz w0, 9f
#define SECOND cbz w1, 9f
#define THIRD cbz x2, 9f
#define EMPTY mov x0, #0
#else
// Rattle's baseline calling convention passes these arguments in RDI,
// RSI, and RDX. R15 holds the stack limit. Each frame fits in one page.
#ifdef _WIN32
#define ENTER pushq %rdi ; pushq %rsi ; movq %rcx, %rdi ; movq %rdx, %rsi ; movq %r8, %rdx
#define LEAVE popq %rsi ; popq %rdi
#else
#define ENTER
#define LEAVE
#endif
.macro ENTRY name
.p2align 4
.globl ratty_layout_\name
ratty_layout_\name:
ENTER
.endm
#define BODY(name) pushq %r15 ; leaq -2048(%rsp), %r15 ; call 8f ; popq %r15 ; LEAVE ; ret ; 8: .incbin name
#define NULL_HISTORY testq %rdi, %rdi ; jz 9f
#define FIRST testw %di, %di ; jz 9f
#define SECOND testw %si, %si ; jz 9f
#define THIRD testq %rdx, %rdx ; jz 9f
#define EMPTY LEAVE ; xorl %eax, %eax
#endif

ENTRY clamp_cursor
SECOND
BODY("clamp_cursor.bin")

ENTRY reflow_span
FIRST
SECOND
BODY("reflow_span.bin")

ENTRY resize_row
THIRD
BODY("resize_row.bin")

ENTRY image_budget
BODY("image_budget.bin")

ENTRY clipped_span
BODY("clipped_span.bin")

ENTRY history_limit
BODY("history_limit.bin")

ENTRY height_pull
NULL_HISTORY
BODY("height_pull.bin")

9:
EMPTY
ret
