#include "barn.h"
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

int main(int count, char **arguments) {
    (void)arguments;
    printf("%lld\n", (long long)barn_add_up(-100, 65535, 7));
    printf("%d\n", barn_small(-128));
    printf("%d %d\n", barn_is_long("hé!"), barn_is_long("hello"));
    char *shouted = barn_shouted("été");
    printf("%s\n", shouted);
    free(shouted);
    char *mended = barn_shouted("a\xff");
    printf("%zu\n", strlen(mended));
    free(mended);
    barn_Spot spot = {3, 4, true};
    printf("%g\n", barn_distance(&spot));
    barn_Field field = {spot, 7};
    barn_move(&field, 0.5f);
    printf("%g %g %d %d\n", field.corner.x, field.corner.y, field.corner.is_free, field.size);
    int32_t number = 4;
    barn_next(&number);
    printf("%d\n", number);
    printf("%lld\n", (long long)barn_count_down(1000));
    printf("%lld\n", (long long)barn_primes_below(1000));
    printf("%lld\n", (long long)barn_divide(9, 2));
    fflush(stdout);
    if (count > 1) {
        barn_divide(1, 0);
    }
    return 0;
}
