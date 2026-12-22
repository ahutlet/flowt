/* Reads pairs of a decimal and whether it is a Float32 (1 or 0), and prints
 * each decimal in full, and with 0, 2 and 20 decimals.
 * Built with the runtime by decimals.rs. */

#include <stdbool.h>
#include <stdint.h>
#include <stdio.h>

void flowt_print_decimal(double value, bool small);
void flowt_print_rounded(double value, bool small, int64_t places);
void flowt_print_end(void);

const char flowt_memory_message[] = "memory";
const int64_t flowt_memory_message_length = 6;
const char flowt_output_message[] = "output";
const int64_t flowt_output_message_length = 6;
const char flowt_nested_message[] = "nested";
const int64_t flowt_nested_message_length = 6;

void flowt_main(void) {
    double pair[2];
    while (fread(pair, sizeof pair, 1, stdin) == 1) {
        double value = pair[0];
        bool small = pair[1] != 0;
        flowt_print_decimal(value, small);
        flowt_print_end();
        for (int i = 0; i < 3; i++) {
            flowt_print_rounded(value, small, (int64_t[]){0, 2, 20}[i]);
            flowt_print_end();
        }
    }
}
