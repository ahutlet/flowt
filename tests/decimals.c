/* Prints each 8-byte decimal it reads: in full, and with 0, 2 and 20 decimals.
 * Built with the runtime by decimals.rs. */

#include <stdint.h>
#include <stdio.h>

void flowt_print_decimal(double value);
void flowt_print_rounded(double value, int64_t places);
void flowt_print_end(void);

const char flowt_memory_message[] = "memory";
const int64_t flowt_memory_message_length = 6;
const char flowt_output_message[] = "output";
const int64_t flowt_output_message_length = 6;

void flowt_main(void) {
    double value;
    while (fread(&value, sizeof value, 1, stdin) == 1) {
        flowt_print_decimal(value);
        flowt_print_end();
        for (int i = 0; i < 3; i++) {
            flowt_print_rounded(value, (int64_t[]){0, 2, 20}[i]);
            flowt_print_end();
        }
    }
}
