/* The same steps as sort.flowt. */

#include <inttypes.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>

static void sort(int64_t *numbers, int64_t first, int64_t last) {
    if (first >= last) {
        return;
    }
    int64_t middle = numbers[(first + last) / 2];
    int64_t low = first, high = last;
    while (low <= high) {
        while (numbers[low] < middle) {
            low++;
        }
        while (numbers[high] > middle) {
            high--;
        }
        if (low <= high) {
            int64_t kept = numbers[low];
            numbers[low] = numbers[high];
            numbers[high] = kept;
            low++;
            high--;
        }
    }
    sort(numbers, first, high);
    sort(numbers, low, last);
}

int main(void) {
    /* The list grows as it is filled, like the one in Flowt. */
    int64_t count = 0, room = 0, *numbers = NULL, seed = 42;
    for (int64_t i = 1; i <= 10000000; i++) {
        seed = (seed * 1103515245 + 12345) % 2147483648;
        if (count == room) {
            room = room == 0 ? 4 : room * 2;
            numbers = realloc(numbers, (size_t)room * sizeof *numbers);
            if (numbers == NULL) {
                return 1;
            }
        }
        numbers[count++] = seed;
    }

    sort(numbers, 0, count - 1);

    for (int64_t i = 1; i < count; i++) {
        if (numbers[i - 1] > numbers[i]) {
            printf("Wrong at %" PRId64 ".\n", i);
        }
    }
    printf("%" PRId64 " %" PRId64 " %" PRId64 "\n", numbers[0], numbers[5000000], numbers[9999999]);
    free(numbers);
}
