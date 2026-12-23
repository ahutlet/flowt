/* The same steps as spectral_norm.flowt. */

#include <math.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>

static double cell(int64_t row, int64_t column) {
    return 1.0 / (double)((row + column) * (row + column + 1) / 2 + row + 1);
}

static void times(const double *restrict values, double *restrict result, int64_t size) {
    for (int64_t row = 0; row < size; row++) {
        double total = 0;
        for (int64_t column = 0; column < size; column++) {
            total += cell(row, column) * values[column];
        }
        result[row] = total;
    }
}

static void times_turned(const double *restrict values, double *restrict result, int64_t size) {
    for (int64_t row = 0; row < size; row++) {
        double total = 0;
        for (int64_t column = 0; column < size; column++) {
            total += cell(column, row) * values[column];
        }
        result[row] = total;
    }
}

static double *filled(double value, int64_t size) {
    double *list = malloc((size_t)size * sizeof *list);
    if (list == NULL) {
        exit(1);
    }
    for (int64_t i = 0; i < size; i++) {
        list[i] = value;
    }
    return list;
}

int main(void) {
    int64_t size = 3000;
    double *u = filled(1, size), *v = filled(0, size), *between = filled(0, size);
    for (int round = 0; round < 10; round++) {
        times(u, between, size);
        times_turned(between, v, size);
        times(v, between, size);
        times_turned(between, u, size);
    }
    double uv = 0, vv = 0;
    for (int64_t i = 0; i < size; i++) {
        uv += u[i] * v[i];
        vv += v[i] * v[i];
    }
    printf("%.9f\n", sqrt(uv / vv));
    free(u);
    free(v);
    free(between);
}
