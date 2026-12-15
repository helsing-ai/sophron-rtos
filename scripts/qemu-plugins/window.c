/*
 * @relation(SPH-PERF-001, SPH-PERF-003, SPH-PERF-007, SPH-PERF-010, scope=file)
 *
 * A QEMU TCG plugin that counts the guest instructions of each kernel entry, for `just perf-qemu`.
 *
 * A window opens when the vCPU executes the instruction at an address of `entry` and closes when it
 * executes the instruction at `exit`. The count includes the instruction at `entry` and at `exit`.
 * At the end of the run the plugin prints these lines:
 *
 *   window INDEX before=0xADDR after=0xADDR exception=N r4=0xWORD insns=N
 *       One line for each window: the address that ran before the window (the task instruction
 *       that trapped, or the instruction that an interrupt preempted), the address that ran after
 *       it, the exception number and r4 at the first instruction, and the number of instructions in
 *       the window. r4 holds the kind of a system call.
 *   stack low=0xADDR
 *       The lowest value of the stack pointer at an instruction, for each range of `stacks`. A range
 *       LOW-HIGH holds a stack pointer above LOW and not above HIGH, so that the empty stack of one
 *       task is not in the range of the task below it.
 *   profile INDEX 0xADDR N
 *       With `profile=INDEX[:INDEX...]`, the number of instructions at each address in each of
 *       those windows.
 *
 * `marked` is 1 when the window executed the instruction at `mark`, for example the first
 * instruction of the function of the kernel core that faults a task.
 *
 * Arguments: entry=0xADDR[:0xADDR...],exit=0xADDR[,mark=0xADDR][,stacks=0xLOW-0xHIGH[:...]]
 *            [,profile=INDEX[:INDEX...]]
 *
 * The stack pointer is read as register `sp`, which QEMU gives as the stack pointer of the current
 * mode: the main stack in a handler, and the process stack in a task.
 *
 * The plugin calls the GLib functions that the QEMU process provides, and builds with the plugin
 * header and a C compiler only (scripts/build-qemu-plugin.sh).
 */
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
#include <inttypes.h>
#include <stdarg.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <qemu-plugin.h>

QEMU_PLUGIN_EXPORT int qemu_plugin_version = QEMU_PLUGIN_VERSION;

#define MAX_ENTRIES 8
#define MAX_STACKS 40
#define MAX_PROFILE 8192
#define MAX_PROFILED 64

static uint64_t entries[MAX_ENTRIES];
static int entry_count;
static uint64_t exit_address;

static uint64_t stack_low[MAX_STACKS];
static uint64_t stack_high[MAX_STACKS];
static uint64_t stack_lowest[MAX_STACKS];
static int stack_count;

static uint64_t profiled[MAX_PROFILED];
static int profile_lists;
static int profiling = -1;
static uint64_t profile_pc[MAX_PROFILED][MAX_PROFILE];
static uint64_t profile_n[MAX_PROFILED][MAX_PROFILE];
static int profile_count[MAX_PROFILED];

static struct qemu_plugin_register *sp_register;
static struct qemu_plugin_register *r4_register;
static struct qemu_plugin_register *r5_register;
static struct qemu_plugin_register *xpsr_register;
static GByteArray *sp_bytes;
static uint64_t entry_r4;
static uint64_t entry_r5;
static uint64_t mark_address;
static int marked;
static uint64_t entry_xpsr;

static int open_window;
static uint64_t count;
static uint64_t previous;
static uint64_t before;
static int awaiting_after;
static uint64_t windows;

static char *report;
static size_t report_len;
static size_t report_cap;

/* Appends formatted text to the report. */
static void append(const char *format, ...)
{
    va_list args;
    va_start(args, format);
    int need = vsnprintf(NULL, 0, format, args);
    va_end(args);
    if (need < 0) {
        return;
    }
    if (report_len + (size_t)need + 1 > report_cap) {
        report_cap = (report_len + (size_t)need + 1) * 2;
        report = realloc(report, report_cap);
        if (report == NULL) {
            abort();
        }
    }
    va_start(args, format);
    vsnprintf(report + report_len, report_cap - report_len, format, args);
    va_end(args);
    report_len += (size_t)need;
}

static int is_entry(uint64_t pc)
{
    for (int i = 0; i < entry_count; i++) {
        if (entries[i] == pc) {
            return 1;
        }
    }
    return 0;
}

/* Reads a 32-bit register, or gives 0 when the register is not known. */
static uint64_t read_word(struct qemu_plugin_register *reg)
{
    if (reg == NULL) {
        return 0;
    }
    g_byte_array_set_size(sp_bytes, 0);
    if (!qemu_plugin_read_register(reg, sp_bytes) || sp_bytes->len < 4) {
        return 0;
    }
    const unsigned char *bytes = sp_bytes->data;
    return (uint64_t)bytes[0] | (uint64_t)bytes[1] << 8 | (uint64_t)bytes[2] << 16 |
           (uint64_t)bytes[3] << 24;
}

/* Records the stack pointer against the range that holds it. */
static void record_stack(void)
{
    if (stack_count == 0 || sp_register == NULL) {
        return;
    }
    uint64_t sp = read_word(sp_register);
    for (int i = 0; i < stack_count; i++) {
        if (sp > stack_low[i] && sp <= stack_high[i]) {
            if (sp < stack_lowest[i]) {
                stack_lowest[i] = sp;
            }
            return;
        }
    }
}

/* Counts one instruction at `pc` in the profile `list`. */
static void record_profile(int list, uint64_t pc)
{
    uint64_t *pcs = profile_pc[list];
    for (int i = 0; i < profile_count[list]; i++) {
        if (pcs[i] == pc) {
            profile_n[list][i]++;
            return;
        }
    }
    if (profile_count[list] < MAX_PROFILE) {
        pcs[profile_count[list]] = pc;
        profile_n[list][profile_count[list]] = 1;
        profile_count[list]++;
    }
}

static void on_insn(unsigned int vcpu, void *udata)
{
    uint64_t pc = (uint64_t)(uintptr_t)udata;
    (void)vcpu;
    record_stack();
    if (!open_window && is_entry(pc)) {
        open_window = 1;
        count = 0;
        before = previous;
        profiling = -1;
        for (int i = 0; i < profile_lists; i++) {
            if (profiled[i] == windows) {
                profiling = i;
            }
        }
        entry_r4 = read_word(r4_register);
        entry_r5 = read_word(r5_register);
        marked = 0;
        entry_xpsr = read_word(xpsr_register);
    }
    if (open_window) {
        count++;
        if (profiling >= 0) {
            record_profile(profiling, pc);
        }
        if (pc == mark_address) {
            marked = 1;
        }
        if (pc == exit_address) {
            open_window = 0;
            awaiting_after = 1;
        }
    } else if (awaiting_after) {
        append("window %" PRIu64 " before=0x%08" PRIx64 " after=0x%08" PRIx64 " exception=%" PRIu64
               " r4=0x%" PRIx64 " r5=0x%" PRIx64 " marked=%d insns=%" PRIu64 "\n",
               windows, before, pc, entry_xpsr & 0x1ff, entry_r4, entry_r5, marked, count);
        windows++;
        awaiting_after = 0;
    }
    previous = pc;
}

static void on_translate(struct qemu_plugin_tb *tb, void *userdata)
{
    size_t n = qemu_plugin_tb_n_insns(tb);
    (void)userdata;
    for (size_t i = 0; i < n; i++) {
        struct qemu_plugin_insn *insn = qemu_plugin_tb_get_insn(tb, i);
        uint64_t pc = qemu_plugin_insn_vaddr(insn);
        qemu_plugin_register_vcpu_insn_exec_cb(insn, on_insn, QEMU_PLUGIN_CB_R_REGS,
                                               (void *)(uintptr_t)pc);
    }
}

/* Finds the handle of the stack pointer register. */
static void on_vcpu_init(unsigned int vcpu, void *userdata)
{
    (void)vcpu;
    (void)userdata;
    GArray *registers = qemu_plugin_get_registers();
    if (registers == NULL) {
        return;
    }
    qemu_plugin_reg_descriptor *descriptors = (qemu_plugin_reg_descriptor *)registers->data;
    for (unsigned int i = 0; i < registers->len; i++) {
        if (strcmp(descriptors[i].name, "sp") == 0) {
            sp_register = descriptors[i].handle;
        }
        if (strcmp(descriptors[i].name, "r4") == 0) {
            r4_register = descriptors[i].handle;
        }
        if (strcmp(descriptors[i].name, "r5") == 0) {
            r5_register = descriptors[i].handle;
        }
        if (strcmp(descriptors[i].name, "xpsr") == 0) {
            xpsr_register = descriptors[i].handle;
        }
    }
    g_array_free(registers, 1);
}

static void on_plugin_exit(void *userdata)
{
    (void)userdata;
    for (int i = 0; i < stack_count; i++) {
        append("stack 0x%08" PRIx64 "-0x%08" PRIx64 " low=0x%08" PRIx64 "\n", stack_low[i],
               stack_high[i], stack_lowest[i]);
    }
    for (int list = 0; list < profile_lists; list++) {
        for (int i = 0; i < profile_count[list]; i++) {
            append("profile %" PRIu64 " 0x%08" PRIx64 " %" PRIu64 "\n", profiled[list],
                   profile_pc[list][i], profile_n[list][i]);
        }
    }
    qemu_plugin_outs(report != NULL ? report : "");
    free(report);
}

/* Parses a list of ADDRESS[:ADDRESS...] into `out`, and gives the number of addresses. */
static int parse_addresses(char *rest, uint64_t *out, int limit)
{
    int n = 0;
    char *token;
    while ((token = strsep(&rest, ":")) != NULL && n < limit) {
        out[n++] = strtoull(token, NULL, 0);
    }
    return n;
}

QEMU_PLUGIN_EXPORT int qemu_plugin_install(qemu_plugin_id_t id, const qemu_info_t *info, int argc,
                                           char **argv)
{
    (void)info;
    for (int i = 0; i < argc; i++) {
        if (strncmp(argv[i], "entry=", 6) == 0) {
            entry_count = parse_addresses(argv[i] + 6, entries, MAX_ENTRIES);
        } else if (strncmp(argv[i], "exit=", 5) == 0) {
            exit_address = strtoull(argv[i] + 5, NULL, 0);
        } else if (strncmp(argv[i], "mark=", 5) == 0) {
            mark_address = strtoull(argv[i] + 5, NULL, 0);
        } else if (strncmp(argv[i], "profile=", 8) == 0) {
            char *rest = argv[i] + 8;
            char *token;
            while ((token = strsep(&rest, ":")) != NULL && profile_lists < MAX_PROFILED) {
                profiled[profile_lists++] = strtoull(token, NULL, 0);
            }
        } else if (strncmp(argv[i], "stacks=", 7) == 0) {
            char *rest = argv[i] + 7;
            char *token;
            while ((token = strsep(&rest, ":")) != NULL && stack_count < MAX_STACKS) {
                char *high = strchr(token, '-');
                if (high == NULL) {
                    fprintf(stderr, "window: a stack range is LOW-HIGH\n");
                    return -1;
                }
                *high = '\0';
                stack_low[stack_count] = strtoull(token, NULL, 0);
                stack_high[stack_count] = strtoull(high + 1, NULL, 0);
                stack_lowest[stack_count] = stack_high[stack_count];
                stack_count++;
            }
        } else {
            fprintf(stderr, "window: unknown argument %s\n", argv[i]);
            return -1;
        }
    }
    if (entry_count == 0 || exit_address == 0) {
        fprintf(stderr, "window: give entry= and exit=\n");
        return -1;
    }
    sp_bytes = g_byte_array_new();
    qemu_plugin_register_vcpu_init_cb(id, on_vcpu_init, NULL);
    qemu_plugin_register_vcpu_tb_trans_cb(id, on_translate, NULL);
    qemu_plugin_register_atexit_cb(id, on_plugin_exit, NULL);
    return 0;
}
