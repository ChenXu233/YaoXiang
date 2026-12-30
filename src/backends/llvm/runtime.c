// AOT-1 最小原生运行时。此文件在每次原生构建时由系统 C 编译器编译，
// 最终产物只引用这里导出的 C ABI 与目标系统 C 基础库，不引用 Rust/VM/LLVM。
#ifndef _DEFAULT_SOURCE
#define _DEFAULT_SOURCE 1
#endif

#include <errno.h>
#include <inttypes.h>
#include <math.h>
#include <stddef.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/stat.h>

#ifdef _WIN32
#define WIN32_LEAN_AND_MEAN
#define NOMINMAX
#include <direct.h>
#include <fcntl.h>
#include <io.h>
#include <share.h>
#include <windows.h>

// MSVC 的 CRT 用下划线前缀名与 _stat64；这里只在 Windows 分支做 ABI 适配，
// POSIX 路径仍走系统原生入口。目录枚举用 Win32 FindFirstFileA/FindNextFileA
// 实现同一份 DIR/dirent 形态，供 read_dir 与 walk 共用。
#define stat _stat64
#define mkdir(path, mode) _mkdir(path)
#define rmdir _rmdir
#define unlink _unlink
#define close _close
#ifndef S_ISREG
#define S_ISREG(m) (((m) & _S_IFMT) == _S_IFREG)
#endif
#ifndef S_ISDIR
#define S_ISDIR(m) (((m) & _S_IFMT) == _S_IFDIR)
#endif

struct dirent {
    char d_name[260];
};

typedef struct yx_win_dir {
    HANDLE handle;
    WIN32_FIND_DATAA data;
    struct dirent entry;
    int first;
} DIR;

static void yx_win_dir_copy_name(DIR *dir) {
    size_t length = 0;
    while (length + 1 < sizeof(dir->entry.d_name) && dir->data.cFileName[length] != '\0') {
        length += 1;
    }
    memcpy(dir->entry.d_name, dir->data.cFileName, length);
    dir->entry.d_name[length] = '\0';
}

static DIR *yx_win_opendir(const char *path) {
    const size_t path_len = strlen(path);
    char *pattern = malloc(path_len + 3);
    if (pattern == NULL) {
        errno = ENOMEM;
        return NULL;
    }
    memcpy(pattern, path, path_len);
    size_t cursor = path_len;
    if (cursor == 0 || (pattern[cursor - 1] != '/' && pattern[cursor - 1] != '\\')) {
        pattern[cursor] = '/';
        cursor += 1;
    }
    pattern[cursor] = '*';
    pattern[cursor + 1] = '\0';
    DIR *dir = calloc(1, sizeof(DIR));
    if (dir == NULL) {
        free(pattern);
        errno = ENOMEM;
        return NULL;
    }
    dir->handle = FindFirstFileA(pattern, &dir->data);
    free(pattern);
    if (dir->handle == INVALID_HANDLE_VALUE) {
        free(dir);
        errno = ENOENT;
        return NULL;
    }
    dir->first = 1;
    yx_win_dir_copy_name(dir);
    return dir;
}

static struct dirent *yx_win_readdir(DIR *dir) {
    if (dir == NULL) {
        return NULL;
    }
    if (dir->first != 0) {
        dir->first = 0;
        return &dir->entry;
    }
    if (!FindNextFileA(dir->handle, &dir->data)) {
        return NULL;
    }
    yx_win_dir_copy_name(dir);
    return &dir->entry;
}

static int yx_win_closedir(DIR *dir) {
    if (dir == NULL) {
        return 0;
    }
    FindClose(dir->handle);
    free(dir);
    return 0;
}

#define opendir yx_win_opendir
#define readdir yx_win_readdir
#define closedir yx_win_closedir

static char *yx_win_mkdtemp(char *template) {
    if (_mktemp_s(template, strlen(template) + 1) != 0) {
        return NULL;
    }
    if (_mkdir(template) != 0) {
        return NULL;
    }
    return template;
}

static int yx_win_mkstemp(char *template) {
    if (_mktemp_s(template, strlen(template) + 1) != 0) {
        return -1;
    }
    int descriptor = -1;
    if (_sopen_s(
            &descriptor,
            template,
            _O_RDWR | _O_CREAT | _O_EXCL | _O_BINARY,
            _SH_DENYNO,
            _S_IREAD | _S_IWRITE
        ) != 0) {
        return -1;
    }
    return descriptor;
}

#define mkdtemp yx_win_mkdtemp
#define mkstemp yx_win_mkstemp

#define YX_IS_PATH_SEP(c) ((c) == '/' || (c) == '\\')
#else
#include <dirent.h>
#include <unistd.h>
#define YX_IS_PATH_SEP(c) ((c) == '/')
#endif

#ifdef _WIN32
// Windows CRT 默认文本模式会把 stdout 的 \n 翻成 \r\n，读取时还会做 CRLF 翻译；
// VM 的 stdout 是 LF 字节流。所有控制台入口首次调用时把三条标准流切到二进制
// 模式，保证 stdout 字节、read_line 与原地错误诊断在 Windows 与 VM 一致。
static int yx_stdio_binary_ready = 0;
static void yx_stdio_init_binary(void) {
    if (yx_stdio_binary_ready == 0) {
        yx_stdio_binary_ready = 1;
        _setmode(_fileno(stdin), _O_BINARY);
        _setmode(_fileno(stdout), _O_BINARY);
        _setmode(_fileno(stderr), _O_BINARY);
    }
}
#else
#define yx_stdio_init_binary() ((void)0)
#endif

typedef struct {
    const char *file;
    uint64_t file_len;
    uint64_t line;
    uint64_t column;
} YxLocation;

__attribute__((noreturn)) static void yx_fail(
    uint64_t code,
    const char *message,
    uint64_t message_len,
    YxLocation location
) {
    yx_stdio_init_binary();
    fprintf(stderr, "error[E%04" PRIu64 "]: ", code);
    if (message != NULL) {
        fwrite(message, 1, (size_t)message_len, stderr);
    }
    fputc('\n', stderr);
    if (location.file != NULL && location.file_len != 0) {
        fputs(" --> ", stderr);
        fwrite(location.file, 1, (size_t)location.file_len, stderr);
        fprintf(stderr, ":%" PRIu64 ":%" PRIu64 "\n", location.line, location.column);
    }
    fflush(stderr);
    exit(1);
}

static void yx_overflow(YxLocation location) {
    static const char message[] = "integer overflow";
    yx_fail(6007, message, sizeof(message) - 1, location);
}

static void yx_division_by_zero(YxLocation location) {
    static const char message[] = "division by zero";
    yx_fail(6001, message, sizeof(message) - 1, location);
}

#define YX_LOCATION_ARGS const char *file, uint64_t file_len, uint64_t line, uint64_t column
#define YX_LOCATION ((YxLocation){file, file_len, line, column})

__attribute__((noreturn)) void __yx_rt_overflow_trap(YX_LOCATION_ARGS) {
    yx_overflow(YX_LOCATION);
}

__attribute__((noreturn)) void __yx_rt_div_zero_trap(YX_LOCATION_ARGS) {
    yx_division_by_zero(YX_LOCATION);
}

void __yx_rt_assert(
    uint64_t condition,
    YX_LOCATION_ARGS,
    const char *message,
    uint64_t message_len
) {
    if (!condition) {
        yx_fail(6005, message, message_len, YX_LOCATION);
    }
}

// ── 受检移位（批次 4.2）────────────────────────────────────────────
//
// 位移量的有效范围与 VM 同口径：先截断成 u32（`b as u32`），只有 < 64 才
// 是有效位移；其余（含负数与 ≥64）走本入口报 E6007，与 VM 的
// `integer overflow in ...` 同码同类。移位本身不做值溢出检查——位被移出不是
// 错误（与 VM 的 checked_shl/checked_shr 一致）。

__attribute__((noreturn)) void __yx_rt_shift_overflow(YX_LOCATION_ARGS) {
    static const char message[] = "integer overflow in shift amount";
    yx_fail(6007, message, sizeof(message) - 1, YX_LOCATION);
}

// ── 控制台输出与码点长度（批次 4.6）──────────────────────────────────
//
// 显示口径与 VM 的 `format_value_with_prefix`（`src/std/io.rs`）逐字节一致：
// Int 十进制、Bool `true`/`false`、String 按显式长度输出原始 UTF-8 字节。
// 全部走 `fwrite` + 显式长度：字符串不以 NUL 结尾，禁止 `%s`/`strlen`/`puts`。
// 换行只由调用方（`println`）通过 `newline` 参数追加一个 `\n`。

void __yx_rt_print_i64(int64_t value, int64_t newline) {
    char buffer[32];
    yx_stdio_init_binary();
    const int written = snprintf(buffer, sizeof buffer, "%" PRId64, value);
    if (written > 0) {
        fwrite(buffer, 1, (size_t)written, stdout);
    }
    if (newline != 0) {
        fputc('\n', stdout);
    }
}

void __yx_rt_print_bool(int64_t value, int64_t newline) {
    yx_stdio_init_binary();
    const char *text = value != 0 ? "true" : "false";
    fwrite(text, 1, value != 0 ? 4u : 5u, stdout);
    if (newline != 0) {
        fputc('\n', stdout);
    }
}

void __yx_rt_print_str(const char *ptr, uint64_t len, int64_t newline) {
    yx_stdio_init_binary();
    if (len != 0) {
        fwrite(ptr, 1, (size_t)len, stdout);
    }
    if (newline != 0) {
        fputc('\n', stdout);
    }
}

// 多参数 print/println 的参数分隔符：VM 的 format_value_with_prefix 用单个空格。
void __yx_rt_print_space(void) {
    yx_stdio_init_binary();
    fputc(' ', stdout);
}

// std.math 的整数/浮点标量入口。Int.abs 用无符号取负，避免 INT64_MIN
// 的有符号溢出 UB；Float 直接转 libm，NaN/符号零语义与 Rust f64 对应函数一致
// （fmax/fmin 为 IEEE maxNum/minNum，单个 NaN 时返回另一个操作数）。
int64_t __yx_rt_math_abs_i64(int64_t value) {
    return value < 0 ? (int64_t)(0u - (uint64_t)value) : value;
}

int64_t __yx_rt_math_max_i64(int64_t lhs, int64_t rhs) {
    return lhs > rhs ? lhs : rhs;
}

int64_t __yx_rt_math_min_i64(int64_t lhs, int64_t rhs) {
    return lhs < rhs ? lhs : rhs;
}

double __yx_rt_math_fabs(double value) {
    return fabs(value);
}

double __yx_rt_math_fmax(double lhs, double rhs) {
    return fmax(lhs, rhs);
}

double __yx_rt_math_fmin(double lhs, double rhs) {
    return fmin(lhs, rhs);
}

double __yx_rt_math_sqrt(double value) {
    return sqrt(value);
}

double __yx_rt_math_floor(double value) {
    return floor(value);
}

double __yx_rt_math_ceil(double value) {
    return ceil(value);
}

double __yx_rt_math_round(double value) {
    return round(value);
}

// std.math.clamp：min > max 是调用方实参错误；VM 报 E6007 + 位置，这里用
// 同一码与位置走运行时诊断，不 panic/不返回错值。
int64_t __yx_rt_math_clamp_i64(
    int64_t value,
    int64_t min,
    int64_t max,
    YX_LOCATION_ARGS
) {
    if (min > max) {
        char message[128];
        const int written = snprintf(
            message,
            sizeof message,
            "math.clamp: min must be <= max, got min = %" PRId64 ", max = %" PRId64,
            min,
            max
        );
        yx_fail(6007, message, written > 0 ? (uint64_t)written : 0, YX_LOCATION);
    }
    return value < min ? min : (value > max ? max : value);
}

double __yx_rt_math_pow(double base, double exponent) {
    return pow(base, exponent);
}

double __yx_rt_math_sin(double value) {
    return sin(value);
}

double __yx_rt_math_cos(double value) {
    return cos(value);
}

double __yx_rt_math_tan(double value) {
    return tan(value);
}

// `std.string.len` 的口径是 Unicode 码点数（`src/std/string.rs` 的 `native_len`，
// #385 D1/D2 定案），不是 UTF-8 字节数：合法 UTF-8 里码点数 = 非续接字节数。
int64_t __yx_rt_str_len_codepoints(const char *ptr, uint64_t len) {
    int64_t count = 0;
    for (uint64_t index = 0; index < len; index++) {
        if (((unsigned char)ptr[index] & 0xC0u) != 0x80u) {
            count += 1;
        }
    }
    return count;
}

// ── 浮点 floor 取模（批次 4.5）────────────────────────────────────
//
// 与 VM 的 `crate::util::arith::floor_mod_f64` 逐行同语义：结果符号随除数
// （`-7.5 % 2.0 == 0.5`、`7.5 % -2.0 == -0.5`），**不是** C 的 `fmod` 截断语义。
// 除数为 0 或任一操作数为 NaN 时返回 NaN（与 Rust 的 `a % b` + 符号修正一致）。

double __yx_rt_floor_mod_f64(double lhs, double rhs) {
    const double remainder = fmod(lhs, rhs);
    if (remainder != 0.0 && ((remainder < 0.0) != (rhs < 0.0))) {
        return remainder + rhs;
    }
    return remainder;
}

// ── 堆对象头与引用计数（S3.1 / S3.4）─────────────────────────────
//
// 运行时分配的每个堆对象在载荷之前放一个 32 字节头：引用计数、种类、载荷
// 字节数与析构函数指针。值形状不变——调用方拿到的是载荷指针，头在它前面；
// 四个 u64 的定长头让载荷保持 16 字节对齐。
//
// `__yx_rt_retain` / `__yx_rt_release` 对 null 空转：非捕获闭包的 envptr
// 是 null，创建点与释放点不必分叉。release 把计数减到 0 时回收对象。
//
// **析构槽（S3.4 / S4.1 / S4.2）**：闭包环境的字符串字段是环境对象持有的
// 引用，容器的元素区/条目区同理是容器对象持有的引用，回收时必须逐个 release。
// 析构函数由发射层按 env 布局生成（经 `__yx_rt_env_alloc` 的第二参数登记）、
// 由运行时按 `Vec(String)` 的元素布局提供（经 `__yx_rt_vec_alloc` 的第三参数
// 登记），或由字典分配自己登记（`__yx_rt_dict_destroy` 按状态块里的键/值
// 种类逐条目 release）；owned 字符串与字面量恒为 NULL。release 只在
// ENV / VEC / DICT / TUPLE 计数**归零**时、在毒化与 free **之前**调用它——析构要读
// 载荷里的字段，毒化会把字段刷成 0xDD。无可释放字段的对象登记 NULL，析构
// 入口对 NULL 空转。
//
// **登记边界**：本运行时分配六种托管对象——闭包环境、owned 字符串、`Vec`
// 容器、`Dict` 容器、`Tuple` 与 `Struct`——它们共用同一套头。字符串字面量也带同一套头（放在
// 只读段里，计数为哨兵，永不释放），因此 `{ ptr, len }` 的读路径对
// 「字面量 / owned」完全一致。
//
// **测试专用诊断**（`YX_RC_TRACE=1`）：分配/释放计数、释放后毒化载荷、
// 重复释放与已释放对象上的 retain 检测；进程退出时往 stderr 打一行计数。
// 未置位时零输出、无额外记账，不改变 stdout 与退出码。

typedef void (*YxEnvDestroy)(void *environment);

typedef struct {
    uint64_t refcount;
    uint64_t kind;
    uint64_t size;
    // 闭包环境的析构函数；owned 字符串与字面量恒为 NULL。
    YxEnvDestroy destroy;
} YxObjectHeader;

#define YX_OBJECT_KIND_ENV 1u
#define YX_OBJECT_KIND_STRING 2u
#define YX_OBJECT_KIND_LITERAL 3u
#define YX_OBJECT_KIND_VEC 4u
#define YX_OBJECT_KIND_DICT 5u
#define YX_OBJECT_KIND_TUPLE 6u
#define YX_OBJECT_KIND_STRUCT 7u
// 容器槽位种类标签：Dict 的 key_kind/value_kind 与 Vec 判等入口的元素种类
// 共用这张表。发射层 `ContainerScalar::runtime_slot_tag` 与这里逐值一致，
// 跨 ABI 的对账见设计文档「容器（Dict）」。
#define YX_DICT_SLOT_INT 0u
#define YX_DICT_SLOT_BOOL 1u
#define YX_DICT_SLOT_FLOAT 2u
#define YX_DICT_SLOT_STRING 3u
// 字面量对象在只读段里：计数写成哨兵，retain/release 必须在**任何写之前**
// 短路返回——往 .rodata 写字节是进程崩溃，不是可恢复错误。
#define YX_RC_IMMORTAL UINT64_MAX
#define YX_RC_POISON 0xDDu

// 头占 4 个 u64：载荷因此保持 16 字节对齐（malloc 的对齐保证）。
_Static_assert(
    sizeof(YxObjectHeader) == 32,
    "the object header must keep the payload 16-byte aligned"
);
_Static_assert(
    offsetof(YxObjectHeader, refcount) == 0,
    "inline LLVM RC fast-path expects refcount at offset 0 of YxObjectHeader"
);

// 导出给 LLVM 内联 RC 快路径读取的跟踪开关（0 = 关闭，1 = 开启 YX_RC_TRACE）。
uint8_t __yx_rt_rc_trace_flag = 0;

static uint64_t yx_rc_allocs = 0;
static uint64_t yx_rc_frees = 0;
static void **yx_rc_live = NULL;
static size_t yx_rc_live_len = 0;
static size_t yx_rc_live_capacity = 0;
// 0 = 尚未读环境变量，1 = 开启，-1 = 关闭。
static int yx_rc_trace_state = 0;

__attribute__((noreturn)) static void yx_rc_fatal(
    const char *message,
    const void *object
) {
    yx_stdio_init_binary();
    fprintf(stderr, "yx-rc: %s (object=%p)\n", message, object);
    fflush(stderr);
    exit(1);
}

static void yx_rc_report(void) {
    yx_stdio_init_binary();
    fprintf(
        stderr,
        "yx-rc: alloc=%" PRIu64 " free=%" PRIu64 " live=%" PRIu64 "\n",
        yx_rc_allocs,
        yx_rc_frees,
        (uint64_t)yx_rc_live_len
    );
    fflush(stderr);
}

static int yx_rc_trace(void) {
    if (yx_rc_trace_state == 0) {
        const char *value = getenv("YX_RC_TRACE");
        const int enabled =
            value != NULL && value[0] != '\0' && strcmp(value, "0") != 0;
        yx_rc_trace_state = enabled ? 1 : -1;
        __yx_rt_rc_trace_flag = enabled ? 1u : 0u;
        if (enabled) {
            atexit(yx_rc_report);
        }
    }
    return yx_rc_trace_state == 1;
}

// 在进程启动时登记 YX_RC_TRACE 报告回调，使零堆分配程序也能稳定输出
// `yx-rc: alloc=0 free=0 live=0`（未置位时零输出、无额外开销）。
__attribute__((constructor)) static void yx_rc_trace_bootstrap(void) {
    (void)yx_rc_trace();
}

static int yx_rc_tracked(const void *object) {
    for (size_t index = 0; index < yx_rc_live_len; index++) {
        if (yx_rc_live[index] == object) {
            return 1;
        }
    }
    return 0;
}

static void yx_rc_track(void *object) {
    if (yx_rc_live_len == yx_rc_live_capacity) {
        const size_t capacity =
            yx_rc_live_capacity == 0 ? 16 : yx_rc_live_capacity * 2;
        void **grown = realloc(yx_rc_live, capacity * sizeof(void *));
        if (grown == NULL) {
            yx_rc_fatal("out of memory while recording live objects", object);
        }
        yx_rc_live = grown;
        yx_rc_live_capacity = capacity;
    }
    yx_rc_live[yx_rc_live_len++] = object;
}

static void yx_rc_untrack(const void *object) {
    for (size_t index = 0; index < yx_rc_live_len; index++) {
        if (yx_rc_live[index] == object) {
            yx_rc_live[index] = yx_rc_live[--yx_rc_live_len];
            return;
        }
    }
}

static size_t yx_rc_find_tracked(const void *object) {
    for (size_t index = 0; index < yx_rc_live_len; index++) {
        if (yx_rc_live[index] == object) {
            return index;
        }
    }
    return SIZE_MAX;
}

static YxObjectHeader *yx_rc_header(void *object) {
    return ((YxObjectHeader *)object) - 1;
}

// 取走一个引用：已持有对象的计数 +1。null 空转（非捕获闭包）。
// 只读段里的字面量是 immortal：计数在哨兵值上，**不写**。
void __yx_rt_retain(void *object) {
    if (object == NULL) {
        return;
    }
    if (yx_rc_header(object)->refcount == YX_RC_IMMORTAL) {
        return;
    }
    if (yx_rc_trace() && !yx_rc_tracked(object)) {
        yx_rc_fatal("retain of a released object (missing lifetime)", object);
    }
    yx_rc_header(object)->refcount += 1;
}

// 内联 LLVM RC 快路径的冷析构慢分支（Phase 2 B1a）：仅当内联快路径把
// refcount 从 1 减到 0 时调用，执行析构并回收内存。
void __yx_rt_release_destroy(void *object) {
    if (object == NULL) {
        return;
    }
    YxObjectHeader *header = yx_rc_header(object);
    if ((header->kind == YX_OBJECT_KIND_ENV || header->kind == YX_OBJECT_KIND_VEC ||
         header->kind == YX_OBJECT_KIND_DICT || header->kind == YX_OBJECT_KIND_TUPLE ||
         header->kind == YX_OBJECT_KIND_STRUCT) &&
        header->destroy != NULL) {
        header->destroy(object);
    }
    if (yx_rc_trace()) {
        yx_rc_frees += 1;
        yx_rc_untrack(object);
        memset(object, YX_RC_POISON, (size_t)header->size);
    }
    free(header);
}

// 释放一个引用：计数归零时回收对象。null 空转。
// immortal 判定必须在递减**之前**：字面量的头在只读段，写它就是崩溃。
void __yx_rt_release(void *object) {
    if (object == NULL) {
        return;
    }
    YxObjectHeader *header = yx_rc_header(object);
    if (header->refcount == YX_RC_IMMORTAL) {
        return;
    }
    if (yx_rc_trace() && !yx_rc_tracked(object)) {
        yx_rc_fatal("release of a released object (double release)", object);
    }
    header->refcount -= 1;
    if (header->refcount != 0) {
        return;
    }
    __yx_rt_release_destroy(object);
}

// ── 全局堆根（S4.7）───────────────────────────────────────────────
//
// 模块级容器/Struct 全局是程序生命周期的根：module init 把拥有对象写进
// 静态槽，函数读写共享同一句柄。槽位本身是 void*，程序退出时由 atexit
// 统一 release 一次；先注册后释放，槽位在 Drop(Global) 后置 NULL，退出
// 钩子跳过空槽。这不让全局根参与函数帧的生命周期，也不改变局部槽的释放
// 事实。
static void ***yx_global_roots = NULL;
static size_t yx_global_root_count = 0;
static size_t yx_global_root_capacity = 0;

static void yx_release_global_roots(void) {
    for (size_t index = 0; index < yx_global_root_count; index += 1) {
        void **slot = yx_global_roots[index];
        if (slot == NULL || *slot == NULL) {
            continue;
        }
        void *value = *slot;
        *slot = NULL;
        __yx_rt_release(value);
    }
}

void __yx_rt_release_global_roots(void) {
    yx_release_global_roots();
}

void __yx_rt_register_global(void **slot) {
    if (yx_global_root_count == yx_global_root_capacity) {
        size_t capacity = yx_global_root_capacity == 0 ? 8 : yx_global_root_capacity * 2;
        void ***roots = realloc(yx_global_roots, capacity * sizeof(*roots));
        if (roots == NULL) {
            fputs("error: cannot allocate global heap root table\n", stderr);
            exit(1);
        }
        yx_global_roots = roots;
        yx_global_root_capacity = capacity;
    }
    if (yx_global_root_count == 0) {
        atexit(yx_release_global_roots);
    }
    yx_global_roots[yx_global_root_count] = slot;
    yx_global_root_count += 1;
}

// ── 闭包环境（curry）─────────────────────────────────────────────
//
// 捕获值由编译器按创建点的 env 布局写进一块带头堆环境，闭包值
// { fnptr, envptr } 只持有载荷指针。环境是**值拷贝**：创建点写一次、闭包体
// 只读（curry 的帧前段与 `LoadUpvalue` 都按同一布局取字段）。
//
// 创建点收养一个引用（refcount = 1）；拷贝点由编译器发 `__yx_rt_retain`，
// 释放点唯一来源是 IR 的 `Drop` 事实（`__yx_rt_release`）；最后一次释放由
// 运行时 free。分配失败必须响亮退出——返回 null 会让后续字段写穿透空指针。
//
// 第二参数是**环境析构**（S3.4）：发射层按 env 布局生成一个只 release 字符串
// 字段的函数（每字段恰好一次），与分配一起登记进对象头。没有字符串字段的
// 布局传 NULL。析构由 `__yx_rt_release` 在计数归零时调用，创建点与释放点
// 因此都不必知道布局里有没有堆字段。

void *__yx_rt_env_alloc(uint64_t bytes, YxEnvDestroy destroy) {
    yx_rc_trace();
    const uint64_t payload = bytes == 0 ? 1 : bytes;
    YxObjectHeader *header = malloc(sizeof(YxObjectHeader) + (size_t)payload);
    if (header == NULL) {
        fputs("error: out of memory while building a closure environment\n", stderr);
        exit(1);
    }
    header->refcount = 1;
    header->kind = YX_OBJECT_KIND_ENV;
    header->size = payload;
    header->destroy = destroy;
    void *environment = (void *)(header + 1);
    if (yx_rc_trace()) {
        yx_rc_allocs += 1;
        yx_rc_track(environment);
    }
    return environment;
}

// ── Struct（S4.5 第一片 + Phase 2 A4 可变别名堆句柄）──────────────────
//
// 结构体与 Tuple 共用「32 字节头 + 固定字段区」的载荷形态；对象 kind 单独
// 记为 STRUCT（7），字段区按发射层的 StructShape 顺序排列。第一片只收
// Int/Bool/Float 标量字段，没有需要 release 的字段，析构槽登记 NULL；
// String 字段留后续切片。
void *__yx_rt_struct_alloc(uint64_t bytes, void (*destroy)(void *)) {
    yx_rc_trace();
    if (bytes > SIZE_MAX - sizeof(YxObjectHeader)) {
        fputs("error: struct payload is too large to allocate\n", stderr);
        exit(1);
    }
    const size_t total = sizeof(YxObjectHeader) + (size_t)bytes;
    YxObjectHeader *header = calloc(1, total);
    if (header == NULL) {
        fputs("error: out of memory while allocating a struct\n", stderr);
        exit(1);
    }
    header->refcount = 1;
    header->kind = YX_OBJECT_KIND_STRUCT;
    header->size = bytes;
    header->destroy = destroy;
    void *payload = (void *)(header + 1);
    if (yx_rc_trace()) {
        yx_rc_allocs += 1;
        yx_rc_track(payload);
    }
    return payload;
}

// ── 字符串（批次 4.1）──────────────────────────────────────────────
//
// 值形状 { const uint8_t *ptr; uint64_t len }：len 是 UTF-8 字节数，不是码点
// 数，也不保证 NUL 结尾。一律按显式长度处理——禁止 strlen/strcmp 一类以 NUL
// 为界的接口。长度为 0 时 ptr 可以是任意值，不得解引用。
//
// 比较语义按 UTF-8 字节字典序；对合法 UTF-8 它与码点序一致，与 VM 侧
// exec_compare 的 String 分支（Rust str 的比较）同结果。内容相等不等于指针
// 相等：两个内容相同的独立字面量是两个全局，必须比较相等。

int64_t __yx_rt_str_eq(
    const uint8_t *lhs,
    uint64_t lhs_len,
    const uint8_t *rhs,
    uint64_t rhs_len
) {
    if (lhs_len != rhs_len) {
        return 0;
    }
    if (lhs_len == 0) {
        return 1;
    }
    return memcmp(lhs, rhs, (size_t)lhs_len) == 0 ? 1 : 0;
}

int64_t __yx_rt_str_cmp(
    const uint8_t *lhs,
    uint64_t lhs_len,
    const uint8_t *rhs,
    uint64_t rhs_len
) {
    const uint64_t common = lhs_len < rhs_len ? lhs_len : rhs_len;
    if (common != 0) {
        const int partial = memcmp(lhs, rhs, (size_t)common);
        if (partial != 0) {
            return partial < 0 ? -1 : 1;
        }
    }
    if (lhs_len == rhs_len) {
        return 0;
    }
    return lhs_len < rhs_len ? -1 : 1;
}

// 子串/前后缀判定：按显式长度比较，needle 为空时 contains 恒真、
// starts_with/ends_with 恒真；hay_len < needle_len 时 contains 与 starts_with
// 为假。返回 1/0。
int64_t __yx_rt_str_contains(
    const uint8_t *hay,
    uint64_t hay_len,
    const uint8_t *needle,
    uint64_t needle_len
) {
    if (needle_len == 0) {
        return 1;
    }
    if (needle_len > hay_len) {
        return 0;
    }
    const uint64_t last = hay_len - needle_len;
    for (uint64_t index = 0; index <= last; index += 1) {
        if (memcmp(hay + index, needle, (size_t)needle_len) == 0) {
            return 1;
        }
    }
    return 0;
}

int64_t __yx_rt_str_starts_with(
    const uint8_t *hay,
    uint64_t hay_len,
    const uint8_t *prefix,
    uint64_t prefix_len
) {
    if (prefix_len > hay_len) {
        return 0;
    }
    return prefix_len == 0 || memcmp(hay, prefix, (size_t)prefix_len) == 0 ? 1 : 0;
}

int64_t __yx_rt_str_ends_with(
    const uint8_t *hay,
    uint64_t hay_len,
    const uint8_t *suffix,
    uint64_t suffix_len
) {
    if (suffix_len > hay_len) {
        return 0;
    }
    return suffix_len == 0 ||
                   memcmp(hay + (hay_len - suffix_len), suffix, (size_t)suffix_len) == 0
               ? 1
               : 0;
}

// UTF-8 前缀码点数（合法 UTF-8 上等于 Rust `chars().count()`；只数
// 非续字节，不做解码校验）。std.string.index_of 返回码点下标，不是字节偏移。
static uint64_t __yx_utf8_prefix_codepoints(const uint8_t *bytes, uint64_t len) {
    uint64_t count = 0;
    for (uint64_t index = 0; index < len; index += 1) {
        if ((bytes[index] & 0xC0) != 0x80) {
            count += 1;
        }
    }
    return count;
}

// 子串首次出现位置，返回**码点下标**（与 src/std/string.rs 的 native_index_of
// 同口径）；未命中返回 -1，空 needle 返回 0。
int64_t __yx_rt_str_index_of(
    const uint8_t *hay,
    uint64_t hay_len,
    const uint8_t *needle,
    uint64_t needle_len
) {
    if (needle_len == 0) {
        return 0;
    }
    if (needle_len > hay_len) {
        return -1;
    }
    const uint64_t last = hay_len - needle_len;
    for (uint64_t index = 0; index <= last; index += 1) {
        if (memcmp(hay + index, needle, (size_t)needle_len) == 0) {
            return (int64_t)__yx_utf8_prefix_codepoints(hay, index);
        }
    }
    return -1;
}

// 解码一个 UTF-8 码点，返回字节宽度（1..4）；非法/截断返回 0，不改 *scalar。
static uint64_t yx_utf8_decode(
    const uint8_t *bytes,
    uint64_t len,
    uint32_t *scalar
) {
    if (len == 0) {
        return 0;
    }
    const uint8_t lead = bytes[0];
    uint64_t width = 1;
    uint32_t value = 0;
    if (lead < 0x80) {
        value = lead;
    } else if ((lead & 0xE0) == 0xC0) {
        width = 2;
        value = lead & 0x1F;
    } else if ((lead & 0xF0) == 0xE0) {
        width = 3;
        value = lead & 0x0F;
    } else if ((lead & 0xF8) == 0xF0) {
        width = 4;
        value = lead & 0x07;
    } else {
        return 0;
    }
    if (width > len) {
        return 0;
    }
    for (uint64_t offset = 1; offset < width; offset += 1) {
        if ((bytes[offset] & 0xC0) != 0x80) {
            return 0;
        }
        value = (value << 6) | (bytes[offset] & 0x3F);
    }
    *scalar = value;
    return width;
}

// 第 index 个码点的标量值（Rust `chars().nth(index)`）；越界或非法 UTF-8
// 返回 -1。只服务于 std.string.char_code，输入按合法 UTF-8 字节流处理。
int64_t __yx_rt_str_char_code(
    const uint8_t *bytes,
    uint64_t len,
    int64_t index
) {
    if (index < 0) {
        return -1;
    }
    uint64_t target = (uint64_t)index;
    uint64_t cursor = 0;
    while (cursor < len) {
        uint32_t scalar = 0;
        const uint64_t width = yx_utf8_decode(bytes + cursor, len - cursor, &scalar);
        if (width == 0) {
            return -1;
        }
        if (target == 0) {
            return (int64_t)scalar;
        }
        target -= 1;
        cursor += width;
    }
    return -1;
}

// ── owned 字符串（S3.2）──────────────────────────────────────────
//
// 与闭包环境共用同一套 32 字节头：载荷是 UTF-8 字节，值仍是 { ptr, len }，
// 头在 ptr 之前。复制点由编译器发 `__yx_rt_retain`，释放点唯一来源是 IR 的
// `Drop(Value)`（`__yx_rt_release`）；字面量带同一套头、计数为哨兵，两个
// 入口对它们空转。
//
// **永远新分配**：即使一侧为空也不返回操作数指针——返回操作数指针会让释放
// 结果把那个操作数的缓冲区一起 free 掉（use-after-free）。空串同样是独立对象。
//
// 长度按字节相加，不做编码校验（与 VM 的 `String + String` 一致：先拷左再
// push 右，结果就是两段 UTF-8 字节的拼接）。分配失败与闭包环境同范式：写
// stderr 并退出 1，不返回 null——null 会被两个入口的 null 空转吞掉，变成
// 「看起来成功、内容为空」的静默错值。

// 分配一个新的 owned 字符串对象，返回载荷首地址（refcount = 1，空串也占
// 1 字节载荷，指针唯一）。分配失败写 stderr 并退出 1——调用方按非空处理。
static uint8_t *yx_string_alloc(uint64_t length) {
    yx_rc_trace();
    const uint64_t payload = length == 0 ? 1 : length;
    YxObjectHeader *header = malloc(sizeof(YxObjectHeader) + (size_t)payload);
    if (header == NULL) {
        fputs("error: out of memory while allocating string\n", stderr);
        exit(1);
    }
    header->refcount = 1;
    header->kind = YX_OBJECT_KIND_STRING;
    header->size = length;
    header->destroy = NULL;
    uint8_t *bytes = (uint8_t *)(header + 1);
    if (yx_rc_trace()) {
        yx_rc_allocs += 1;
        yx_rc_track(bytes);
    }
    return bytes;
}

void *__yx_rt_str_concat(
    const uint8_t *lhs,
    uint64_t lhs_len,
    const uint8_t *rhs,
    uint64_t rhs_len
) {
    if (lhs_len > UINT64_MAX - rhs_len) {
        fputs("error: string concatenation length overflows\n", stderr);
        exit(1);
    }
    const uint64_t length = lhs_len + rhs_len;
    uint8_t *bytes = yx_string_alloc(length);
    if (lhs_len != 0) {
        memcpy(bytes, lhs, (size_t)lhs_len);
    }
    if (rhs_len != 0) {
        memcpy(bytes + lhs_len, rhs, (size_t)rhs_len);
    }
    return bytes;
}

// std.string.repeat：`s.repeat(n)` 的字节级重复；n < 0 在 VM 侧会被转成
// 巨大 usize，这里按长度溢出/分配失败显式退出，不返回部分对象。
void *__yx_rt_str_repeat(
    const uint8_t *bytes,
    uint64_t len,
    int64_t count
) {
    if (count < 0) {
        fputs("error: string repeat count is negative\n", stderr);
        exit(1);
    }
    const uint64_t repeats = (uint64_t)count;
    if (repeats != 0 && len > UINT64_MAX / repeats) {
        fputs("error: string repeat length overflows\n", stderr);
        exit(1);
    }
    const uint64_t length = len * repeats;
    uint8_t *result = yx_string_alloc(length);
    for (uint64_t index = 0; index < repeats; index += 1) {
        if (len != 0) {
            memcpy(result + index * len, bytes, (size_t)len);
        }
    }
    return result;
}

// FBIP 独占原地复用字符串拼接（Phase 2 B2）：消费 `lhs` 的所有权引用。
// 当 `lhs` 是独占 owned 字符串（`refcount == 1`、`kind == STRING` 且非空拼接）时
// 直接 `realloc` 原地扩展缓冲，零额外 alloc/free；共享或字面量时退回新建并释放 `lhs`。
void *__yx_rt_str_concat_reuse(
    const uint8_t *lhs,
    uint64_t lhs_len,
    const uint8_t *rhs,
    uint64_t rhs_len
) {
    if (lhs != NULL && lhs_len != 0 && rhs_len != 0) {
        YxObjectHeader *header = yx_rc_header((void *)lhs);
        if (header->kind == YX_OBJECT_KIND_STRING && header->refcount == 1) {
            if (lhs_len > UINT64_MAX - rhs_len) {
                fputs("error: string concatenation length overflows\n", stderr);
                exit(1);
            }
            const uint64_t length = lhs_len + rhs_len;
            // 在 realloc 之前定位追踪槽下标，避免 realloc 成功后继续比较失效旧指针（UB）。
            const int traced = yx_rc_trace();
            const size_t tracked_index = traced ? yx_rc_find_tracked(lhs) : SIZE_MAX;
            YxObjectHeader *grown = realloc(header, sizeof(YxObjectHeader) + (size_t)length);
            if (grown == NULL) {
                fputs("error: out of memory while growing reused string\n", stderr);
                exit(1);
            }
            grown->size = length;
            uint8_t *bytes = (uint8_t *)(grown + 1);
            memcpy(bytes + lhs_len, rhs, (size_t)rhs_len);
            if (traced && tracked_index != SIZE_MAX) {
                yx_rc_live[tracked_index] = bytes;
            }
            return bytes;
        }
    }
    void *fresh = __yx_rt_str_concat(lhs, lhs_len, rhs, rhs_len);
    __yx_rt_release((void *)lhs);
    return fresh;
}

// ── Vec 容器（S4.1，可增长）───────────────────────────────────────
//
// 容器与闭包环境、owned 字符串共用同一套 32 字节头。载荷是**容器状态块**
// （YxVecState）：元素数据指针、当前长度、容量与元素大小。Vec(T) 的值是状态块
// 首地址（指针句柄），长度与数据指针都不进值形状——句柄是共享的堆对象，拷贝
// 只是复制指针（R2 retain）；追加/扩容改的是同一份状态块，因此**所有别名都
// 看得见**新长度与新数据地址。元素数据区单独分配：扩容时 realloc 可能搬动它，
// 任何按值保存的元素地址都会悬垂，所以发射层每次索引都重新读状态块的 data
// （经 __yx_rt_vec_data），不缓存。
//
// 头里的 size 是**载荷（状态块）字节数**，不参与元素数计算——元素数只由
// 状态块的 len 给出（禁令一：同一事实只有一份）。
//
// **容量与增长**：vec_alloc 至少分配 4 个元素容量（len 更大时按 len），数据区
// 整段零初始化（calloc），Vec(String) 的每个空元素因此是 { NULL, 0 }。追加到
// idx == len 时按**至少 2 倍**增长（__yx_rt_vec_reserve），新容量段同样清零。
// 增长不改容器对象的引用计数：数据区不是托管对象，只有状态块是。
//
// **写路径与越界**（S4.1，对齐 VM 的 StoreElement 语义）：
// - 读（LoadIndex）：负索引与 idx >= len 同归 E6003；
// - 写（StoreIndex）：负索引与 idx > len 同归 E6003；idx == len 是**追加**——
//   扩容、写入、len += 1，与 VM 对 List 的 append 同结果。
// 失败写 error[E6003] + 源码位置并 exit 1；诊断只比较 E 码、文件与行（见设计
// 文档「错误 ABI」）。
//
// **元素所有权**：写入点先 retain 新值、覆盖元素、再 release 旧值（这个顺序
// 保证「新值与旧值是同一对象」时不会自释放）；追加写到的槽是零初始化的旧值，
// release 空转。容器计数归零时由**容器析构**逐元素 release 并 free 数据区
// （__yx_rt_vec_string_destroy / __yx_rt_vec_destroy，登记在本头的析构槽里）。

// Vec(String) 的元素布局：{ ptr, len }，与 LLVM 侧的 { i8*, i64 } 逐位一致
// （16 字节、8 字节对齐）。析构按这个布局逐元素 release。
typedef struct {
    const uint8_t *ptr;
    uint64_t len;
} YxString;

_Static_assert(sizeof(YxString) == 16, "Vec(String) elements must stay 16 bytes");

// 码点下标 → UTF-8 字节偏移；下标超过总数时返回 len。只按前导/续字节
// 走宽度，输入按合法 UTF-8 处理（与 std.string.substring 的 VM 口径一致）。
static uint64_t yx_utf8_offset(
    const uint8_t *bytes,
    uint64_t len,
    uint64_t codepoints
) {
    uint64_t cursor = 0;
    uint64_t remaining = codepoints;
    while (cursor < len && remaining != 0) {
        const uint8_t lead = bytes[cursor];
        uint64_t width = 1;
        if ((lead & 0xF8) == 0xF0) {
            width = 4;
        } else if ((lead & 0xF0) == 0xE0) {
            width = 3;
        } else if ((lead & 0xE0) == 0xC0) {
            width = 2;
        }
        if (cursor + width > len) {
            width = 1;
        }
        cursor += width;
        remaining -= 1;
    }
    return cursor;
}

// std.string.substring：码点区间 [start, end)，端点按 VM 语义 clamp；
// 负 start 等价于起点被 clamp 到末尾（结果为空），负 end 取总码点数。
// 返回新建 owned 字符串，空结果也是独立对象。
YxString __yx_rt_str_substring(
    const uint8_t *bytes,
    uint64_t len,
    int64_t start_raw,
    int64_t end_raw
) {
    const uint64_t total = __yx_utf8_prefix_codepoints(bytes, len);
    uint64_t end = end_raw < 0 ? total : (uint64_t)end_raw;
    if (end > total) {
        end = total;
    }
    uint64_t start = start_raw < 0 ? total : (uint64_t)start_raw;
    if (start > end) {
        start = end;
    }
    const uint64_t start_offset = yx_utf8_offset(bytes, len, start);
    const uint64_t end_offset = yx_utf8_offset(bytes, len, end);
    const uint64_t length = end_offset - start_offset;
    uint8_t *result = yx_string_alloc(length);
    if (length != 0) {
        memcpy(result, bytes + start_offset, (size_t)length);
    }
    YxString value = {result, length};
    return value;
}

// std.string.replace：替换全部**不重叠**出现（Rust str::replace 口径）；
// old 为空时返回 s 的新 owned 副本。结果长度按出现次数结算，不改操作数。
YxString __yx_rt_str_replace(
    const uint8_t *bytes,
    uint64_t len,
    const uint8_t *old,
    uint64_t old_len,
    const uint8_t *replacement,
    uint64_t replacement_len
) {
    uint64_t count = 0;
    if (old_len != 0 && old_len <= len) {
        uint64_t cursor = 0;
        while (cursor + old_len <= len) {
            if (memcmp(bytes + cursor, old, (size_t)old_len) == 0) {
                count += 1;
                cursor += old_len;
            } else {
                cursor += 1;
            }
        }
    }
    const uint64_t removed = count * old_len;
    if (replacement_len != 0 && count > UINT64_MAX / replacement_len) {
        fputs("error: string replace length overflows\n", stderr);
        exit(1);
    }
    const uint64_t added = count * replacement_len;
    if (added > UINT64_MAX - (len - removed)) {
        fputs("error: string replace length overflows\n", stderr);
        exit(1);
    }
    const uint64_t result_len = len - removed + added;
    uint8_t *result = yx_string_alloc(result_len);
    uint64_t read_cursor = 0;
    uint64_t write_cursor = 0;
    if (count != 0) {
        while (read_cursor + old_len <= len) {
            if (memcmp(bytes + read_cursor, old, (size_t)old_len) == 0) {
                if (replacement_len != 0) {
                    memcpy(
                        result + write_cursor,
                        replacement,
                        (size_t)replacement_len
                    );
                    write_cursor += replacement_len;
                }
                read_cursor += old_len;
            } else {
                result[write_cursor] = bytes[read_cursor];
                write_cursor += 1;
                read_cursor += 1;
            }
        }
    }
    if (read_cursor < len) {
        memcpy(result + write_cursor, bytes + read_cursor, (size_t)(len - read_cursor));
    }
    YxString value = {result, result_len};
    return value;
}

// Unicode White_Space 属性（Rust char::is_whitespace 的集合）：U+0009..000D、
// U+0020、U+0085、U+00A0、U+1680、U+2000..200A、U+2028、U+2029、U+202F、
// U+205F、U+3000。
static int yx_is_unicode_whitespace(uint32_t scalar) {
    return (scalar >= 0x09 && scalar <= 0x0D) || scalar == 0x20 ||
           scalar == 0x85 || scalar == 0xA0 || scalar == 0x1680 ||
           (scalar >= 0x2000 && scalar <= 0x200A) || scalar == 0x2028 ||
           scalar == 0x2029 || scalar == 0x202F || scalar == 0x205F ||
           scalar == 0x3000;
}

// std.string.trim：去掉首尾 Unicode White_Space（Rust str::trim 口径），返回
// 新建 owned 字符串；全空白结果为独立空串。
YxString __yx_rt_str_trim(const uint8_t *bytes, uint64_t len) {
    uint64_t start = 0;
    while (start < len) {
        uint32_t scalar = 0;
        const uint64_t width = yx_utf8_decode(bytes + start, len - start, &scalar);
        if (width == 0 || !yx_is_unicode_whitespace(scalar)) {
            break;
        }
        start += width;
    }
    uint64_t end = len;
    while (end > start) {
        uint64_t begin = end - 1;
        while (begin > start && (bytes[begin] & 0xC0) == 0x80) {
            begin -= 1;
        }
        uint32_t scalar = 0;
        const uint64_t width = yx_utf8_decode(bytes + begin, end - begin, &scalar);
        if (width == 0 || begin + width != end ||
            !yx_is_unicode_whitespace(scalar)) {
            break;
        }
        end = begin;
    }
    const uint64_t length = end - start;
    uint8_t *result = yx_string_alloc(length);
    if (length != 0) {
        memcpy(result, bytes + start, (size_t)length);
    }
    YxString value = {result, length};
    return value;
}

// std.io.read_line：读一行（去掉尾部 \n，若为 CRLF 再去掉 \r），EOF 返回空串。
// 返回新建 owned 字符串；读失败写 stderr 并退出 1。
YxString __yx_rt_read_line(void) {
    yx_stdio_init_binary();
    size_t capacity = 128;
    size_t length = 0;
    char *buffer = malloc(capacity);
    if (buffer == NULL) {
        fputs("error: out of memory while reading a line\n", stderr);
        exit(1);
    }
    int ch = 0;
    while ((ch = fgetc(stdin)) != EOF && ch != '\n') {
        if (length + 1 == capacity) {
            if (capacity > SIZE_MAX / 2) {
                fputs("error: input line is too long\n", stderr);
                exit(1);
            }
            capacity *= 2;
            char *grown = realloc(buffer, capacity);
            if (grown == NULL) {
                fputs("error: out of memory while reading a line\n", stderr);
                exit(1);
            }
            buffer = grown;
        }
        buffer[length] = (char)ch;
        length += 1;
    }
    if (ch == EOF && ferror(stdin)) {
        fputs("error: failed to read a line\n", stderr);
        exit(1);
    }
    if (length != 0 && buffer[length - 1] == '\r') {
        length -= 1;
    }
    uint8_t *result = yx_string_alloc(length);
    if (length != 0) {
        memcpy(result, buffer, length);
    }
    free(buffer);
    YxString value = {result, length};
    return value;
}

// std.fs 的 C 入口。路径是 {ptr, len}（不以 NUL 结尾），先复制成 NUL 终止
// 的临时缓冲；嵌入 NUL 视为非法路径。文件内容按字节读写，不校验 UTF-8。
static char *yx_path_cstr(const uint8_t *path, uint64_t path_len) {
    if (memchr(path, 0, (size_t)path_len) != NULL) {
        fputs("error: file path contains a NUL byte\n", stderr);
        exit(1);
    }
    char *buffer = malloc((size_t)path_len + 1);
    if (buffer == NULL) {
        fputs("error: out of memory while copying a file path\n", stderr);
        exit(1);
    }
    if (path_len != 0) {
        memcpy(buffer, path, (size_t)path_len);
    }
    buffer[path_len] = '\0';
    return buffer;
}

__attribute__((noreturn)) static void yx_fs_fail(
    const char *operation,
    const char *path
) {
    char message[512];
    const int written = snprintf(
        message,
        sizeof message,
        "Failed to %s '%s': %s",
        operation,
        path,
        strerror(errno)
    );
    yx_fail(
        6007,
        message,
        written > 0 ? (uint64_t)written : 0,
        (YxLocation){NULL, 0, 0, 0}
    );
}

YxString __yx_rt_fs_read_file(const uint8_t *path, uint64_t path_len) {
    char *cpath = yx_path_cstr(path, path_len);
    FILE *file = fopen(cpath, "rb");
    if (file == NULL) {
        yx_fs_fail("read file", cpath);
    }
    size_t capacity = 4096;
    size_t length = 0;
    char *buffer = malloc(capacity);
    if (buffer == NULL) {
        fclose(file);
        free(cpath);
        fputs("error: out of memory while reading a file\n", stderr);
        exit(1);
    }
    for (;;) {
        if (length == capacity) {
            if (capacity > SIZE_MAX / 2) {
                fclose(file);
                free(buffer);
                free(cpath);
                fputs("error: file is too large\n", stderr);
                exit(1);
            }
            capacity *= 2;
            char *grown = realloc(buffer, capacity);
            if (grown == NULL) {
                fclose(file);
                free(buffer);
                free(cpath);
                fputs("error: out of memory while reading a file\n", stderr);
                exit(1);
            }
            buffer = grown;
        }
        const size_t read = fread(buffer + length, 1, capacity - length, file);
        length += read;
        if (read == 0) {
            if (ferror(file)) {
                fclose(file);
                free(buffer);
                free(cpath);
                yx_fs_fail("read file", cpath);
            }
            break;
        }
    }
    fclose(file);
    free(cpath);
    uint8_t *result = yx_string_alloc(length);
    if (length != 0) {
        memcpy(result, buffer, length);
    }
    free(buffer);
    YxString value = {result, length};
    return value;
}

int64_t __yx_rt_fs_write_file(
    const uint8_t *path,
    uint64_t path_len,
    const uint8_t *content,
    uint64_t content_len,
    int64_t append
) {
    char *cpath = yx_path_cstr(path, path_len);
    FILE *file = fopen(cpath, append != 0 ? "ab" : "wb");
    if (file == NULL) {
        yx_fs_fail(append != 0 ? "append to file" : "write file", cpath);
    }
    if (content_len != 0 && fwrite(content, 1, (size_t)content_len, file) != content_len) {
        fclose(file);
        yx_fs_fail("write file", cpath);
    }
    if (fclose(file) != 0) {
        yx_fs_fail("close file", cpath);
    }
    free(cpath);
    return 1;
}

int64_t __yx_rt_fs_stat(const uint8_t *path, uint64_t path_len, int64_t kind) {
    char *cpath = yx_path_cstr(path, path_len);
    struct stat info;
    const int found = stat(cpath, &info) == 0;
    free(cpath);
    if (!found) {
        return 0;
    }
    if (kind == 0) {
        return 1;
    }
    if (kind == 1) {
        return S_ISREG(info.st_mode) ? 1 : 0;
    }
    return S_ISDIR(info.st_mode) ? 1 : 0;
}

// std.fs 路径分量操作（平台分隔符：Windows '\'、其它 '/'；与 Rust Path 的常用成功路径同口径）。
static YxString yx_path_string(const uint8_t *bytes, uint64_t len) {
    uint8_t *result = yx_string_alloc(len);
    if (len != 0) {
        memcpy(result, bytes, (size_t)len);
    }
    YxString value = {result, len};
    return value;
}

YxString __yx_rt_fs_path_join(
    const uint8_t *base,
    uint64_t base_len,
    const uint8_t *rel,
    uint64_t rel_len
) {
    if (rel_len != 0 && YX_IS_PATH_SEP(rel[0])) {
        return yx_path_string(rel, rel_len);
    }
    if (base_len == 0) {
        return yx_path_string(rel, rel_len);
    }
    // 与 Rust Path::join 一致：保留 base 原有的尾分隔符；没有时才按平台补一个。
    const uint64_t base_used = base_len;
    const int needs_separator = !YX_IS_PATH_SEP(base[base_used - 1]);
#ifdef _WIN32
    const char separator = '\\';
#else
    const char separator = '/';
#endif
    if (base_used > UINT64_MAX - rel_len - 1) {
        fputs("error: joined path is too long\n", stderr);
        exit(1);
    }
    const uint64_t length = base_used + (needs_separator ? 1 : 0) + rel_len;
    uint8_t *joined = malloc((size_t)length + 1);
    if (joined == NULL) {
        fputs("error: out of memory while joining paths\n", stderr);
        exit(1);
    }
    memcpy(joined, base, (size_t)base_used);
    uint64_t cursor = base_used;
    if (needs_separator) {
        joined[cursor] = separator;
        cursor += 1;
    }
    if (rel_len != 0) {
        memcpy(joined + cursor, rel, (size_t)rel_len);
    }
    YxString value = yx_path_string(joined, length);
    free(joined);
    return value;
}

YxString __yx_rt_fs_path_basename(const uint8_t *path, uint64_t path_len) {
    uint64_t end = path_len;
    while (end > 1 && YX_IS_PATH_SEP(path[end - 1])) {
        end -= 1;
    }
    if (end == 1 && YX_IS_PATH_SEP(path[0])) {
        return yx_path_string(path, 0);
    }
    uint64_t start = end;
    while (start > 0 && !YX_IS_PATH_SEP(path[start - 1])) {
        start -= 1;
    }
    const uint64_t length = end - start;
    if ((length == 1 && path[start] == '.') ||
        (length == 2 && path[start] == '.' && path[start + 1] == '.')) {
        return yx_path_string(path, 0);
    }
    return yx_path_string(path + start, length);
}

YxString __yx_rt_fs_path_dirname(const uint8_t *path, uint64_t path_len) {
    uint64_t end = path_len;
    while (end > 1 && YX_IS_PATH_SEP(path[end - 1])) {
        end -= 1;
    }
    if (end == 0) {
        return yx_path_string(path, 0);
    }
    uint64_t slash = end;
    while (slash > 0 && !YX_IS_PATH_SEP(path[slash - 1])) {
        slash -= 1;
    }
    if (slash == 0) {
        return yx_path_string(path, 0);
    }
    while (slash > 1 && YX_IS_PATH_SEP(path[slash - 1])) {
        slash -= 1;
    }
    return yx_path_string(path, slash);
}

YxString __yx_rt_fs_path_extension(const uint8_t *path, uint64_t path_len) {
    uint64_t end = path_len;
    while (end > 1 && YX_IS_PATH_SEP(path[end - 1])) {
        end -= 1;
    }
    uint64_t start = end;
    while (start > 0 && !YX_IS_PATH_SEP(path[start - 1])) {
        start -= 1;
    }
    if (start == end || path[start] == '.') {
        return yx_path_string(path, 0);
    }
    uint64_t cursor = end;
    while (cursor > start && path[cursor - 1] != '.') {
        cursor -= 1;
    }
    if (cursor == start) {
        return yx_path_string(path, 0);
    }
    return yx_path_string(path + cursor, end - cursor);
}

// std.fs 目录/条目操作。成功返回 1；失败写 E6007 并退出 1（与 VM 的
// runtime_only 错误路径同.exit 语义）。
static int yx_fs_mkdir_single(const char *path) {
    if (mkdir(path, 0777) != 0 && errno != EEXIST) {
        return -1;
    }
    struct stat info;
    if (stat(path, &info) != 0 || !S_ISDIR(info.st_mode)) {
        errno = ENOTDIR;
        return -1;
    }
    return 0;
}

static int yx_fs_mkdir_all_cstr(char *path) {
    for (char *cursor = path + 1; *cursor != '\0'; cursor += 1) {
        if (!YX_IS_PATH_SEP(*cursor)) {
            continue;
        }
        // Windows 的盘符前缀 `C:\` / `C:/` 是根，不是待创建的中间目录。
        if (cursor == path + 2 && path[1] == ':') {
            continue;
        }
        *cursor = '\0';
        const int result = yx_fs_mkdir_single(path);
        *cursor = '/';
        if (result != 0) {
            return -1;
        }
    }
    return yx_fs_mkdir_single(path);
}

int64_t __yx_rt_fs_mkdir(
    const uint8_t *path,
    uint64_t path_len,
    int64_t recursive
) {
    char *cpath = yx_path_cstr(path, path_len);
    const int result = recursive != 0
                           ? yx_fs_mkdir_all_cstr(cpath)
                           : yx_fs_mkdir_single(cpath);
    if (result != 0) {
        yx_fs_fail("create directory", cpath);
    }
    free(cpath);
    return 1;
}

int64_t __yx_rt_fs_rmdir(const uint8_t *path, uint64_t path_len) {
    char *cpath = yx_path_cstr(path, path_len);
    if (rmdir(cpath) != 0) {
        yx_fs_fail("remove directory", cpath);
    }
    free(cpath);
    return 1;
}

int64_t __yx_rt_fs_remove(const uint8_t *path, uint64_t path_len) {
    char *cpath = yx_path_cstr(path, path_len);
    if (unlink(cpath) != 0) {
        yx_fs_fail("remove file", cpath);
    }
    free(cpath);
    return 1;
}

int64_t __yx_rt_fs_copy(
    const uint8_t *src,
    uint64_t src_len,
    const uint8_t *dst,
    uint64_t dst_len
) {
    char *csrc = yx_path_cstr(src, src_len);
    char *cdst = yx_path_cstr(dst, dst_len);
    FILE *input = fopen(csrc, "rb");
    if (input == NULL) {
        yx_fs_fail("copy from", csrc);
    }
    FILE *output = fopen(cdst, "wb");
    if (output == NULL) {
        fclose(input);
        yx_fs_fail("copy to", cdst);
    }
    uint8_t buffer[8192];
    for (;;) {
        const size_t read = fread(buffer, 1, sizeof buffer, input);
        if (read != 0 && fwrite(buffer, 1, read, output) != read) {
            fclose(input);
            fclose(output);
            yx_fs_fail("copy to", cdst);
        }
        if (read < sizeof buffer) {
            if (ferror(input)) {
                fclose(input);
                fclose(output);
                yx_fs_fail("copy from", csrc);
            }
            break;
        }
    }
    fclose(input);
    if (fclose(output) != 0) {
        yx_fs_fail("copy to", cdst);
    }
    free(csrc);
    free(cdst);
    return 1;
}

int64_t __yx_rt_fs_rename(
    const uint8_t *src,
    uint64_t src_len,
    const uint8_t *dst,
    uint64_t dst_len
) {
    char *csrc = yx_path_cstr(src, src_len);
    char *cdst = yx_path_cstr(dst, dst_len);
    if (rename(csrc, cdst) != 0) {
        yx_fs_fail("rename", csrc);
    }
    free(csrc);
    free(cdst);
    return 1;
}

// std.convert.to_string 的标量分支：Int/Bool/String。Float 的格式化仍未纳入。
YxString __yx_rt_int_to_string(int64_t value) {
    char buffer[32];
    const int written = snprintf(buffer, sizeof buffer, "%" PRId64, value);
    if (written < 0) {
        fputs("error: failed to format an integer\n", stderr);
        exit(1);
    }
    return yx_path_string((const uint8_t *)buffer, (uint64_t)written);
}

YxString __yx_rt_bool_to_string(int64_t value) {
    const char *text = value != 0 ? "true" : "false";
    return yx_path_string((const uint8_t *)text, strlen(text));
}

YxString __yx_rt_string_copy(const uint8_t *value, uint64_t len) {
    return yx_path_string(value, len);
}

// std.fs 临时目录/文件。路径由系统临时目录 + 前缀 + mkdtemp/mkstemp 的随机后缀
// 组成；不自动回收，调用方自行 rmdir/remove。
static const char *yx_system_temp_dir(void) {
    const char *configured = getenv("TMPDIR");
#ifdef _WIN32
    if (configured == NULL || configured[0] == '\0') {
        configured = getenv("TEMP");
    }
    if (configured == NULL || configured[0] == '\0') {
        configured = getenv("TMP");
    }
    if (configured == NULL || configured[0] == '\0') {
        configured = ".";
    }
#else
    if (configured == NULL || configured[0] == '\0') {
        configured = "/tmp";
    }
#endif
    return configured;
}

static char *yx_temp_template(const uint8_t *prefix, uint64_t prefix_len) {
    if (memchr(prefix, 0, (size_t)prefix_len) != NULL ||
        memchr(prefix, '/', (size_t)prefix_len) != NULL ||
#ifdef _WIN32
        memchr(prefix, '\\', (size_t)prefix_len) != NULL ||
#endif
        0) {
        fputs("error: temp prefix must not contain a path separator or NUL\n", stderr);
        exit(1);
    }
    const char *directory = yx_system_temp_dir();
    const size_t directory_len = strlen(directory);
    if (directory_len > SIZE_MAX - prefix_len - 8) {
        fputs("error: temp path is too long\n", stderr);
        exit(1);
    }
    char *template = malloc(directory_len + 1 + (size_t)prefix_len + 6 + 1);
    if (template == NULL) {
        fputs("error: out of memory while creating a temp path\n", stderr);
        exit(1);
    }
    memcpy(template, directory, directory_len);
    size_t cursor = directory_len;
    if (cursor != 0 && !YX_IS_PATH_SEP(template[cursor - 1])) {
        template[cursor] = '/';
        cursor += 1;
    }
    if (prefix_len != 0) {
        memcpy(template + cursor, prefix, (size_t)prefix_len);
        cursor += (size_t)prefix_len;
    }
    memcpy(template + cursor, "XXXXXX", 6);
    cursor += 6;
    template[cursor] = '\0';
    return template;
}

YxString __yx_rt_fs_temp_dir(void) {
    const char *directory = yx_system_temp_dir();
    return yx_path_string((const uint8_t *)directory, strlen(directory));
}

YxString __yx_rt_fs_mkdtemp(const uint8_t *prefix, uint64_t prefix_len) {
    char *template = yx_temp_template(prefix, prefix_len);
    if (mkdtemp(template) == NULL) {
        yx_fs_fail("create temp directory", template);
    }
    YxString result = yx_path_string((const uint8_t *)template, strlen(template));
    free(template);
    return result;
}

YxString __yx_rt_fs_tmpfile(const uint8_t *prefix, uint64_t prefix_len) {
    char *template = yx_temp_template(prefix, prefix_len);
    const int descriptor = mkstemp(template);
    if (descriptor < 0) {
        yx_fs_fail("create temp file", template);
    }
    close(descriptor);
    YxString result = yx_path_string((const uint8_t *)template, strlen(template));
    free(template);
    return result;
}

// 容器状态块：载荷就是这四个字段。data 单独分配（容量 cap 个元素），len 是
// 当前元素数；elem_size 是增长/析构的唯一位宽来源（发射层不再另算一份）。
typedef struct {
    uint8_t *data;
    uint64_t len;
    uint64_t cap;
    uint64_t elem_size;
} YxVecState;

_Static_assert(sizeof(YxVecState) == 32, "the vector state block must stay 32 bytes");

// 初始容量：至少 4 个元素，避免字面量后第一次追加就 realloc。
#define YX_VEC_MIN_CAPACITY 4u

static YxVecState *yx_vec_state(const void *handle) {
    return (YxVecState *)handle;
}

// 保证容量 >= needed：按至少 2 倍增长，新容量段清零；失败即退出。
static void yx_vec_reserve(YxVecState *state, uint64_t needed) {
    if (needed <= state->cap) {
        return;
    }
    uint64_t capacity =
        state->cap < YX_VEC_MIN_CAPACITY ? YX_VEC_MIN_CAPACITY : state->cap;
    while (capacity < needed) {
        if (capacity > UINT64_MAX / 2) {
            capacity = needed;
            break;
        }
        capacity *= 2;
    }
    if (capacity > UINT64_MAX / state->elem_size) {
        fputs("error: vector element area length overflows\n", stderr);
        exit(1);
    }
    const uint64_t old_bytes = state->cap * state->elem_size;
    const uint64_t new_bytes = capacity * state->elem_size;
    if (new_bytes > SIZE_MAX) {
        fputs("error: vector element area is too large to allocate\n", stderr);
        exit(1);
    }
    uint8_t *data = realloc(state->data, (size_t)new_bytes);
    if (data == NULL) {
        fputs("error: out of memory while growing a vector\n", stderr);
        exit(1);
    }
    memset(data + old_bytes, 0, (size_t)(new_bytes - old_bytes));
    state->data = data;
    state->cap = capacity;
}

void *__yx_rt_vec_alloc(uint64_t elem_size, uint64_t len, YxEnvDestroy destroy) {
    yx_rc_trace();
    if (elem_size == 0) {
        fputs("error: vector element size must be non-zero\n", stderr);
        exit(1);
    }
    const uint64_t capacity =
        len < YX_VEC_MIN_CAPACITY ? YX_VEC_MIN_CAPACITY : len;
    if (capacity > UINT64_MAX / elem_size) {
        fputs("error: vector element area length overflows\n", stderr);
        exit(1);
    }
    const uint64_t bytes = capacity * elem_size;
    if (bytes > SIZE_MAX) {
        fputs("error: vector element area is too large to allocate\n", stderr);
        exit(1);
    }
    // 数据区与对象分开分配：对象载荷是状态块（定长），数据区按容量零初始化。
    uint8_t *data = calloc(1, (size_t)bytes);
    if (data == NULL) {
        fputs("error: out of memory while allocating a vector\n", stderr);
        exit(1);
    }
    YxObjectHeader *header =
        calloc(1, sizeof(YxObjectHeader) + sizeof(YxVecState));
    if (header == NULL) {
        fputs("error: out of memory while allocating a vector\n", stderr);
        exit(1);
    }
    header->refcount = 1;
    header->kind = YX_OBJECT_KIND_VEC;
    header->size = sizeof(YxVecState);
    header->destroy = destroy;
    YxVecState *state = (YxVecState *)(header + 1);
    state->data = data;
    state->len = len;
    state->cap = capacity;
    state->elem_size = elem_size;
    void *handle = state;
    if (yx_rc_trace()) {
        yx_rc_allocs += 1;
        yx_rc_track(handle);
    }
    return handle;
}

// 元素数据指针：扩容会搬动数据区，发射层每次索引都从这里重新取，不缓存。
const void *__yx_rt_vec_data(const void *handle) {
    const YxVecState *state = (const YxVecState *)handle;
    return state == NULL ? NULL : state->data;
}

// 元素数来自状态块的 len；null 句柄返回 0（与 retain/release 的 null 空转同口径）。
uint64_t __yx_rt_vec_len(const void *handle) {
    const YxVecState *state = (const YxVecState *)handle;
    return state == NULL ? 0 : state->len;
}

// Vec 内容判等（S4.4）：Eq/Ne 的运行时入口。先比句柄（同一状态块直接相等，
// 含 NaN 元素时也自反，与 VM 的 deep_eq 快速路径一致），再比长度，最后按元素
// 种类逐元素比较。元素种类标签与 Dict 的 key_kind/value_kind 共用同一张表
//（发射层 ContainerScalar::runtime_slot_tag）。
//
// Float 元素按 VM 容器 deep_eq 的口径比较：VM 的 RuntimeValue::Float 在
// PartialEq 里比较 to_bits（不是 IEEE 的 double ==），所以 NaN 与同 bit 的
// NaN 相等、0.0 与 -0.0 不等。这里用 memcpy 取位模式再比，逐位对齐；标量
// Float 的 Eq/Ne 仍走 IEEE 的 fcmp，两者不是同一口径。String 按 {ptr, len}
// 内容比较，不看地址。
// 本入口只读容器，不 retain/release 任何元素。
int64_t __yx_rt_vec_eq(
    const void *lhs_handle,
    const void *rhs_handle,
    uint64_t elem_kind
) {
    if (lhs_handle == rhs_handle) {
        return 1;
    }
    const YxVecState *lhs = (const YxVecState *)lhs_handle;
    const YxVecState *rhs = (const YxVecState *)rhs_handle;
    if (lhs == NULL || rhs == NULL) {
        return 0;
    }
    if (lhs->len != rhs->len || lhs->elem_size != rhs->elem_size) {
        return 0;
    }
    const uint8_t *left_data = lhs->data;
    const uint8_t *right_data = rhs->data;
    for (uint64_t index = 0; index < lhs->len; index++) {
        const uint8_t *left = left_data + index * lhs->elem_size;
        const uint8_t *right = right_data + index * rhs->elem_size;
        switch (elem_kind) {
            case YX_DICT_SLOT_INT: {
                int64_t left_value;
                int64_t right_value;
                memcpy(&left_value, left, sizeof left_value);
                memcpy(&right_value, right, sizeof right_value);
                if (left_value != right_value) {
                    return 0;
                }
                break;
            }
            // Bool 的 Vec 元素在内存里是 1 字节（LLVM i1 的 store size），与
            // Dict 槽位里零扩展成 8 字节的 Bool 不同；这里按 1 字节比较。
            case YX_DICT_SLOT_BOOL: {
                if (left[0] != right[0]) {
                    return 0;
                }
                break;
            }
            case YX_DICT_SLOT_FLOAT: {
                uint64_t left_bits;
                uint64_t right_bits;
                memcpy(&left_bits, left, sizeof left_bits);
                memcpy(&right_bits, right, sizeof right_bits);
                if (left_bits != right_bits) {
                    return 0;
                }
                break;
            }
            case YX_DICT_SLOT_STRING: {
                YxString left_value;
                YxString right_value;
                memcpy(&left_value, left, sizeof left_value);
                memcpy(&right_value, right, sizeof right_value);
                if (left_value.len != right_value.len) {
                    return 0;
                }
                if (left_value.len != 0
                    && memcmp(left_value.ptr, right_value.ptr, (size_t)left_value.len) != 0) {
                    return 0;
                }
                break;
            }
            default:
                fputs("error: unknown Vec element kind\n", stderr);
                exit(1);
        }
    }
    return 1;
}

// 读路径越界检查：负索引与 idx >= len 同归 E6003（与 VM 的 index_arg_at 同口径）。
void __yx_rt_vec_read_check(const void *handle, int64_t index, YX_LOCATION_ARGS) {
    const YxVecState *state = (const YxVecState *)handle;
    const uint64_t len = state == NULL ? 0 : state->len;
    if (index >= 0 && (uint64_t)index < len) {
        return;
    }
    char message[128];
    const int written = snprintf(
        message,
        sizeof message,
        "index out of bounds: valid range is 0..%" PRIu64 ", found %" PRId64,
        len,
        index
    );
    yx_fail(6003, message, written > 0 ? (uint64_t)written : 0, YX_LOCATION);
}

// 写路径检查（对齐 VM 的 StoreElement）：负索引与 idx > len 报 E6003；idx == len
// 是追加——扩容、写入由发射层随后完成，这里先把 len 加一。null 句柄没有可追加
// 的状态块，任何下标都按越界失败（不静默丢写）。
void __yx_rt_vec_write_check(void *handle, int64_t index, YX_LOCATION_ARGS) {
    YxVecState *state = yx_vec_state(handle);
    const uint64_t len = state == NULL ? 0 : state->len;
    if (state != NULL && index >= 0 && (uint64_t)index <= len) {
        if ((uint64_t)index == len) {
            yx_vec_reserve(state, len + 1);
            state->len = len + 1;
        }
        return;
    }
    char message[128];
    const int written = snprintf(
        message,
        sizeof message,
        "index out of bounds: valid range is 0..%" PRIu64 ", found %" PRId64,
        len,
        index
    );
    yx_fail(6003, message, written > 0 ? (uint64_t)written : 0, YX_LOCATION);
}

// 标量容器的析构：数据区不是托管对象，释放容器时 free 一次。
void __yx_rt_vec_destroy(void *handle) {
    YxVecState *state = yx_vec_state(handle);
    if (state == NULL) {
        return;
    }
    free(state->data);
    state->data = NULL;
    state->len = 0;
    state->cap = 0;
}

// FBIP 独占复用 / 写时拷贝（Phase 2 B2）：消费一个 `Vec` 句柄的所有权引用。
// - 若 `header->refcount == 1`（独占持有），直接原地返回同一状态块与元素缓冲（零分配、零拷贝）；
// - 若 `header->refcount > 1`（被别名共享），分配独立副本并逐元素拷贝（String 元素 retain），
//   再 release 旧句柄，确保共享别名绝不被原地篡改。
void *__yx_rt_vec_ensure_unique(void *handle, uint64_t elem_kind) {
    if (handle == NULL) {
        return NULL;
    }
    YxObjectHeader *header = yx_rc_header(handle);
    if (header->refcount == 1) {
        return handle;
    }
    const YxVecState *old_state = (const YxVecState *)handle;
    void *fresh_handle = __yx_rt_vec_alloc(old_state->elem_size, old_state->len, header->destroy);
    YxVecState *new_state = yx_vec_state(fresh_handle);
    if (old_state->len != 0) {
        const uint64_t bytes = old_state->len * old_state->elem_size;
        memcpy(new_state->data, old_state->data, (size_t)bytes);
        if (elem_kind == YX_DICT_SLOT_STRING) {
            const YxString *items = (const YxString *)new_state->data;
            for (uint64_t index = 0; index < new_state->len; index++) {
                __yx_rt_retain((void *)items[index].ptr);
            }
        }
    }
    __yx_rt_release(handle);
    return fresh_handle;
}

// FBIP 值语义 `std.list.pop`（Phase 2 B2）：独占原地缩短长度（释放弹出的 String 元素），
// 共享时先 CoW 拷贝，空列表原样返回（与 `src/std/list.yx` 同口径）。
void *__yx_rt_vec_pop_fbip(void *handle, uint64_t elem_kind) {
    void *unique = __yx_rt_vec_ensure_unique(handle, elem_kind);
    YxVecState *state = yx_vec_state(unique);
    if (state == NULL || state->len == 0) {
        return unique;
    }
    state->len -= 1;
    if (elem_kind == YX_DICT_SLOT_STRING) {
        YxString *items = (YxString *)state->data;
        __yx_rt_release((void *)items[state->len].ptr);
        items[state->len].ptr = NULL;
        items[state->len].len = 0;
    }
    return unique;
}

// Vec(String) 的容器析构：计数归零时逐元素 release 一次，再 free 数据区。
// 元素区在毒化之前仍然有效（见 __yx_rt_release）；字符串字面量元素因 immortal
// 哨兵空转。
void __yx_rt_vec_string_destroy(void *handle) {
    YxVecState *state = yx_vec_state(handle);
    if (state == NULL) {
        return;
    }
    YxString *items = (YxString *)state->data;
    for (uint64_t index = 0; index < state->len; index++) {
        __yx_rt_release((void *)items[index].ptr);
    }
    free(state->data);
    state->data = NULL;
    state->len = 0;
    state->cap = 0;
}

// std.string.split / chars：构造新的 Vec(String)。空分隔符按码点切分（与
// src/std/string.rs 的 native_split 同义）；非空分隔符保留首尾/连续空段
//（Rust str::split 口径）。每个元素是独立 owned 字符串，容器析构负责逐个
// release；结果句柄由调用方收养。
static uint64_t yx_utf8_width(uint8_t lead) {
    if ((lead & 0xF8) == 0xF0) {
        return 4;
    }
    if ((lead & 0xF0) == 0xE0) {
        return 3;
    }
    if ((lead & 0xE0) == 0xC0) {
        return 2;
    }
    return 1;
}

static void yx_split_store(
    void *handle,
    uint64_t index,
    const uint8_t *bytes,
    uint64_t length
) {
    YxString *items = (YxString *)__yx_rt_vec_data(handle);
    uint8_t *copy = yx_string_alloc(length);
    if (length != 0) {
        memcpy(copy, bytes, (size_t)length);
    }
    items[index].ptr = copy;
    items[index].len = length;
}

void *__yx_rt_str_split(
    const uint8_t *bytes,
    uint64_t len,
    const uint8_t *separator,
    uint64_t separator_len
) {
    uint64_t count = 1;
    if (separator_len == 0) {
        count = __yx_utf8_prefix_codepoints(bytes, len);
    } else if (separator_len <= len) {
        const uint64_t last = len - separator_len;
        for (uint64_t index = 0; index <= last; index += 1) {
            if (memcmp(bytes + index, separator, (size_t)separator_len) == 0) {
                count += 1;
                index += separator_len - 1;
            }
        }
    }
    void *handle =
        __yx_rt_vec_alloc(sizeof(YxString), count, __yx_rt_vec_string_destroy);
    if (separator_len == 0) {
        uint64_t cursor = 0;
        uint64_t index = 0;
        while (cursor < len && index < count) {
            const uint64_t width = yx_utf8_width(bytes[cursor]);
            yx_split_store(
                handle,
                index,
                bytes + cursor,
                width <= len - cursor ? width : 1
            );
            cursor += width <= len - cursor ? width : 1;
            index += 1;
        }
        return handle;
    }
    uint64_t start = 0;
    uint64_t item = 0;
    while (start <= len && item < count) {
        uint64_t end = start;
        while (end + separator_len <= len &&
               memcmp(bytes + end, separator, (size_t)separator_len) != 0) {
            end += 1;
        }
        yx_split_store(handle, item, bytes + start, end - start);
        item += 1;
        start = end + separator_len;
    }
    return handle;
}

// std.fs.read_dir：返回目录项名称（不含 "." / ".."），按名称字节序排序，
// 每个名称是独立 owned 字符串，容器析构逐个 release。
static int yx_compare_string_slices(const void *lhs, const void *rhs) {
    const YxString *left = (const YxString *)lhs;
    const YxString *right = (const YxString *)rhs;
    const uint64_t common = left->len < right->len ? left->len : right->len;
    if (common != 0) {
        const int partial = memcmp(left->ptr, right->ptr, (size_t)common);
        if (partial != 0) {
            return partial;
        }
    }
    if (left->len == right->len) {
        return 0;
    }
    return left->len < right->len ? -1 : 1;
}

void *__yx_rt_fs_read_dir(const uint8_t *path, uint64_t path_len) {
    char *cpath = yx_path_cstr(path, path_len);
    DIR *directory = opendir(cpath);
    if (directory == NULL) {
        yx_fs_fail("read directory", cpath);
    }
    YxString *items = NULL;
    uint64_t count = 0;
    uint64_t capacity = 0;
    struct dirent *entry = NULL;
    while ((entry = readdir(directory)) != NULL) {
        if (strcmp(entry->d_name, ".") == 0 || strcmp(entry->d_name, "..") == 0) {
            continue;
        }
        if (count == capacity) {
            capacity = capacity == 0 ? 8 : capacity * 2;
            YxString *grown = realloc(items, (size_t)capacity * sizeof(YxString));
            if (grown == NULL) {
                closedir(directory);
                free(cpath);
                fputs("error: out of memory while listing a directory\n", stderr);
                exit(1);
            }
            items = grown;
        }
        const uint64_t length = strlen(entry->d_name);
        uint8_t *name = yx_string_alloc(length);
        if (length != 0) {
            memcpy(name, entry->d_name, (size_t)length);
        }
        items[count].ptr = name;
        items[count].len = length;
        count += 1;
    }
    closedir(directory);
    free(cpath);
    if (count > 1) {
        qsort(items, (size_t)count, sizeof(YxString), yx_compare_string_slices);
    }
    void *handle = __yx_rt_vec_alloc(sizeof(YxString), count, __yx_rt_vec_string_destroy);
    if (count != 0) {
        YxString *destination = (YxString *)__yx_rt_vec_data(handle);
        memcpy(destination, items, (size_t)count * sizeof(YxString));
    }
    free(items);
    return handle;
}

// std.fs.walk：按层排序的深度优先遍历，收集目录项自身与所有后代路径。
typedef struct {
    char *name;
    int is_dir;
} YxWalkEntry;

static int yx_walk_entry_compare(const void *lhs, const void *rhs) {
    const YxWalkEntry *left = (const YxWalkEntry *)lhs;
    const YxWalkEntry *right = (const YxWalkEntry *)rhs;
    return strcmp(left->name, right->name);
}

static void yx_walk_append(
    YxString **items,
    uint64_t *count,
    uint64_t *capacity,
    const char *path
) {
    const uint64_t length = strlen(path);
    if (*count == *capacity) {
        *capacity = *capacity == 0 ? 8 : *capacity * 2;
        YxString *grown = realloc(*items, (size_t)*capacity * sizeof(YxString));
        if (grown == NULL) {
            fputs("error: out of memory while walking a directory\n", stderr);
            exit(1);
        }
        *items = grown;
    }
    uint8_t *copy = yx_string_alloc(length);
    if (length != 0) {
        memcpy(copy, path, (size_t)length);
    }
    (*items)[*count].ptr = copy;
    (*items)[*count].len = length;
    *count += 1;
}

static void yx_walk_collect(
    const char *directory,
    YxString **items,
    uint64_t *count,
    uint64_t *capacity
) {
    DIR *handle = opendir(directory);
    if (handle == NULL) {
        yx_fs_fail("walk directory", directory);
    }
    YxWalkEntry *entries = NULL;
    uint64_t entry_count = 0;
    uint64_t entry_capacity = 0;
    struct dirent *entry = NULL;
    while ((entry = readdir(handle)) != NULL) {
        if (strcmp(entry->d_name, ".") == 0 || strcmp(entry->d_name, "..") == 0) {
            continue;
        }
        if (entry_count == entry_capacity) {
            entry_capacity = entry_capacity == 0 ? 8 : entry_capacity * 2;
            YxWalkEntry *grown =
                realloc(entries, (size_t)entry_capacity * sizeof(YxWalkEntry));
            if (grown == NULL) {
                closedir(handle);
                fputs("error: out of memory while walking a directory\n", stderr);
                exit(1);
            }
            entries = grown;
        }
        const size_t name_len = strlen(entry->d_name);
        entries[entry_count].name = malloc(name_len + 1);
        if (entries[entry_count].name == NULL) {
            closedir(handle);
            fputs("error: out of memory while walking a directory\n", stderr);
            exit(1);
        }
        memcpy(entries[entry_count].name, entry->d_name, name_len + 1);
        entries[entry_count].is_dir = 0;
        entry_count += 1;
    }
    closedir(handle);
    if (entry_count > 1) {
        qsort(entries, (size_t)entry_count, sizeof(YxWalkEntry), yx_walk_entry_compare);
    }
    const size_t directory_len = strlen(directory);
    const int needs_separator =
        directory_len == 0 || !YX_IS_PATH_SEP(directory[directory_len - 1]);
#ifdef _WIN32
    const char separator = '\\';
#else
    const char separator = '/';
#endif
    for (uint64_t index = 0; index < entry_count; index += 1) {
        const size_t name_len = strlen(entries[index].name);
        const size_t full_len =
            directory_len + (needs_separator ? 1 : 0) + name_len;
        char *full = malloc(full_len + 1);
        if (full == NULL) {
            fputs("error: out of memory while walking a directory\n", stderr);
            exit(1);
        }
        memcpy(full, directory, directory_len);
        size_t cursor = directory_len;
        if (needs_separator) {
            full[cursor] = separator;
            cursor += 1;
        }
        memcpy(full + cursor, entries[index].name, name_len);
        full[full_len] = '\0';
        struct stat info;
        entries[index].is_dir =
            stat(full, &info) == 0 && S_ISDIR(info.st_mode) ? 1 : 0;
        yx_walk_append(items, count, capacity, full);
        if (entries[index].is_dir != 0) {
            yx_walk_collect(full, items, count, capacity);
        }
        free(entries[index].name);
        free(full);
    }
    free(entries);
}

void *__yx_rt_fs_walk(const uint8_t *path, uint64_t path_len) {
    char *root = yx_path_cstr(path, path_len);
    struct stat info;
    if (stat(root, &info) != 0 || !S_ISDIR(info.st_mode)) {
        free(root);
        fputs("error: walk expects a directory\n", stderr);
        exit(1);
    }
    YxString *items = NULL;
    uint64_t count = 0;
    uint64_t capacity = 0;
    yx_walk_collect(root, &items, &count, &capacity);
    free(root);
    void *handle = __yx_rt_vec_alloc(sizeof(YxString), count, __yx_rt_vec_string_destroy);
    if (count != 0) {
        YxString *destination = (YxString *)__yx_rt_vec_data(handle);
        memcpy(destination, items, (size_t)count * sizeof(YxString));
    }
    free(items);
    return handle;
}

// ── Dict 容器（S4.2）──────────────────────────────────────────────
//
// 与 Vec 共用同一套 32 字节对象头；载荷是**字典状态块**（YxDictState）：
// 条目区指针、条目数、容量与键/值种类。Dict(K, V) 的值是状态块首地址（指针
// 句柄）——拷贝共享同一份条目区，插入/更新对所有别名可见。
//
// 条目区是连续的 [键槽][值槽] 记录：槽宽只由种类决定（Int/Float/Bool 8 字节、
// String 16 字节），条目步长 = 键槽宽 + 值槽宽，恒为 8 的倍数——条目区因此
// 保持 8 字节对齐，i64/f64 的类型化读取不会踩到未对齐访存。Bool 按零扩展的
// i64 存 0/1（发射层落栈前完成扩展），运行时只比较/格式化这个整数。
//
// 布局是运行时的**单点事实**：发射层不 GEP 条目区，只把键/值落到栈上再传指针
// 给这里的入口。种类标签（key_kind/value_kind）是跨 ABI 的常量表，与发射层
// `ContainerScalar::runtime_slot_tag` 逐值一致，见设计文档「容器（Dict）」。
//
// 语义对齐 VM（`src/backends/interpreter/executor/ops/container.rs`）：
// - 构造：按字面量顺序 insert，重复键 last-wins（HashMap::insert 同结果）；
// - 读：线性查找，缺键报 E6008 `key not found: {key}` + 源码位置；
// - 写：按键 insert/update（缺键新增、命中更新）；
// - contains：键成员判定，命中 1 / 未命中 0，不报错；
// - length：条目数。
//
// **String 键/值所有权**：条目区是容器对象持有的引用——插入时 retain 新键/
// 新值（更新路径在覆盖前 retain 新值、覆盖、再 release 被替换的旧值），容器
// 计数归零时析构逐条目 release 键与值，然后才毒化与 free；字面量因 immortal
// 哨兵空转。null 句柄：get 按缺键 E6008、contains/len 返回 0、insert 响亮
// 退出，绝不空指针解引用。

// 容器状态块：载荷就是这五个字段。条目区单独分配（容量 cap 个条目，整段零
// 初始化），key_kind/value_kind 同时决定槽宽、比较与格式化口径。
typedef struct {
    uint8_t *data;
    uint64_t len;
    uint64_t cap;
    uint64_t key_kind;
    uint64_t value_kind;
} YxDictState;

_Static_assert(sizeof(YxDictState) == 40, "the dict state block must stay 40 bytes");

// 初始容量：至少 4 个条目，与 Vec 的初始容量同口径。
#define YX_DICT_MIN_CAPACITY 4u

void __yx_rt_dict_destroy(void *handle);

// 槽宽表：Dict 条目布局的**单点**判据（发射层的 `dict_slot_llvm_type` 给
// LLVM 存储形态，这里给运行时字节宽度；两侧都从同一份种类标签派生）。
static uint64_t yx_dict_slot_size(uint64_t kind) {
    switch (kind) {
        case YX_DICT_SLOT_INT:
        case YX_DICT_SLOT_FLOAT:
        case YX_DICT_SLOT_BOOL:
            return 8;
        case YX_DICT_SLOT_STRING:
            return sizeof(YxString);
        default:
            fputs("error: unknown dictionary slot kind\n", stderr);
            exit(1);
    }
}

static uint64_t yx_dict_entry_size(const YxDictState *state) {
    return yx_dict_slot_size(state->key_kind) +
           yx_dict_slot_size(state->value_kind);
}

// 键判等：Int/Bool（Float 键不在语言支持集内，为防御保留同一比较）按槽里的
// 8 字节读回比较；String 按 {ptr, len} 的内容比较（与 VM 的 HashMap 键相等同
// 口径：内容相等即可，不看地址）。
static int yx_dict_key_equals(
    uint64_t key_kind,
    const uint8_t *lhs,
    const uint8_t *rhs
) {
    switch (key_kind) {
        case YX_DICT_SLOT_INT: {
            int64_t left;
            int64_t right;
            memcpy(&left, lhs, sizeof left);
            memcpy(&right, rhs, sizeof right);
            return left == right;
        }
        case YX_DICT_SLOT_BOOL: {
            int64_t left;
            int64_t right;
            memcpy(&left, lhs, sizeof left);
            memcpy(&right, rhs, sizeof right);
            return left == right;
        }
        case YX_DICT_SLOT_STRING: {
            YxString left;
            YxString right;
            memcpy(&left, lhs, sizeof left);
            memcpy(&right, rhs, sizeof right);
            if (left.len != right.len) {
                return 0;
            }
            if (left.len == 0) {
                return 1;
            }
            return memcmp(left.ptr, right.ptr, (size_t)left.len) == 0;
        }
        default:
            fputs("error: unknown dictionary key kind\n", stderr);
            exit(1);
    }
}

// 缺键诊断：消息与 VM 的 `format!("{}", key)` 同口径——Int 十进制、Bool
// true/false、String 原始 UTF-8 字节（按显式长度，不以 NUL 为界）。
__attribute__((noreturn)) static void yx_dict_key_not_found(
    uint64_t key_kind,
    const uint8_t *key,
    YxLocation location
) {
    static const char prefix[] = "key not found: ";
    char number[32];
    const char *text = NULL;
    uint64_t text_len = 0;
    switch (key_kind) {
        case YX_DICT_SLOT_INT: {
            int64_t value;
            memcpy(&value, key, sizeof value);
            const int written = snprintf(number, sizeof number, "%" PRId64, value);
            text = number;
            text_len = written > 0 ? (uint64_t)written : 0;
            break;
        }
        case YX_DICT_SLOT_BOOL: {
            int64_t value;
            memcpy(&value, key, sizeof value);
            text = value != 0 ? "true" : "false";
            text_len = value != 0 ? 4u : 5u;
            break;
        }
        case YX_DICT_SLOT_STRING: {
            YxString string;
            memcpy(&string, key, sizeof string);
            text = (const char *)string.ptr;
            text_len = string.len;
            break;
        }
        default:
            text = "?";
            text_len = 1;
            break;
    }
    const uint64_t prefix_len = sizeof(prefix) - 1;
    char *message = malloc((size_t)(prefix_len + text_len + 1));
    if (message == NULL) {
        yx_fail(6008, prefix, prefix_len, location);
    }
    memcpy(message, prefix, (size_t)prefix_len);
    if (text_len != 0) {
        memcpy(message + prefix_len, text, (size_t)text_len);
    }
    yx_fail(6008, message, prefix_len + text_len, location);
}

// 保证容量 >= needed：按至少 2 倍增长，新容量段清零；失败即退出。
static void yx_dict_reserve(YxDictState *state, uint64_t needed) {
    if (needed <= state->cap) {
        return;
    }
    const uint64_t entry_size = yx_dict_entry_size(state);
    uint64_t capacity =
        state->cap < YX_DICT_MIN_CAPACITY ? YX_DICT_MIN_CAPACITY : state->cap;
    while (capacity < needed) {
        if (capacity > UINT64_MAX / 2) {
            capacity = needed;
            break;
        }
        capacity *= 2;
    }
    if (entry_size == 0 || capacity > UINT64_MAX / entry_size) {
        fputs("error: dictionary entry area length overflows\n", stderr);
        exit(1);
    }
    const uint64_t old_bytes = state->cap * entry_size;
    const uint64_t new_bytes = capacity * entry_size;
    if (new_bytes > SIZE_MAX) {
        fputs("error: dictionary entry area is too large to allocate\n", stderr);
        exit(1);
    }
    uint8_t *data = realloc(state->data, (size_t)new_bytes);
    if (data == NULL) {
        fputs("error: out of memory while growing a dictionary\n", stderr);
        exit(1);
    }
    memset(data + old_bytes, 0, (size_t)(new_bytes - old_bytes));
    state->data = data;
    state->cap = capacity;
}

// 分配：状态块与条目区各自零初始化（calloc）；析构登记在对象头里，按状态块
// 的键/值种类逐条目 release。Float 键不在语言支持集内，运行时也在分配点拒绝
// （诊断通道，正常程序走不到）。
void *__yx_rt_dict_alloc(uint64_t key_kind, uint64_t value_kind) {
    yx_rc_trace();
    if (key_kind == YX_DICT_SLOT_FLOAT) {
        fputs("error: dictionary Float keys are outside the runtime contract\n", stderr);
        exit(1);
    }
    const uint64_t key_size = yx_dict_slot_size(key_kind);
    const uint64_t value_size = yx_dict_slot_size(value_kind);
    const uint64_t entry_size = key_size + value_size;
    if (YX_DICT_MIN_CAPACITY > UINT64_MAX / entry_size) {
        fputs("error: dictionary entry area length overflows\n", stderr);
        exit(1);
    }
    const uint64_t bytes = YX_DICT_MIN_CAPACITY * entry_size;
    if (bytes > SIZE_MAX) {
        fputs("error: dictionary entry area is too large to allocate\n", stderr);
        exit(1);
    }
    uint8_t *data = calloc(1, (size_t)bytes);
    if (data == NULL) {
        fputs("error: out of memory while allocating a dictionary\n", stderr);
        exit(1);
    }
    YxObjectHeader *header =
        calloc(1, sizeof(YxObjectHeader) + sizeof(YxDictState));
    if (header == NULL) {
        fputs("error: out of memory while allocating a dictionary\n", stderr);
        exit(1);
    }
    header->refcount = 1;
    header->kind = YX_OBJECT_KIND_DICT;
    header->size = sizeof(YxDictState);
    header->destroy = __yx_rt_dict_destroy;
    YxDictState *state = (YxDictState *)(header + 1);
    state->data = data;
    state->len = 0;
    state->cap = YX_DICT_MIN_CAPACITY;
    state->key_kind = key_kind;
    state->value_kind = value_kind;
    void *handle = state;
    if (yx_rc_trace()) {
        yx_rc_allocs += 1;
        yx_rc_track(handle);
    }
    return handle;
}

// 插入或更新。命中已有键时：String 值先 retain 新值、覆盖、再 release 旧值
// （新值与旧值是同一对象时计数净零，不会自释放）；缺键时按键值种类 retain
// 新键/新值后写入新条目。键的相等判据只由 `key_kind` 决定。
void __yx_rt_dict_insert(void *handle, const uint8_t *key, const uint8_t *value) {
    YxDictState *state = (YxDictState *)handle;
    if (state == NULL) {
        fputs("error: cannot insert into a null dictionary handle\n", stderr);
        exit(1);
    }
    const uint64_t key_size = yx_dict_slot_size(state->key_kind);
    const uint64_t value_size = yx_dict_slot_size(state->value_kind);
    const uint64_t entry_size = key_size + value_size;
    for (uint64_t index = 0; index < state->len; index++) {
        uint8_t *entry = state->data + index * entry_size;
        if (!yx_dict_key_equals(state->key_kind, entry, key)) {
            continue;
        }
        uint8_t *slot = entry + key_size;
        YxString previous = {NULL, 0};
        if (state->value_kind == YX_DICT_SLOT_STRING) {
            YxString incoming;
            memcpy(&incoming, value, sizeof incoming);
            memcpy(&previous, slot, sizeof previous);
            __yx_rt_retain((void *)incoming.ptr);
        }
        memcpy(slot, value, (size_t)value_size);
        if (state->value_kind == YX_DICT_SLOT_STRING) {
            __yx_rt_release((void *)previous.ptr);
        }
        return;
    }
    yx_dict_reserve(state, state->len + 1);
    uint8_t *entry = state->data + state->len * entry_size;
    if (state->key_kind == YX_DICT_SLOT_STRING) {
        YxString incoming;
        memcpy(&incoming, key, sizeof incoming);
        __yx_rt_retain((void *)incoming.ptr);
    }
    memcpy(entry, key, (size_t)key_size);
    uint8_t *slot = entry + key_size;
    if (state->value_kind == YX_DICT_SLOT_STRING) {
        YxString incoming;
        memcpy(&incoming, value, sizeof incoming);
        __yx_rt_retain((void *)incoming.ptr);
    }
    memcpy(slot, value, (size_t)value_size);
    state->len += 1;
}

// 按键查找，返回**值槽地址**；缺键写 E6008 + 位置并 exit 1。null 句柄没有
// 键种类可读，用调用点给的 key_kind 格式化键（发射层按指令形态给出）。
void *__yx_rt_dict_get(
    const void *handle,
    uint64_t key_kind,
    const uint8_t *key,
    YX_LOCATION_ARGS
) {
    const YxDictState *state = (const YxDictState *)handle;
    if (state != NULL) {
        if (state->key_kind != key_kind) {
            fputs("error: dictionary key kind mismatch\n", stderr);
            exit(1);
        }
        const uint64_t key_size = yx_dict_slot_size(key_kind);
        const uint64_t entry_size = yx_dict_entry_size(state);
        for (uint64_t index = 0; index < state->len; index++) {
            const uint8_t *entry = state->data + index * entry_size;
            if (yx_dict_key_equals(key_kind, entry, key)) {
                return (void *)(entry + key_size);
            }
        }
    }
    yx_dict_key_not_found(key_kind, key, YX_LOCATION);
}

// 键成员判定：命中 1 / 未命中 0；null 句柄按空字典（0），不报错、不释放键。
int64_t __yx_rt_dict_contains(const void *handle, const uint8_t *key) {
    const YxDictState *state = (const YxDictState *)handle;
    if (state == NULL) {
        return 0;
    }
    const uint64_t entry_size = yx_dict_entry_size(state);
    for (uint64_t index = 0; index < state->len; index++) {
        const uint8_t *entry = state->data + index * entry_size;
        if (yx_dict_key_equals(state->key_kind, entry, key)) {
            return 1;
        }
    }
    return 0;
}

// 条目数：null 句柄返回 0（与 retain/release 的 null 空转同口径）。
uint64_t __yx_rt_dict_len(const void *handle) {
    const YxDictState *state = (const YxDictState *)handle;
    return state == NULL ? 0 : state->len;
}

// 字典析构：计数归零时逐条目 release 键与值（String 才有引用计数），再 free
// 条目区。条目区在毒化之前仍然有效（见 __yx_rt_release）；字面量因 immortal
// 哨兵空转。
void __yx_rt_dict_destroy(void *handle) {
    YxDictState *state = (YxDictState *)handle;
    if (state == NULL) {
        return;
    }
    const uint64_t key_size = yx_dict_slot_size(state->key_kind);
    const uint64_t entry_size = yx_dict_entry_size(state);
    for (uint64_t index = 0; index < state->len; index++) {
        uint8_t *entry = state->data + index * entry_size;
        if (state->key_kind == YX_DICT_SLOT_STRING) {
            YxString key;
            memcpy(&key, entry, sizeof key);
            __yx_rt_release((void *)key.ptr);
        }
        if (state->value_kind == YX_DICT_SLOT_STRING) {
            YxString value;
            memcpy(&value, entry + key_size, sizeof value);
            __yx_rt_release((void *)value.ptr);
        }
    }
    free(state->data);
    state->data = NULL;
    state->len = 0;
    state->cap = 0;
}

// ── C ABI FFI 隔离编组辅助（Phase 4 / RFC-026 §3.2 & §3.4）───────────────────
//
// String 入参：分配调用期临时 NUL 结尾副本供 C 只读，绝不交出 YaoXiang 托管对象指针；
// 调用返回后由发射层立即调用 `__yx_rt_cstr_release` 回收。
char *__yx_rt_cstr_acquire(const uint8_t *ptr, uint64_t len) {
    if (len == UINT64_MAX) {
        fputs("error: FFI C string length overflows\n", stderr);
        exit(1);
    }
    char *buf = (char *)malloc((size_t)(len + 1));
    if (buf == NULL) {
        fputs("error: out of memory while marshalling FFI C string\n", stderr);
        exit(1);
    }
    if (len != 0 && ptr != NULL) {
        memcpy(buf, ptr, (size_t)len);
    }
    buf[len] = '\0';
    return buf;
}

void __yx_rt_cstr_release(char *cstr) {
    free(cstr);
}

// String 返参：对 C 返回的 `const char *` 执行 `strlen + memcpy`，构造成 YaoXiang 拥有的
// 托管字符串对象（原 C 指针不释放、不长期持有）。当前 ABI 没有可空 String；按 RFC-026 §4.5，
// 非可空返回遇到 `NULL` 必须明确失败，不能静默折叠成空串。
void *__yx_rt_str_from_cstr(const char *cstr, uint64_t *out_len) {
    yx_rc_trace();
    if (cstr == NULL) {
        fputs("error: FFI C string return is NULL for a non-nullable String\n", stderr);
        exit(1);
    }
    const uint64_t length = (uint64_t)strlen(cstr);
    const uint64_t payload = length == 0 ? 1u : length;
    YxObjectHeader *header = malloc(sizeof(YxObjectHeader) + (size_t)payload);
    if (header == NULL) {
        fputs("error: out of memory while copying FFI C string return\n", stderr);
        exit(1);
    }
    header->refcount = 1;
    header->kind = YX_OBJECT_KIND_STRING;
    header->size = length;
    header->destroy = NULL;
    uint8_t *bytes = (uint8_t *)(header + 1);
    if (length != 0) {
        memcpy(bytes, cstr, (size_t)length);
    } else {
        bytes[0] = 0;
    }
    if (yx_rc_trace()) {
        yx_rc_allocs += 1;
        yx_rc_track(bytes);
    }
    if (out_len != NULL) {
        *out_len = length;
    }
    return bytes;
}

// ── LocalShared / Weak 非原子控制块（C2）────────────────────────────
//
// `weak` 含所有存活强句柄共同持有的一份隐式弱引用（初始为 1）：
// - `strong` 归零时调用 `destroy(payload)` 销毁载荷并毒化（YX_RC_TRACE），
//   随后释放隐式弱引用；若仍有外部 `Weak`，控制块继续存活以便 `upgrade` 返回 NULL。
// - `weak` 归零时真正 `free(block)` 并记入 `yx_rc_frees`。
typedef struct {
    uint64_t strong;
    uint64_t weak;
    uint64_t size;
    YxEnvDestroy destroy;
} YxLocalSharedBlock;

_Static_assert(
    sizeof(YxLocalSharedBlock) == 32,
    "the LocalShared control block must keep the payload 16-byte aligned"
);

static YxLocalSharedBlock *yx_local_shared_block(void *payload) {
    return ((YxLocalSharedBlock *)payload) - 1;
}

void __yx_rt_local_shared_destroy_string(void *payload) {
    if (payload == NULL) {
        return;
    }
    void **slot = (void **)payload;
    if (*slot != NULL) {
        __yx_rt_release(*slot);
    }
}

void *__yx_rt_local_shared_new(uint64_t size, YxEnvDestroy destroy) {
    yx_rc_trace();
    const uint64_t alloc_payload = size == 0 ? 1u : size;
    YxLocalSharedBlock *block =
        malloc(sizeof(YxLocalSharedBlock) + (size_t)alloc_payload);
    if (block == NULL) {
        fputs("error: out of memory while allocating LocalShared\n", stderr);
        exit(1);
    }
    block->strong = 1;
    block->weak = 1;
    block->size = size;
    block->destroy = destroy;
    void *payload = (void *)(block + 1);
    memset(payload, 0, (size_t)alloc_payload);
    if (yx_rc_trace()) {
        yx_rc_allocs += 1;
        yx_rc_track(payload);
    }
    return payload;
}

void __yx_rt_local_weak_drop(void *payload) {
    if (payload == NULL) {
        return;
    }
    YxLocalSharedBlock *block = yx_local_shared_block(payload);
    if (yx_rc_trace() && (!yx_rc_tracked(payload) || block->weak == 0)) {
        yx_rc_fatal("weak drop of a released LocalShared control block", payload);
    }
    block->weak -= 1;
    if (block->weak != 0) {
        return;
    }
    if (yx_rc_trace()) {
        yx_rc_frees += 1;
        yx_rc_untrack(payload);
    }
    free(block);
}

void *__yx_rt_local_shared_dup(void *payload) {
    if (payload == NULL) {
        return NULL;
    }
    YxLocalSharedBlock *block = yx_local_shared_block(payload);
    if (yx_rc_trace() && (!yx_rc_tracked(payload) || block->strong == 0)) {
        yx_rc_fatal("dup of a destroyed LocalShared", payload);
    }
    block->strong += 1;
    return payload;
}

void __yx_rt_local_shared_drop(void *payload) {
    if (payload == NULL) {
        return;
    }
    YxLocalSharedBlock *block = yx_local_shared_block(payload);
    if (yx_rc_trace() && (!yx_rc_tracked(payload) || block->strong == 0)) {
        yx_rc_fatal("drop of a destroyed LocalShared (double drop)", payload);
    }
    block->strong -= 1;
    if (block->strong != 0) {
        return;
    }
    if (block->destroy != NULL) {
        block->destroy(payload);
    }
    if (yx_rc_trace() && block->size > 0) {
        memset(payload, YX_RC_POISON, (size_t)block->size);
    }
    __yx_rt_local_weak_drop(payload);
}

void *__yx_rt_local_shared_downgrade(void *payload) {
    if (payload == NULL) {
        return NULL;
    }
    YxLocalSharedBlock *block = yx_local_shared_block(payload);
    if (yx_rc_trace() && (!yx_rc_tracked(payload) || block->strong == 0)) {
        yx_rc_fatal("downgrade of a destroyed LocalShared", payload);
    }
    block->weak += 1;
    return payload;
}

void *__yx_rt_local_weak_dup(void *payload) {
    if (payload == NULL) {
        return NULL;
    }
    YxLocalSharedBlock *block = yx_local_shared_block(payload);
    if (yx_rc_trace() && (!yx_rc_tracked(payload) || block->weak == 0)) {
        yx_rc_fatal("dup of a released LocalWeak control block", payload);
    }
    block->weak += 1;
    return payload;
}

void *__yx_rt_local_weak_upgrade(void *payload) {
    if (payload == NULL) {
        return NULL;
    }
    YxLocalSharedBlock *block = yx_local_shared_block(payload);
    if (yx_rc_trace() && (!yx_rc_tracked(payload) || block->weak == 0)) {
        yx_rc_fatal("upgrade of a released LocalWeak control block", payload);
    }
    if (block->strong == 0) {
        return NULL;
    }
    block->strong += 1;
    return payload;
}

