/* The same steps as matrix.flowt. */

#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>

typedef struct {
    int64_t size;
    double *cells;
} Matrix;

static double *room_for(int64_t count) {
    double *cells = malloc((size_t)count * sizeof *cells);
    if (cells == NULL) {
        exit(1);
    }
    return cells;
}

static Matrix filled(int64_t size, int64_t seed) {
    double *cells = room_for(size * size);
    for (int64_t row = 0; row < size; row++) {
        for (int64_t column = 0; column < size; column++) {
            int64_t number = (row * 31 + column * 17 + seed) % 100;
            cells[row * size + column] = (double)number / 10;
        }
    }
    return (Matrix){size, cells};
}

static Matrix product(const Matrix *left, const Matrix *right) {
    int64_t size = left->size;
    double *restrict cells = room_for(size * size);
    for (int64_t i = 0; i < size * size; i++) {
        cells[i] = 0;
    }
    for (int64_t row = 0; row < size; row++) {
        for (int64_t middle = 0; middle < size; middle++) {
            double factor = left->cells[row * size + middle];
            for (int64_t column = 0; column < size; column++) {
                cells[row * size + column] += factor * right->cells[middle * size + column];
            }
        }
    }
    return (Matrix){size, cells};
}

int main(void) {
    Matrix grid = filled(700, 1);
    for (int64_t round = 1; round <= 3; round++) {
        Matrix right = filled(700, round);
        Matrix next = product(&grid, &right);
        free(grid.cells);
        free(right.cells);
        grid = next;
        for (int64_t place = 0; place < grid.size * grid.size; place++) {
            grid.cells[place] /= 10000;
        }
    }
    printf("%.6f %.6f\n", grid.cells[0], grid.cells[250000]);
    free(grid.cells);
}
