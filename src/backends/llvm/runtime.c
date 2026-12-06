// AOT-1 最小原生运行时。此文件在每次原生构建时由系统 C 编译器编译，
// 最终产物只引用这里导出的 C ABI 与目标系统 C 基础库，不引用 Rust/VM/LLVM。
#include <inttypes.h>
#include <math.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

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

int64_t __yx_rt_add_i64(int64_t lhs, int64_t rhs, YX_LOCATION_ARGS) {
    int64_t result;
    if (__builtin_add_overflow(lhs, rhs, &result)) {
        yx_overflow(YX_LOCATION);
    }
    return result;
}

int64_t __yx_rt_sub_i64(int64_t lhs, int64_t rhs, YX_LOCATION_ARGS) {
    int64_t result;
    if (__builtin_sub_overflow(lhs, rhs, &result)) {
        yx_overflow(YX_LOCATION);
    }
    return result;
}

int64_t __yx_rt_mul_i64(int64_t lhs, int64_t rhs, YX_LOCATION_ARGS) {
    int64_t result;
    if (__builtin_mul_overflow(lhs, rhs, &result)) {
        yx_overflow(YX_LOCATION);
    }
    return result;
}

int64_t __yx_rt_neg_i64(int64_t value, YX_LOCATION_ARGS) {
    int64_t result;
    if (__builtin_sub_overflow((int64_t)0, value, &result)) {
        yx_overflow(YX_LOCATION);
    }
    return result;
}

int64_t __yx_rt_div_i64(int64_t lhs, int64_t rhs, YX_LOCATION_ARGS) {
    if (rhs == 0) {
        yx_division_by_zero(YX_LOCATION);
    }
    if (lhs == INT64_MIN && rhs == -1) {
        yx_overflow(YX_LOCATION);
    }
    return lhs / rhs;
}

int64_t __yx_rt_mod_i64(int64_t lhs, int64_t rhs, YX_LOCATION_ARGS) {
    if (rhs == 0) {
        yx_division_by_zero(YX_LOCATION);
    }
    if (lhs == INT64_MIN && rhs == -1) {
        yx_overflow(YX_LOCATION);
    }
    int64_t result = lhs % rhs;
    if (result != 0 && ((result < 0) != (rhs < 0))) {
        result += rhs;
    }
    return result;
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
    const int written = snprintf(buffer, sizeof buffer, "%" PRId64, value);
    if (written > 0) {
        fwrite(buffer, 1, (size_t)written, stdout);
    }
    if (newline != 0) {
        fputc('\n', stdout);
    }
}

void __yx_rt_print_bool(int64_t value, int64_t newline) {
    const char *text = value != 0 ? "true" : "false";
    fwrite(text, 1, value != 0 ? 4u : 5u, stdout);
    if (newline != 0) {
        fputc('\n', stdout);
    }
}

void __yx_rt_print_str(const char *ptr, uint64_t len, int64_t newline) {
    if (len != 0) {
        fwrite(ptr, 1, (size_t)len, stdout);
    }
    if (newline != 0) {
        fputc('\n', stdout);
    }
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
// **析构槽（S3.4 / S4.1）**：闭包环境的字符串字段是环境对象持有的引用，容器
// 的元素区同理是容器对象持有的引用，回收时必须逐个 release。析构函数由发射层
// 按 env 布局生成（经 `__yx_rt_env_alloc` 的第二参数登记）、或由运行时按
// `Vec(String)` 的元素布局提供（经 `__yx_rt_vec_alloc` 的第三参数登记）；
// owned 字符串与字面量恒为 NULL。release 只在 ENV / VEC 计数**归零**时、在
// 毒化与 free **之前**调用它——析构要读载荷里的字段，毒化会把字段刷成 0xDD。
// 无可释放字段的对象登记 NULL，析构入口对 NULL 空转。
//
// **登记边界**：本运行时分配三种托管对象——闭包环境、owned 字符串与容器
// （Vec）——它们共用同一套头。字符串字面量也带同一套头（放在只读段里，计数
// 为哨兵，永不释放），因此 `{ ptr, len }` 的读路径对「字面量 / owned」完全
// 一致。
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
// 字面量对象在只读段里：计数写成哨兵，retain/release 必须在**任何写之前**
// 短路返回——往 .rodata 写字节是进程崩溃，不是可恢复错误。
#define YX_RC_IMMORTAL UINT64_MAX
#define YX_RC_POISON 0xDDu

// 头占 4 个 u64：载荷因此保持 16 字节对齐（malloc 的对齐保证）。
_Static_assert(
    sizeof(YxObjectHeader) == 32,
    "the object header must keep the payload 16-byte aligned"
);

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
    fprintf(stderr, "yx-rc: %s (object=%p)\n", message, object);
    fflush(stderr);
    exit(1);
}

static void yx_rc_report(void) {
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
        if (enabled) {
            atexit(yx_rc_report);
        }
    }
    return yx_rc_trace_state == 1;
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
    // 析构先于毒化与 free（S3.4 / S4.1）：环境析构读载荷里的字符串字段、容器
    // 析构逐元素 release，毒化会把载荷刷成 0xDD；析构期间对象自身仍然有效。
    // 无字段可释放的布局（无字符串字段的环境、标量元素容器、owned 字符串与
    // 字面量）登记 NULL，这里空转——「没有字段要 release」与「没有析构」是
    // 同一种形态。
    if ((header->kind == YX_OBJECT_KIND_ENV || header->kind == YX_OBJECT_KIND_VEC) &&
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

void *__yx_rt_str_concat(
    const uint8_t *lhs,
    uint64_t lhs_len,
    const uint8_t *rhs,
    uint64_t rhs_len
) {
    yx_rc_trace();
    if (lhs_len > UINT64_MAX - rhs_len) {
        fputs("error: string concatenation length overflows\n", stderr);
        exit(1);
    }
    const uint64_t length = lhs_len + rhs_len;
    const uint64_t payload = length == 0 ? 1 : length;
    YxObjectHeader *header = malloc(sizeof(YxObjectHeader) + (size_t)payload);
    if (header == NULL) {
        fputs("error: out of memory while concatenating strings\n", stderr);
        exit(1);
    }
    header->refcount = 1;
    header->kind = YX_OBJECT_KIND_STRING;
    header->size = length;
    header->destroy = NULL;
    uint8_t *bytes = (uint8_t *)(header + 1);
    if (lhs_len != 0) {
        memcpy(bytes, lhs, (size_t)lhs_len);
    }
    if (rhs_len != 0) {
        memcpy(bytes + lhs_len, rhs, (size_t)rhs_len);
    }
    if (yx_rc_trace()) {
        yx_rc_allocs += 1;
        yx_rc_track(bytes);
    }
    return bytes;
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

