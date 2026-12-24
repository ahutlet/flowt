/* The same steps as collatz.flowt. */

#include <inttypes.h>
#include <stdint.h>
#include <stdio.h>

int main(void) {
    int64_t best = 0;
    int64_t most = 0;
    for (int64_t start = 1; start <= 3000000; start++) {
        int64_t n = start;
        int64_t steps = 0;
        while (n != 1) {
            if (n % 2 == 0) {
                n = n / 2;
            } else {
                n = 3 * n + 1;
            }
            steps++;
        }
        if (steps > most) {
            most = steps;
            best = start;
        }
    }
    printf("%" PRId64 " %" PRId64 "\n", best, most);
}
