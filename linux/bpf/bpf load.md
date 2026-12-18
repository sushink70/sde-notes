# How the BPF verifier works

The verifier doesn't run your program. It **simulates every possible execution path** with abstract values, tracking what each register could hold, and rejects the program if any path could do something unsafe. The snippets below are simplified from `kernel/bpf/syscall.c` and `kernel/bpf/verifier.c`.

## Step 1: User space calls `bpf(BPF_PROG_LOAD)`

Here is a minimal raw loader with no libbpf, so you can see exactly what the kernel receives:

```c
#include <linux/bpf.h>
#include <sys/syscall.h>
#include <unistd.h>
#include <stdint.h>
#include <stdio.h>

char log_buf[65536];

int main(void) {
    struct bpf_insn prog[] = {
        /* r0 = 0 */  { .code = BPF_ALU64 | BPF_MOV | BPF_K, .dst_reg = BPF_REG_0, .imm = 0 },
        /* exit   */  { .code = BPF_JMP | BPF_EXIT },
    };

    union bpf_attr attr = {
        .prog_type = BPF_PROG_TYPE_SOCKET_FILTER,
        .insn_cnt  = 2,
        .insns     = (uint64_t)prog,
        .license   = (uint64_t)"GPL",
        .log_level = 1,                    /* ask the verifier to explain itself */
        .log_buf   = (uint64_t)log_buf,
        .log_size  = sizeof(log_buf),
    };

    int fd = syscall(SYS_bpf, BPF_PROG_LOAD, &attr, sizeof(attr));
    if (fd < 0) perror("load");
    printf("%s\n", log_buf);
    return fd < 0;
}
```

Run it and the log shows the verifier walking the program:

```
0: (b7) r0 = 0
1: (95) exit
processed 2 insns (limit 1000000) max_states_per_insn 0 ...
```

Now remove the `r0 = 0` instruction, so the program exits without setting a return value. The load fails with:

```
0: (95) exit
R0 !read_ok
```

The verifier caught that `r0` is uninitialized, so the program would return garbage.

## Step 2: Syscall entry in the kernel

```c
SYSCALL_DEFINE3(bpf, int, cmd, union bpf_attr __user *, uattr, unsigned int, size)
{
    return __sys_bpf(cmd, USER_PTR(uattr), size);
}

static int __sys_bpf(enum bpf_cmd cmd, bpfptr_t uattr, unsigned int size)
{
    ...
    switch (cmd) {
    case BPF_PROG_LOAD:
        err = bpf_prog_load(&attr, uattr, size);
        break;
    ...
```

## Step 3: `bpf_prog_load()` does the pre-flight work

```c
static int bpf_prog_load(union bpf_attr *attr, bpfptr_t uattr, u32 uattr_size)
{
    /* 1. Permission check */
    if (sysctl_unprivileged_bpf_disabled && !bpf_capable())
        return -EPERM;           /* needs CAP_BPF (+CAP_PERFMON/NET_ADMIN) or root */

    /* 2. Sanity limits */
    if (attr->insn_cnt == 0 || attr->insn_cnt > BPF_MAXINSNS /* 4096 for unpriv */)
        return -E2BIG;

    /* 3. Allocate a prog and COPY the instructions from user space */
    prog = bpf_prog_alloc(bpf_prog_size(attr->insn_cnt), GFP_USER);
    copy_from_bpfptr(prog->insns, make_bpfptr(attr->insns, ...),
                     bpf_prog_insn_size(prog));

    /* 4. Pick the program type's rules (which helpers, which ctx struct) */
    err = find_prog_type(type, prog);

    /* 5. THE VERIFIER */
    err = bpf_check(&prog, attr, uattr, uattr_size);
    if (err < 0)
        goto free_used_maps;

    /* 6. JIT compile (or set up the interpreter) */
    prog = bpf_prog_select_runtime(prog, &err);

    /* 7. Hand back a file descriptor */
    err = bpf_prog_new_fd(prog);
```

The kernel copies the instructions before verifying. That prevents user space from changing them after the check (a TOCTOU attack).

## Step 4: `bpf_check()` runs the verifier passes

```c
int bpf_check(struct bpf_prog **prog, union bpf_attr *attr, ...)
{
    env = kvzalloc(sizeof(struct bpf_verifier_env), ...);
    bpf_vlog_init(&env->log, attr->log_level, ...);

    ret = check_btf_info(env, attr, uattr);       /* validate type info */
    ret = add_subprog_and_kfunc(env);             /* find function boundaries */
    ret = check_subprogs(env);                    /* jumps stay inside functions */
    ret = resolve_pseudo_ldimm64(env);            /* map fd -> kernel map pointer */
    ret = check_cfg(env);                         /* control-flow graph checks */
    ret = do_check_main(env);                     /* simulate all paths */
    ret = fixup_call_args(env);
    ret = convert_ctx_accesses(env);              /* rewrite ctx loads/stores */
    ret = do_misc_fixups(env);                    /* inline helpers, add masking */
    ...
}
```

### 4a. `check_cfg()`: structural checks

It runs a depth-first search over the instruction graph and rejects:
- a jump outside the program or into the middle of a 16-byte `LD_IMM64` instruction
- **unreachable instructions** (dead code is rejected)
- **back-edges the verifier can't prove terminate** (bounded loops are allowed since kernel 5.3 and `bpf_loop()`, but the loop must be provably bounded)
- a path that falls off the end without `exit`

### 4b. `do_check()`: the symbolic execution core

Every register has an abstract state:

```c
struct bpf_reg_state {
    enum bpf_reg_type type;   /* SCALAR_VALUE, PTR_TO_CTX, PTR_TO_MAP_VALUE,
                                 PTR_TO_PACKET, PTR_TO_STACK, PTR_TO_MAP_VALUE_OR_NULL ... */
    s32 off;                  /* fixed offset from the pointer base */
    u32 range;                /* for packet ptrs: how many bytes are proven safe */
    struct tnum var_off;      /* known/unknown bits of the value */
    s64 smin_value, smax_value;   /* signed bounds */
    u64 umin_value, umax_value;   /* unsigned bounds */
    ...
};
```

The main loop is conceptually:

```c
for (;;) {
    insn = &env->prog->insnsi[env->insn_idx];

    if (class == BPF_ALU || class == BPF_ALU64) {
        err = check_alu_op(env, insn);     /* update dst reg's bounds/type */
    } else if (class == BPF_LDX) {
        check_reg_arg(env, insn->src_reg, SRC_OP);   /* src must be initialized! */
        err = check_mem_access(env, ..., BPF_READ);  /* is this load safe? */
    } else if (class == BPF_STX || class == BPF_ST) {
        err = check_mem_access(env, ..., BPF_WRITE);
    } else if (class == BPF_JMP || class == BPF_JMP32) {
        if (opcode == BPF_CALL)
            err = check_helper_call(env, insn, &env->insn_idx);
        else if (opcode == BPF_EXIT)
            err = check_return_code(env);  /* r0 initialized and in allowed range */
        else
            err = check_cond_jmp_op(env, insn, &env->insn_idx);  /* FORKS state */
    }
    ...
}
```

At each conditional jump the verifier pushes the other branch onto a stack (`push_stack`) and explores both. A path is finished at `exit`, then it pops the next pending branch.

## Step 5: A real-world walkthrough, XDP packet parsing

```c
SEC("xdp")
int parse(struct xdp_md *ctx)
{
    void *data     = (void *)(long)ctx->data;
    void *data_end = (void *)(long)ctx->data_end;
    struct ethhdr *eth = data;

    if ((void *)(eth + 1) > data_end)    /* bounds check */
        return XDP_DROP;

    return eth->h_proto == bpf_htons(ETH_P_IP) ? XDP_PASS : XDP_DROP;
}
```

This is how the verifier reasons about it:

| Instruction | Verifier's state |
|---|---|
| start | `r1 = ctx` |
| `r2 = *(u32*)(r1+0)` | `check_mem_access` on ctx, which is allowed. `r2 = pkt(off=0, range=0)` |
| `r3 = *(u32*)(r1+4)` | `r3 = pkt_end` |
| `r4 = r2; r4 += 14` | `r4 = pkt(off=14, range=0)` |
| `if r4 > r3 goto drop` | **fork**. On the fall-through branch the verifier learns `r4 <= pkt_end` and sets `range = 14` on all packet pointers with the same base (`find_good_pkt_pointers`) |
| `r5 = *(u16*)(r2+12)` | offset 12 + size 2 = 14 ≤ range 14, so it's **OK** |

Now delete the `if (...) > data_end` check. The same load fails:

```
invalid access to packet, off=12 size=2, R2(id=0,off=12,r=0)
R2 offset is outside of the packet
```

Packet memory length is only known at runtime, so the verifier insists you prove the bound to it.

### The same idea for map lookups (NULL checks)

```c
int *val = bpf_map_lookup_elem(&my_map, &key);
*val = 1;                     /* REJECTED */
```
```
R0 invalid mem access 'map_value_or_null'
```

`bpf_map_lookup_elem` returns `PTR_TO_MAP_VALUE_OR_NULL`. Only after `if (val)` does the verifier convert the register to `PTR_TO_MAP_VALUE` on the non-NULL branch.

## What `check_mem_access` and `check_helper_call` enforce

```c
static int check_mem_access(env, regno, off, size, t, ...)
{
    reg = &regs[regno];
    if (reg->type == PTR_TO_MAP_VALUE)
        err = check_map_access(env, regno, off, size, ...);  /* inside value_size? */
    else if (reg->type == PTR_TO_CTX)
        err = check_ctx_access(env, insn_idx, off, size, t, &reg_type);
    else if (reg->type == PTR_TO_STACK)
        err = check_stack_access(...);       /* within 512 bytes, initialized if read */
    else if (reg->type == PTR_TO_PACKET)
        err = check_packet_access(env, regno, off, size, false);
    else if (reg->type == SCALAR_VALUE)
        verbose(env, "R%d invalid mem access 'scalar'\n", regno);  /* can't deref an integer */
    ...
}
```

`check_helper_call` does the same for calls. It looks up the helper's prototype (`bpf_func_proto`), checks each argument register against the expected type (`ARG_PTR_TO_MAP_KEY`, `ARG_PTR_TO_MEM`, `ARG_CONST_SIZE`, ...), verifies the helper is allowed for this program type, and then sets `r0` to the declared return type.

## Step 6: Keeping it tractable (state pruning)

Exploring every path would explode exponentially. At prune points, `is_state_visited()` compares the current state to previously verified ones with `states_equal()`. If the current state is **at least as constrained** as one already proven safe from this instruction, that path is dropped. Verification is also capped at 1,000,000 processed instructions (`BPF_COMPLEXITY_LIMIT_INSNS`), which is the "BPF program is too large" / "processed 1000001 insns" error you may have hit.

## Step 7: Post-verification rewriting

After proving safety, the kernel rewrites the program:

- `convert_ctx_accesses()` turns `ctx->data` accesses into real `struct xdp_buff` offset loads, since the program sees a fake `xdp_md`.
- `do_misc_fixups()` inlines helpers, adds divide-by-zero guards, and inserts masking for Spectre v1 mitigation (`BPF_ALU64 | BPF_AND` on pointer offsets).
- The result goes through the JIT (`bpf_int_jit_compile`) into native machine code.

## Debugging tips

- Use `bpftool prog load prog.o /sys/fs/bpf/p` and add `-d` for the verifier log, or set `log_level = 2` for per-instruction register states.
- Read the log **backwards** from the error line. The last few lines show the register state that triggered the rejection.
- Common fixes are adding bounds or NULL checks, using `__always_inline`, bounding loops, and masking indexes (`idx &= 0xff`) so the verifier can prove a range.

## Caveat

"Safe" here means *memory-safe and guaranteed to terminate*, not "harmless". A verified program can still burn CPU within its bounds or drop all your packets, which is why loading requires `CAP_BPF`. The verifier has also had bugs (several CVEs) where its abstract model disagreed with real execution. It reduces risk a lot, but it isn't a formal proof.

If you tell me what you're trying to do (writing a program, debugging a rejection, or reading the kernel source), I can go deeper on that part, for example `tnum` arithmetic or how state pruning works.