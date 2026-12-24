/* The Flowt runtime: output, text, lists, and stopping.
 *
 * The compiler builds this file into every program, with the same clang. The
 * functions here are called from compiler/llvm.flowt, which must agree with them on
 * names, arguments and the layout of Text and List.
 *
 * Only the parts under "The system" need an operating system. Everything that
 * stops a program goes through flowt_stop.
 */

#include <stdbool.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <unistd.h>

#if defined(__unix__) || defined(__APPLE__)
#include <sys/resource.h>
#endif

typedef struct {
    const char *letters;
    int64_t length;
    /* How many bytes of its own it has. LETTERS_IN_PROGRAM means that they are
     * part of the program, and never go. LETTERS_IN_TEXT means that they are
     * part of another text, which is why a copy needs its own. */
    int64_t room;
} Text;

enum { LETTERS_IN_PROGRAM = 0, LETTERS_IN_TEXT = -1 };

typedef struct {
    void *items;
    int64_t count;
    /* For how many items it has memory, or 0 when there is none to free. Taking out the
     * first item of a long list only moves `items`. Then this is below zero, and right
     * before the items is where the memory starts. */
    int64_t room;
} List;

/* What the compiler writes for items that are more than plain numbers. */
typedef int64_t HashItem(const void *item);
typedef void CopyItem(void *to, const void *from);
typedef void FreeItem(void *item);
typedef bool EqualItems(const void *a, const void *b);
typedef void ShowItem(Text *text, const void *item);

/* Written by the compiler. */
void flowt_main(void);
extern const char flowt_memory_message[];
extern const int64_t flowt_memory_message_length;
extern const char flowt_output_message[];
extern const int64_t flowt_output_message_length;
extern const char flowt_nested_message[];
extern const int64_t flowt_nested_message_length;

/* The system */

/* Programs with parallel loops, and those with functions that C can call on
 * its threads, have some of what is below once for each thread. The others
 * don't pay for that. */
#if defined(FLOWT_PARALLEL) || defined(FLOWT_GIVES_FUNCTIONS)
#define EACH_THREAD _Thread_local
#else
#define EACH_THREAD
#endif
#ifdef FLOWT_PARALLEL
#include <pthread.h>
#include <unistd.h>

/* What the rounds of a parallel loop print, until it is their turn. */
typedef struct {
    char *letters;
    int64_t length;
    int64_t room;
} Output;

static EACH_THREAD Output *output;
/* Whether the lines are shown right away instead, one at a time. */
static EACH_THREAD bool shows_lines;
static EACH_THREAD bool in_loop;
#endif

#ifdef FLOWT_PARALLEL
/* Several rounds of a parallel loop can stop. This waits for the rounds before this one,
 * and then says whether none of them did, so that it is always the same one. */
static bool is_first_to_stop(void);
#ifdef FLOWT_GUARDED
/* Whether the round itself stops, and not only something that it does. */
static bool leaves_a_loop(void);
#endif
#endif

#ifdef FLOWT_GUARDED
/* Web sites go on when one of their answers stops. So everything that an answer
 * takes from the memory is written down, and goes back if it stops. */
#if defined(__has_feature)
#if __has_feature(thread_sanitizer) && defined(__x86_64__)
/* The checker for threads knows only the setjmp of older systems. */
#define BUILT_IN_JUMP
#endif
#endif
#ifdef BUILT_IN_JUMP
typedef void *WayOut[5];
#define REMEMBER(way) __builtin_setjmp(way)
#define GO_BACK(way) __builtin_longjmp(way, 1)
#else
#include <setjmp.h>
typedef jmp_buf WayOut;
/* The plain ones also keep what the system knows about signals on a Mac. That belongs to
 * the thread, and not to a place in the program. */
#define REMEMBER(way) _setjmp(way)
#define GO_BACK(way) _longjmp(way, 1)
#endif

/* A hash table of pieces of memory, with 0 where there is none. */
typedef struct {
    uintptr_t *pieces;
    size_t count;
    size_t room; /* a power of two, or 0 */
} Pieces;

/* Where to go on, or NULL if stopping ends the program. */
static _Thread_local WayOut *way_out;
static _Thread_local Pieces taken;
/* What the program is busy with, for whoever reads the error. */
static _Thread_local const char *busy_with;
/* How many functions in C it is inside of. Those can't be left halfway. */
static _Thread_local int inside_c;

void flowt_c_enter(void) {
    inside_c++;
}

void flowt_c_leave(void) {
    inside_c--;
}

static size_t home_of(const Pieces *in, uintptr_t piece) {
    return (size_t)((piece * UINT64_C(0x9E3779B97F4A7C15)) >> 32) & (in->room - 1);
}

/* The place that has this piece, or the empty one where it could go. */
static size_t place_of(const Pieces *in, uintptr_t piece) {
    size_t at = home_of(in, piece);
    while (in->pieces[at] != 0 && in->pieces[at] != piece) {
        at = (at + 1) & (in->room - 1);
    }
    return at;
}

/* Returns false if there is no memory to write it down in. */
static bool write_down(Pieces *in, uintptr_t piece) {
    if (in->count * 2 >= in->room) {
        Pieces larger = {.count = in->count, .room = in->room == 0 ? 64 : in->room * 2};
        larger.pieces = calloc(larger.room, sizeof *larger.pieces);
        if (larger.pieces == NULL) {
            return false;
        }
        for (size_t at = 0; at < in->room; at++) {
            if (in->pieces[at] != 0) {
                larger.pieces[place_of(&larger, in->pieces[at])] = in->pieces[at];
            }
        }
        free(in->pieces);
        *in = larger;
    }
    in->pieces[place_of(in, piece)] = piece;
    in->count++;
    return true;
}

static void cross_out(Pieces *in, uintptr_t piece) {
    if (in->room == 0) {
        return;
    }
    size_t hole = place_of(in, piece);
    if (in->pieces[hole] == 0) {
        return;
    }
    /* What comes after it moves up, unless that is before its own place. */
    for (size_t at = hole;;) {
        at = (at + 1) & (in->room - 1);
        if (in->pieces[at] == 0) {
            break;
        }
        size_t home = home_of(in, in->pieces[at]);
        if (((at - home) & (in->room - 1)) >= ((at - hole) & (in->room - 1))) {
            in->pieces[hole] = in->pieces[at];
            hole = at;
        }
    }
    in->pieces[hole] = 0;
    in->count--;
}

/* Forgets all pieces. They go back too if they are not `kept`. */
static void clear(Pieces *in, bool kept) {
    for (size_t at = 0; !kept && at < in->room; at++) {
        free((void *)in->pieces[at]);
    }
    free(in->pieces);
    *in = (Pieces){0};
}

/* Shows why it stopped, and leaves what the thread was doing. */
static _Noreturn void give_up(const char *message, int64_t length) {
#ifdef FLOWT_PARALLEL
    if (leaves_a_loop() && !is_first_to_stop()) {
        GO_BACK(*way_out);
    }
    if (output != NULL && output->length > 0) {
        fwrite(output->letters, 1, (size_t)output->length, stdout);
        output->length = 0;
    }
#endif
    fflush(stdout);
    flockfile(stderr);
    fwrite(message, 1, (size_t)length, stderr);
    /* The messages for tools are JSON, and stay that. */
    if (message[0] != '{') {
        fprintf(stderr,
                "This happened while answering \"%s\". That visitor got an error page, and the "
                "site goes on.\n",
                busy_with);
    }
    funlockfile(stderr);
    GO_BACK(*way_out);
}
#endif

_Noreturn void flowt_stop(const char *message, int64_t length) {
#ifdef FLOWT_GUARDED
    if (way_out != NULL && inside_c == 0) {
        give_up(message, length);
    }
#endif
#ifdef FLOWT_PARALLEL
    if (!is_first_to_stop()) {
        /* The thread of that round ends the program. */
        for (;;) {
            pause();
        }
    }
    /* The first thread that stops the program does it for all of them. */
    static pthread_mutex_t stopping = PTHREAD_MUTEX_INITIALIZER;
    static EACH_THREAD bool is_stopping;
    if (!is_stopping) {
        is_stopping = true;
        pthread_mutex_lock(&stopping);
    }
    if (output != NULL && output->length > 0) {
        fwrite(output->letters, 1, (size_t)output->length, stdout);
    }
#endif
    fflush(stdout);
    fwrite(message, 1, (size_t)length, stderr);
#ifdef FLOWT_PARALLEL
    if (in_loop) {
        /* The other threads are still working. */
        _exit(2);
    }
#endif
    exit(2);
}

static void write_out(const char *letters, int64_t length) {
#ifdef FLOWT_PARALLEL
    if (output != NULL) {
        if (length > output->room - output->length) {
            int64_t room = output->length + length;
            room = room < output->room * 2 ? output->room * 2 : room;
            char *larger = realloc(output->letters, (size_t)room);
            if (larger == NULL) {
                flowt_stop(flowt_memory_message, flowt_memory_message_length);
            }
            output->letters = larger;
            output->room = room;
        }
        if (length > 0) {
            memcpy(output->letters + output->length, letters, (size_t)length);
        }
        output->length += length;
        return;
    }
#endif
    if (fwrite(letters, 1, (size_t)length, stdout) != (size_t)length) {
        flowt_stop(flowt_output_message, flowt_output_message_length);
    }
}

static char *resize(char *memory, int64_t size) {
    char *resized = NULL;
#ifdef FLOWT_GUARDED
    uintptr_t before = (uintptr_t)memory;
#endif
    if ((uint64_t)size <= SIZE_MAX) {
        resized = realloc(memory, (size_t)size);
    }
    if (resized == NULL) {
        flowt_stop(flowt_memory_message, flowt_memory_message_length);
    }
#ifdef FLOWT_GUARDED
    if (way_out != NULL) {
        cross_out(&taken, before);
        if (!write_down(&taken, (uintptr_t)resized)) {
            free(resized);
            flowt_stop(flowt_memory_message, flowt_memory_message_length);
        }
    }
#endif
    return resized;
}

/* Gives back what `resize` gave. */
static void release(void *memory) {
#ifdef FLOWT_GUARDED
    if (way_out != NULL) {
        cross_out(&taken, (uintptr_t)memory);
    }
#endif
    free(memory);
}

/* Functions that call themselves compare their position on the stack with this
 * and stop before it is full. The stack grows down. On a thread that C made it
 * is NULL, because nothing says how large that one's stack is. */
EACH_THREAD char *flowt_stack_limit;

enum {
    USUAL_STACK = 1 << 20,
    LARGEST_STACK = 1 << 30,
    /* Room for the runtime, and for functions that don't check. */
    STACK_RESERVE = 256 << 10,
};

#ifndef FLOWT_LIBRARY
static void find_stack_limit(char **arguments) {
    size_t size = USUAL_STACK;
    char *top = __builtin_frame_address(0);
#if defined(__unix__) || defined(__APPLE__)
    struct rlimit limit;
    if (getrlimit(RLIMIT_STACK, &limit) == 0) {
        size = limit.rlim_cur < LARGEST_STACK ? (size_t)limit.rlim_cur : LARGEST_STACK;
    }
    /* The arguments and the environment are on the stack too, one after the
     * other, and count towards its size. */
    for (int lists = 0; lists < 2; arguments++) {
        if (*arguments == NULL) {
            lists++;
        } else if (*arguments > top) {
            top = *arguments + strlen(*arguments);
        }
    }
#else
    (void)arguments;
#endif
    size_t reserve = size / 4 < STACK_RESERVE ? size / 4 : STACK_RESERVE;
    flowt_stack_limit = top - size + reserve;
}
#endif

/* What the program was started with, for the library. */
int flowt_argument_count;
char **flowt_arguments_given;

#ifdef FLOWT_LIBRARY
/* For a C program. The constants get their values before anything can use them.
 * There is no limit for the stack, because C can call from any thread. */
__attribute__((constructor)) static void start_library(void) {
    flowt_main();
}
#else
/* "flowt run" builds a program into a temporary folder and becomes it. So the
 * program is the one that cleans up: it deletes its own file and that folder,
 * and nothing else. It goes on without them. */
static void leave_no_traces(const char *program) {
    const char *folder = getenv("FLOWT_RUN_FOLDER");
    if (folder == NULL) {
        return;
    }
    /* The name of that folder has the number of the process that made it, and
     * this is still the same one. */
    char start[48];
    snprintf(start, sizeof start, "/flowt-%lld-", (long long)getpid());
    size_t length = strlen(folder);
    const char *name = strrchr(folder, '/');
    if (name != NULL && strncmp(name, start, strlen(start)) == 0 &&
        strncmp(program, folder, length) == 0 && program[length] == '/' &&
        strchr(program + length + 1, '/') == NULL && unlink(program) == 0) {
        rmdir(folder);
    }
    /* Programs that this one starts have nothing to do with it. */
    unsetenv("FLOWT_RUN_FOLDER");
}

/* "flowt run" says where the code of the program is, because the program itself
 * is in a temporary folder. That isn't so for programs that this one starts. */
char *flowt_folder_of_code;

static void find_code(void) {
    const char *folder = getenv("FLOWT_PROGRAM_FOLDER");
    if (folder != NULL && *folder != '\0') {
        flowt_folder_of_code = strdup(folder);
        unsetenv("FLOWT_PROGRAM_FOLDER");
    }
}

int main(int count, char **arguments) {
    flowt_argument_count = count;
    flowt_arguments_given = arguments;
    find_code();
    if (count > 0) {
        leave_no_traces(arguments[0]);
    }
    find_stack_limit(arguments);
    flowt_main();
    if (fflush(stdout) != 0) {
        flowt_stop(flowt_output_message, flowt_output_message_length);
    }
    return 0;
}
#endif

/* Whole numbers */

enum { WHOLE_ROOM = 20 };

/* Writes the digits at the end of `room` and returns where they start. A value
 * without a sign can be too large for int64_t. */
static char *whole_digits(int64_t value, bool has_sign, char room[WHOLE_ROOM]) {
    bool negative = has_sign && value < 0;
    uint64_t rest = negative ? 0 - (uint64_t)value : (uint64_t)value;
    char *at = room + WHOLE_ROOM;
    do {
        *--at = (char)('0' + rest % 10);
        rest /= 10;
    } while (rest != 0);
    if (negative) {
        *--at = '-';
    }
    return at;
}

/* Decimal numbers
 *
 * A decimal prints as the shortest digits that read back as the same number.
 * Short ones take a quick path. The rest use exact arithmetic on large whole
 * numbers: Steele and White's method, as improved by Burger and Dybvig in
 * "Printing Floating-Point Numbers Quickly and Accurately" (1996).
 */

enum {
    BIG_PARTS = 40, /* 1280 bits; the largest value needed is under 1130 */
    MOST_DIGITS = 17,
    DECIMAL_ROOM = 32,
    ROUNDED_ROOM = 340, /* the largest has 309 digits before the point */
};

typedef struct {
    uint32_t parts[BIG_PARTS]; /* smallest first */
    int count;
} Big;

static void big_set(Big *big, uint64_t value) {
    big->count = 0;
    for (; value != 0; value >>= 32) {
        big->parts[big->count++] = (uint32_t)value;
    }
}

static void big_multiply(Big *big, uint32_t by) {
    uint64_t carry = 0;
    for (int i = 0; i < big->count; i++) {
        carry += (uint64_t)big->parts[i] * by;
        big->parts[i] = (uint32_t)carry;
        carry >>= 32;
    }
    if (carry != 0) {
        big->parts[big->count++] = (uint32_t)carry;
    }
}

static void big_multiply_power(Big *big, uint32_t base, int power) {
    for (; power > 0; power--) {
        big_multiply(big, base);
    }
}

static void big_shift(Big *big, int bits) {
    for (; bits >= 31; bits -= 31) {
        big_multiply(big, (uint32_t)1 << 31);
    }
    big_multiply(big, (uint32_t)1 << bits);
}

static int big_compare(const Big *a, const Big *b) {
    if (a->count != b->count) {
        return a->count < b->count ? -1 : 1;
    }
    for (int i = a->count - 1; i >= 0; i--) {
        if (a->parts[i] != b->parts[i]) {
            return a->parts[i] < b->parts[i] ? -1 : 1;
        }
    }
    return 0;
}

static void big_add(Big *a, const Big *b) {
    uint64_t carry = 0;
    for (int i = 0; i < b->count || carry != 0; i++) {
        if (i == a->count) {
            a->parts[a->count++] = 0;
        }
        carry += (uint64_t)a->parts[i] + (i < b->count ? b->parts[i] : 0);
        a->parts[i] = (uint32_t)carry;
        carry >>= 32;
    }
}

/* Needs a >= b. */
static void big_subtract(Big *a, const Big *b) {
    int64_t carry = 0;
    for (int i = 0; i < a->count; i++) {
        carry += (int64_t)a->parts[i] - (i < b->count ? b->parts[i] : 0);
        a->parts[i] = (uint32_t)carry;
        carry >>= 32;
    }
    while (a->count > 0 && a->parts[a->count - 1] == 0) {
        a->count--;
    }
}

/* Compares a + b with c. */
static int big_compare_sum(const Big *a, const Big *b, const Big *c) {
    Big sum = *a;
    big_add(&sum, b);
    return big_compare(&sum, c);
}

/* The digits d1 d2 d3... and `point` such that value = 0.d1d2d3... * 10^point.
 * The value is fraction * 2^exponent. `uneven` is for powers of two, where the
 * numbers below are half as far apart. Returns how many digits there are. */
static int exact_digits(uint64_t fraction, int exponent, int uneven, char *digits, int *point) {
    /* value = rest / scale. Anything closer to it than `below` or `above`
     * reads back as the same number. */
    Big rest, scale, below, above;
    bool even = (fraction & 1) == 0;

    big_set(&rest, fraction);
    big_set(&scale, 1);
    big_set(&below, 1);
    big_set(&above, 1);
    big_shift(&rest, 1 + uneven + (exponent > 0 ? exponent : 0));
    big_shift(&scale, 1 + uneven + (exponent < 0 ? -exponent : 0));
    big_shift(&below, exponent > 0 ? exponent : 0);
    big_shift(&above, uneven + (exponent > 0 ? exponent : 0));

    /* Estimate the power of ten from the power of two. The estimate is never
     * too high, and the loop raises it until it is right. */
    int bits = 64 - __builtin_clzll(fraction) + exponent;
    int power = (int)(((int64_t)(bits - 1) * 1233) >> 12);
    if (power >= 0) {
        big_multiply_power(&scale, 10, power);
    } else {
        big_multiply_power(&rest, 10, -power);
        big_multiply_power(&below, 10, -power);
        big_multiply_power(&above, 10, -power);
    }
    for (;;) {
        int compared = big_compare_sum(&rest, &above, &scale);
        if (compared < 0 || (compared == 0 && !even)) {
            break;
        }
        big_multiply(&scale, 10);
        power++;
    }
    *point = power;

    int count = 0;
    for (;;) {
        big_multiply(&rest, 10);
        big_multiply(&below, 10);
        big_multiply(&above, 10);
        int digit = 0;
        while (big_compare(&rest, &scale) >= 0) {
            big_subtract(&rest, &scale);
            digit++;
        }
        int low = big_compare(&rest, &below);
        int high = big_compare_sum(&rest, &above, &scale);
        bool can_end_here = low < 0 || (low == 0 && even);
        bool can_round_up = high > 0 || (high == 0 && even);
        if (can_end_here || can_round_up) {
            if (can_end_here && can_round_up) {
                /* Both read back, so take the closer one. */
                can_round_up = big_compare_sum(&rest, &rest, &scale) >= 0;
            }
            digits[count++] = (char)('0' + digit + can_round_up);
            return count;
        }
        digits[count++] = (char)('0' + digit);
    }
}

/* Finds up to 15 digits by trying 0, 1, 2... places after the point. A whole
 * number below 2^53 divided by a power of ten up to 10^22 is rounded the same
 * way reading is, so if the division gives the value back, reading will too.
 * Different decimals of 15 digits never read as the same number, so the first
 * one found is the shortest. Returns 0 if there is none. */
static int quick_digits(double value, char *digits, int *point) {
    if (value < 1e-5 || value >= 1e15) {
        return 0;
    }
    double power = 1;
    for (int places = 0; places <= 19; places++, power *= 10) {
        double scaled = value * power;
        if (scaled >= 1e15) {
            return 0;
        }
        int64_t whole = (int64_t)(scaled + 0.5);
        if (whole != 0 && (double)whole / power == value) {
            char room[WHOLE_ROOM];
            char *start = whole_digits(whole, true, room);
            int count = (int)(room + WHOLE_ROOM - start);
            memcpy(digits, start, (size_t)count);
            *point = count - places;
            while (digits[count - 1] == '0') {
                count--;
            }
            return count;
        }
    }
    return 0;
}

/* The shortest digits of a number above zero, as in exact_digits. A small one
 * is a Float32, which needs fewer digits to read back as itself. */
static int shortest_digits(double value, bool small, char *digits, int *point) {
    int count = small ? 0 : quick_digits(value, digits, point);
    if (count != 0) {
        return count;
    }
    uint64_t bits;
    int fraction_bits;
    int exponent;
    if (small) {
        float exact = (float)value;
        uint32_t small_bits;
        memcpy(&small_bits, &exact, sizeof small_bits);
        bits = small_bits;
        fraction_bits = 23;
        exponent = (int)(bits >> 23);
    } else {
        memcpy(&bits, &value, sizeof bits);
        fraction_bits = 52;
        exponent = (int)(bits >> 52);
    }
    int lowest = small ? -149 : -1074;
    uint64_t one = (uint64_t)1 << fraction_bits;
    uint64_t fraction = bits & (one - 1);
    if (exponent == 0) {
        return exact_digits(fraction, lowest, 0, digits, point);
    }
    int uneven = fraction == 0 && exponent > 1;
    return exact_digits(fraction | one, exponent - 1 + lowest, uneven, digits, point);
}

/* Writes the values that have no digits. Returns 0 for all others. */
static int write_special(double value, char *out) {
    const char *word = value != value          ? "nan"
                       : value == __builtin_inf()  ? "infinity"
                       : value == -__builtin_inf() ? "-infinity"
                                                   : "";
    size_t length = strlen(word);
    memcpy(out, word, length);
    return (int)length;
}

/* Writes `value` the way Flowt prints it and returns the length. */
static int write_decimal(double value, bool small, char out[DECIMAL_ROOM]) {
    int special = write_special(value, out);
    if (special != 0) {
        return special;
    }
    char *at = out;
    if (__builtin_signbit(value)) {
        *at++ = '-';
        value = -value;
    }
    if (value == 0) {
        memcpy(at, "0.0", 3);
        return (int)(at + 3 - out);
    }

    char digits[MOST_DIGITS + 1];
    int point;
    int count = shortest_digits(value, small, digits, &point);

    int power = 0;
    if (point < -4 || point > 16) {
        power = point - 1;
        point = 1;
    }
    if (point <= 0) {
        *at++ = '0';
        *at++ = '.';
        for (int i = point; i < 0; i++) {
            *at++ = '0';
        }
    }
    int places = count > point ? count : point;
    for (int i = 0; i < places; i++) {
        *at++ = i < count ? digits[i] : '0';
        if (i + 1 == point) {
            *at++ = '.';
        }
    }
    if (point >= count) {
        *at++ = '0';
    }
    if (power != 0) {
        *at++ = 'e';
        char room[WHOLE_ROOM];
        char *start = whole_digits(power, true, room);
        size_t length = (size_t)(room + WHOLE_ROOM - start);
        memcpy(at, start, length);
        at += length;
    }
    return (int)(at - out);
}

/* Writes `value` with exactly `places` digits after the point. It rounds the
 * digits Flowt would print, so what people see is what gets rounded: 1.005
 * becomes 1.01, although the stored number is a little less than 1.005. */
static int write_rounded(double value, bool small, int places, char out[ROUNDED_ROOM]) {
    int special = write_special(value, out);
    if (special != 0) {
        return special;
    }
    char digits[MOST_DIGITS + 1];
    int point = 0;
    int count = 0;
    bool negative = value < 0;
    if (value != 0) {
        count = shortest_digits(negative ? -value : value, small, digits, &point);
    }

    int keep = point + places;
    if (keep < 0) {
        count = 0;
    } else if (keep < count) {
        bool up = digits[keep] >= '5';
        count = keep;
        while (up && count > 0 && digits[count - 1] == '9') {
            count--;
        }
        if (up && count > 0) {
            digits[count - 1]++;
        } else if (up) {
            digits[count++] = '1';
            point++;
        }
    }

    char *at = out;
    if (negative && count > 0) {
        *at++ = '-';
    }
    if (point <= 0 || count == 0) {
        *at++ = '0';
    } else {
        for (int i = 0; i < point; i++) {
            *at++ = i < count ? digits[i] : '0';
        }
    }
    if (places > 0) {
        *at++ = '.';
    }
    for (int i = point; i < point + places; i++) {
        *at++ = i >= 0 && i < count ? digits[i] : '0';
    }
    return (int)(at - out);
}

/* Output */

void flowt_print_letters(const char *letters, int64_t length) {
    write_out(letters, length);
}

void flowt_print_text(const Text *text) {
    write_out(text->letters, text->length);
}

void flowt_print_whole(int64_t value, bool has_sign) {
    char room[WHOLE_ROOM];
    char *start = whole_digits(value, has_sign, room);
    write_out(start, room + WHOLE_ROOM - start);
}

void flowt_print_decimal(double value, bool small) {
    char out[DECIMAL_ROOM];
    write_out(out, write_decimal(value, small, out));
}

void flowt_print_rounded(double value, bool small, int64_t places) {
    char out[ROUNDED_ROOM];
    write_out(out, write_rounded(value, small, (int)places, out));
}

void flowt_print_bool(bool value) {
    write_out(value ? "true" : "false", value ? 4 : 5);
}

void flowt_print_end(void) {
    write_out("\n", 1);
#ifdef FLOWT_PARALLEL
    if (output != NULL && shows_lines) {
        Output line = *output;
        output->length = 0;
        fwrite(line.letters, 1, (size_t)line.length, stdout);
        fflush(stdout);
    }
#endif
}

/* Text */

void flowt_text_start(Text *text) {
    *text = (Text){"", 0, 0};
}

void flowt_text_add_letters(Text *text, const char *letters, int64_t length) {
    if (length == 0) {
        return;
    }
    if (length > INT64_MAX / 4 - text->length) {
        flowt_stop(flowt_memory_message, flowt_memory_message_length);
    }
    int64_t needed = text->length + length;
    char *memory = (char *)text->letters;
    if (needed > text->room) {
        bool is_own = text->room > 0;
        int64_t room = text->room * 2 > needed ? text->room * 2 : needed;
        memory = resize(is_own ? memory : NULL, room);
        if (!is_own) {
            memcpy(memory, text->letters, (size_t)text->length);
        }
        text->letters = memory;
        text->room = room;
    }
    memcpy(memory + text->length, letters, (size_t)length);
    text->length = needed;
}

void flowt_text_add_text(Text *text, const Text *added) {
    flowt_text_add_letters(text, added->letters, added->length);
}

void flowt_text_add_whole(Text *text, int64_t value, bool has_sign) {
    char room[WHOLE_ROOM];
    char *start = whole_digits(value, has_sign, room);
    flowt_text_add_letters(text, start, room + WHOLE_ROOM - start);
}

void flowt_text_add_decimal(Text *text, double value, bool small) {
    char out[DECIMAL_ROOM];
    flowt_text_add_letters(text, out, write_decimal(value, small, out));
}

void flowt_text_add_rounded(Text *text, double value, bool small, int64_t places) {
    char out[ROUNDED_ROOM];
    flowt_text_add_letters(text, out, write_rounded(value, small, (int)places, out));
}

void flowt_text_add_bool(Text *text, bool value) {
    flowt_text_add_letters(text, value ? "true" : "false", value ? 4 : 5);
}

void flowt_text_copy(Text *to, const Text *from) {
    if (from->room == LETTERS_IN_PROGRAM) {
        *to = *from;
        return;
    }
    flowt_text_start(to);
    flowt_text_add_text(to, from);
}

void flowt_text_free(Text *text) {
    if (text->room > 0) {
        release((char *)text->letters);
    }
}

bool flowt_text_equal(const Text *a, const Text *b) {
    return a->length == b->length &&
           memcmp(a->letters, b->letters, (size_t)a->length) == 0;
}

/* UTF-8 keeps the order of the letters' numbers. */
int64_t flowt_text_order(const Text *a, const Text *b) {
    int64_t shorter = a->length < b->length ? a->length : b->length;
    int order = memcmp(a->letters, b->letters, (size_t)shorter);
    return order != 0 ? order : (a->length > b->length) - (a->length < b->length);
}

/* How many bytes the letter that starts with this one takes. */
static int64_t letter_size(char first) {
    unsigned char byte = (unsigned char)first;
    return byte < 0x80 ? 1 : byte < 0xE0 ? 2 : byte < 0xF0 ? 3 : 4;
}

/* Finds the letter at `at` and moves on. It borrows from the text. */
bool flowt_text_next(const Text *text, int64_t *at, Text *letter) {
    if (*at >= text->length) {
        return false;
    }
    const char *letters = text->letters + *at;
    int64_t size = letter_size(*letters);
    int64_t room = text->room == LETTERS_IN_PROGRAM ? LETTERS_IN_PROGRAM : LETTERS_IN_TEXT;
    *letter = (Text){letters, size, room};
    *at += size;
    return true;
}

/* Where `wanted` first is in the text from `start` on, or -1. */
static int64_t find_letters(const Text *text, const Text *wanted, int64_t start) {
    if (wanted->length == 0) {
        return start;
    }
    const char *at = text->letters + start;
    /* The last place where it could start. */
    const char *last = text->letters + text->length - wanted->length;
    while (at <= last) {
        at = memchr(at, wanted->letters[0], (size_t)(last - at + 1));
        if (at == NULL) {
            break;
        }
        if (memcmp(at, wanted->letters, (size_t)wanted->length) == 0) {
            return at - text->letters;
        }
        at++;
    }
    return -1;
}

bool flowt_text_has(const Text *text, const Text *wanted) {
    return find_letters(text, wanted, 0) >= 0;
}

/* Adds a text the way it is written in code, with its quotes. */
void flowt_text_show(Text *text, const Text *shown) {
    flowt_text_add_letters(text, "\"", 1);
    int64_t start = 0;
    for (int64_t at = 0; at < shown->length; at++) {
        const char *written;
        switch (shown->letters[at]) {
        case '\n': written = "\\n"; break;
        case '\t': written = "\\t"; break;
        case '"': written = "\\\""; break;
        case '\\': written = "\\\\"; break;
        case '{': written = "{{"; break;
        case '}': written = "}}"; break;
        default: continue;
        }
        flowt_text_add_letters(text, shown->letters + start, at - start);
        flowt_text_add_letters(text, written, 2);
        start = at + 1;
    }
    flowt_text_add_letters(text, shown->letters + start, shown->length - start);
    flowt_text_add_letters(text, "\"", 1);
}

/* Lists
 *
 * `size` is how many bytes one item takes. The functions for items are missing
 * when an item is plain memory.
 */

/* No list gets more items than this. The compiler counts on it: MOST_ITEMS in
 * compiler/ranges.flowt is the same number. */
#define MOST_ITEMS (INT64_C(1) << 60)

static void *list_memory(void *items, int64_t room, int64_t size) {
    if (room > MOST_ITEMS || room > INT64_MAX / size) {
        flowt_stop(flowt_memory_message, flowt_memory_message_length);
    }
    return resize(items, room * size);
}

/* Memory for a new list with at least one item. */
void *flowt_list_memory(int64_t count, int64_t size) {
    return list_memory(NULL, count, size);
}

/* The items are lists or things too, which can go on inside each other. Stop
 * before that fills the stack. */
static void check_depth(void) {
    if ((char *)__builtin_frame_address(0) < flowt_stack_limit) {
        flowt_stop(flowt_nested_message, flowt_nested_message_length);
    }
}

/* Where the memory of a list starts. */
static char *list_start(const List *list) {
    char *start = list->items;
    if (list->room < 0) {
        memcpy(&start, start - sizeof start, sizeof start);
    }
    return start;
}

/* Moves the items back to the start of their memory. */
static void settle(List *list, int64_t size) {
    if (list->room < 0) {
        char *start = list_start(list);
        int64_t gone = ((char *)list->items - start) / size;
        memmove(start, list->items, (size_t)(list->count * size));
        list->items = start;
        list->room = gone - list->room;
    }
}

/* Makes room for at least one more item. */
void flowt_list_grow(List *list, int64_t size) {
    if (list->room < 0) {
        if (list->count < -list->room) {
            return;
        }
        int64_t gone = ((char *)list->items - list_start(list)) / size;
        /* Moving them now and then is as good as moving none, if there is much to gain. */
        if (gone < list->count / 2) {
            int64_t larger = list->count * 2;
            char *memory = list_memory(NULL, larger, size);
            memcpy(memory, list->items, (size_t)(list->count * size));
            release(list_start(list));
            list->items = memory;
            list->room = larger;
            return;
        }
        settle(list, size);
        return;
    }
    int64_t room = list->room < 4 ? 4 : list->room * 2;
    list->items = list_memory(list->items, room, size);
    list->room = room;
}

void flowt_list_copy(List *to, const List *from, int64_t size, CopyItem *copy_item) {
    *to = (List){NULL, from->count, from->count};
    if (from->count == 0) {
        return;
    }
    to->items = flowt_list_memory(from->count, size);
    if (copy_item == NULL) {
        memcpy(to->items, from->items, (size_t)(from->count * size));
        return;
    }
    check_depth();
    for (int64_t at = 0; at < from->count; at++) {
        copy_item((char *)to->items + at * size, (const char *)from->items + at * size);
    }
}

bool flowt_list_equal(const List *a, const List *b, int64_t size, EqualItems *equal_items) {
    if (a->count != b->count) {
        return false;
    }
    check_depth();
    for (int64_t at = 0; at < a->count; at++) {
        if (!equal_items((const char *)a->items + at * size, (const char *)b->items + at * size)) {
            return false;
        }
    }
    return true;
}

bool flowt_list_has(const List *list, const void *wanted, int64_t size, EqualItems *equal_items) {
    for (int64_t at = 0; at < list->count; at++) {
        if (equal_items((const char *)list->items + at * size, wanted)) {
            return true;
        }
    }
    return false;
}

/* Adds a list to a text the way it is written in code. */
void flowt_list_show(Text *text, const List *list, int64_t size, ShowItem *show_item) {
    check_depth();
    flowt_text_add_letters(text, "[", 1);
    for (int64_t at = 0; at < list->count; at++) {
        if (at != 0) {
            flowt_text_add_letters(text, ", ", 2);
        }
        show_item(text, (const char *)list->items + at * size);
    }
    flowt_text_add_letters(text, "]", 1);
}

/* Found for a key that isn't there, and what is in a field of its own memory that has
 * no value. It reads as nothing, whatever the type of
 * the value is, and no thing is larger than this. The program has one of its own, so
 * that clang knows what is in it. Only what an older compiler wrote needs this one. */
__attribute__((weak)) const char flowt_no_value[64 << 10];

/* A field that is in memory of its own, because its thing would be inside itself.
 * Going from one to the next can go on for as long as with lists. */

void flowt_apart_copy(void **to, void *const *from, int64_t size, CopyItem *copy_item) {
    if (*from == flowt_no_value) {
        *to = *from;
        return;
    }
    check_depth();
    void *copy = flowt_list_memory(1, size);
    copy_item(copy, *from);
    *to = copy;
}

/* The place of a value that may change. One that is missing gets memory first. */
void *flowt_apart_own(void **field, int64_t size) {
    if (*field == flowt_no_value) {
        *field = flowt_list_memory(1, size);
        *(bool *)*field = false;
    }
    return *field;
}

bool flowt_apart_equal(void *const *a, void *const *b, int64_t size, EqualItems *equal_items) {
    (void)size;
    check_depth();
    return equal_items(*a, *b);
}

void flowt_apart_show(Text *text, void *const *from, int64_t size, ShowItem *show_item) {
    (void)size;
    check_depth();
    show_item(text, *from);
}

int64_t flowt_apart_hash(void *const *from, int64_t size, HashItem *hash_item) {
    (void)size;
    check_depth();
    return hash_item(*from);
}

/* Moves the items after a gap up by one. The item that was there has already
 * been moved out or freed. */
void flowt_list_close(List *list, void *gap, int64_t size) {
    enum { MANY_ITEMS = 32 };
    char *start;
    if (gap == list->items && list->count > MANY_ITEMS && size >= (int64_t)sizeof start) {
        start = list_start(list);
        list->items = (char *)gap + size;
        memcpy((char *)list->items - sizeof start, &start, sizeof start);
        list->room = list->room < 0 ? list->room + 1 : 1 - list->room;
        list->count--;
        return;
    }
    char *next = (char *)gap + size;
    char *end = (char *)list->items + list->count * size;
    memmove(gap, next, (size_t)(end - next));
    list->count--;
}

/* Maps and sets
 *
 * The entries are in one piece of memory, in the order in which they were
 * added. An entry is its hash, its key and its value, and the hash of one that
 * was taken out is 0. The table next to it finds an entry by its hash: each
 * place has the number of an entry plus one, or 0 if it was never used. The
 * bits that this doesn't need have a part of the hash, so that most entries
 * with another key don't have to be looked at. In a large map that takes a long
 * time.
 */

/* Where an entry has its key, if that is a number. */
enum { NUMBER_KEY_AT = sizeof(int64_t) };

/* A place in the table has 32 bits. */
#define MOST_ENTRIES (INT64_C(1) << 31)

typedef struct {
    char *entries;
    int64_t count; /* where a list has it too */
    int64_t used;  /* with the ones that were taken out */
    int64_t room;
    uint32_t *table; /* twice as many places as there is room for entries */
} Map;


/* What is in a map, written by the compiler. A set has no values. The functions
 * that copy and free are missing for plain memory. */
typedef struct {
    int64_t entry_size;
    int64_t key_at;
    int64_t value_at;
    int64_t key_size;
    int64_t value_size;
    HashItem *hash;
    EqualItems *equal_keys;
    CopyItem *copy_key;
    FreeItem *free_key;
    ShowItem *show_key;
    EqualItems *equal_values;
    CopyItem *copy_value;
    FreeItem *free_value;
    ShowItem *show_value;
    /* Whether the keys are whole numbers of 8 bytes. Those are common, and need
     * no calls to be compared. */
    int64_t has_number_keys;
} MapKind;

int64_t flowt_hash_whole(int64_t value) {
    uint64_t mixed = (uint64_t)value * 0x9E3779B97F4A7C15;
    mixed = (mixed ^ (mixed >> 32)) * 0xD6E8FEB86659FD93;
    return (int64_t)(mixed ^ (mixed >> 32));
}

int64_t flowt_hash_decimal(double value) {
    /* 0.0 and -0.0 are equal. */
    double number = value == 0 ? 0 : value;
    int64_t bits;
    memcpy(&bits, &number, sizeof bits);
    return flowt_hash_whole(bits);
}

int64_t flowt_hash_both(int64_t first, int64_t second) {
    return flowt_hash_whole((int64_t)((uint64_t)first * 31 + (uint64_t)second));
}

int64_t flowt_text_hash(const Text *text) {
    uint64_t hash = (uint64_t)text->length;
    const char *at = text->letters;
    int64_t left = text->length;
    for (; left >= 8; left -= 8, at += 8) {
        uint64_t part;
        memcpy(&part, at, 8);
        hash = (hash ^ part) * 0x9E3779B97F4A7C15;
        hash ^= hash >> 32;
    }
    uint64_t part = 0;
    memcpy(&part, at, (size_t)left);
    return flowt_hash_whole((int64_t)(hash ^ part));
}

int64_t flowt_list_hash(const List *list, int64_t size, HashItem *hash_item) {
    check_depth();
    int64_t hash = list->count;
    for (int64_t at = 0; at < list->count; at++) {
        hash = flowt_hash_both(hash, hash_item((const char *)list->items + at * size));
    }
    return hash;
}

static int64_t entry_hash(const char *entry) {
    int64_t hash;
    memcpy(&hash, entry, sizeof hash);
    return hash;
}

static int64_t number_at(const void *place) {
    int64_t number;
    memcpy(&number, place, sizeof number);
    return number;
}

static inline bool same_key(const void *a, const void *b, const MapKind *kind) {
    return kind->has_number_keys ? number_at(a) == number_at(b) : kind->equal_keys(a, b);
}

/* The bits of a place that have the number of an entry. The ones of the hash
 * that say where to start looking are the same ones, and the others are above. */
static inline uint32_t number_bits(const Map *map) {
    return (uint32_t)(map->room * 2 - 1);
}

static inline int64_t entry_number(const Map *map, uint32_t found) {
    return (int64_t)(found & number_bits(map)) - 1;
}

/* What the table has for an entry. */
static inline uint32_t table_value(const Map *map, int64_t number, int64_t hash) {
    return ((uint32_t)hash & ~number_bits(map)) | (uint32_t)(number + 1);
}

/* Memory for this many entries. The processor reads 64 bytes at once, and starts at a
 * multiple of that. An entry that goes over such an edge would take twice as long. */
static char *entries_memory(int64_t room, const MapKind *kind) {
#ifdef FLOWT_GUARDED
    /* This keeps track of the memory of an answer that may stop. */
    return list_memory(NULL, room, kind->entry_size);
#else
    if (room > MOST_ENTRIES || room > (INT64_MAX - 64) / kind->entry_size) {
        flowt_stop(flowt_memory_message, flowt_memory_message_length);
    }
    void *entries;
    if (posix_memalign(&entries, 64, (size_t)(room * kind->entry_size)) != 0) {
        flowt_stop(flowt_memory_message, flowt_memory_message_length);
    }
    return entries;
#endif
}

/* An empty table for this many entries. */
static uint32_t *new_table(int64_t room) {
    if (room > MOST_ENTRIES) {
        flowt_stop(flowt_memory_message, flowt_memory_message_length);
    }
    uint32_t *table = list_memory(NULL, room * 2, sizeof *table);
    return memset(table, 0, (size_t)(room * 2) * sizeof *table);
}

/* The place in the table for this key, or for a new entry with it. */
static inline int64_t table_place(const Map *map, const void *key, int64_t hash, const MapKind *kind) {
    int64_t mask = map->room * 2 - 1;
    int64_t place = hash & mask;
    uint32_t others = ~number_bits(map);
    uint32_t found;
    while ((found = map->table[place]) != 0) {
        const char *entry = map->entries + entry_number(map, found) * kind->entry_size;
        if (((found ^ (uint32_t)hash) & others) == 0 && entry_hash(entry) == hash && same_key(entry + kind->key_at, key, kind)) {
            break;
        }
        place = (place + 1) & mask;
    }
    return place;
}

/* 0 is for entries that were taken out. The highest bit doesn't decide where to look. */
static inline int64_t number_hash(int64_t key) {
    return flowt_hash_whole(key) | INT64_MIN;
}

static inline int64_t key_hash(const void *key, const MapKind *kind) {
    if (kind->has_number_keys) {
        return number_hash(number_at(key));
    }
    int64_t hash = kind->hash(key);
    return hash == 0 ? 1 : hash;
}

/* The last entry that was found, by its number and the entries it is in. Many
 * programs look something up and then store under the same key. It is only a
 * hint: whoever uses it looks at the key. */
static EACH_THREAD struct {
    const char *entries;
    int64_t number;
} last_found;

/* The same as below for a key that is a number. The compiler writes this once more
 * for each such map, in compiler/llvm_parts.flowt, so that looking something up needs
 * no call. The processor can then work on several lookups while it waits for the
 * memory. */
static inline char *find_number(const Map *map, int64_t key, const MapKind *kind) {
    int64_t entry_size = kind->entry_size;
    int64_t hash = number_hash(key);
    uint32_t bits = number_bits(map);
    uint32_t place = (uint32_t)hash & bits;
    uint32_t found;
    while ((found = map->table[place]) != 0) {
        if (((found ^ (uint32_t)hash) & ~bits) == 0) {
            int64_t number = (int64_t)(found & bits) - 1;
            char *entry = map->entries + number * entry_size;
            if (number_at(entry + NUMBER_KEY_AT) == key && entry_hash(entry) != 0) {
                return entry;
            }
        }
        place = (place + 1) & bits;
    }
    return NULL;
}

/* The entry with this key, or NULL. */
static char *find_entry(const Map *map, const void *key, const MapKind *kind) {
    if (map->count == 0) {
        return NULL;
    }
    if (kind->has_number_keys) {
        return find_number(map, number_at(key), kind);
    }
    if (last_found.entries == map->entries && last_found.number < map->used) {
        char *entry = map->entries + last_found.number * kind->entry_size;
        if (entry_hash(entry) != 0 && same_key(entry + kind->key_at, key, kind)) {
            return entry;
        }
    }
    uint32_t found = map->table[table_place(map, key, key_hash(key, kind), kind)];
    if (found == 0) {
        return NULL;
    }
    last_found.entries = map->entries;
    last_found.number = entry_number(map, found);
    return map->entries + last_found.number * kind->entry_size;
}

const void *flowt_map_find(const Map *map, const void *key, const MapKind *kind) {
    const char *entry = find_entry(map, key, kind);
    return entry == NULL ? flowt_no_value : entry + kind->value_at;
}

bool flowt_map_has(const Map *map, const void *key, const MapKind *kind) {
    return find_entry(map, key, kind) != NULL;
}

/* The first entry at or after `at` that is there. */
const char *flowt_map_next(const Map *map, int64_t *at, const MapKind *kind) {
    while (*at < map->used) {
        const char *entry = map->entries + (*at)++ * kind->entry_size;
        if (entry_hash(entry) != 0) {
            return entry;
        }
    }
    return NULL;
}

/* Puts the entries into new memory. The ones that were taken out go away. */
static void move_map(Map *map, int64_t room, const MapKind *kind) {
    Map grown = {.count = map->count, .room = room, .table = new_table(room)};
    grown.entries = entries_memory(room, kind);
    int64_t mask = room * 2 - 1;
    int64_t at = 0;
    const char *entry;
    while ((entry = flowt_map_next(map, &at, kind)) != NULL) {
        memcpy(grown.entries + grown.used * kind->entry_size, entry, (size_t)kind->entry_size);
        int64_t hash = entry_hash(entry);
        int64_t place = hash & mask;
        while (grown.table[place] != 0) {
            place = (place + 1) & mask;
        }
        grown.table[place] = table_value(&grown, grown.used++, hash);
    }
    release(map->entries);
    release(map->table);
    *map = grown;
}

/* Makes room for one more entry. */
static void grow_map(Map *map, const MapKind *kind) {
    int64_t room = map->room;
    if (map->count >= room / 2) {
        room = room == 0 ? 8 : room * 2;
    }
    move_map(map, room, kind);
}

static void copy_item(void *to, const void *from, int64_t size, CopyItem *copy) {
    if (copy == NULL) {
        memcpy(to, from, (size_t)size);
    } else {
        copy(to, from);
    }
}

/* Adds an entry without its key and its value. */
static char *new_entry(Map *map, const void *key, const MapKind *kind) {
    if (map->used == map->room) {
        grow_map(map, kind);
    }
    int64_t hash = key_hash(key, kind);
    int64_t place = table_place(map, key, hash, kind);
    char *entry = map->entries + map->used * kind->entry_size;
    memcpy(entry, &hash, sizeof hash);
    map->table[place] = table_value(map, map->used++, hash);
    map->count++;
    return entry;
}

static void free_entry(char *entry, const MapKind *kind) {
    if (kind->free_key != NULL) {
        kind->free_key(entry + kind->key_at);
    }
    if (kind->free_value != NULL) {
        kind->free_value(entry + kind->value_at);
    }
}

void flowt_map_remove(Map *map, const void *key, const MapKind *kind) {
    char *entry = find_entry(map, key, kind);
    if (entry == NULL) {
        return;
    }
    /* The table still leads here, so that it finds what comes after. */
    memset(entry, 0, sizeof(int64_t));
    free_entry(entry, kind);
    map->count--;
    /* A loop goes past all that were taken out, so there can't be too many. */
    if (map->used >= 64 && map->count < map->used / 4) {
        int64_t room = 8;
        while (room < map->count * 2) {
            room *= 2;
        }
        move_map(map, room, kind);
    }
}

/* Moves the value in. It begins with whether it is there. */
void flowt_map_store(Map *map, const void *key, const void *value, const MapKind *kind) {
    if (!*(const bool *)value) {
        flowt_map_remove(map, key, kind);
        return;
    }
    char *entry = find_entry(map, key, kind);
    if (entry != NULL) {
        if (kind->free_value != NULL) {
            kind->free_value(entry + kind->value_at);
        }
    } else {
        entry = new_entry(map, key, kind);
        copy_item(entry + kind->key_at, key, kind->key_size, kind->copy_key);
    }
    /* The size of a number that may be missing, which needs no call. */
    if (kind->value_size == 16) {
        memcpy(entry + kind->value_at, value, 16);
    } else {
        memcpy(entry + kind->value_at, value, (size_t)kind->value_size);
    }
}

/* Moves the item in, or frees it if there is one like it. */
void flowt_set_add(Map *set, void *item, const MapKind *kind) {
    if (find_entry(set, item, kind) != NULL) {
        if (kind->free_key != NULL) {
            kind->free_key(item);
        }
        return;
    }
    char *entry = new_entry(set, item, kind);
    memcpy(entry + kind->key_at, item, (size_t)kind->key_size);
}

void flowt_map_copy(Map *to, const Map *from, const MapKind *kind) {
    *to = (Map){0};
    if (from->count == 0) {
        return;
    }
    check_depth();
    int64_t room = 8;
    while (room < from->count) {
        room *= 2;
    }
    to->entries = entries_memory(room, kind);
    to->table = new_table(room);
    to->room = room;
    int64_t at = 0;
    const char *entry;
    while ((entry = flowt_map_next(from, &at, kind)) != NULL) {
        char *copy = new_entry(to, entry + kind->key_at, kind);
        copy_item(copy + kind->key_at, entry + kind->key_at, kind->key_size, kind->copy_key);
        copy_item(copy + kind->value_at, entry + kind->value_at, kind->value_size,
                  kind->copy_value);
    }
}

/* Giving back what is inside of lists and maps
 *
 * They can be inside each other more deeply than the stack has room for. This
 * must not stop the program, so what comes too deep waits until there is room
 * again. */

typedef struct {
    /* One of them has something in it, and `kind` is only there for a map. */
    List list;
    Map map;
    int64_t size;
    FreeItem *free_item;
    const MapKind *kind;
} Waiting;

static EACH_THREAD Waiting *waiting;
static EACH_THREAD int64_t waiting_count;
static EACH_THREAD int64_t waiting_room;
/* How many of these are inside each other at the moment. */
static EACH_THREAD int64_t freeing;

enum { DEEPEST_FREEING = 500 };

static void free_items(const List *list, int64_t size, FreeItem *free_item) {
    for (int64_t at = 0; at < list->count; at++) {
        free_item((char *)list->items + at * size);
    }
    release(list_start(list));
}

static void free_entries(const Map *map, const MapKind *kind) {
    int64_t at = 0;
    const char *entry;
    while ((entry = flowt_map_next(map, &at, kind)) != NULL) {
        free_entry((char *)entry, kind);
    }
    release(map->entries);
    release(map->table);
}

/* Goes on inside of a list or a map. The first one of all also takes care of
 * those that have to wait. */
static void free_inside(const Waiting *next) {
    bool is_first = freeing == 0;
    bool has_room = (char *)__builtin_frame_address(0) >= flowt_stack_limit;
    if (!is_first && (freeing == DEEPEST_FREEING || !has_room)) {
        if (waiting_count == waiting_room) {
            int64_t room = waiting_room == 0 ? 16 : waiting_room * 2;
            Waiting *larger = realloc(waiting, (size_t)room * sizeof *waiting);
            if (larger == NULL) {
                /* An answer of a web site can stop without the program. */
                freeing = 0;
                waiting_count = 0;
                flowt_stop(flowt_memory_message, flowt_memory_message_length);
            }
            waiting = larger;
            waiting_room = room;
        }
        waiting[waiting_count++] = *next;
        return;
    }
    freeing++;
    Waiting now = *next;
    for (;;) {
        if (now.kind == NULL) {
            free_items(&now.list, now.size, now.free_item);
        } else {
            free_entries(&now.map, now.kind);
        }
        if (!is_first || waiting_count == 0) {
            break;
        }
        now = waiting[--waiting_count];
    }
    freeing--;
    if (is_first) {
        free(waiting);
        waiting = NULL;
        waiting_room = 0;
    }
}

void flowt_list_free(List *list, int64_t size, FreeItem *free_item) {
    if (list->room == 0) {
        return;
    }
    if (free_item == NULL) {
        release(list_start(list));
        return;
    }
    free_inside(&(Waiting){.list = *list, .size = size, .free_item = free_item});
}

/* There is nothing at this place if reading a value for it failed. */
void flowt_apart_free(void **from, int64_t size, FreeItem *free_item) {
    if (*from == NULL || *from == flowt_no_value) {
        return;
    }
    /* Inside of something else that is being freed there is often nothing to wait for. */
    bool has_room = (char *)__builtin_frame_address(0) >= flowt_stack_limit;
    if (free_item != NULL && freeing > 0 && freeing < DEEPEST_FREEING && has_room) {
        freeing++;
        free_item(*from);
        freeing--;
        release(*from);
        return;
    }
    List one = {.items = *from, .count = 1, .room = 1};
    flowt_list_free(&one, size, free_item);
}

void flowt_map_free(Map *map, const MapKind *kind) {
    if (map->room == 0) {
        return;
    }
    if (kind->free_key == NULL && kind->free_value == NULL) {
        release(map->entries);
        release(map->table);
        return;
    }
    free_inside(&(Waiting){.map = *map, .kind = kind});
}

/* The order doesn't matter. */
bool flowt_map_equal(const Map *a, const Map *b, const MapKind *kind) {
    if (a->count != b->count) {
        return false;
    }
    check_depth();
    int64_t at = 0;
    const char *entry;
    while ((entry = flowt_map_next(a, &at, kind)) != NULL) {
        const char *other = find_entry(b, entry + kind->key_at, kind);
        if (other == NULL || (kind->equal_values != NULL &&
                              !kind->equal_values(entry + kind->value_at, other + kind->value_at))) {
            return false;
        }
    }
    return true;
}

/* Adds a map or a set to a text the way it is written in code. */
void flowt_map_show(Text *text, const Map *map, const MapKind *kind) {
    check_depth();
    flowt_text_add_letters(text, "[", 1);
    int64_t at = 0;
    bool is_first = true;
    const char *entry;
    while ((entry = flowt_map_next(map, &at, kind)) != NULL) {
        if (!is_first) {
            flowt_text_add_letters(text, ", ", 2);
        }
        is_first = false;
        kind->show_key(text, entry + kind->key_at);
        if (kind->show_value != NULL) {
            flowt_text_add_letters(text, ": ", 2);
            kind->show_value(text, entry + kind->value_at);
        }
    }
    flowt_text_add_letters(text, "]", 1);
}

/* Stops because a list has no item at `position`. The message has places for
 * the position and the count, which are only known now. */
_Noreturn void flowt_stop_item(const char *message, int64_t length, int64_t position_at,
                               int64_t count_at, int64_t position, bool has_sign, int64_t count) {
    Text text;
    flowt_text_start(&text);
    flowt_text_add_letters(&text, message, position_at);
    flowt_text_add_whole(&text, position, has_sign);
    flowt_text_add_letters(&text, message + position_at, count_at - position_at);
    flowt_text_add_whole(&text, count, true);
    flowt_text_add_letters(&text, message + count_at, length - count_at);
    flowt_stop(text.letters, text.length);
}

/* Adds a text the way it is written inside a JSON string. */
static void add_json(Text *text, const Text *added) {
    static const char digits[] = "0123456789abcdef";
    int64_t start = 0;
    for (int64_t at = 0; at < added->length; at++) {
        unsigned char letter = (unsigned char)added->letters[at];
        if (letter >= 0x20 && letter != '"' && letter != '\\') {
            continue;
        }
        char written[] = {'\\', 'u', '0', '0', digits[letter >> 4], digits[letter & 15]};
        flowt_text_add_letters(text, added->letters + start, at - start);
        flowt_text_add_letters(text, written, sizeof written);
        start = at + 1;
    }
    flowt_text_add_letters(text, added->letters + start, added->length - start);
}

/* Stops with the reason that the program gives. It goes in the message at
 * `reason_at`, which is inside a JSON string if `json` is set. */
_Noreturn void flowt_stop_reason(const char *message, int64_t length, int64_t reason_at,
                                 Text *reason, bool json) {
    Text text;
    flowt_text_start(&text);
    flowt_text_add_letters(&text, message, reason_at);
    if (json) {
        add_json(&text, reason);
    } else {
        flowt_text_add_text(&text, reason);
    }
    flowt_text_add_letters(&text, message + reason_at, length - reason_at);
    flowt_text_free(reason);
    flowt_stop(text.letters, text.length);
}
