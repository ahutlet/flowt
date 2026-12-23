/* What tests/run/foreign_calls.flowt calls. */
#include <stdbool.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

int8_t small_sum(int8_t a, uint8_t b, int16_t c, uint16_t d) {
    return (int8_t)(a + b + c + d);
}
uint8_t below_zero(int8_t a, int16_t b, int32_t c, int64_t d) {
    return a < 0 && b < 0 && c < 0 && d < 0;
}
int8_t minus_one(void) { return -1; }
uint16_t largest(void) { return 65535; }
uint64_t huge(uint64_t n) { return n + 1; }
float half(float x) { return x / 2; }
double sum(double a, float b) { return a + (double)b; }
bool turned(bool x) { return !x; }

static int calls;
void count_call(void) { calls++; }
int call_count(void) { return calls; }

/* Parts of a larger number. On some machines the rest of it stays in the
 * register, so whoever gets the small number may not look at that. */
int8_t low_byte(int32_t wide) { return (int8_t)wide; }
uint16_t low_half(int64_t wide) { return (uint16_t)wide; }
bool is_odd(int32_t wide) { return wide & 1; }
typedef int64_t Seen(int8_t byte, uint16_t half, bool odd);
int64_t show_parts(int32_t wide, Seen *seen) {
    return seen((int8_t)wide, (uint16_t)wide, (bool)(wide & 1));
}
typedef int8_t Small(int32_t wide);
int64_t from_small(Small *small, int32_t wide) { return (int64_t)small(wide) * 2; }

/* Text */
int32_t bytes_in(const char *text) { return (int32_t)strlen(text); }
int32_t bytes_if_any(const char *text) { return text == NULL ? -1 : bytes_in(text); }
const char *greeting(void) { return "hé from C"; }
const char *no_text(void) { return NULL; }
const char *bad_text(void) { return "a\xff" "b"; }
static char joined[64];
const char *join(const char *a, const char *b) {
    snprintf(joined, sizeof joined, "%s+%s", a, b);
    return joined;
}

/* Things and lists */
typedef struct {
    float x;
    float y;
} Point;
typedef struct {
    uint8_t kind;
    Point at;
    bool down;
    int64_t time;
    uint16_t last;
} Event;
float across(const Point *a, const Point *b) { return b->x - a->x + (b->y - a->y); }
bool next_event(Event *event) {
    event->kind++;
    event->at.y = 2.5f;
    event->down = !event->down;
    event->time = -5;
    event->last = 65535;
    return event->kind < 3;
}
int64_t total(const int32_t *items, int64_t count) {
    int64_t sum = 0;
    for (int64_t at = 0; at < count; at++) {
        sum += items[at];
    }
    return sum;
}
void fill(uint8_t *items, int64_t count, uint8_t with) { memset(items, with, (size_t)count); }
void both(int32_t *a, double *b) {
    *a = -7;
    *b = 1.5;
}

/* Handles */
typedef struct {
    int32_t value;
} Counter;
Counter *counter_new(int32_t start) {
    if (start < 0) {
        return NULL;
    }
    Counter *counter = malloc(sizeof *counter);
    counter->value = start;
    return counter;
}
int32_t counter_next(Counter *counter) { return counter == NULL ? -1 : counter->value++; }
void counter_free(Counter *counter) { free(counter); }

/* Functions that C calls */
typedef int8_t Change(int8_t value, bool last);
int32_t change_all(const int8_t *items, int64_t count, Change *change) {
    int32_t sum = 0;
    for (int64_t at = 0; at < count; at++) {
        sum += change(items[at], at == count - 1);
    }
    return sum;
}
void each_counter(Counter *counter, void (*act)(Counter *)) {
    act(counter);
    act(counter);
}
